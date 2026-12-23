//! Messages without a live session. Where login is required (`ledgerd app`, `serve --data-dir`,
//! `serve --auth required`), a message whose token gives no live session (no token, an invalid one,
//! a session that ended or is ending now, a revoked agent token) carries at most
//! [`MAX_BATCH_WITHOUT_SESSION`] requests. A longer one gets a single −32600 before any of it runs,
//! with the same bytes whatever the token was. It waits in its own small queue, ahead of the queue
//! of its database, and a message of the login screen waits in another one, so the login stays open
//! while the API description is requested without a login. A live session (a person's or an agent
//! token) and `serve --auth optional` (where no token means «Система») are not limited. The request
//! log reads the message the envelope parsed and never reads the body again.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::build_app;
use serde_json::{Value, json};
use server::app_mode::open_state;
use server::paths::Layout;
use server::{
    AppState, AuthMode, Caller, MAX_BATCH_ITEMS, MAX_BATCH_WITHOUT_SESSION, OriginPolicy,
    PoolLimits,
};

/// The `Host` port of the app-mode state (nothing listens on it).
const PORT: u16 = 17382;

pub(crate) fn caller(token: Option<&str>) -> Caller {
    Caller {
        token: token.map(str::to_string),
        ..Caller::local()
    }
}

pub(crate) fn request(id: u64, method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

/// A batch of `n` requests of `method` with `params`, ids from 1.
fn batch(n: usize, method: &str, params: &Value) -> String {
    let items: Vec<Value> = (1..=n as u64)
        .map(|id| request(id, method, params.clone()))
        .collect();
    Value::Array(items).to_string()
}

pub(crate) fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("runtime")
}

/// The state of `ledgerd app` (login required) with one database: the database, the token of its
/// first user and her id.
pub(crate) fn app_mode(dir: &std::path::Path) -> (AppState, String, String, String) {
    let state = crate::app_client::with_admin(
        open_state(
            build_app(None).expect("app"),
            Layout::new(dir),
            None,
            OriginPolicy::own_origin(PORT),
            PORT,
        )
        .expect("app mode state"),
    )
    .with_auth(AuthMode::Required);
    let created = state
        .dispatch_blocking(
            &request(
                1,
                "infobase.create",
                json!({
                    "serverPassword": crate::app_client::ADMIN_PASSWORD,
                    "name": "Без входу",
                    "template": "empty",
                    "firstUser": {"name": "Анна Коваль", "password": crate::app_client::PASSWORD},
                }),
            )
            .to_string(),
            &Caller::local(),
        )
        .response
        .expect("a response");
    let base = created["result"]["id"].as_str().expect("base").to_string();
    let token = created["result"]["token"]
        .as_str()
        .unwrap_or_else(|| panic!("infobase.create: {created:#}"))
        .to_string();
    let users = one(&state, None, "auth.user.list", json!({"baseId": base}));
    let user = users["users"][0]["id"].as_str().expect("user").to_string();
    (state, base, token, user)
}

/// One call through the blocking entry; its result.
#[track_caller]
pub(crate) fn one(state: &AppState, token: Option<&str>, method: &str, params: Value) -> Value {
    let out = state
        .dispatch_blocking(&request(1, method, params).to_string(), &caller(token))
        .response
        .expect("a response");
    assert!(out.get("error").is_none(), "{method}: {out:#}");
    out["result"].clone()
}

/// A second session for the user: a login token.
pub(crate) fn login(state: &AppState, base: &str, user: &str) -> String {
    one(
        state,
        None,
        "auth.login",
        json!({"baseId": base, "userId": user, "password": crate::app_client::PASSWORD}),
    )["token"]
        .as_str()
        .expect("token")
        .to_string()
}

/// An agent token for the user.
pub(crate) fn agent(state: &AppState, person: &str) -> String {
    one(
        state,
        Some(person),
        "user.agentToken.create",
        json!({"label": "без входу", "access": "READ"}),
    )["token"]
        .as_str()
        .expect("agent token")
        .to_string()
}

/// The number of open sessions in database `base`.
fn sessions(state: &AppState, base: &str) -> i64 {
    state
        .with_base(base, |c| {
            Ok(c.query_row(
                "SELECT COUNT(*) FROM sys_core_auth_sessions WHERE ended_at IS NULL",
                [],
                |r| r.get(0),
            )?)
        })
        .expect("sessions")
}

/// Checks that `got` is the rejection of a message without a live session that exceeds the limit.
#[track_caller]
fn assert_refused(got: Option<&Value>, what: &str) {
    let got = got.unwrap_or_else(|| panic!("{what}: no answer"));
    assert!(
        got.is_object(),
        "{what}: one answer, not an array: {}",
        short(got)
    );
    assert_eq!(got["jsonrpc"], "2.0", "{what}: {got}");
    assert_eq!(got["id"], Value::Null, "{what}: {got}");
    assert_eq!(got["error"]["code"], -32600, "{what}: {got}");
    assert_eq!(
        got["error"]["data"],
        json!({"kind": "BATCH_TOO_LARGE_WITHOUT_SESSION", "maxItems": MAX_BATCH_WITHOUT_SESSION}),
        "{what}: {got}"
    );
    let message = got["error"]["message"].as_str().unwrap_or_default();
    assert!(
        message.contains(&MAX_BATCH_WITHOUT_SESSION.to_string()),
        "{what}: {message}"
    );
}

fn short(v: &Value) -> String {
    v.to_string().chars().take(300).collect()
}

/// In `ledgerd app`, every kind of token that gives no live session gets the same rejection bytes
/// (no token oracle), and nothing of the message runs, not even a login (the only call that writes
/// without a session), on either entry of the server; at the limit every request runs. A person's
/// session and an agent token are not limited.
#[test]
fn a_message_without_a_live_session_carries_at_most_the_bound() {
    let dir = tempfile::tempdir().expect("dir");
    let (state, base, person, user) = app_mode(dir.path());
    let logged_out = login(&state, &base, &user);
    one(&state, Some(&logged_out), "auth.logout", json!({}));
    // The first agent token is revoked (the only one in the list then), the second one works.
    let revoked = agent(&state, &person);
    let listed = one(&state, Some(&person), "user.agentToken.list", json!({}));
    let id = listed["items"][0]["id"].clone();
    one(
        &state,
        Some(&person),
        "user.agentToken.revoke",
        json!({"id": id}),
    );
    let agent_token = agent(&state, &person);
    let probe = |token: &str| {
        state
            .dispatch_blocking(
                &request(1, "catalog.list", json!({"type": "counterparty"})).to_string(),
                &caller(Some(token)),
            )
            .response
            .expect("answer")
    };
    assert_eq!(
        probe(&revoked)["error"]["data"]["kind"],
        "SESSION_ENDED",
        "the revoked token"
    );
    assert!(
        probe(&agent_token).get("result").is_some(),
        "the agent token works"
    );
    let rt = runtime();
    let logins = |n| {
        batch(
            n,
            "auth.login",
            &json!({"baseId": base, "userId": user, "password": crate::app_client::PASSWORD}),
        )
    };
    let not_live: Vec<(&str, Option<String>)> = vec![
        ("без токена", None),
        ("порожній токен", Some("   ".into())),
        ("токен без бази", Some("не-токен".into())),
        ("токен невідомої бази", Some("nemaye-bazy.abcdef".into())),
        ("чужий секрет", Some(format!("{base}.abcdef"))),
        ("завершений сеанс", Some(logged_out.clone())),
        ("відкликаний токен агента", Some(revoked.clone())),
    ];
    let mut bytes: Vec<(String, String)> = Vec::new();
    for (what, token) in &not_live {
        let before = sessions(&state, &base);
        let body = logins(MAX_BATCH_WITHOUT_SESSION + 1);
        let (out, calls) =
            rt.block_on(state.dispatch_logged(body.clone(), caller(token.as_deref())));
        assert_refused(out.response.as_ref(), what);
        assert!(calls.is_empty(), "{what}: ran {calls:?}");
        let blocking = state.dispatch_blocking(&body, &caller(token.as_deref()));
        assert_eq!(
            blocking.response, out.response,
            "{what}: the blocking entry answers alike"
        );
        assert_eq!(
            sessions(&state, &base),
            before,
            "{what}: a login of the refused message ran"
        );
        // A batch far past the limit gets the same single response.
        let long = batch(MAX_BATCH_ITEMS, "rpc.discover", &json!({}));
        let started = Instant::now();
        let (out_long, calls) = rt.block_on(state.dispatch_logged(long, caller(token.as_deref())));
        assert_eq!(out_long.response, out.response, "{what}: the longest batch");
        assert!(calls.is_empty(), "{what}");
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "{what}: {:?}",
            started.elapsed()
        );
        bytes.push((
            what.to_string(),
            out.response
                .as_ref()
                .map(Value::to_string)
                .unwrap_or_default(),
        ));
    }
    let first = &bytes[0].1;
    for (what, b) in &bytes {
        assert_eq!(b, first, "«{what}» answers otherwise than «{}»", bytes[0].0);
    }
    // At the limit every request runs: four logins give four sessions.
    for (what, token) in [
        ("без токена", None),
        ("завершений сеанс", Some(logged_out.as_str())),
    ] {
        let before = sessions(&state, &base);
        let (out, calls) =
            rt.block_on(state.dispatch_logged(logins(MAX_BATCH_WITHOUT_SESSION), caller(token)));
        let answers = out.response.expect("answers");
        let answers = answers.as_array().expect("an array");
        assert_eq!(answers.len(), MAX_BATCH_WITHOUT_SESSION, "{what}");
        assert!(
            answers.iter().all(|a| a["result"]["token"].is_string()),
            "{what}: {answers:?}"
        );
        assert_eq!(calls.len(), MAX_BATCH_WITHOUT_SESSION, "{what}");
        assert_eq!(
            sessions(&state, &base),
            before + MAX_BATCH_WITHOUT_SESSION as i64,
            "{what}"
        );
    }
    // A live session (a person's or an agent token) is not limited.
    let reads = batch(MAX_BATCH_WITHOUT_SESSION + 2, "system.info.get", &json!({}));
    for (what, token) in [("сеанс людини", &person), ("токен агента", &agent_token)]
    {
        let (out, calls) = rt.block_on(state.dispatch_logged(reads.clone(), caller(Some(token))));
        let answers = out.response.expect("answers");
        let answers = answers.as_array().expect("an array");
        assert_eq!(answers.len(), MAX_BATCH_WITHOUT_SESSION + 2, "{what}");
        assert!(
            answers.iter().all(|a| a.get("result").is_some()),
            "{what}: {answers:?}"
        );
        assert_eq!(calls.len(), MAX_BATCH_WITHOUT_SESSION + 2, "{what}");
    }
}

/// A session idle past the limit ends at its next request, so its token gives no live session
/// either. The check that detects this writes nothing: a call ends the session, not the rejection.
#[test]
fn a_session_that_ends_now_is_not_live() {
    let dir = tempfile::tempdir().expect("dir");
    let (state, base, _person, user) = app_mode(dir.path());
    let state = state.with_idle_limit(Duration::from_secs(1));
    let idle = login(&state, &base, &user);
    std::thread::sleep(Duration::from_millis(2200));
    let before = sessions(&state, &base);
    let rt = runtime();
    let (out, calls) = rt.block_on(state.dispatch_logged(
        batch(MAX_BATCH_WITHOUT_SESSION + 1, "system.info.get", &json!({})),
        caller(Some(&idle)),
    ));
    assert_refused(out.response.as_ref(), "сеанс, що завершується зараз");
    assert!(calls.is_empty());
    assert_eq!(sessions(&state, &base), before, "the refusal ended nothing");
}

/// `ledgerd serve --db … --auth required` applies the same limit on its single database, without a
/// token or with one that names no session; at the limit every request runs.
#[test]
fn the_one_base_with_the_login_required_is_bound_alike() {
    let app = build_app(Some(":memory:")).expect("app");
    let conn = app.open_in_memory().expect("base");
    let state =
        crate::app_client::with_admin(AppState::new(app, conn)).with_auth(AuthMode::Required);
    let rt = runtime();
    let over = batch(MAX_BATCH_WITHOUT_SESSION + 1, "system.info.get", &json!({}));
    let mut first: Option<Value> = None;
    for token in [None, Some("local.abcdef"), Some("x")] {
        let (out, calls) = rt.block_on(state.dispatch_logged(over.clone(), caller(token)));
        assert_refused(out.response.as_ref(), &format!("{token:?}"));
        assert!(calls.is_empty(), "{token:?}");
        match &first {
            None => first = out.response.clone(),
            Some(f) => assert_eq!(out.response.as_ref(), Some(f), "{token:?}"),
        }
    }
    let at = batch(MAX_BATCH_WITHOUT_SESSION, "system.info.get", &json!({}));
    let (out, calls) = rt.block_on(state.dispatch_logged(at, caller(None)));
    let answers = out.response.expect("answers");
    assert_eq!(
        answers.as_array().map(Vec::len),
        Some(MAX_BATCH_WITHOUT_SESSION),
        "{}",
        short(&answers)
    );
    assert_eq!(calls.len(), MAX_BATCH_WITHOUT_SESSION);
}

/// `ledgerd serve --db … --auth optional` (loopback only) has no limit except the one on every
/// batch ([`MAX_BATCH_ITEMS`]), because a call without a token is «Система» by design and a token
/// that names no session could simply be omitted: every request runs and writes.
#[test]
fn the_optional_login_has_no_bound_of_its_own() {
    let app = build_app(Some(":memory:")).expect("app");
    let conn = app.open_in_memory().expect("base");
    let state = AppState::new(app, conn);
    assert_eq!(state.auth_mode(), AuthMode::Optional);
    let rt = runtime();
    let n = MAX_BATCH_WITHOUT_SESSION * 3;
    let saves: Vec<Value> = (1..=n as u64)
        .map(|i| {
            request(
                i,
                "catalog.save",
                json!({"type": "counterparty", "item": {"name": format!("Без межі {i}"), "data": {"kind": "LEGAL"}}}),
            )
        })
        .collect();
    let (out, calls) =
        rt.block_on(state.dispatch_logged(Value::Array(saves).to_string(), caller(None)));
    let answers = out.response.expect("answers");
    let answers = answers.as_array().expect("an array");
    assert_eq!(answers.len(), n);
    assert!(
        answers.iter().all(|a| a.get("result").is_some()),
        "{answers:?}"
    );
    assert_eq!(calls.len(), n);
    let saved: i64 = state
        .with_base(server::auth::SINGLE_BASE, |c| {
            Ok(c.query_row(
                "SELECT COUNT(*) FROM pri_core_catalog_items WHERE name LIKE 'Без межі %'",
                [],
                |r| r.get(0),
            )?)
        })
        .expect("count");
    assert_eq!(saved, n as i64);
    // With a token that names no session, the public methods run as before, every one of them.
    let (out, calls) = rt.block_on(state.dispatch_logged(
        batch(n, "system.info.get", &json!({})),
        caller(Some("local.abcdef")),
    ));
    let answers = out.response.expect("answers");
    assert_eq!(answers.as_array().map(Vec::len), Some(n));
    assert_eq!(calls.len(), n);
}

/// The queues for messages without a live session (`server::ANONYMOUS_JOBS`, `server::LOGIN_JOBS`).
/// With no turn in the API queue, a message without a session that calls the engine waits and is
/// rejected with the 1009 `BUSY` of every busy queue. This applies to the single database of
/// `serve` too: its turn comes before the database queue. Meanwhile the login, the messages of the
/// login screen and every message of a live session are served; a message past the limit is
/// rejected immediately, before any queue. With no login turn, the login waits and is rejected, and
/// everything else is served.
#[test]
fn the_queues_without_a_session_keep_the_login_open() {
    let limits = PoolLimits {
        write_wait: Duration::from_millis(300),
        ..PoolLimits::default()
    };
    let dir = tempfile::tempdir().expect("dir");
    let (state, base, person, user) = app_mode(dir.path());
    let state = state.with_pool_limits(limits);
    let rt = runtime();
    let discover = request(1, "rpc.discover", json!({})).to_string();
    let info = request(1, "system.info.get", json!({})).to_string();
    let login_body = request(
        1,
        "auth.login",
        json!({"baseId": base, "userId": user, "password": crate::app_client::PASSWORD}),
    )
    .to_string();
    let screen = json!([
        request(1, "auth.status.get", json!({})),
        request(2, "infobase.list", json!({})),
        request(3, "auth.user.list", json!({"baseId": base})),
    ])
    .to_string();
    let busy = |v: &Option<Value>| v.as_ref().map(|v| v["error"]["data"]["kind"].clone());

    let no_api = state.clone().with_anonymous_turns(0, server::LOGIN_JOBS);
    let started = Instant::now();
    let (out, _) = rt.block_on(no_api.dispatch_logged(discover.clone(), caller(None)));
    assert_eq!(
        out.response.as_ref().unwrap()["error"]["code"],
        1009,
        "{:?}",
        out.response
    );
    assert_eq!(busy(&out.response), Some(json!("BUSY")));
    assert!(
        started.elapsed() >= Duration::from_millis(250),
        "{:?}",
        started.elapsed()
    );
    // A token that names no session waits there too, the login screen with it as well: what decides
    // is the session, not the form of the token.
    let made_up = format!("{base}.abcdef");
    let (out, _) = rt.block_on(no_api.dispatch_logged(discover.clone(), caller(Some(&made_up))));
    assert_eq!(
        busy(&out.response),
        Some(json!("BUSY")),
        "{:?}",
        out.response
    );
    let (out, _) = rt.block_on(no_api.dispatch_logged(screen.clone(), caller(Some(&made_up))));
    assert_eq!(
        out.response.as_ref().unwrap()[0]["error"]["data"]["kind"],
        "BUSY",
        "{:?}",
        out.response
    );
    // The user's own call of the login screen is served, because her session is live.
    let (out, _) = rt.block_on(no_api.dispatch_logged(
        request(1, "auth.status.get", json!({})).to_string(),
        caller(Some(&person)),
    ));
    assert!(
        out.response.as_ref().unwrap().get("result").is_some(),
        "{:?}",
        out.response
    );
    // Past the limit the message is rejected immediately, before the queue.
    let started = Instant::now();
    let (out, _) = rt.block_on(no_api.dispatch_logged(
        batch(MAX_BATCH_WITHOUT_SESSION + 1, "rpc.discover", &json!({})),
        caller(None),
    ));
    assert_refused(out.response.as_ref(), "past the bound with the queue full");
    assert!(
        started.elapsed() < Duration::from_millis(250),
        "{:?}",
        started.elapsed()
    );
    // The login and the login screen are served.
    let (out, _) = rt.block_on(no_api.dispatch_logged(login_body.clone(), caller(None)));
    assert!(
        out.response.as_ref().unwrap()["result"]["token"].is_string(),
        "{:?}",
        out.response
    );
    let (out, _) = rt.block_on(no_api.dispatch_logged(screen.clone(), caller(None)));
    let answers = out.response.expect("answers");
    assert!(
        answers
            .as_array()
            .unwrap()
            .iter()
            .all(|a| a.get("result").is_some()),
        "{answers}"
    );
    // A live session is served: one call and a batch longer than the bound.
    let (out, _) = rt.block_on(no_api.dispatch_logged(discover.clone(), caller(Some(&person))));
    assert!(out.response.as_ref().unwrap().get("result").is_some());
    let (out, _) = rt.block_on(no_api.dispatch_logged(
        batch(MAX_BATCH_WITHOUT_SESSION + 2, "system.info.get", &json!({})),
        caller(Some(&person)),
    ));
    assert_eq!(
        out.response.unwrap().as_array().map(Vec::len),
        Some(MAX_BATCH_WITHOUT_SESSION + 2)
    );

    let no_login = state
        .clone()
        .with_anonymous_turns(server::ANONYMOUS_JOBS, 0);
    let (out, _) = rt.block_on(no_login.dispatch_logged(login_body, caller(None)));
    assert_eq!(
        busy(&out.response),
        Some(json!("BUSY")),
        "{:?}",
        out.response
    );
    let (out, _) = rt.block_on(no_login.dispatch_logged(info.clone(), caller(None)));
    assert!(
        out.response.as_ref().unwrap().get("result").is_some(),
        "{:?}",
        out.response
    );
    let (out, _) = rt.block_on(no_login.dispatch_logged(
        request(1, "infobase.list", json!({})).to_string(),
        caller(Some(&person)),
    ));
    assert!(
        out.response.as_ref().unwrap().get("result").is_some(),
        "{:?}",
        out.response
    );

    // Under `serve --db --auth required`, a message without a session takes its turn before it gets
    // the read connection of the single database.
    let app = build_app(Some(":memory:")).expect("app");
    let conn = app.open_in_memory().expect("base");
    let serve = AppState::new(app, conn)
        .with_auth(AuthMode::Required)
        .with_pool_limits(limits)
        .with_anonymous_turns(0, server::LOGIN_JOBS);
    let (out, _) = rt.block_on(serve.dispatch_logged(info, caller(None)));
    assert_eq!(
        busy(&out.response),
        Some(json!("BUSY")),
        "{:?}",
        out.response
    );
}

/// A writer into a shared buffer for the JSON log.
#[derive(Clone, Default)]
pub(crate) struct Buffer(pub(crate) Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Buffer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

std::thread_local! {
    /// The buffer of the test that runs on this thread, if it captures the log.
    pub(crate) static CAPTURE: std::cell::RefCell<Option<Buffer>> = const { std::cell::RefCell::new(None) };
}

/// The writer of this test binary's log subscriber: it writes to the [`CAPTURE`] of the event's
/// thread, or nowhere if that thread captures nothing.
struct Routed;

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Routed {
    type Writer = Routed;
    fn make_writer(&'a self) -> Routed {
        Routed
    }
}

impl std::io::Write for Routed {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        CAPTURE.with(|c| {
            if let Some(b) = c.borrow_mut().as_mut() {
                let _ = std::io::Write::write(b, buf);
            }
        });
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Sets one global subscriber for the whole binary, once. A scoped one (`with_default`) races with
/// another test thread registering a callsite, and an event lost that way is never seen (its
/// interest is cached as «never»). The global one exists before any callsite. The tests of the
/// delegated tokens read the same log (`crate::delegated`).
pub(crate) fn capture_log() {
    use tracing_subscriber::layer::SubscriberExt;
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let subscriber =
            tracing_subscriber::registry().with(server::logging::JsonLayer::new(Routed));
        let _ = tracing::subscriber::set_global_default(subscriber);
        tracing::callsite::rebuild_interest_cache();
    });
}

/// The `oblik::rpc` lines of the request log that `path` with `body` produces on `state` through
/// the router, and the HTTP status.
fn logged(state: &AppState, path: &str, body: String, token: Option<&str>) -> (u16, Vec<Value>) {
    let (status, _, lines) = logged_with_answer(state, path, body, token);
    (status, lines)
}

/// [`logged`] with the body of the answer.
pub(crate) fn logged_with_answer(
    state: &AppState,
    path: &str,
    body: String,
    token: Option<&str>,
) -> (u16, Value, Vec<Value>) {
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;
    server::logging::set_request_log(true);
    capture_log();
    let buf = Buffer::default();
    let mut request = Request::builder()
        .method("POST")
        .uri(path)
        .header("content-type", "application/json")
        .header("user-agent", "curl/8.5.0");
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    let request = request.body(Body::from(body)).expect("request");
    let router = server::router(state.clone());
    // The handler runs on this thread, the log of a long batch on a blocking thread of the runtime:
    // the buffer of the test is on both.
    let blocking = buf.clone();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .on_thread_start(move || CAPTURE.with(|c| *c.borrow_mut() = Some(blocking.clone())))
        .build()
        .expect("runtime");
    CAPTURE.with(|c| *c.borrow_mut() = Some(buf.clone()));
    let (status, answer) = rt.block_on(async move {
        use http_body_util::BodyExt;
        let resp = router.oneshot(request).await.expect("response");
        let status = resp.status();
        let bytes = resp.into_body().collect().await.expect("body").to_bytes();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    });
    // Dropping the runtime waits for its blocking threads, so every line is written before the
    // buffer is read.
    drop(rt);
    CAPTURE.with(|c| *c.borrow_mut() = None);
    let text = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
    let lines = text
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|l| l["target"] == "oblik::rpc" && l["msg"] == "запит RPC")
        .collect();
    (status.as_u16(), answer, lines)
}

/// The request log reads the message the envelope parsed, not the body. A batch past the limit of
/// every batch produces one line with its rejection (the body is not read element by element a
/// second time, which would write a line for each element). A message rejected without a session
/// produces one line with its count and its rejection, without a method. A valid batch produces one
/// line per request. The same applies to the log of a request of a channel rejected without a
/// token.
#[test]
fn the_log_reads_the_parsed_message() {
    let app = build_app(Some(":memory:")).expect("app");
    let conn = app.open_in_memory().expect("base");
    let state = AppState::new(app, conn).with_auth(AuthMode::Required);
    let empty = vec!["{}"; MAX_BATCH_ITEMS + 1].join(",");
    let started = Instant::now();
    let (status, lines) = logged(&state, "/rpc", format!("[{empty}]"), None);
    assert_eq!(status, 200);
    assert_eq!(
        lines.len(),
        1,
        "{:?}",
        lines.iter().take(3).collect::<Vec<_>>()
    );
    assert_eq!(lines[0]["code"], -32600, "{}", lines[0]);
    assert_eq!(lines[0]["errorKind"], "BATCH_TOO_LARGE", "{}", lines[0]);
    assert!(lines[0].get("method").is_none(), "{}", lines[0]);
    assert!(
        started.elapsed() < Duration::from_secs(60),
        "{:?}",
        started.elapsed()
    );

    let n = MAX_BATCH_WITHOUT_SESSION + 1;
    let (_, lines) = logged(
        &state,
        "/rpc",
        batch(n, "system.info.get", &json!({"requestId": "r-1"})),
        // A made-up secret shaped like a login token (a token of no known shape gives no database
        // in the log).
        Some("local.made-up-secret-of-the-test-0000000000000000"),
    );
    assert_eq!(lines.len(), 1, "{lines:?}");
    let line = &lines[0];
    assert_eq!(line["code"], -32600, "{line}");
    assert_eq!(
        line["errorKind"], "BATCH_TOO_LARGE_WITHOUT_SESSION",
        "{line}"
    );
    assert_eq!(line["batch"], n, "{line}");
    assert_eq!(line["baseId"], "local", "{line}");
    assert_eq!(line["client"], "script", "{line}");
    for absent in [
        "method",
        "requestId",
        "userId",
        "sessionId",
        "actor",
        "object",
    ] {
        assert!(line.get(absent).is_none(), "{absent}: {line}");
    }

    let (_, lines) = logged(
        &state,
        "/rpc",
        batch(2, "system.info.get", &json!({"requestId": "r-2"})),
        None,
    );
    assert_eq!(lines.len(), 2, "{lines:?}");
    for line in &lines {
        assert_eq!(line["method"], "system.info.get", "{line}");
        assert_eq!(line["requestId"], "r-2", "{line}");
        assert_eq!(line["batch"], 2, "{line}");
        assert!(line.get("code").is_none(), "{line}");
    }
    // A channel alike: the tests of the build that mounts one.
}

/// The log of a batch with more lines than are written on the runtime (64) is written on a blocking
/// thread after the response, and the log test sees it: a batch of 100 requests in a session gives
/// 100 lines. Without the buffer on the blocking threads it would give none, and a rejection that
/// wrote a line per element from such a thread would pass a «one line» check unseen.
#[test]
fn the_log_of_a_long_batch_is_seen_from_its_blocking_thread() {
    let dir = tempfile::tempdir().expect("dir");
    let (state, _base, person, _user) = app_mode(dir.path());
    let n = 100;
    let (status, lines) = logged(
        &state,
        "/rpc",
        batch(n, "system.info.get", &json!({"requestId": "r-100"})),
        Some(&person),
    );
    assert_eq!(status, 200);
    assert_eq!(
        lines.len(),
        n,
        "{:?}",
        lines.iter().take(3).collect::<Vec<_>>()
    );
    assert!(
        lines
            .iter()
            .all(|l| l["method"] == "system.info.get" && l["batch"] == n),
        "{:?}",
        lines.iter().take(3).collect::<Vec<_>>()
    );
}

/// Anything that ends a token in this process (revoking an agent token, a logout) immediately
/// clears the memory of live tokens. Right after that, a message with the token waits in the queue
/// without a session (here with no turns: rejected with 1009, nothing runs) and a message past the
/// limit is rejected, also sixteen at the same time; before it, the same token is served.
#[test]
fn what_ends_a_token_clears_the_memory_of_the_live_ones() {
    let dir = tempfile::tempdir().expect("dir");
    let (state, base, person, user) = app_mode(dir.path());
    let full = state.clone().with_anonymous_turns(0, server::LOGIN_JOBS);
    let rt = runtime();
    let one_discover = request(1, "rpc.discover", json!({})).to_string();
    let five = batch(MAX_BATCH_WITHOUT_SESSION + 1, "system.info.get", &json!({}));
    let busy = |v: &Option<Value>| v.as_ref().map(|v| v["error"]["data"]["kind"].clone());
    // An agent token, seen live by one of its calls; the user then revokes it.
    let agent_token = agent(&state, &person);
    let (out, _) =
        rt.block_on(full.dispatch_logged(one_discover.clone(), caller(Some(&agent_token))));
    assert!(
        out.response.as_ref().unwrap().get("result").is_some(),
        "{:?}",
        out.response
    );
    let listed = one(&state, Some(&person), "user.agentToken.list", json!({}));
    let id = listed["items"][0]["id"].clone();
    one(
        &state,
        Some(&person),
        "user.agentToken.revoke",
        json!({"id": id}),
    );
    let (out, calls) =
        rt.block_on(full.dispatch_logged(one_discover.clone(), caller(Some(&agent_token))));
    assert_eq!(
        busy(&out.response),
        Some(json!("BUSY")),
        "revoked: {:?}",
        out.response
    );
    assert!(calls.is_empty());
    let (out, calls) = rt.block_on(state.dispatch_logged(five.clone(), caller(Some(&agent_token))));
    assert_refused(out.response.as_ref(), "відкликаний щойно");
    assert!(calls.is_empty());
    // Sixteen messages at the same time right after a revocation: none runs.
    let second = agent(&state, &person);
    let (out, _) = rt.block_on(state.dispatch_logged(five.clone(), caller(Some(&second))));
    assert_eq!(
        out.response.unwrap().as_array().map(Vec::len),
        Some(5),
        "live: no bound"
    );
    let listed = one(&state, Some(&person), "user.agentToken.list", json!({}));
    // The list omits revoked tokens, so the second token is the only one.
    assert_eq!(
        listed["items"].as_array().map(Vec::len),
        Some(1),
        "{listed}"
    );
    let id = listed["items"][0]["id"].clone();
    one(
        &state,
        Some(&person),
        "user.agentToken.revoke",
        json!({"id": id}),
    );
    let twenty = batch(20, "rpc.discover", &json!({}));
    let answers = rt.block_on(async {
        let mut jobs = Vec::new();
        for _ in 0..16 {
            let (s, body, c) = (state.clone(), twenty.clone(), caller(Some(&second)));
            jobs.push(tokio::spawn(
                async move { s.dispatch_logged(body, c).await },
            ));
        }
        let mut out = Vec::new();
        for j in jobs {
            out.push(j.await.expect("join"));
        }
        out
    });
    for (out, calls) in &answers {
        assert_refused(out.response.as_ref(), "шістнадцять після відкликання");
        assert!(calls.is_empty());
    }
    // A logout: the token of that session is not live a moment later either.
    let session = login(&state, &base, &user);
    let (out, _) = rt.block_on(full.dispatch_logged(one_discover.clone(), caller(Some(&session))));
    assert!(
        out.response.as_ref().unwrap().get("result").is_some(),
        "{:?}",
        out.response
    );
    one(&state, Some(&session), "auth.logout", json!({}));
    let (out, _) = rt.block_on(full.dispatch_logged(one_discover, caller(Some(&session))));
    assert_eq!(
        busy(&out.response),
        Some(json!("BUSY")),
        "logged out: {:?}",
        out.response
    );
    let (out, calls) = rt.block_on(state.dispatch_logged(five, caller(Some(&session))));
    assert_refused(out.response.as_ref(), "вихід");
    assert!(calls.is_empty());
}

/// Measures the memory of live tokens (is 10 s needed?), run on demand:
/// `cargo test -p server --test it -- --ignored the_memory_of_live_tokens`. It simulates 15 s of a
/// user's window: a call that needs the session every 3 s (like the polling of `changes.since`),
/// `auth.status.get` every 5 s (a method without a session, checked first unless remembered), a
/// batch of 6 `catalog.list` at 1, 7 and 13 s (the dashboard) and the 22 `api.module` of the
/// «Модель даних» at 4 s (past the limit with public methods, so always checked). It prints the
/// number of database acquisitions for each memory duration and how many fewer that is than without
/// the memory.
#[test]
#[ignore = "a measure, not a check: about 80 s"]
fn the_memory_of_live_tokens_spares_reads() {
    let mut rows = Vec::new();
    for live in [0_u64, 2, 3, 5, 10] {
        let dir = tempfile::tempdir().expect("dir");
        let (state, _base, person, _user) = app_mode(dir.path());
        state
            .services()
            .auth
            .set_live_for(Duration::from_secs(live));
        let rt = runtime();
        let me = caller(Some(&person));
        let poll = request(1, "catalog.list", json!({"type": "counterparty"})).to_string();
        let status = request(1, "auth.status.get", json!({})).to_string();
        let dashboard = batch(6, "catalog.list", &json!({"type": "counterparty"}));
        let model = batch(22, "api.module", &json!({"code": "engine"}));
        let before = state.services().pool.acquisitions();
        let started = Instant::now();
        for tick in 0..30_u64 {
            let at = Duration::from_millis(500 * tick);
            while started.elapsed() < at {
                std::thread::sleep(Duration::from_millis(5));
            }
            let half_seconds = tick;
            let send = |body: &String| {
                let (out, _) = rt.block_on(state.dispatch_logged(body.clone(), me.clone()));
                assert!(out.response.is_some());
            };
            if half_seconds % 6 == 0 {
                send(&poll);
            }
            if half_seconds % 10 == 0 {
                send(&status);
            }
            if [2, 14, 26].contains(&half_seconds) {
                send(&dashboard);
            }
            if half_seconds == 8 {
                send(&model);
            }
        }
        rows.push((live, state.services().pool.acquisitions() - before));
    }
    let base = rows[0].1;
    for (live, n) in &rows {
        println!(
            "пам'ять {live} с: захоплень бази {n}, на {} менше, ніж без пам'яті",
            base - n
        );
    }
}

/// Returns `text` of a source with its `#[cfg(test)]` modules blanked out line by line, so the
/// lines keep their numbers: a module in braces up to the `}` that starts a line (rustfmt closes a
/// top-level module that way), or just `mod x;`. The code after a test module is still checked.
fn without_test_modules(mut text: String) -> String {
    const MARK: &str = "\n#[cfg(test)]\nmod ";
    while let Some(at) = text.find(MARK) {
        let head = at + MARK.len();
        let line_end = text[head..].find('\n').map_or(text.len(), |e| head + e);
        let end = if text[head..line_end].trim_end().ends_with('{') {
            text[line_end..]
                .find("\n}")
                .map_or(text.len(), |e| line_end + e + 2)
        } else {
            line_end
        };
        let lines = text[at..end].matches('\n').count();
        text.replace_range(at..end, &"\n".repeat(lines));
    }
    text
}

/// Finds the SQL in the backend sources that writes `table` (an insert, update, delete or replace
/// of its rows, `UPDATE OR …` included), as `(file from backend/crates/, line)`. Tests and
/// `#[cfg(test)]` modules are skipped ([`without_test_modules`]).
fn sql_writes_of(table: &str) -> Vec<(String, usize)> {
    fn sources(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("dir").flatten() {
            let path = entry.path();
            let name = entry.file_name();
            if path.is_dir() {
                if name != "tests" && name != "target" {
                    sources(&path, out);
                }
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates");
    let write = regex::Regex::new(&format!(
        r"(?i)\b(insert\s+(or\s+\w+\s+)?into|replace\s+into|update(\s+or\s+\w+)?|delete\s+from)\s+(main\.)?{table}\b"
    ))
    .expect("regex");
    let mut files = Vec::new();
    sources(crates, &mut files);
    let mut found = Vec::new();
    for file in files {
        let rel = file
            .strip_prefix(crates)
            .expect("in crates")
            .to_string_lossy()
            .replace('\\', "/");
        if !rel.contains("/src/") {
            continue;
        }
        let text = without_test_modules(std::fs::read_to_string(&file).expect("source"));
        for m in write.find_iter(&text) {
            let line = text[..m.start()].matches('\n').count() + 1;
            found.push((rel.clone(), line));
        }
    }
    found
}

/// An agent token for the user, with its id.
fn agent_with_id(state: &AppState, person: &str) -> (String, Value) {
    let made = one(
        state,
        Some(person),
        "user.agentToken.create",
        json!({"label": "чинність", "access": "READ"}),
    );
    (
        made["token"].as_str().expect("agent token").to_string(),
        made["id"].clone(),
    )
}

/// Remembers `token` live in the memory of the process: a call of it checked its session.
#[track_caller]
fn remember(state: &AppState, token: &str) {
    let out = state
        .dispatch_blocking(
            &request(1, "catalog.list", json!({"type": "counterparty"})).to_string(),
            &caller(Some(token)),
        )
        .response
        .expect("answer");
    assert!(out.get("error").is_none(), "{out:#}");
    assert!(state.services().auth.seen_live(token), "remembered live");
}

/// A token dies through its writer: each table of [`TOKEN_LIFE`] has one, which reports it, and the
/// memory of live tokens is cleared after the write commits, no matter which method, use case or
/// tool made it. This is checked in three ways: (1) every table of users, sessions, tokens and
/// roles of a database is in the list or named harmless here, and every column of a listed table
/// either may end a token or is named harmless (a new one, such as a delegated agent token, fails
/// this test until it is classified); (2) the SQL that writes a listed table is only in its writer
/// (and in the schema that creates a database, which has no live token); (3) every writer ends a
/// remembered token through the dispatcher, while the writes made on every use (`last_seen_at`,
/// `last_used_at`, `last_login_at`, a login, a new agent token) do not.
#[test]
fn every_way_a_token_dies_clears_the_memory_of_the_live_ones() {
    use server::auth::life::{Ends, TOKEN_LIFE};
    const HARMLESS_TABLES: &[&str] = &[
        "sys_core_auth_failures",
        "pri_core_user_prefs",
        "pri_core_report_user_defaults",
        "sys_demo_sessions",
    ];
    const HARMLESS_COLUMNS: &[(&str, &[&str])] = &[
        (
            "pri_core_users",
            &[
                "id",
                "name",
                "name_key",
                "position",
                "version",
                "created_at",
                "created_by",
                "updated_at",
                "last_login_at",
            ],
        ),
        (
            "sys_core_auth_sessions",
            &[
                "id",
                "created_at",
                "last_seen_at",
                "end_reason",
                "ended_by",
                "peer",
                "agent",
            ],
        ),
        (
            "pri_core_agent_tokens",
            &[
                "id",
                "label",
                "hint",
                "created_at",
                "created_by",
                "last_used_at",
                "revoked_by",
            ],
        ),
    ];
    // The database schema creates the users of a new database, which has no live token yet.
    const CREATES_A_BASE: &str = "engine/src/platform/schema.rs";
    let dir = tempfile::tempdir().expect("dir");
    let (state, base, person, user) = app_mode(dir.path());
    let columns_of = |table: &str| -> Vec<String> {
        state
            .with_base(&base, |c| {
                let mut st =
                    c.prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))?;
                let names = st
                    .query_map([], |r| r.get::<_, String>(0))?
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(names)
            })
            .expect("columns")
    };
    // (1) the declaration
    let tables: Vec<String> = state
        .with_base(&base, |c| {
            let mut st =
                c.prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")?;
            let names = st
                .query_map([], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(names)
        })
        .expect("tables");
    let of_identity = |t: &str| {
        ["user", "auth_", "agent_", "access_"]
            .iter()
            .any(|p| t.contains(p))
            || ["token", "session", "role", "grant", "deleg"]
                .iter()
                .any(|w| t.contains(w))
    };
    for t in tables.iter().filter(|t| of_identity(t)) {
        assert!(
            TOKEN_LIFE.iter().any(|w| w.table.name() == t) || HARMLESS_TABLES.contains(&t.as_str()),
            "the table «{t}» of the people, sessions, tokens or roles is neither in \
             server::auth::life::TOKEN_LIFE nor named harmless here"
        );
    }
    for watched in TOKEN_LIFE {
        assert!(
            tables.iter().any(|t| t == watched.table.name()),
            "the table «{}» of TOKEN_LIFE is not in a base",
            watched.table
        );
        let Ends::Of(ends) = watched.ends else {
            continue;
        };
        let mut columns = columns_of(watched.table.name());
        columns.sort();
        let harmless = HARMLESS_COLUMNS
            .iter()
            .find(|(t, _)| *t == watched.table.name())
            .map(|(_, c)| *c)
            .unwrap_or_default();
        let mut classified: Vec<String> = ends
            .iter()
            .chain(harmless)
            .map(|c| (*c).to_string())
            .collect();
        classified.sort();
        assert_eq!(
            columns, classified,
            "the columns of «{}»: each may end a token (TOKEN_LIFE) or is named harmless here",
            watched.table
        );
    }
    // (2) one writer per table
    for watched in TOKEN_LIFE {
        let foreign: Vec<_> = sql_writes_of(watched.table.name())
            .into_iter()
            .filter(|(file, _)| file != watched.writer && file != CREATES_A_BASE)
            .collect();
        assert!(
            foreign.is_empty(),
            "«{}» is written past its writer {}: {foreign:?}",
            watched.table,
            watched.writer
        );
        assert!(
            !sql_writes_of(watched.table.name()).is_empty(),
            "no write of «{}» found: the scan does not see its writer {}",
            watched.table,
            watched.writer
        );
    }

    // (3) through the dispatcher: Олег with a role, a session and two agent tokens
    let auth = &state.services().auth;
    let oleg = one(
        &state,
        Some(&person),
        "user.create",
        json!({"name": "Олег Петренко", "password": crate::app_client::PASSWORD, "roles": ["administrator"]}),
    )["id"]
        .as_str()
        .expect("oleg")
        .to_string();
    one(
        &state,
        Some(&person),
        "access.userRoles.set",
        json!({"user": oleg, "roles": ["administrator"]}),
    );
    let oleg_session = login(&state, &base, &oleg);
    let (_, other_id) = agent_with_id(&state, &person);
    let agent_token = agent(&state, &person);
    let tokens = [&person, &oleg_session, &agent_token];
    let remember_all = || {
        for t in tokens {
            remember(&state, t);
        }
    };
    let forgotten = |what: &str| {
        for t in tokens {
            assert!(!auth.seen_live(t), "{what}: a token stays remembered live");
        }
    };
    // The writes made on every use and the new rows leave every token live.
    remember_all();
    let anna_again = login(&state, &base, &user);
    agent(&state, &oleg_session);
    remember_all();
    for t in tokens {
        assert!(auth.seen_live(t), "a login, a new token, a use: still live");
    }
    let session_of = |token: &str| -> String {
        let listed = one(&state, Some(token), "session.list", json!({}));
        let mine = listed
            .as_array()
            .expect("sessions")
            .iter()
            .find(|s| s["self"] == true)
            .cloned()
            .unwrap_or_else(|| panic!("my session in {listed:#}"));
        mine["id"].as_str().expect("id").to_string()
    };
    // Covers every writer: in the engine, a revoked agent token, roles, a role, a password and a
    // disabled user; in the server, an ended session and a logout.
    type End<'a> = (&'static str, Box<dyn Fn() + 'a>);
    let ends: Vec<End<'_>> = vec![
        (
            "user.agentToken.revoke",
            Box::new(|| {
                one(
                    &state,
                    Some(&person),
                    "user.agentToken.revoke",
                    json!({"id": other_id}),
                );
            }),
        ),
        (
            "access.userRoles.set",
            Box::new(|| {
                one(
                    &state,
                    Some(&person),
                    "access.userRoles.set",
                    // This is an open role, present in every build; the writes to roles themselves
                    // (`access.role.*`) belong to the Enterprise roles module.
                    json!({"user": oleg, "roles": ["administrator", "accountant"]}),
                );
            }),
        ),
        (
            "session.end",
            Box::new(|| {
                let id = session_of(&anna_again);
                one(&state, Some(&person), "session.end", json!({"id": id}));
            }),
        ),
    ];
    for (what, end) in &ends {
        remember_all();
        end();
        forgotten(what);
    }
    // The last ones end the tokens they write: each with the rest remembered.
    remember_all();
    one(
        &state,
        Some(&person),
        "user.setPassword",
        json!({"id": oleg, "password": "пароль-олега-2"}),
    );
    forgotten("user.setPassword");
    let oleg_session = one(
        &state,
        None,
        "auth.login",
        json!({"baseId": base, "userId": oleg, "password": "пароль-олега-2"}),
    )["token"]
        .as_str()
        .expect("token")
        .to_string();
    for t in [&person, &oleg_session, &agent_token] {
        remember(&state, t);
    }
    one(&state, Some(&person), "user.disable", json!({"id": oleg}));
    for t in [&person, &oleg_session, &agent_token] {
        assert!(
            !auth.seen_live(t),
            "user.disable: a token stays remembered live"
        );
    }
    for t in [&person, &agent_token] {
        remember(&state, t);
    }
    one(&state, Some(&agent_token), "auth.status.get", json!({}));
    let logged_out = login(&state, &base, &user);
    remember(&state, &logged_out);
    one(&state, Some(&logged_out), "auth.logout", json!({}));
    for t in [&person, &agent_token, &logged_out] {
        assert!(
            !auth.seen_live(t),
            "auth.logout: a token stays remembered live"
        );
    }
}

/// The pool is the boundary for «the memory after the commit»: a write of the roles on any lease of
/// the pool (here `BasePool::with_write`, bypassing `Services` and the dispatcher, as the service
/// tasks write) clears the memory of live tokens after it. The same write on a connection of the
/// database outside the pool is rejected, never lost.
#[test]
fn a_write_on_any_lease_of_the_pool_clears_the_memory_and_none_is_lost() {
    let dir = tempfile::tempdir().expect("dir");
    let (state, base, person, _user) = app_mode(dir.path());
    let auth = &state.services().auth;
    let oleg = one(
        &state,
        Some(&person),
        "user.create",
        json!({"name": "Олег Петренко", "password": crate::app_client::PASSWORD, "roles": ["administrator"]}),
    )["id"]
        .as_str()
        .expect("oleg")
        .to_string();
    let roles = |list: &[&str]| json!({"user": oleg, "roles": list});
    remember(&state, &person);
    state
        .services()
        .pool
        .with_write(
            &base,
            || Err(engine::Error::internal("the base is open")),
            |conn| {
                state.app().call_as(
                    conn,
                    engine::Actor::system(),
                    "access.userRoles.set",
                    roles(&["accountant"]),
                )
            },
        )
        .expect("a write of the roles on a lease of the pool");
    assert!(
        !auth.seen_live(&person),
        "a write of the roles on BasePool::with_write left a token remembered live"
    );
    // Outside the pool: refused, the roles as they were.
    let file = state
        .with_base(&base, |c| Ok(c.path().expect("a file").to_string()))
        .expect("the file of the base");
    let mut raw = state.app().open(&file).expect("a connection of the file");
    let refused = state.app().call_as(
        &mut raw,
        engine::Actor::system(),
        "access.userRoles.set",
        roles(&["administrator"]),
    );
    let e = refused.expect_err("a write outside the pool is refused");
    assert!(e.to_string().contains("поза межею"), "{e}");
    drop(raw);
    let id = engine::kernel::Id::parse(&oleg).expect("id");
    let now = state
        .with_base(&base, |c| {
            let access = engine::platform::access::store::export(c)?;
            Ok(access.codes_of(&id).map(str::to_string).collect::<Vec<_>>())
        })
        .expect("roles");
    assert_eq!(now, ["accountant"], "the refused write changed nothing");
}

/// A call that ends its own token leaves it dead in the memory: the check of the call read the
/// session before the write that ended it committed, so what it found is not remembered
/// (`server::auth::life::LiveTicket`). Otherwise the call would be remembered live after its own
/// write, and a user who disabled herself would count as live for another 5 s.
#[test]
fn a_call_that_ends_its_own_token_leaves_it_dead() {
    let dir = tempfile::tempdir().expect("dir");
    let (state, base, person, _user) = app_mode(dir.path());
    let auth = &state.services().auth;
    let oleg = one(
        &state,
        Some(&person),
        "user.create",
        json!({"name": "Олег Петренко", "password": crate::app_client::PASSWORD, "roles": ["administrator"]}),
    )["id"]
        .as_str()
        .expect("oleg")
        .to_string();
    one(
        &state,
        Some(&person),
        "access.userRoles.set",
        json!({"user": oleg, "roles": ["administrator"]}),
    );
    let oleg_session = login(&state, &base, &oleg);
    remember(&state, &oleg_session);
    one(
        &state,
        Some(&oleg_session),
        "user.disable",
        json!({"id": oleg}),
    );
    assert!(
        !auth.seen_live(&oleg_session),
        "the session the call ended is remembered live"
    );
    let out = state
        .dispatch_blocking(
            &request(1, "catalog.list", json!({"type": "counterparty"})).to_string(),
            &caller(Some(&oleg_session)),
        )
        .response
        .expect("answer");
    assert_eq!(out["error"]["code"], 1007, "{out:#}");
}

/// A revoked agent token no longer works, and a check that races the revocation cannot leave it
/// remembered as live: the memory is cleared after the revocation commits, and a check whose read
/// began before that is not remembered (`server::auth::life::LiveTicket`). Two threads use the
/// token as fast as they can while the revocation happens; once the revocation has answered, the
/// token is never seen as live again and every call with it is rejected.
#[test]
fn a_revocation_racing_the_use_of_a_token_leaves_it_dead() {
    let dir = tempfile::tempdir().expect("dir");
    let (state, _base, person, _user) = app_mode(dir.path());
    let auth = &state.services().auth;
    let use_once = |token: &str| -> Value {
        state
            .dispatch_blocking(
                &request(1, "catalog.list", json!({"type": "counterparty"})).to_string(),
                &caller(Some(token)),
            )
            .response
            .expect("answer")
    };
    for round in 0..8 {
        let (token, id) = agent_with_id(&state, &person);
        assert!(
            use_once(&token).get("error").is_none(),
            "round {round}: live"
        );
        assert!(auth.seen_live(&token));
        let revoked = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|s| {
            for _ in 0..2 {
                s.spawn(|| {
                    // Keep using it a while after the revocation answered, too.
                    let mut after = 0;
                    while after < 20 {
                        let done = revoked.load(std::sync::atomic::Ordering::SeqCst);
                        let out = use_once(&token);
                        if done {
                            after += 1;
                            assert_eq!(out["error"]["code"], 1007, "round {round}: {out:#}");
                            assert!(
                                !auth.seen_live(&token),
                                "round {round}: remembered live after its revocation"
                            );
                        }
                    }
                });
            }
            std::thread::sleep(Duration::from_millis(5 + round * 3));
            one(
                &state,
                Some(&person),
                "user.agentToken.revoke",
                json!({"id": id}),
            );
            // The users stop after their 20 calls even when the check below fails.
            let remembered = auth.seen_live(&token);
            revoked.store(true, std::sync::atomic::Ordering::SeqCst);
            assert!(
                !remembered,
                "round {round}: remembered live when the revocation answered"
            );
        });
        assert!(
            !auth.seen_live(&token),
            "round {round}: remembered after the race"
        );
        assert_eq!(use_once(&token)["error"]["code"], 1007, "round {round}");
    }
}
