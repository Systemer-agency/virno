//! Request bodies without a live session. Where a login is required, a body without a live session
//! is at most [`MAX_BODY_WITHOUT_SESSION`], decided from the headers before the body is read (a
//! larger `Content-Length` is rejected unread; a body with no `Content-Length`, or with a false
//! one, stops being read at the bound). A body larger than [`BIG_BODY_BYTES`] without a live
//! session waits for one of [`BIG_BODY_JOBS`] turns before it is read and parsed, holds the turn
//! until its response, and is read for a limited time at most. A live session (a user's or an agent
//! token's) reads up to [`MAX_BODY_BYTES`] and never waits in that queue.
//!
//! The bodies here are generated as they are read ([`feed`]): a server that reads what it must not
//! hits a stream error, and the test fails on the count of bytes it took, not on the machine
//! running out of memory (eight bodies of millions of small values parsed at once take more than 12
//! GB).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::build_app;
use axum::body::{Body, Bytes};
use axum::http::Request;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use server::{
    AppState, BIG_BODY_BYTES, BIG_BODY_JOBS, BIG_BODY_READ_FOR, MAX_BATCH_ITEMS, MAX_BODY_BYTES,
    MAX_BODY_VALUES, MAX_BODY_WITHOUT_SESSION,
};
use tower::ServiceExt;

use crate::without_session::{agent, app_mode, login, one, request, runtime};

/// The size of a piece of a [`feed`].
pub(crate) const PIECE: usize = 64 * 1024;

/// What a [`feed`] sends.
#[derive(Clone, Copy)]
pub(crate) enum Fill {
    /// `{"jsonrpc":"2.0","id":1,"method":"system.info.get","params":{"x":[[],[],…[]]}}`:
    /// millions of small values — the most expensive body to parse.
    Small,
    /// The same request with one long string instead: a legitimate big body that is cheap to parse.
    Text,
}

impl Fill {
    fn head(self) -> &'static str {
        match self {
            Fill::Small => r#"{"jsonrpc":"2.0","id":1,"method":"system.info.get","params":{"x":["#,
            Fill::Text => r#"{"jsonrpc":"2.0","id":1,"method":"system.info.get","params":{"x":""#,
        }
    }
    fn tail(self) -> &'static str {
        match self {
            Fill::Small => "[]]}}",
            Fill::Text => "\"}}",
        }
    }
    fn unit(self) -> &'static str {
        match self {
            Fill::Small => "[],",
            Fill::Text => "a",
        }
    }
}

/// A body of `total` bytes generated as it is read, in pieces of [`PIECE`]: `pulled` counts what
/// the server took; past `stop` bytes the stream fails instead of giving more; with `hold`, the
/// stream waits for `go` after that many bytes (a client that sends slowly or not at all).
pub(crate) struct Feed {
    total: usize,
    stop: usize,
    fill: Fill,
    hold: Option<(usize, Arc<tokio::sync::Notify>)>,
}

impl Feed {
    pub(crate) fn new(total: usize, fill: Fill) -> Feed {
        Feed {
            total,
            stop: usize::MAX,
            fill,
            hold: None,
        }
    }
    pub(crate) fn stop_at(mut self, stop: usize) -> Feed {
        self.stop = stop;
        self
    }
    pub(crate) fn hold_at(mut self, at: usize, go: Arc<tokio::sync::Notify>) -> Feed {
        self.hold = Some((at, go));
        self
    }
}

/// The text of a feed of `fill`, `total` bytes long: the head, units, the tail.
fn text_of(fill: Fill, total: usize) -> Vec<u8> {
    let (head, tail, unit) = (fill.head(), fill.tail(), fill.unit());
    let body = total - head.len() - tail.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(head.as_bytes());
    // `[],` units end with a comma; the tail closes the array with one more value
    let units = body / unit.len();
    for _ in 0..units {
        out.extend_from_slice(unit.as_bytes());
    }
    out.resize(head.len() + body, b' ');
    out.extend_from_slice(tail.as_bytes());
    out
}

pub(crate) fn feed(f: Feed, pulled: Arc<AtomicUsize>) -> Body {
    let Feed {
        total,
        stop,
        fill,
        hold,
    } = f;
    // The text is made lazily, once per feed, only if the server reads past the head, so a feed
    // that is rejected unread costs nothing.
    let text: Arc<std::sync::OnceLock<Bytes>> = Arc::new(std::sync::OnceLock::new());
    let stream = futures_util::stream::unfold(0usize, move |sent| {
        let pulled = pulled.clone();
        let text = text.clone();
        let hold = hold.clone();
        async move {
            if sent >= total {
                return None;
            }
            if sent >= stop {
                let past = std::io::Error::other("the server read past what it may read");
                return Some((Err(past), total));
            }
            if let Some((at, go)) = &hold
                && sent >= *at
                && sent < at + PIECE
            {
                go.notified().await;
            }
            let all = text.get_or_init(|| Bytes::from(text_of(fill, total)));
            let n = PIECE.min(total - sent);
            pulled.fetch_add(n, Ordering::SeqCst);
            Some((Ok(all.slice(sent..sent + n)), sent + n))
        }
    });
    Body::from_stream(stream)
}

/// How the request names its length.
#[derive(Clone, Copy)]
enum Length {
    /// `Content-Length` with the true length.
    True,
    /// No `Content-Length` (chunked).
    None,
    /// A `Content-Length` that states this value, whatever the body is.
    Says(usize),
}

/// `POST <path>` of `body` with `token` through the router: the status and the answer.
async fn post(
    state: &AppState,
    path: &str,
    token: Option<&str>,
    length: (Length, usize),
    body: Body,
) -> (u16, Value) {
    let mut request = Request::builder()
        .method("POST")
        .uri(path)
        .header("content-type", "application/json");
    match length {
        (Length::True, n) | (Length::Says(n), _) => {
            request = request.header("content-length", n.to_string());
        }
        (Length::None, _) => {}
    }
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    let resp = server::router(state.clone())
        .oneshot(request.body(body).expect("request"))
        .await
        .expect("response");
    let status = resp.status().as_u16();
    let bytes = resp.into_body().collect().await.expect("body").to_bytes();
    let answer = serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| json!({"not-json": String::from_utf8_lossy(&bytes)}));
    (status, answer)
}

/// A small request of `body` text through the router.
async fn post_text(state: &AppState, token: Option<&str>, body: String) -> (u16, Value) {
    let n = body.len();
    post(state, "/rpc", token, (Length::True, n), Body::from(body)).await
}

/// The refusal of a body past [`MAX_BODY_WITHOUT_SESSION`] without a live session.
#[track_caller]
fn assert_too_big_without_session(status: u16, got: &Value, what: &str) {
    assert_eq!(status, 413, "{what}: {got}");
    assert_eq!(got["jsonrpc"], "2.0", "{what}: {got}");
    assert_eq!(got["id"], Value::Null, "{what}: {got}");
    assert_eq!(got["error"]["code"], -32600, "{what}: {got}");
    assert_eq!(
        got["error"]["data"],
        json!({"kind": "BODY_TOO_LARGE_WITHOUT_SESSION", "maxBytes": MAX_BODY_WITHOUT_SESSION}),
        "{what}: {got}"
    );
    let message = got["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("12 МБ"), "{what}: {message}");
}

#[track_caller]
fn assert_busy(status: u16, got: &Value, what: &str) {
    assert_eq!(status, 200, "{what}: {got}");
    assert_eq!(got["id"], Value::Null, "{what}: {got}");
    assert_eq!(got["error"]["code"], 1009, "{what}: {got}");
    assert_eq!(got["error"]["data"]["kind"], "BUSY", "{what}: {got}");
}

/// Eight 32 MB bodies of millions of small values arrive at once without a live session (no token,
/// a made-up secret of the real database, an ended session): each is rejected from its
/// `Content-Length` without a byte of it read, and the server serves the next request. Reading and
/// parsing each in full would take 2.6 GB a body, and with eight of them the kernel would kill the
/// server at 12 GB.
#[test]
fn eight_big_bodies_without_a_session_are_refused_unread() {
    let dir = tempfile::tempdir().expect("dir");
    let (state, base, _person, user) = app_mode(dir.path());
    let ended = login(&state, &base, &user);
    one(&state, Some(&ended), "auth.logout", json!({}));
    let made_up = format!("{base}.abcdef");
    let rt = runtime();
    let tokens: Vec<Option<String>> = vec![
        None,
        None,
        None,
        None,
        Some(made_up.clone()),
        Some(made_up),
        Some(ended.clone()),
        Some(ended),
    ];
    let pulled = Arc::new(AtomicUsize::new(0));
    let started = Instant::now();
    let answers = rt.block_on(async {
        let mut jobs = Vec::new();
        for token in tokens {
            let state = state.clone();
            let body = feed(
                Feed::new(MAX_BODY_BYTES, Fill::Small).stop_at(2 * BIG_BODY_BYTES),
                pulled.clone(),
            );
            jobs.push(tokio::spawn(async move {
                post(
                    &state,
                    "/rpc",
                    token.as_deref(),
                    (Length::True, MAX_BODY_BYTES),
                    body,
                )
                .await
            }));
        }
        let mut out = Vec::new();
        for job in jobs {
            out.push(job.await.expect("job"));
        }
        out
    });
    for (n, (status, got)) in answers.iter().enumerate() {
        assert_too_big_without_session(*status, got, &format!("body {n}"));
    }
    assert_eq!(
        pulled.load(Ordering::SeqCst),
        0,
        "a body refused from its Content-Length was read"
    );
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "{:?}",
        started.elapsed()
    );
    // The server is alive and serves.
    let (status, got) = rt.block_on(post_text(
        &state,
        None,
        request(1, "system.info.get", json!({})).to_string(),
    ));
    assert_eq!(status, 200, "{got}");
    assert!(got.get("result").is_some(), "{got}");
}

/// A 13 MB body without a live session is rejected before it is parsed, however its length is
/// given: with a true `Content-Length`, unread; without one (chunked) or with a false one, read
/// only up to the bound. With a live session the same body is read and answered.
#[test]
fn a_body_past_the_bound_without_a_session_is_refused_before_it_is_parsed() {
    let dir = tempfile::tempdir().expect("dir");
    let (state, base, person, _user) = app_mode(dir.path());
    let rt = runtime();
    let size = 13_000_000;
    let past = MAX_BODY_WITHOUT_SESSION + 2 * PIECE;
    let made_up = format!("{base}.abcdef");
    for (what, token, length, most) in [
        ("Content-Length, без токена", None, Length::True, 0),
        (
            "Content-Length, чужий секрет",
            Some(made_up.as_str()),
            Length::True,
            0,
        ),
        ("без Content-Length", None, Length::None, past),
        ("Content-Length бреше", None, Length::Says(1000), past),
        (
            "без Content-Length, чужий секрет",
            Some(made_up.as_str()),
            Length::None,
            past,
        ),
    ] {
        let pulled = Arc::new(AtomicUsize::new(0));
        let body = feed(Feed::new(size, Fill::Small).stop_at(past), pulled.clone());
        let (status, got) = rt.block_on(post(&state, "/rpc", token, (length, size), body));
        assert_too_big_without_session(status, &got, what);
        let read = pulled.load(Ordering::SeqCst);
        assert!(read <= most, "{what}: read {read} bytes, at most {most}");
    }
    // With a live session, the same size is read and answered (a long string, cheap to parse).
    for length in [Length::True, Length::None] {
        let pulled = Arc::new(AtomicUsize::new(0));
        let body = feed(Feed::new(size, Fill::Text), pulled.clone());
        let (status, got) = rt.block_on(post(&state, "/rpc", Some(&person), (length, size), body));
        assert_eq!(status, 200, "{got}");
        assert!(got.get("result").is_some(), "{got}");
        assert_eq!(pulled.load(Ordering::SeqCst), size);
    }
}

/// The queue of big bodies without a live session: two bodies larger than [`BIG_BODY_BYTES`] hold
/// the two turns while they are read (here their clients stop sending), and a third one waits and,
/// after the wait, is rejected unread with 1009 `BUSY`. Meanwhile the login, a small request
/// without a login and a big body of a live session are served. A client that breaks its connection
/// frees its turn at once, and the other body is served when its client sends the rest.
#[test]
fn the_third_big_body_without_a_session_waits_and_is_refused() {
    assert_eq!(BIG_BODY_JOBS, 2);
    let dir = tempfile::tempdir().expect("dir");
    let (state, base, person, user) = app_mode(dir.path());
    let rt = runtime();
    let size = 2 * BIG_BODY_BYTES;
    let (stalled, held) = rt.block_on(async {
        let mut stalled = Vec::new();
        let mut held = Vec::new();
        for _ in 0..BIG_BODY_JOBS {
            let go = Arc::new(tokio::sync::Notify::new());
            let pulled = Arc::new(AtomicUsize::new(0));
            let body = feed(
                Feed::new(size, Fill::Text).hold_at(BIG_BODY_BYTES, go.clone()),
                pulled.clone(),
            );
            let state = state.clone();
            let job = tokio::spawn(async move {
                post(&state, "/rpc", None, (Length::True, size), body).await
            });
            // The turn is taken before the body is read: the first byte read means it is held.
            let waited = Instant::now();
            while pulled.load(Ordering::SeqCst) < BIG_BODY_BYTES {
                assert!(waited.elapsed() < Duration::from_secs(20), "never read");
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            stalled.push((job, go));
            held.push(pulled);
        }
        (stalled, held)
    });

    // The third waits for a turn and is refused unread.
    let pulled = Arc::new(AtomicUsize::new(0));
    let started = Instant::now();
    let (status, got) = rt.block_on(post(
        &state,
        "/rpc",
        None,
        (Length::True, size),
        feed(Feed::new(size, Fill::Text), pulled.clone()),
    ));
    let waited = started.elapsed();
    assert_busy(status, &got, "the third big body");
    assert_eq!(pulled.load(Ordering::SeqCst), 0, "the third body was read");
    assert!(
        waited >= Duration::from_millis(4500) && waited < Duration::from_secs(15),
        "{waited:?}"
    );

    // meanwhile: the login, a small call without a login, a big body of a live session
    let started = Instant::now();
    let (status, got) = rt.block_on(post_text(
        &state,
        None,
        request(
            1,
            "auth.login",
            json!({"baseId": base, "userId": user, "password": crate::app_client::PASSWORD}),
        )
        .to_string(),
    ));
    assert_eq!(status, 200, "{got}");
    assert!(got["result"]["token"].is_string(), "{got}");
    let (status, got) = rt.block_on(post_text(
        &state,
        None,
        request(1, "auth.status.get", json!({})).to_string(),
    ));
    assert_eq!(status, 200, "{got}");
    assert!(got.get("result").is_some(), "{got}");
    let (status, got) = rt.block_on(post(
        &state,
        "/rpc",
        Some(&person),
        (Length::True, size),
        feed(Feed::new(size, Fill::Text), Arc::new(AtomicUsize::new(0))),
    ));
    assert_eq!(status, 200, "{got}");
    assert!(got.get("result").is_some(), "{got}");
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "{:?}",
        started.elapsed()
    );

    // A broken connection frees its turn: the next big body is served at once.
    let mut stalled = stalled.into_iter();
    let (first, _) = stalled.next().expect("first");
    first.abort();
    let started = Instant::now();
    let (status, got) = rt.block_on(async {
        // The abort reaches the task at its next poll.
        let _ = first.await;
        post(
            &state,
            "/rpc",
            None,
            (Length::True, size),
            feed(Feed::new(size, Fill::Text), Arc::new(AtomicUsize::new(0))),
        )
        .await
    });
    assert_eq!(status, 200, "{got}");
    assert!(got.get("result").is_some(), "{got}");
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "{:?}",
        started.elapsed()
    );

    // The other client sends the rest: its request is served.
    let (second, go) = stalled.next().expect("second");
    go.notify_one();
    let (status, got) = rt.block_on(second).expect("second job");
    assert_eq!(status, 200, "{got}");
    assert!(got.get("result").is_some(), "{got}");
    assert_eq!(held[1].load(Ordering::SeqCst), size);
}

/// A body without a live session that arrives too slowly does not keep its turn: past the read time
/// limit ([`BIG_BODY_READ_FOR`], shortened here) it is rejected (408, `data.kind`
/// `BODY_TOO_SLOW_WITHOUT_SESSION`), and the turn goes to the next one.
#[test]
fn a_slow_body_without_a_session_does_not_keep_its_turn() {
    assert!(BIG_BODY_READ_FOR >= Duration::from_secs(30));
    let dir = tempfile::tempdir().expect("dir");
    let (state, ..) = app_mode(dir.path());
    let state = state.with_big_body_turns(1, Duration::from_millis(800));
    let rt = runtime();
    let size = 2 * BIG_BODY_BYTES;
    let never = Arc::new(tokio::sync::Notify::new());
    let started = Instant::now();
    let (status, got) = rt.block_on(async {
        let slow = post(
            &state,
            "/rpc",
            None,
            (Length::True, size),
            feed(
                Feed::new(size, Fill::Text).hold_at(BIG_BODY_BYTES, never.clone()),
                Arc::new(AtomicUsize::new(0)),
            ),
        );
        tokio::time::timeout(Duration::from_secs(20), slow)
            .await
            .expect("the server waited for the rest of a slow body without a session")
    });
    assert_eq!(status, 408, "{got}");
    assert_eq!(got["id"], Value::Null, "{got}");
    assert_eq!(got["error"]["code"], -32600, "{got}");
    assert_eq!(
        got["error"]["data"]["kind"], "BODY_TOO_SLOW_WITHOUT_SESSION",
        "{got}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    // The only turn is free again.
    let (status, got) = rt.block_on(post(
        &state,
        "/rpc",
        None,
        (Length::True, size),
        feed(Feed::new(size, Fill::Text), Arc::new(AtomicUsize::new(0))),
    ));
    assert_eq!(status, 200, "{got}");
    assert!(got.get("result").is_some(), "{got}");
}

/// Legitimate big bodies. A problem report with the largest screenshot, sent from the login screen
/// (≈ 11.2 MB, no token), is accepted. An import of a 24 MB bank statement in a session, and one of
/// the same size with an agent token, is read and reaches its method without going through the
/// queue of big bodies (here the queue has no turn at all). A batch at the size limit of any batch
/// (200 000 requests, ≈ 14 MB) is answered in a session and rejected unread without one. Of 48
/// bodies of 1 MB sent at once without a session, at most two are read (and so parsed) at a time
/// and served; the rest wait for a turn and are rejected unread with 1009.
#[test]
fn forty_eight_bodies_of_a_megabyte_without_a_session_are_read_two_at_a_time() {
    // With the queue bound at 1 MB, 48 such bodies would be parsed side by side (3.9 GB), so every
    // body larger than 64 KB without a session waits for one of the two turns.
    assert_eq!(BIG_BODY_BYTES, 64 * 1024);
    let dir = tempfile::tempdir().expect("dir");
    let (state, ..) = app_mode(dir.path());
    let rt = runtime();
    let size = 1024 * 1024;
    let n = 48;
    let go = Arc::new(tokio::sync::Notify::new());
    let pulled: Vec<Arc<AtomicUsize>> = (0..n).map(|_| Arc::new(AtomicUsize::new(0))).collect();
    let answers = rt.block_on(async {
        let mut jobs = Vec::new();
        for p in &pulled {
            // Each client sends its first 64 KB, then waits: a body read is a body in its turn.
            let body = feed(
                Feed::new(size, Fill::Small).hold_at(PIECE, go.clone()),
                p.clone(),
            );
            let state = state.clone();
            jobs.push(tokio::spawn(async move {
                post(&state, "/rpc", None, (Length::True, size), body).await
            }));
        }
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let reading = pulled
            .iter()
            .filter(|p| p.load(Ordering::SeqCst) > 0)
            .count();
        assert_eq!(reading, BIG_BODY_JOBS, "bodies read at once");
        // The others wait for a turn and are refused unread; then the two send the rest.
        let mut out = Vec::new();
        let mut held = Vec::new();
        for (job, p) in jobs.into_iter().zip(&pulled) {
            if p.load(Ordering::SeqCst) > 0 {
                held.push(job);
            } else {
                out.push(job.await.expect("job"));
            }
        }
        for _ in 0..held.len() {
            go.notify_one();
        }
        for job in held {
            out.push(job.await.expect("job"));
        }
        out
    });
    let served = answers
        .iter()
        .filter(|(status, got)| *status == 200 && got.get("result").is_some())
        .count();
    assert_eq!(served, BIG_BODY_JOBS, "{answers:?}");
    for (status, got) in answers
        .iter()
        .filter(|(_, got)| got.get("result").is_none())
    {
        assert_busy(*status, got, "a body past 64 KB without a turn");
    }
    let read = pulled
        .iter()
        .filter(|p| p.load(Ordering::SeqCst) > 0)
        .count();
    assert_eq!(read, BIG_BODY_JOBS, "a refused body was read");
}

/// The bound of the queue of big bodies, to the byte: with no turn at all, a 64 KB body without a
/// session is served, and one byte more waits and is rejected unread with 1009.
#[test]
fn the_queue_of_big_bodies_starts_one_byte_past_64_kb() {
    let dir = tempfile::tempdir().expect("dir");
    let (state, ..) = app_mode(dir.path());
    let no_turns = state.with_big_body_turns(0, BIG_BODY_READ_FOR);
    let rt = runtime();
    for length in [Length::True, Length::None] {
        let (status, got) = rt.block_on(post(
            &no_turns,
            "/rpc",
            None,
            (length, BIG_BODY_BYTES),
            feed(
                Feed::new(BIG_BODY_BYTES, Fill::Text),
                Arc::new(AtomicUsize::new(0)),
            ),
        ));
        assert_eq!(status, 200, "{got}");
        assert!(got.get("result").is_some(), "64 KB: {got}");
        let pulled = Arc::new(AtomicUsize::new(0));
        let (status, got) = rt.block_on(post(
            &no_turns,
            "/rpc",
            None,
            (length, BIG_BODY_BYTES + 1),
            feed(Feed::new(BIG_BODY_BYTES + 1, Fill::Text), pulled.clone()),
        ));
        assert_busy(status, &got, "64 KB + 1");
        // With `Content-Length` it is left unread; without it, it is read up to its first 64 KB and
        // one more piece.
        let most = match length {
            Length::True => 0,
            _ => BIG_BODY_BYTES + PIECE,
        };
        assert!(pulled.load(Ordering::SeqCst) <= most);
    }
}

#[test]
fn the_honest_big_bodies_pass() {
    use base64::Engine as _;
    let dir = tempfile::tempdir().expect("dir");
    let (state, _base, person, _user) = app_mode(dir.path());
    let outbox = dir.path().join("bug-reports");
    let mut github = server::bug_report::GithubConfig::for_api("http://127.0.0.1:9", "i", "f");
    github.issues_token = None;
    github.files_token = None;
    let state = state
        .with_bug_reports(Arc::new(server::bug_report::Reporter::new(&outbox, github)))
        .with_big_body_turns(BIG_BODY_JOBS, BIG_BODY_READ_FOR);
    let rt = runtime();

    // The largest screenshot the report takes: a PNG of 8 MB, 11 184 812 characters of base64.
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.resize(server::usecases::bug::report::MAX_SCREENSHOT_BYTES, 7);
    let report = request(
        1,
        "bug.report",
        json!({
            "title": "Не входить у базу",
            "description": "Після оновлення екран входу показує помилку.",
            "screenshot": base64::engine::general_purpose::STANDARD.encode(&png),
            "context": {"app": {"version": "0.17.1"}, "route": "/login", "rpcCalls": []},
        }),
    )
    .to_string();
    assert!(
        report.len() > 11_000_000 && report.len() < MAX_BODY_WITHOUT_SESSION,
        "{}",
        report.len()
    );
    for length in [Length::True, Length::None] {
        let n = report.len();
        let (status, got) = rt.block_on(post(
            &state,
            "/rpc",
            None,
            (length, n),
            Body::from(report.clone()),
        ));
        assert_eq!(status, 200, "{got}");
        assert_eq!(got["result"]["queued"], true, "{got}");
    }
    // A report without a screenshot but with the fullest context the client keeps (50 calls, 30
    // errors with their stacks: ≈ 0.4 MB) is larger than 64 KB, so it goes through the queue of big
    // bodies.
    let errors: Vec<Value> = (0..30)
        .map(|i| json!({"kind": "flutter", "message": "м".repeat(4000), "stack": format!("#{i} ").repeat(1500)}))
        .collect();
    let calls: Vec<Value> = (0..50)
        .map(|i| json!({"method": "auth.status.get", "params": {"note": "п".repeat(2000)}, "durationMs": i}))
        .collect();
    let plain = request(
        1,
        "bug.report",
        json!({
            "title": "Не входить у базу",
            "context": {"app": {"version": "0.17.1"}, "route": "/login", "rpcCalls": calls, "errors": errors},
        }),
    )
    .to_string();
    assert!(plain.len() > BIG_BODY_BYTES, "{}", plain.len());
    let plain_len = plain.len();
    let started = Instant::now();
    let (status, got) = rt.block_on(post_text(&state, None, plain));
    assert_eq!(status, 200, "{got}");
    assert_eq!(got["result"]["queued"], true, "{got}");
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "{:?}",
        started.elapsed()
    );
    println!(
        "bug.report без знімка: {plain_len} Б, {:?}",
        started.elapsed()
    );

    // An import of a 24 MB statement in a session, with no turn in the queue of big bodies: it is
    // read whole and answered by its method (the account does not exist, so 1001/1004, not a
    // transport error).
    let agent_token = agent(&state, &person);
    let no_turns = state.clone().with_big_body_turns(0, BIG_BODY_READ_FOR);
    let statement = request(
        1,
        "cash.bankStatement.preview",
        json!({
            "org": "0192f000-0000-7000-8000-000000000001",
            "bankAccount": "0192f000-0000-7000-8000-000000000002",
            "content": base64::engine::general_purpose::STANDARD.encode(vec![b'1'; 18_000_000]),
        }),
    )
    .to_string();
    assert!(statement.len() > 24_000_000 && statement.len() < MAX_BODY_BYTES);
    for (what, token) in [("сеанс людини", &person), ("токен агента", &agent_token)]
    {
        for length in [Length::True, Length::None] {
            let n = statement.len();
            let (status, got) = rt.block_on(post(
                &no_turns,
                "/rpc",
                Some(token),
                (length, n),
                Body::from(statement.clone()),
            ));
            assert_eq!(status, 200, "{what}: {got}");
            // The method answered: not the transport, not a queue, not the lack of a session.
            let code = got["error"]["code"].as_i64().unwrap_or_default();
            let kind = got["error"]["data"]["kind"].as_str().unwrap_or_default();
            assert!(
                got.get("result").is_some()
                    || (![-32600, -32700, 1009].contains(&code)
                        && !["NOT_LOGGED_IN", "SESSION_ENDED"].contains(&kind)),
                "{what}: {got}"
            );
        }
    }

    // A batch at the batch size limit, ≈ 14 MB: answered in a session and rejected unread without
    // one.
    let item = |id: usize| {
        format!(r#"{{"jsonrpc":"2.0","id":{id},"pad":"0123456789abcdef0123456789ab"}}"#)
    };
    let items: Vec<String> = (1..=MAX_BATCH_ITEMS).map(item).collect();
    let big = format!("[{}]", items.join(","));
    assert!(big.len() > MAX_BODY_WITHOUT_SESSION, "{}", big.len());
    let (status, got) = rt.block_on(post_text(&no_turns, Some(&person), big.clone()));
    assert_eq!(status, 200);
    assert_eq!(got.as_array().map(Vec::len), Some(MAX_BATCH_ITEMS));
    let pulled = Arc::new(AtomicUsize::new(0));
    let n = big.len();
    let (status, got) = rt.block_on(post(
        &state,
        "/rpc",
        None,
        (Length::True, n),
        feed(Feed::new(n, Fill::Small).stop_at(PIECE), pulled.clone()),
    ));
    assert_too_big_without_session(status, &got, "the batch without a session");
    assert_eq!(pulled.load(Ordering::SeqCst), 0);
}

/// `ledgerd serve --db … --auth required` bounds a body without a session alike; `--auth
/// optional` (a call without a token is «Система») does not.
#[test]
fn the_one_base_is_bound_alike_and_the_optional_login_is_not() {
    let rt = runtime();
    let size = 13_000_000;
    for (mode, bound) in [
        (server::AuthMode::Required, true),
        (server::AuthMode::Optional, false),
    ] {
        let app = build_app(Some(":memory:")).expect("app");
        let conn = app.open_in_memory().expect("base");
        let state = AppState::new(app, conn).with_auth(mode);
        let pulled = Arc::new(AtomicUsize::new(0));
        let (status, got) = rt.block_on(post(
            &state,
            "/rpc",
            None,
            (Length::True, size),
            feed(Feed::new(size, Fill::Text), pulled.clone()),
        ));
        if bound {
            assert_too_big_without_session(status, &got, "serve --auth required");
            assert_eq!(pulled.load(Ordering::SeqCst), 0);
        } else {
            assert_eq!(status, 200, "{got}");
            assert!(got.get("result").is_some(), "{got}");
        }
    }
}

/// A body with a live session waits for no parsing turn (up to 32 MB), so its cost is bounded by
/// the number of its values: a body of more than [`MAX_BODY_VALUES`] tiny values (parsing takes ≈
/// 80 times its size) is rejected before it is parsed, with the kind of the rejection; a base64
/// file of the same size is a single string and passes the bound.
#[test]
fn a_body_of_too_many_values_is_refused_with_a_live_session_too() {
    let dir = tempfile::tempdir().expect("dir");
    let (state, base, token, _user) = app_mode(dir.path());
    let rt = runtime();
    let tiny = format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"auth.status.get","params":{{"baseId":"{base}","x":[{}0]}}}}"#,
        "0,".repeat(MAX_BODY_VALUES)
    );
    assert!(tiny.len() < MAX_BODY_BYTES);
    let (status, got) = rt.block_on(post_text(&state, Some(&token), tiny));
    assert_eq!(status, 413, "{got}");
    assert_eq!(
        got["error"]["data"]["kind"], "BODY_TOO_MANY_VALUES",
        "{got}"
    );
    assert_eq!(got["error"]["data"]["maxValues"], MAX_BODY_VALUES, "{got}");
    // The same size as one string is read and parsed (whether or not the method rejects the unknown
    // field, the body is not rejected).
    let file = format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"auth.status.get","params":{{"baseId":"{base}","x":"{}"}}}}"#,
        "QUJD".repeat(MAX_BODY_VALUES / 2)
    );
    let (status, got) = rt.block_on(post_text(&state, Some(&token), file));
    assert_ne!(
        got["error"]["data"]["kind"], "BODY_TOO_MANY_VALUES",
        "{got}"
    );
    assert_eq!(status, 200, "{got}");
}
