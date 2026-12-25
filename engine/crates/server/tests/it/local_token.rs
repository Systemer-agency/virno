//! The access token of the local clients of `ledgerd app` (`server::local_token`, «Безпека», items
//! 1 and 4): a loopback request counts as «this computer» only with the token in
//! `X-Oblik-Local-Token`. Any other process on the machine, even of another OS user, gets what a
//! colleague on the local network gets: without a session, only the login screen; no first password
//! for the server administrator, no first password for a user, no stopping the program. One test
//! per boundary, plus a sweep of every method without a session and without the token.

use std::net::SocketAddr;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::Request;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use server::app_mode::open_state;
use server::local_token::{HEADER, LocalToken};
use server::paths::Layout;
use server::{AppState, AuthMode, OriginPolicy, router};
use tower::ServiceExt;

use crate::app_client::{ADMIN_PASSWORD, PASSWORD, with_admin};

const PORT: u16 = 17390;

/// What a loopback request sends in [`HEADER`].
#[derive(Clone, Copy)]
enum Local<'a> {
    /// No header: any process of the machine.
    None,
    /// A token other than the server's.
    Wrong,
    /// The server's token: the program window and the browser it opened send it.
    Token(&'a LocalToken),
}

fn data_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("oblik-local-token-")
        .tempdir()
        .expect("temporary data directory")
}

/// `ledgerd app` as `app_mode::run` makes it: the login required, the token of the local clients.
fn desktop(dir: &std::path::Path, token: &LocalToken) -> AppState {
    open_state(
        crate::build_app(None).expect("app"),
        Layout::new(dir),
        None,
        OriginPolicy::own_origin(PORT),
        PORT,
    )
    .expect("app mode state")
    .with_auth(AuthMode::Required)
    .with_local_token(token.clone())
}

/// `POST /rpc` through the router from the loopback, as a process of this machine sends it.
async fn post(
    state: &AppState,
    local: Local<'_>,
    session: Option<&str>,
    method: &str,
    params: Value,
) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let from: SocketAddr = "127.0.0.1:50123".parse().unwrap();
    let mut req = Request::builder()
        .method("POST")
        .uri("/rpc")
        .header("host", format!("127.0.0.1:{PORT}"))
        .header("content-type", "application/json")
        .extension(ConnectInfo(from));
    let wrong = LocalToken::generate().unwrap();
    match local {
        Local::None => {}
        Local::Wrong => req = req.header(HEADER, wrong.expose()),
        Local::Token(t) => req = req.header(HEADER, t.expose()),
    }
    if let Some(t) = session {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    let resp = router(state.clone())
        .oneshot(req.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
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

/// On first start, the server administrator password is set by the person at the program's screen,
/// not by whichever process reaches the port first.
#[tokio::test]
async fn the_first_password_of_the_administrator_of_the_server_needs_the_token() {
    let dir = data_dir();
    let token = LocalToken::generate().unwrap();
    let s = desktop(dir.path(), &token);
    for other in [Local::None, Local::Wrong] {
        let status = result(post(&s, other, None, "auth.status.get", json!({})).await);
        assert_eq!(status["network"]["local"], false, "{status}");
        assert_eq!(status["serverAdmin"]["canSetFirst"], false, "{status}");
        error(
            post(
                &s,
                other,
                None,
                "server.adminPassword.set",
                json!({"password": "чужий-пароль-сервера"}),
            )
            .await,
        );
    }
    let status = result(post(&s, Local::Token(&token), None, "auth.status.get", json!({})).await);
    assert_eq!(status["network"]["local"], true, "{status}");
    assert_eq!(
        status["serverAdmin"]["passwordSet"], false,
        "nobody set it: {status}"
    );
    assert_eq!(status["serverAdmin"]["canSetFirst"], true, "{status}");
    result(
        post(
            &s,
            Local::Token(&token),
            None,
            "server.adminPassword.set",
            json!({"password": ADMIN_PASSWORD}),
        )
        .await,
    );
    let status = result(post(&s, Local::None, None, "auth.status.get", json!({})).await);
    assert_eq!(status["serverAdmin"]["passwordSet"], true, "{status}");
}

/// A process on the machine cannot take over a user without a password (a database from an older
/// version): only the person at the program's screen sets the first password.
#[tokio::test]
async fn the_first_password_of_a_person_needs_the_token() {
    let dir = data_dir();
    let token = LocalToken::generate().unwrap();
    let s = with_admin(desktop(dir.path(), &token));
    let created = result(
        post(
            &s,
            Local::Token(&token),
            None,
            "infobase.create",
            json!({"serverPassword": ADMIN_PASSWORD, "name": "Локальна", "template": "empty",
                   "firstUser": {"name": "Анна Коваль", "password": PASSWORD}}),
        )
        .await,
    );
    let base = created["id"].as_str().unwrap().to_string();
    let anna = created["token"].as_str().unwrap().to_string();
    let oleg = result(
        post(
            &s,
            Local::None,
            Some(&anna),
            "user.create",
            json!({"name": "Олег Петренко", "password": "тимчасовий-пароль", "roles": ["administrator"]}),
        )
        .await,
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    crate::first_password::clear_password(dir.path(), &base, &oleg);
    let set = json!({"baseId": base, "userId": oleg, "password": "пароль-олега"});
    for other in [Local::None, Local::Wrong] {
        let list = result(post(&s, other, None, "auth.user.list", json!({"baseId": base})).await);
        assert_eq!(list["canSetFirstPassword"], false, "{list}");
        let e = error(post(&s, other, None, "auth.password.set", set.clone()).await);
        assert_eq!(e["code"], 1007, "{e}");
        assert_eq!(e["data"]["reason"], "ADMIN_SETS_PASSWORD", "{e}");
    }
    let list = result(
        post(
            &s,
            Local::Token(&token),
            None,
            "auth.user.list",
            json!({"baseId": base}),
        )
        .await,
    );
    assert_eq!(list["canSetFirstPassword"], true, "{list}");
    result(post(&s, Local::Token(&token), None, "auth.password.set", set).await);
}

/// Stopping the program and the bug-report tokens without a login are for this computer only. With
/// a session but without the token, a person on the machine can still work in the database.
#[tokio::test]
async fn the_privileges_of_this_computer_need_the_token() {
    let dir = data_dir();
    let token = LocalToken::generate().unwrap();
    let s = with_admin(desktop(dir.path(), &token));
    let created = result(
        post(
            &s,
            Local::None,
            None,
            "infobase.create",
            json!({"serverPassword": ADMIN_PASSWORD, "name": "Сеанс", "template": "empty",
                   "firstUser": {"name": "Анна Коваль", "password": PASSWORD}}),
        )
        .await,
    );
    let anna = created["token"].as_str().unwrap().to_string();
    // A session counts wherever it comes from (an agent on this machine with its token).
    result(post(&s, Local::None, Some(&anna), "doc.list", json!({})).await);
    for other in [Local::None, Local::Wrong] {
        let stop = error(
            post(
                &s,
                other,
                Some(&anna),
                "server.shutdown",
                json!({"force": true}),
            )
            .await,
        );
        assert_eq!(stop["code"], 1006, "{stop}");
        let stop = error(post(&s, other, None, "server.shutdown", json!({"force": true})).await);
        assert_eq!(stop["code"], 1006, "{stop}");
        let tokens = error(post(&s, other, None, "bug.token.get", json!({})).await);
        assert_eq!(tokens["code"], 1007, "{tokens}");
        let network = error(
            post(
                &s,
                other,
                None,
                "server.network.set",
                json!({"serverPassword": ADMIN_PASSWORD, "enabled": true}),
            )
            .await,
        );
        assert_eq!(network["code"], 1007, "{network}");
        assert_eq!(network["data"]["reason"], "LOCAL_ONLY", "{network}");
    }
    let stopped = tokio::time::timeout(
        std::time::Duration::from_millis(100),
        s.shutdown_requested(),
    )
    .await;
    assert!(stopped.is_err(), "nobody stopped the program");
    // This computer sees the state of the tokens (this test server has no outbox, as 1006 says).
    let tokens = post(&s, Local::Token(&token), None, "bug.token.get", json!({})).await;
    assert_ne!(tokens["error"]["code"], 1007, "{tokens}");
    result(
        post(
            &s,
            Local::Token(&token),
            Some(&anna),
            "server.shutdown",
            json!({"force": true}),
        )
        .await,
    );
    tokio::time::timeout(std::time::Duration::from_secs(5), s.shutdown_requested())
        .await
        .expect("the person at the screen stops the program");
}

/// Login-screen methods: the ones that run without a session and without the local clients' token
/// (a wrong param gives 1001, which shows the method ran). The build description also runs
/// (`meta.*`, `api.*`, `rpc.discover`, `system.info.get`: what the open source says anyway).
const LOGIN_SCREEN: &[&str] = &[
    "auth.status.get",
    "auth.user.list",
    "auth.login",
    "auth.name.login",
    // A user changes their own password with the current one (`PASSWORD_CHANGE_REQUIRED`); only the
    // database or server administrator can set the first one.
    "auth.password.set",
    "infobase.list",
    "infobase.template.list",
    "bug.report",
    // The first-start consent and the state of the new-version check, which the screen shows before
    // any database exists (`required` and `mayChange` are true only for this computer).
    "server.consent.get",
    "server.updateCheck.get",
];

/// Settings of the person at this computer whose input is validated before the «this computer»
/// check (with `{}` they return 1001). Without the token they are rejected:
/// [`without_a_session_and_the_token_only_the_login_screen_runs`] also calls them with a complete
/// input.
const THIS_COMPUTER: &[&str] = &["server.consent.set"];

/// Server actions on the login screen («Керування базами…») whose input is validated before the
/// server administrator password (with `{}` they return 1001). Without the password they are
/// rejected: [`without_a_session_and_the_token_only_the_login_screen_runs`] also calls them with a
/// complete input.
const BY_SERVER_PASSWORD: &[&str] = &[
    "infobase.delete",
    "infobase.reset",
    "server.adminPassword.set",
];

/// The sweep: every server and engine method called from the loopback without a session or the
/// token is rejected, unless it belongs to the login screen ([`LOGIN_SCREEN`]) or the build
/// description. A new method that would run there fails this test until it is listed here.
#[tokio::test]
async fn without_a_session_and_the_token_only_the_login_screen_runs() {
    let dir = data_dir();
    let token = LocalToken::generate().unwrap();
    let s = with_admin(desktop(dir.path(), &token));
    let base = result(
        post(
            &s,
            Local::Token(&token),
            None,
            "infobase.create",
            json!({"serverPassword": ADMIN_PASSWORD, "name": "Перевірка", "template": "empty",
                   "firstUser": {"name": "Анна Коваль", "password": PASSWORD}}),
        )
        .await,
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    let mut names: Vec<String> = server::usecases::methods()
        .map(|m| m.name().to_string())
        .chain(s.app().rpc_methods().map(|m| m.name().to_string()))
        .collect();
    names.sort();
    names.dedup();
    let description = |m: &str| {
        m.starts_with("meta.")
            || m.starts_with("api.")
            || matches!(m, "rpc.discover" | "system.info.get")
    };
    let mut ran = Vec::new();
    for name in &names {
        let answer = post(&s, Local::None, None, name, json!({})).await;
        let code = answer["error"]["code"].as_i64();
        let refused = match code {
            // No session, no server administrator password, not this computer, or a method absent
            // in this mode.
            Some(1007 | -32601) => true,
            // The stop answers «only on the computer where it runs» itself.
            Some(1006) => name == "server.shutdown",
            _ => false,
        };
        if !refused {
            ran.push(name.clone());
        }
    }
    let unexpected: Vec<&String> = ran
        .iter()
        .filter(|m| {
            !LOGIN_SCREEN.contains(&m.as_str())
                && !BY_SERVER_PASSWORD.contains(&m.as_str())
                && !THIS_COMPUTER.contains(&m.as_str())
                && !description(m)
        })
        .collect();
    assert!(
        unexpected.is_empty(),
        "run without a session and without the token: {unexpected:?}"
    );
    for m in LOGIN_SCREEN {
        assert!(
            ran.iter().any(|r| r == m),
            "{m} is of the login screen: {ran:?}"
        );
    }
    // With a complete input but without the password they are rejected, and the database and the
    // password remain.
    for (method, params) in [
        (
            "infobase.delete",
            json!({"id": base, "confirm": "Перевірка"}),
        ),
        (
            "infobase.reset",
            json!({"id": base, "confirm": "Перевірка", "mode": "empty"}),
        ),
        (
            "server.adminPassword.set",
            json!({"password": "чужий-пароль-сервера"}),
        ),
    ] {
        let e = error(post(&s, Local::None, None, method, params).await);
        assert_ne!(e["code"], 1001, "{method}: the input is whole: {e}");
    }
    // With a complete input but without the token it is not this computer, so nothing is saved.
    for (method, params) in [("server.consent.set", json!({"version": 1}))] {
        let e = error(post(&s, Local::None, None, method, params).await);
        assert_eq!(e["code"], 1007, "{method}: {e}");
    }
    let consent = result(post(&s, Local::None, None, "server.consent.get", json!({})).await);
    assert!(consent.get("acceptedVersion").is_none(), "{consent}");
    let bases = result(post(&s, Local::None, None, "infobase.list", json!({})).await);
    assert!(
        bases["bases"]
            .as_array()
            .is_some_and(|b| b.iter().any(|x| x["id"] == base.as_str())),
        "{bases}"
    );
    let stopped = tokio::time::timeout(
        std::time::Duration::from_millis(100),
        s.shutdown_requested(),
    )
    .await;
    assert!(stopped.is_err(), "the sweep stopped nothing");
}
