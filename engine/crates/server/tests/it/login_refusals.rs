//! Login on the stand without barriers.
//!
//! 1. Every rejected `auth.login` has its reason code on the `oblik::rpc` line of the request log
//!    (`refusal`); the response to the user is unchanged, and that line never contains the user's
//!    name or password (`LoginRefusal`).
//! 2. A problem report without a login: the server accepts it where `auth.status.get` says it does
//!    (`bugReportWithoutLogin`), and only there, namely this computer in `ledgerd app`; a network
//!    server rejects it (1007) until the user logs in.

use std::sync::Arc;

use crate::build_app;
use serde_json::{Value, json};
use server::app_mode::{ServerConfig, open_state, server_state};
use server::bug_report::Reporter;
use server::bug_report::github::GithubConfig;
use server::paths::Layout;
use server::{AppState, AuthMode, Caller, OriginPolicy};

use crate::app_client::{ADMIN_PASSWORD, PASSWORD, with_admin};

const PORT: u16 = 17380;

/// An address of another computer of the network (RFC 5737).
const FAR: &str = "192.0.2.31";

/// A name no line of the log may show.
const OLEG: &str = "Олег Петренко";

/// The password of Олег: no log line may show it, or any typed password.
const OLEG_PASSWORD: &str = "пароль-олега-1";

fn data_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("oblik-login-refusals-")
        .tempdir()
        .expect("temporary data directory")
}

/// `ledgerd app` (this computer) with the outbox of the reports.
fn desktop(dir: &std::path::Path) -> AppState {
    with_admin(
        open_state(
            build_app(None).expect("app"),
            Layout::new(dir),
            None,
            OriginPolicy::own_origin(PORT),
            PORT,
        )
        .expect("app mode state")
        .with_auth(AuthMode::Required),
    )
    .with_bug_reports(Arc::new(outbox(dir)))
}

/// `ledgerd serve --data-dir` (the stand) with a report outbox: the loopback is a proxy, not «this
/// computer».
fn network(dir: &std::path::Path) -> AppState {
    with_admin(
        server_state(
            build_app(None).expect("app"),
            Layout::new(dir),
            &ServerConfig {
                port: 8080,
                ..ServerConfig::default()
            },
        )
        .expect("server state"),
    )
    .with_bug_reports(Arc::new(outbox(dir)))
}

/// An outbox whose GitHub endpoint is a closed port on this computer: a report waits in it, and
/// nothing leaves the machine.
fn outbox(dir: &std::path::Path) -> Reporter {
    Reporter::new(
        dir.join("bug-reports"),
        GithubConfig::for_api("http://127.0.0.1:9", "issues-token", "files-token"),
    )
}

async fn call_from(
    state: &AppState,
    peer: &str,
    token: Option<&str>,
    method: &str,
    params: Value,
) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let caller = Caller {
        token: token.map(str::to_string),
        peer: peer.to_string(),
        ..Caller::local()
    };
    state
        .dispatch_as(body.to_string(), caller)
        .await
        .response
        .expect("a response")
}

#[track_caller]
fn result(v: Value) -> Value {
    assert!(v.get("error").is_none(), "unexpected error: {v:#}");
    v["result"].clone()
}

/// A database with its creator logged in: `(base id, token)`.
async fn base_with_creator(state: &AppState, peer: &str) -> (String, String) {
    let r = result(
        call_from(
            state,
            peer,
            None,
            "infobase.create",
            json!({"serverPassword": ADMIN_PASSWORD, "name": "Вхід", "template": "empty",
                   "firstUser": {"name": "Анна Коваль", "password": PASSWORD}}),
        )
        .await,
    );
    (
        r["id"].as_str().unwrap().to_string(),
        r["token"].as_str().unwrap().to_string(),
    )
}

/// A colleague made by the creator: his id.
async fn colleague(state: &AppState, token: &str, name: &str, password: &str) -> String {
    result(
        call_from(
            state,
            "local",
            Some(token),
            "user.create",
            json!({"name": name, "password": password, "roles": ["administrator"]}),
        )
        .await,
    )["id"]
        .as_str()
        .unwrap()
        .to_string()
}

/// `auth.login` through the router: returns the response and its single `oblik::rpc` line.
fn login_line(state: &AppState, base: &str, user: &str, password: &str) -> (Value, Value) {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "auth.login",
                      "params": {"baseId": base, "userId": user, "password": password}});
    // The router runs on its own runtime (`logged_with_answer`) and its own thread, because it
    // cannot start inside the test's runtime.
    let (_, answer, lines) = std::thread::scope(|scope| {
        scope
            .spawn(|| {
                crate::without_session::logged_with_answer(state, "/rpc", body.to_string(), None)
            })
            .join()
            .expect("the thread of the request")
    });
    assert_eq!(lines.len(), 1, "{lines:?}");
    let line = lines.into_iter().next().unwrap();
    assert_eq!(line["method"], "auth.login", "{line}");
    (answer, line)
}

/// A rejected login: the reason code is on the line, the response is what the user sees, and
/// nothing about the user is on the line.
#[track_caller]
fn refused(answer: &Value, line: &Value, code: &str, error: i64, message: &str) {
    assert_eq!(line["refusal"], code, "{line}");
    assert_eq!(answer["error"]["code"], error, "{answer}");
    let text = answer["error"].to_string();
    assert!(text.contains(message), "{message}: {answer}");
    let logged = line.to_string();
    for secret in [OLEG, "Олег", OLEG_PASSWORD, "не-той-пароль", PASSWORD] {
        assert!(!logged.contains(secret), "{secret} on the line: {logged}");
    }
}

/// Every reason for a rejected login has its own code on the log line; the response to the user is
/// unchanged, and a successful login has no code.
#[tokio::test(flavor = "multi_thread")]
async fn every_refused_login_logs_the_code_of_its_reason() {
    let dir = data_dir();
    let s = desktop(dir.path());
    let (base, anna) = base_with_creator(&s, "local").await;
    let oleg = colleague(&s, &anna, OLEG, OLEG_PASSWORD).await;

    // EMPTY_PASSWORD: «Введіть пароль» under the field
    let (a, l) = login_line(&s, &base, &oleg, "");
    refused(&a, &l, "EMPTY_PASSWORD", 1001, "Введіть пароль");
    assert_eq!(l["errorKind"], "VALIDATION", "{l}");

    // WRONG_PASSWORD: «Неправильний пароль» under the field, with the same 1001 but a different
    // code.
    let (a, l) = login_line(&s, &base, &oleg, "не-той-пароль");
    refused(&a, &l, "WRONG_PASSWORD", 1001, "Неправильний пароль");
    assert_eq!(l["errorKind"], "VALIDATION", "{l}");

    // UNKNOWN_USER: an id the database does not know.
    let nobody = "01900000-0000-7000-8000-000000000001";
    let (a, l) = login_line(&s, &base, nobody, OLEG_PASSWORD);
    refused(&a, &l, "UNKNOWN_USER", 1007, "Користувача не знайдено");

    // A right password: no code.
    let (a, l) = login_line(&s, &base, &oleg, OLEG_PASSWORD);
    assert!(a["result"]["token"].is_string(), "{a}");
    assert!(l.get("refusal").is_none(), "{l}");
    assert!(!l.to_string().contains(OLEG_PASSWORD), "{l}");

    // PASSWORD_CHANGE_REQUIRED: the password the administrator gave with «попросити змінити»
    result(
        call_from(
            &s,
            "local",
            Some(&anna),
            "user.setPassword",
            json!({"id": oleg, "password": OLEG_PASSWORD, "mustChangePassword": true}),
        )
        .await,
    );
    let (a, l) = login_line(&s, &base, &oleg, OLEG_PASSWORD);
    refused(
        &a,
        &l,
        "PASSWORD_CHANGE_REQUIRED",
        1006,
        "задати свій пароль",
    );

    // USER_DISABLED: the message names the user, but the line does not.
    let ivan = colleague(&s, &anna, "Іван Мельник", OLEG_PASSWORD).await;
    result(
        call_from(
            &s,
            "local",
            Some(&anna),
            "user.disable",
            json!({"id": ivan}),
        )
        .await,
    );
    let (a, l) = login_line(&s, &base, &ivan, OLEG_PASSWORD);
    refused(&a, &l, "USER_DISABLED", 1007, "Іван Мельник");
    assert!(!l.to_string().contains("Іван"), "{l}");

    // PASSWORD_NOT_SET: a user of a database created before passwords were required.
    let petro = colleague(&s, &anna, "Петро Шевчук", OLEG_PASSWORD).await;
    crate::first_password::clear_password(dir.path(), &base, &petro);
    let (a, l) = login_line(&s, &base, &petro, OLEG_PASSWORD);
    refused(&a, &l, "PASSWORD_NOT_SET", 1006, "Пароль ще не задано");
}

/// The pauses after failed attempts have their own codes: a user paused in the database
/// (`USER_PAUSED`, after [`server::auth::FAILURES_BEFORE_PAUSE`] wrong passwords) and an address
/// paused after more failures than its limit (`ADDRESS_PAUSED`), each with its limit's response.
#[tokio::test(flavor = "multi_thread")]
async fn the_pauses_of_the_login_log_their_codes() {
    let dir = data_dir();
    let s = desktop(dir.path());
    let (base, anna) = base_with_creator(&s, "local").await;
    let mut people = Vec::new();
    for i in 0..8 {
        people.push(colleague(&s, &anna, &format!("Колега {i}"), OLEG_PASSWORD).await);
    }
    // The first user: five wrong passwords, then the user's pause.
    for _ in 0..server::auth::FAILURES_BEFORE_PAUSE {
        let (_, l) = login_line(&s, &base, &people[0], "не-той-пароль");
        assert_eq!(l["refusal"], "WRONG_PASSWORD", "{l}");
    }
    let (a, l) = login_line(&s, &base, &people[0], OLEG_PASSWORD);
    refused(&a, &l, "USER_PAUSED", 1006, "Забагато невдалих спроб");
    // The address: wrong passwords for other users until the address is paused (the address limit
    // is higher than a user's: more than 30 failures in 10 minutes).
    let mut address = None;
    'people: for p in &people[1..] {
        for _ in 0..server::auth::FAILURES_BEFORE_PAUSE {
            let (a, l) = login_line(&s, &base, p, "не-той-пароль");
            if l["refusal"] == "ADDRESS_PAUSED" {
                address = Some((a, l));
                break 'people;
            }
            assert_eq!(l["refusal"], "WRONG_PASSWORD", "{l}");
        }
    }
    let (a, l) = address.expect("the address paused");
    refused(&a, &l, "ADDRESS_PAUSED", 1006, "Забагато невдалих спроб");
}

/// On this computer in `ledgerd app`, the login screen offers the report, and the server accepts it
/// without a login.
#[tokio::test(flavor = "multi_thread")]
async fn this_computer_reports_before_the_login() {
    let dir = data_dir();
    let s = desktop(dir.path());
    let status = result(call_from(&s, "local", None, "auth.status.get", json!({})).await);
    assert_eq!(status["bugReportWithoutLogin"], true, "{status}");
    let r = call_from(&s, "local", None, "bug.report", report()).await;
    assert_eq!(result(r)["queued"], true);
    // Another computer on the same program's network cannot report without a login.
    let status = result(call_from(&s, FAR, None, "auth.status.get", json!({})).await);
    assert_eq!(status["bugReportWithoutLogin"], false, "{status}");
    let r = call_from(&s, FAR, None, "bug.report", report()).await;
    assert_eq!(r["error"]["code"], 1007, "{r}");
}

/// A network server (the stand): the login screen does not offer the report, since the server would
/// reject it (1007), both from another computer and from its loopback (a proxy there). After
/// logging in, the same user can report.
#[tokio::test(flavor = "multi_thread")]
async fn a_network_server_takes_the_report_after_the_login() {
    let dir = data_dir();
    let s = network(dir.path());
    for peer in [FAR, "local"] {
        let status = result(call_from(&s, peer, None, "auth.status.get", json!({})).await);
        assert_eq!(status["bugReportWithoutLogin"], false, "{peer}: {status}");
        let r = call_from(&s, peer, None, "bug.report", report()).await;
        assert_eq!(r["error"]["code"], 1007, "{peer}: {r}");
        let r = call_from(&s, peer, None, "bug.token.get", json!({})).await;
        assert_eq!(r["error"]["code"], 1007, "{peer}: {r}");
    }
    let (_, anna) = base_with_creator(&s, FAR).await;
    let r = call_from(&s, FAR, Some(&anna), "bug.report", report()).await;
    assert_eq!(result(r)["queued"], true);
}

/// A server without an outbox accepts no reports, so the login screen does not offer one.
#[tokio::test(flavor = "multi_thread")]
async fn without_the_outbox_no_report_is_offered() {
    let dir = data_dir();
    let s = with_admin(
        open_state(
            build_app(None).expect("app"),
            Layout::new(dir.path()),
            None,
            OriginPolicy::own_origin(PORT),
            PORT,
        )
        .expect("app mode state")
        .with_auth(AuthMode::Required),
    );
    let status = result(call_from(&s, "local", None, "auth.status.get", json!({})).await);
    assert_eq!(status["bugReportWithoutLogin"], false, "{status}");
}

fn report() -> Value {
    json!({"title": "Не входить у базу", "context": {"route": "/login"}})
}
