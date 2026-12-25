//! A server open to the internet (`OBLIK_LOGIN_BY_NAME`): it names no database and no user before
//! the login, and people sign in with the names they type (`auth.name.login`).
//!
//! 1. Before the login a stranger gets neither list, no id on `/health`, and no answer that tells a
//!    guessed name from a wrong password.
//! 2. A session sees its own database only.
//! 3. An empty server hides nothing: its first start is the usual one.

use crate::app_client::{ADMIN_PASSWORD, PASSWORD, with_admin};
use crate::build_app;
use serde_json::{Value, json};
use server::app_mode::{ServerConfig, server_state};
use server::paths::Layout;
use server::profile::LoginNames;
use server::{AppState, Caller};

/// An address of another computer of the network (RFC 5737).
const FAR: &str = "192.0.2.41";

const BASE: &str = "ТОВ «Ромашка-Плюс»";
const ANNA: &str = "Анна Коваль";
const OLEG: &str = "Олег Петренко";
const OLEG_PASSWORD: &str = "пароль-олега-1";

/// The one answer to wrong names and to a wrong password.
const WRONG: &str = "Неправильна назва бази, ім'я або пароль";

fn data_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("oblik-login-by-name-")
        .tempdir()
        .expect("temporary data directory")
}

/// `ledgerd serve --data-dir` with `OBLIK_LOGIN_BY_NAME=on`.
fn open_to_the_internet(dir: &std::path::Path) -> AppState {
    with_admin(
        server_state(
            build_app(None).expect("app"),
            Layout::new(dir),
            &ServerConfig {
                port: 8080,
                login_names: LoginNames::Typed,
                ..ServerConfig::default()
            },
        )
        .expect("server state"),
    )
}

async fn call(state: &AppState, token: Option<&str>, method: &str, params: Value) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let caller = Caller {
        token: token.map(str::to_string),
        peer: FAR.to_string(),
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

/// A new database `name` with its creator [`ANNA`]: `(base id, token)`.
async fn base(state: &AppState, name: &str) -> (String, String) {
    let r = result(
        call(
            state,
            None,
            "infobase.create",
            json!({"serverPassword": ADMIN_PASSWORD, "name": name, "template": "empty",
                   "firstUser": {"name": ANNA, "password": PASSWORD}}),
        )
        .await,
    );
    let text = |key: &str| r[key].as_str().unwrap().to_string();
    (text("id"), text("token"))
}

/// [`OLEG`], whose password the administrator `token` gives, asked to change it if `change`: his id.
async fn oleg(state: &AppState, token: &str, change: bool) -> String {
    let user = json!({"name": OLEG, "password": OLEG_PASSWORD, "mustChangePassword": change,
                      "roles": ["administrator"]});
    let r = result(call(state, Some(token), "user.create", user).await);
    r["id"].as_str().unwrap().to_string()
}

async fn sign_in(state: &AppState, base: &str, user: &str, password: &str) -> Value {
    let names = json!({"base": base, "user": user, "password": password});
    call(state, None, "auth.name.login", names).await
}

/// `auth.name.login` through the router: the answer and its line of the request log.
fn sign_in_line(state: &AppState, base: &str, user: &str, password: &str) -> (Value, Value) {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "auth.name.login",
                      "params": {"base": base, "user": user, "password": password}});
    let (_, answer, lines) = std::thread::scope(|scope| {
        scope
            .spawn(|| {
                crate::without_session::logged_with_answer(state, "/rpc", body.to_string(), None)
            })
            .join()
            .expect("the thread of the request")
    });
    assert_eq!(lines.len(), 1, "{lines:?}");
    (answer, lines.into_iter().next().unwrap())
}

#[track_caller]
fn hidden(answer: &Value) {
    assert_eq!(answer["error"]["code"], 1007, "{answer}");
    let data = &answer["error"]["data"];
    assert_eq!(data["kind"], "FORBIDDEN", "{answer}");
    assert_eq!(data["reason"], "LOGIN_BY_NAME", "{answer}");
    assert!(!answer.to_string().contains("Ромашка"), "{answer}");
}

/// Neither the list of databases nor that of the users is shown before the login, and the status
/// says that the names are typed. After it, a session sees its own database only.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_named_before_the_login() {
    let dir = data_dir();
    let s = open_to_the_internet(dir.path());
    let (own, anna) = base(&s, BASE).await;
    let (other, _) = base(&s, "ФОП Ткач").await;

    let status = result(call(&s, None, "auth.status.get", json!({})).await);
    assert_eq!(status["loginByName"], true, "{status}");
    assert_eq!(status["lastBase"], Value::Null, "{status}");
    hidden(&call(&s, None, "infobase.list", json!({})).await);
    for id in [own.as_str(), other.as_str(), "немає-такої"] {
        hidden(&call(&s, None, "auth.user.list", json!({"baseId": id})).await);
    }

    let list = result(call(&s, Some(&anna), "infobase.list", json!({})).await);
    let bases = list["bases"].as_array().unwrap();
    assert_eq!(bases.len(), 1, "{list}");
    assert_eq!(bases[0]["id"], own.as_str(), "{list}");
    let users = call(&s, Some(&anna), "auth.user.list", json!({"baseId": own})).await;
    assert_eq!(result(users)["users"].as_array().unwrap().len(), 1);
    hidden(&call(&s, Some(&anna), "auth.user.list", json!({"baseId": other})).await);

    // «Керування базами»: the server administrator sees them all, nobody else does.
    for (token, password) in [(None, "не-той-пароль"), (Some(anna.as_str()), "")] {
        let answer = call(
            &s,
            token,
            "infobase.listAll",
            json!({"serverPassword": password}),
        )
        .await;
        assert_eq!(answer["error"]["code"], 1007, "{answer}");
        assert!(!answer.to_string().contains("Ромашка"), "{answer}");
    }
    let admin = json!({"serverPassword": ADMIN_PASSWORD});
    let all = result(call(&s, None, "infobase.listAll", admin).await);
    assert_eq!(all["bases"].as_array().unwrap().len(), 2, "{all}");
}

/// The id of a database is made from its name, so a guessed id must not be confirmed either: a
/// stranger gets one answer whether the database exists or not.
#[tokio::test(flavor = "multi_thread")]
async fn a_guessed_id_is_not_confirmed() {
    let dir = data_dir();
    let s = open_to_the_internet(dir.path());
    let (own, _) = base(&s, BASE).await;
    let nobody = "01900000-0000-7000-8000-000000000001";
    for (method, params) in [
        (
            "auth.login",
            json!({"userId": nobody, "password": PASSWORD}),
        ),
        (
            "auth.password.set",
            json!({"userId": nobody, "password": PASSWORD}),
        ),
        (
            "auth.firstUser.create",
            json!({"name": "Хтось", "password": PASSWORD}),
        ),
        ("infobase.delete", json!({"id": "", "confirm": ""})),
    ] {
        let mut answers = Vec::new();
        for id in [own.as_str(), "guessed"] {
            let mut params = params.clone();
            let key = if method == "infobase.delete" {
                "id"
            } else {
                "baseId"
            };
            params[key] = id.into();
            let answer = call(&s, None, method, params).await;
            assert!(answer["error"].is_object(), "{method}: {answer}");
            answers.push(answer.to_string().replace(id, "ID"));
        }
        assert_eq!(answers[0], answers[1], "{method}");
    }
}

/// The names are found as people type them, and the session is the usual one.
#[tokio::test(flavor = "multi_thread")]
async fn typed_names_sign_in() {
    let dir = data_dir();
    let s = open_to_the_internet(dir.path());
    let (own, _) = base(&s, BASE).await;
    for (base, user) in [(BASE, ANNA), ("тов ромашка плюс", "анна коваль")]
    {
        let r = result(sign_in(&s, base, user, PASSWORD).await);
        assert_eq!(r["session"]["base"]["id"], own.as_str(), "{r}");
        assert_eq!(r["session"]["base"]["name"], BASE, "{r}");
        assert_eq!(r["session"]["user"]["name"], ANNA, "{r}");
        let token = r["token"].as_str().unwrap();
        let status = result(call(&s, Some(token), "auth.status.get", json!({})).await);
        assert_eq!(status["authenticated"], true, "{status}");
    }
}

/// An unknown database, an unknown user, a disabled one, one without a password and a wrong password
/// have one answer; only the log line knows the reason, and it names nobody.
#[tokio::test(flavor = "multi_thread")]
async fn a_stranger_learns_nothing_from_a_refusal() {
    let dir = data_dir();
    let s = open_to_the_internet(dir.path());
    let (own, anna) = base(&s, BASE).await;
    let id = oleg(&s, &anna, false).await;
    let mut answers = Vec::new();
    let mut refused = |base: &str, user: &str, password: &str, code: &str| {
        let (answer, line) = sign_in_line(&s, base, user, password);
        assert_eq!(line["refusal"], code, "{line}");
        assert_eq!(answer["error"]["code"], 1001, "{answer}");
        assert!(answer.to_string().contains(WRONG), "{answer}");
        let logged = line.to_string();
        for secret in ["Ромашка", "Олег", OLEG_PASSWORD, PASSWORD, "не-той-пароль"]
        {
            assert!(!logged.contains(secret), "{secret} on the line: {logged}");
        }
        answers.push(answer);
    };
    refused("ТОВ Невідоме", OLEG, OLEG_PASSWORD, "UNKNOWN_USER");
    refused(BASE, "Хтось Інший", OLEG_PASSWORD, "UNKNOWN_USER");
    refused(BASE, OLEG, "не-той-пароль", "WRONG_PASSWORD");
    crate::first_password::clear_password(dir.path(), &own, &id);
    refused(BASE, OLEG, OLEG_PASSWORD, "PASSWORD_NOT_SET");
    let off = call(&s, Some(&anna), "user.disable", json!({"id": id})).await;
    result(off);
    refused(BASE, OLEG, OLEG_PASSWORD, "UNKNOWN_USER");
    for answer in &answers {
        assert_eq!(answer, &answers[0]);
    }

    let (answer, line) = sign_in_line(&s, BASE, ANNA, "");
    assert_eq!(line["refusal"], "EMPTY_PASSWORD", "{line}");
    assert!(answer.to_string().contains("Введіть пароль"), "{answer}");
}

/// Guessing names pauses the address like guessing passwords.
#[tokio::test(flavor = "multi_thread")]
async fn guessing_names_pauses_the_address() {
    let dir = data_dir();
    let s = open_to_the_internet(dir.path());
    base(&s, BASE).await;
    let mut paused = None;
    for i in 0..60 {
        let answer = sign_in(&s, &format!("ТОВ Фірма {i}"), ANNA, PASSWORD).await;
        if answer["error"]["code"] == 1006 {
            paused = Some((i, answer));
            break;
        }
        assert_eq!(answer["error"]["code"], 1001, "{answer}");
    }
    let (after, answer) = paused.expect("the address paused");
    assert!(after >= 10, "a person may mistype a name: {after}");
    assert!(
        answer.to_string().contains("Забагато невдалих спроб"),
        "{answer}"
    );
    // The right names wait too.
    let answer = sign_in(&s, BASE, ANNA, PASSWORD).await;
    assert_eq!(answer["error"]["code"], 1006, "{answer}");
}

/// The password the administrator gave is changed before the first session: the answer has the ids
/// that `auth.password.set` needs, for whoever knows that password.
#[tokio::test(flavor = "multi_thread")]
async fn a_given_password_is_changed_at_the_first_login() {
    let dir = data_dir();
    let s = open_to_the_internet(dir.path());
    let (own, anna) = base(&s, BASE).await;
    let id = oleg(&s, &anna, true).await;
    let answer = sign_in(&s, BASE, OLEG, OLEG_PASSWORD).await;
    let data = &answer["error"]["data"];
    assert_eq!(data["kind"], "PASSWORD_CHANGE_REQUIRED", "{answer}");
    assert_eq!(data["baseId"], own.as_str(), "{answer}");
    assert_eq!(data["userId"], id.as_str(), "{answer}");
    let new = json!({"baseId": data["baseId"], "userId": data["userId"],
                     "currentPassword": OLEG_PASSWORD, "password": "Свій-пароль-1"});
    result(call(&s, None, "auth.password.set", new).await);
    result(sign_in(&s, BASE, OLEG, "Свій-пароль-1").await);
}

/// The first start of an empty server is the usual one: there is nothing to hide yet.
#[tokio::test(flavor = "multi_thread")]
async fn an_empty_server_hides_nothing() {
    let dir = data_dir();
    let s = open_to_the_internet(dir.path());
    let status = result(call(&s, None, "auth.status.get", json!({})).await);
    assert_eq!(status["loginByName"], false, "{status}");
    let list = result(call(&s, None, "infobase.list", json!({})).await);
    assert_eq!(list["bases"], json!([]), "{list}");
}

/// `/health` is open to everyone: it names no database.
#[tokio::test(flavor = "multi_thread")]
async fn health_names_no_database() {
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;
    let dir = data_dir();
    let s = open_to_the_internet(dir.path());
    let (own, _) = base(&s, BASE).await;
    let request = Request::builder()
        .uri("/health")
        .body(Body::empty())
        .expect("request");
    let response = server::router(s).oneshot(request).await.expect("health");
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .expect("body");
    let health: Value = serde_json::from_slice(&bytes).expect("JSON");
    assert_eq!(health["status"], "ok", "{health}");
    assert!(!health.to_string().contains(&own), "{health}");
    assert!(health["upgrade"]["bases"].is_null(), "{health}");
}
