//! Tests for the downloadable archives: the check for new versions against a fake GitHub Releases
//! API (a newer release, the same one, 404 for a repository that is not open yet, a source that
//! does not answer in time, nonsense) and what the user is told (`server.updateCheck.get`); the
//! switch and «Пізніше», available only from this computer; the consent of the first start, kept in
//! the data directory (`server.consent.*`). No request ever leaves the machine: the source is a
//! local fake.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::get;
use serde_json::{Value, json};
use server::app_mode::{ServerConfig, open_state, server_state};
use server::paths::{Layout, Settings};
use server::update_check::{Updates, Version};
use server::{AppState, AuthMode, Caller, OriginPolicy};

use crate::build_app;

const PORT: u16 = 17380;
/// The address of another computer on the network (RFC 5737).
const FAR: &str = "192.0.2.10";
const PROGRAM: &str = env!("CARGO_PKG_VERSION");

/// A request the fake source received: the method, the path with its query, the headers that
/// matter.
#[derive(Debug, Clone)]
struct Seen {
    path: String,
    user_agent: String,
    accept: String,
    authorization: bool,
}

type Log = Arc<Mutex<Vec<Seen>>>;

fn release(tag: &str) -> Value {
    json!({
        "tag_name": tag,
        "name": format!("chekchek {tag}"),
        "html_url": format!("https://github.com/example-org/oblik/releases/tag/{tag}"),
        "published_at": "2026-12-24T10:00:00Z",
        "draft": false,
        "prerelease": false,
        "body": "Що нового",
        "assets": [],
    })
}

async fn answer(
    State(log): State<Log>,
    uri: axum::http::Uri,
    headers: HeaderMap,
) -> axum::response::Response {
    let header = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string()
    };
    log.lock().unwrap().push(Seen {
        path: uri.to_string(),
        user_agent: header("user-agent"),
        accept: header("accept"),
        authorization: headers.contains_key("authorization"),
    });
    match uri.path() {
        "/newer" => axum::Json(release("v99.1.0")).into_response(),
        "/same" => axum::Json(release(&format!("v{PROGRAM}"))).into_response(),
        "/older" => axum::Json(release("v0.0.1")).into_response(),
        // A private repository (and one without releases) answers 404 without a login.
        "/missing" => (
            StatusCode::NOT_FOUND,
            axum::Json(json!({"message": "Not Found"})),
        )
            .into_response(),
        "/slow" => {
            tokio::time::sleep(Duration::from_secs(5)).await;
            axum::Json(release("v99.1.0")).into_response()
        }
        "/html" => "<html>rate limited</html>".into_response(),
        "/mark" => axum::Json(release("ce-tree-e54d81b9bc6b")).into_response(),
        _ => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// Starts the fake source on its own port and returns its address and what it receives.
async fn fake_source() -> (String, Log) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let log: Log = Arc::default();
    let app = Router::new().fallback(get(answer)).with_state(log.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, log)
}

fn data_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("oblik-update-check-")
        .tempdir()
        .expect("temporary data directory")
}

/// `ledgerd app` over `dir`.
fn desktop(dir: &std::path::Path) -> AppState {
    crate::app_client::with_admin(
        open_state(
            build_app(None).expect("app"),
            Layout::new(dir),
            None,
            OriginPolicy::own_origin(PORT),
            PORT,
        )
        .expect("app mode state"),
    )
    .with_auth(AuthMode::Required)
}

/// The update checks of `source` with data in `dir` (for the program version of this build).
fn updates(dir: &std::path::Path, source: &str) -> Arc<Updates> {
    Arc::new(
        Updates::new(
            Layout::new(dir),
            source.to_string(),
            Version::of_program().unwrap(),
        )
        .with_timeout(Duration::from_millis(700)),
    )
}

/// One check, off the runtime of the test (the request is blocking).
async fn check(u: &Arc<Updates>) {
    let u = u.clone();
    let _answer = tokio::task::spawn_blocking(move || u.check_now())
        .await
        .unwrap();
}

async fn call_from(state: &AppState, peer: &str, method: &str, params: Value) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let caller = Caller {
        peer: peer.to_string(),
        ..Caller::local()
    };
    state
        .dispatch_as(body.to_string(), caller)
        .await
        .response
        .expect("a response")
}

async fn call(state: &AppState, method: &str, params: Value) -> Value {
    call_from(state, "local", method, params).await
}

#[track_caller]
fn result(v: Value) -> Value {
    assert!(v.get("error").is_none(), "unexpected error: {v:#}");
    v["result"].clone()
}

#[track_caller]
fn error(v: Value) -> Value {
    assert!(v.get("result").is_none(), "an error expected: {v:#}");
    v["error"].clone()
}

async fn status(state: &AppState) -> Value {
    result(call(state, "server.updateCheck.get", json!({})).await)
}

#[tokio::test]
async fn a_newer_release_is_told_with_its_page_and_postponed_until_the_next_start() {
    let (url, log) = fake_source().await;
    let dir = data_dir();
    let u = updates(dir.path(), &format!("{url}/newer"));
    let state = desktop(dir.path()).with_updates_of(Some(u.clone()));
    let s = status(&state).await;
    assert_eq!(s["status"], "WAITING", "{s:#}");
    assert_eq!(s["currentVersion"], PROGRAM);

    check(&u).await;
    let s = status(&state).await;
    assert_eq!(s["status"], "NEWER", "{s:#}");
    assert_eq!(s["latest"]["version"], "99.1.0");
    assert_eq!(
        s["latest"]["url"],
        "https://github.com/example-org/oblik/releases/tag/v99.1.0"
    );
    assert_eq!(s["latest"]["publishedAt"], "2026-12-24T10:00:00Z");
    assert_eq!(
        (s["mayChange"].clone(), s["postponed"].clone()),
        (json!(true), json!(false))
    );
    assert!(s["checkedAt"].is_string());

    // What went to the source: a GET of that address, no token, no data, the name of the program.
    let seen = log.lock().unwrap().clone();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].path, "/newer");
    assert!(seen[0].user_agent.starts_with("chekchek/"), "{seen:?}");
    assert_eq!(seen[0].accept, "application/vnd.github+json");
    assert!(!seen[0].authorization);

    // «Пізніше»: the user is not told again during this run; another computer may neither postpone
    // nor switch.
    let e = error(
        call_from(
            &state,
            FAR,
            "server.updateCheck.set",
            json!({"postpone": "99.1.0"}),
        )
        .await,
    );
    assert_eq!(e["data"]["reason"], "LOCAL_ONLY", "{e:#}");
    let far = result(call_from(&state, FAR, "server.updateCheck.get", json!({})).await);
    assert_eq!(
        (far["status"].clone(), far["mayChange"].clone()),
        (json!("NEWER"), json!(false))
    );
    result(
        call(
            &state,
            "server.updateCheck.set",
            json!({"postpone": "99.1.0"}),
        )
        .await,
    );
    assert_eq!(status(&state).await["postponed"], true);

    // The next start reads the record in the data directory, sends no request and tells the user
    // again.
    let again =
        desktop(dir.path()).with_updates_of(Some(updates(dir.path(), &format!("{url}/newer"))));
    let s = status(&again).await;
    assert_eq!(
        (s["status"].clone(), s["postponed"].clone()),
        (json!("NEWER"), json!(false))
    );
    assert_eq!(log.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn the_same_or_an_older_release_is_the_latest() {
    let (url, _log) = fake_source().await;
    for path in ["same", "older"] {
        let dir = data_dir();
        let u = updates(dir.path(), &format!("{url}/{path}"));
        let state = desktop(dir.path()).with_updates_of(Some(u.clone()));
        check(&u).await;
        let s = status(&state).await;
        assert_eq!(s["status"], "LATEST", "{path}: {s:#}");
        assert!(s["latest"]["version"].is_string());
    }
}

/// 404 of a repository not open yet, a source that does not answer in time, an answer that is
/// not a release: «не вдалося перевірити», never an error of the call.
#[tokio::test]
async fn a_failed_check_is_quiet() {
    let (url, _log) = fake_source().await;
    for path in ["missing", "slow", "html", "mark"] {
        let dir = data_dir();
        let u = updates(dir.path(), &format!("{url}/{path}"));
        let state = desktop(dir.path()).with_updates_of(Some(u.clone()));
        let started = std::time::Instant::now();
        check(&u).await;
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "{path}: the timeout holds ({:?})",
            started.elapsed()
        );
        let s = status(&state).await;
        assert_eq!(s["status"], "FAILED", "{path}: {s:#}");
        assert!(s.get("latest").is_none(), "{path}: {s:#}");
    }
    // Nobody listens there at all.
    let dir = data_dir();
    let u = updates(dir.path(), "http://127.0.0.1:9/latest");
    let state = desktop(dir.path()).with_updates_of(Some(u.clone()));
    check(&u).await;
    assert_eq!(status(&state).await["status"], "FAILED");
}

#[tokio::test]
async fn the_switch_is_kept_in_the_settings_and_a_build_without_a_source_has_none() {
    let (url, log) = fake_source().await;
    let dir = data_dir();
    let u = updates(dir.path(), &format!("{url}/newer"));
    let state = desktop(dir.path()).with_updates_of(Some(u.clone()));
    let e = error(call(&state, "server.updateCheck.set", json!({"enabled": "так"})).await);
    assert_eq!(e["code"], 1001, "{e:#}");
    result(call(&state, "server.updateCheck.set", json!({"enabled": false})).await);
    assert_eq!(status(&state).await["status"], "OFF");
    assert!(
        !Settings::load(&Layout::new(dir.path()))
            .update_check
            .enabled
    );
    // A start after it keeps it off.
    let again = updates(dir.path(), &format!("{url}/newer"));
    assert_eq!(
        again.status(true).status,
        server::update_check::UpdateStatus::Off
    );
    assert!(
        log.lock().unwrap().is_empty(),
        "switched off, nothing is asked"
    );
    // Once it is switched on, the job of the server queue checks immediately.
    result(call(&state, "server.updateCheck.set", json!({"enabled": true})).await);
    let mut s = status(&state).await;
    for _ in 0..100 {
        if s["status"] != "WAITING" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        s = status(&state).await;
    }
    assert_eq!(s["status"], "NEWER", "{s:#}");
    assert_eq!(log.lock().unwrap().len(), 1, "one request");

    // The testers' build, the stand and development have no source, so there is nothing to check or
    // switch.
    let plain = desktop(data_dir().path());
    let s = status(&plain).await;
    assert_eq!(s["status"], "UNAVAILABLE", "{s:#}");
    assert_eq!(s["mayChange"], false);
    let e = error(call(&plain, "server.updateCheck.set", json!({"enabled": false})).await);
    assert!(
        e["message"]
            .as_str()
            .unwrap()
            .contains("не перевіряє нових версій"),
        "{e:#}"
    );
}

#[tokio::test]
async fn the_consent_is_asked_of_this_computer_once_per_number_of_its_text() {
    let dir = data_dir();
    // A build that asks for no consent.
    let plain = desktop(dir.path());
    let c = result(call(&plain, "server.consent.get", json!({})).await);
    assert_eq!(c, json!({"required": false}));

    let state = desktop(dir.path()).with_consent_asked(true);
    let c = result(call(&state, "server.consent.get", json!({})).await);
    assert_eq!(c, json!({"required": true}));
    // A colleague on the network is not asked and may not accept.
    let far = result(call_from(&state, FAR, "server.consent.get", json!({})).await);
    assert_eq!(far, json!({"required": false}));
    let e = error(call_from(&state, FAR, "server.consent.set", json!({"version": 1})).await);
    assert_eq!(e["data"]["reason"], "LOCAL_ONLY", "{e:#}");
    // All field errors are reported together, in Ukrainian.
    let e = error(call(&state, "server.consent.set", json!({"version": 0})).await);
    assert_eq!(e["code"], 1001, "{e:#}");
    assert!(
        e["message"]
            .as_str()
            .unwrap()
            .contains("Номер тексту згоди"),
        "{e:#}"
    );

    result(call(&state, "server.consent.set", json!({"version": 1})).await);
    let c = result(call(&state, "server.consent.get", json!({})).await);
    assert_eq!(c, json!({"required": true, "acceptedVersion": 1}));
    // The consent is kept in the data directory, so after a restart the user is not asked again.
    let restarted = desktop(dir.path()).with_consent_asked(true);
    let c = result(call(&restarted, "server.consent.get", json!({})).await);
    assert_eq!(c["acceptedVersion"], 1);
    let kept = Settings::load(&Layout::new(dir.path())).consent.unwrap();
    assert_eq!(kept.version, 1);
    // A new text is asked about again; an older number changes nothing.
    result(call(&restarted, "server.consent.set", json!({"version": 2})).await);
    result(call(&restarted, "server.consent.set", json!({"version": 1})).await);
    let c = result(call(&restarted, "server.consent.get", json!({})).await);
    assert_eq!(c["acceptedVersion"], 2);
}

/// Under `ledgerd serve --data-dir` the loopback is not «this computer», so there is no consent and
/// no switch.
#[tokio::test]
async fn a_server_of_the_network_asks_no_consent() {
    let dir = data_dir();
    let state = crate::app_client::with_admin(
        server_state(
            build_app(None).expect("app"),
            Layout::new(dir.path()),
            &ServerConfig {
                port: 8080,
                ..ServerConfig::default()
            },
        )
        .expect("server state"),
    )
    .with_consent_asked(true);
    let c = result(call(&state, "server.consent.get", json!({})).await);
    assert_eq!(c, json!({"required": false}));
    let e = error(call(&state, "server.consent.set", json!({"version": 1})).await);
    assert_eq!(e["code"], -32601, "{e:#}");
    let s = status(&state).await;
    assert_eq!(s["status"], "UNAVAILABLE");
}
