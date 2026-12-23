//! Who sets a user's password. Without these checks, on a network server whoever first picked a
//! user with no password could set one and take the account over. Every new user is created with a
//! password. The first password of a user without one is set only on this computer in
//! `ledgerd app`, with the server administrator password, or by the database administrator;
//! anonymously from the network it is 1007 `ADMIN_SETS_PASSWORD`. A password the administrator sets
//! with «попросити змінити» opens no session until the user sets their own. One test per boundary.

use crate::build_app;
use serde_json::{Value, json};
use server::app_mode::{ServerConfig, open_state, server_state};
use server::catalog::journal::{Action, Outcome};
use server::paths::Layout;
use server::{AppState, AuthMode, Caller, OriginPolicy};

use crate::app_client::{ADMIN_PASSWORD, PASSWORD, with_admin};

const PORT: u16 = 17380;
/// An address of another computer of the network (RFC 5737).
const FAR: &str = "192.0.2.20";
/// The password the administrator sets.
const GIVEN: &str = "пароль-від-адміна";

fn data_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("oblik-first-password-")
        .tempdir()
        .expect("temporary data directory")
}

/// `ledgerd app` with a server administrator password set.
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
}

/// `ledgerd serve --data-dir` with a server administrator password set: the loopback is a proxy,
/// not «this computer».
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

#[track_caller]
fn error(v: Value) -> Value {
    assert!(v.get("result").is_none(), "an error expected: {v:#}");
    v["error"].clone()
}

/// Removes the password of user `user` directly in the database file, to simulate a user of a
/// database created before passwords were required (the API no longer creates such users).
pub(crate) fn clear_password(dir: &std::path::Path, base: &str, user: &str) {
    let conn = rusqlite::Connection::open(Layout::new(dir).base_file(base)).unwrap();
    conn.busy_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    let n = conn
        .execute(
            "UPDATE pri_core_users SET password_hash = NULL WHERE id = ?1",
            [user],
        )
        .unwrap();
    assert_eq!(n, 1, "the person {user}");
}

/// A new empty database with its creator logged in: `(base id, token)`.
async fn base_with_creator(state: &AppState, peer: &str) -> (String, String) {
    let r = result(
        call_from(
            state,
            peer,
            None,
            "infobase.create",
            json!({"serverPassword": ADMIN_PASSWORD, "name": "Перша", "template": "empty",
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
async fn colleague(state: &AppState, token: &str, name: &str, params: Value) -> String {
    let mut p = json!({"name": name, "roles": ["administrator"]});
    p.as_object_mut()
        .unwrap()
        .extend(params.as_object().unwrap().clone());
    result(call_from(state, FAR, Some(token), "user.create", p).await)["id"]
        .as_str()
        .unwrap()
        .to_string()
}

fn set(base: &str, user: &str, password: &str) -> Value {
    json!({"baseId": base, "userId": user, "password": password})
}

/// `user.create` without a password gives 1001 on the field and creates nobody; with one, it
/// creates a user who can log in with it.
#[tokio::test]
async fn a_person_is_created_with_a_password() {
    let dir = data_dir();
    let s = network(dir.path());
    let (base, anna) = base_with_creator(&s, FAR).await;
    for params in [json!({}), json!({"password": ""})] {
        let mut p = json!({"name": "Олег Петренко", "roles": ["administrator"]});
        p.as_object_mut()
            .unwrap()
            .extend(params.as_object().unwrap().clone());
        let e = error(call_from(&s, FAR, Some(&anna), "user.create", p).await);
        assert_eq!(e["code"], 1001, "{e}");
        assert!(
            e["data"]["messages"]
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["field"] == "password"
                    && m["message"] == "Введіть пароль: без пароля людина не ввійде"),
            "{e}"
        );
    }
    let list = result(call_from(&s, FAR, None, "auth.user.list", json!({"baseId": base})).await);
    assert_eq!(list["users"].as_array().unwrap().len(), 1, "{list}");
    let oleg = colleague(&s, &anna, "Олег Петренко", json!({"password": GIVEN})).await;
    result(
        call_from(
            &s,
            FAR,
            None,
            "auth.login",
            json!({"baseId": base, "userId": oleg, "password": GIVEN}),
        )
        .await,
    );
}

/// On the network, an anonymous caller cannot set a password for a user without one, either from
/// another computer or through the loopback proxy. `canSetFirstPassword` tells the login screen so,
/// and the user stays without a password.
#[tokio::test]
async fn nobody_from_the_network_takes_over_a_person_without_a_password() {
    let dir = data_dir();
    let s = network(dir.path());
    let (base, anna) = base_with_creator(&s, FAR).await;
    let oleg = colleague(&s, &anna, "Олег Петренко", json!({"password": GIVEN})).await;
    clear_password(dir.path(), &base, &oleg);
    for peer in [FAR, "local"] {
        let list =
            result(call_from(&s, peer, None, "auth.user.list", json!({"baseId": base})).await);
        assert_eq!(list["canSetFirstPassword"], false, "{peer}: {list}");
        let e = error(
            call_from(
                &s,
                peer,
                None,
                "auth.password.set",
                set(&base, &oleg, "захоплення-1"),
            )
            .await,
        );
        assert_eq!(
            (e["code"].clone(), e["data"]["reason"].clone()),
            (json!(1007), json!("ADMIN_SETS_PASSWORD")),
            "{peer}: {e}"
        );
        assert!(
            e["message"]
                .as_str()
                .unwrap()
                .starts_with("Пароль цій людині задає адміністратор бази"),
            "{e}"
        );
    }
    let list = result(call_from(&s, FAR, None, "auth.user.list", json!({"baseId": base})).await);
    let person = list["users"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["id"] == oleg)
        .unwrap()
        .clone();
    assert_eq!(person["hasPassword"], false, "{list}");
}

/// The server administrator sets it with `serverPassword` from any computer, and the server journal
/// records it. A wrong one gives 1007 `SERVER_PASSWORD` and a `REFUSED` row.
#[tokio::test]
async fn the_administrator_of_the_server_gives_the_first_password() {
    let dir = data_dir();
    let s = network(dir.path());
    let (base, anna) = base_with_creator(&s, FAR).await;
    let oleg = colleague(&s, &anna, "Олег Петренко", json!({"password": GIVEN})).await;
    clear_password(dir.path(), &base, &oleg);
    let mut wrong = set(&base, &oleg, "олегів-пароль");
    wrong["serverPassword"] = json!("не-той");
    let e = error(call_from(&s, FAR, None, "auth.password.set", wrong).await);
    assert_eq!(e["data"]["reason"], "SERVER_PASSWORD", "{e}");
    let mut right = set(&base, &oleg, "олегів-пароль");
    right["serverPassword"] = json!(ADMIN_PASSWORD);
    let r = result(call_from(&s, FAR, None, "auth.password.set", right).await);
    assert_eq!(r["session"]["user"]["hasPassword"], true, "{r}");
    let rows = server::catalog::Catalog::open_file(&Layout::new(dir.path()).catalog_file())
        .unwrap()
        .read(server::catalog::journal::list)
        .unwrap();
    let mine: Vec<_> = rows
        .iter()
        .filter(|r| r.event.action == Action::UserPasswordSet)
        .collect();
    assert_eq!(mine.len(), 2, "{rows:?}");
    assert!(
        mine.iter()
            .any(|r| r.event.outcome == Outcome::Refused && r.event.peer.as_deref() == Some(FAR)),
        "{rows:?}"
    );
    assert!(
        mine.iter().any(|r| r.event.outcome == Outcome::Done
            && r.event.base_id.as_deref() == Some(base.as_str())
            && r.event
                .details
                .as_ref()
                .is_some_and(|d| d["serverAdmin"] == true)),
        "{rows:?}"
    );
    assert!(
        !format!("{rows:?}").contains(ADMIN_PASSWORD),
        "no password in the journal"
    );
}

/// The database administrator (a session with «Користувачі й ролі») sets it from another computer.
/// A colleague without that permission gets 1007 `ADMIN_SETS_PASSWORD`, and a session of another
/// database cannot set it either.
#[tokio::test]
async fn the_administrator_of_the_base_gives_the_first_password() {
    let dir = data_dir();
    let s = network(dir.path());
    let (base, anna) = base_with_creator(&s, FAR).await;
    let oleg = colleague(&s, &anna, "Олег Петренко", json!({"password": GIVEN})).await;
    let iryna = colleague(
        &s,
        &anna,
        "Ірина Мельник",
        // «Бухгалтер», a role present in every build, has no «Користувачі й ролі».
        json!({"password": GIVEN, "roles": ["accountant"]}),
    )
    .await;
    let iryna = result(
        call_from(
            &s,
            FAR,
            None,
            "auth.login",
            json!({"baseId": base, "userId": iryna, "password": GIVEN}),
        )
        .await,
    )["token"]
        .as_str()
        .unwrap()
        .to_string();
    clear_password(dir.path(), &base, &oleg);
    let e = error(
        call_from(
            &s,
            FAR,
            Some(&iryna),
            "auth.password.set",
            set(&base, &oleg, "захоплення-1"),
        )
        .await,
    );
    assert_eq!(e["data"]["reason"], "ADMIN_SETS_PASSWORD", "{e}");
    let r = result(
        call_from(
            &s,
            FAR,
            Some(&anna),
            "auth.password.set",
            set(&base, &oleg, "олегів-пароль"),
        )
        .await,
    );
    assert_eq!(r["session"]["user"]["name"], "Олег Петренко", "{r}");
    // The database journal shows it by Анна, as «Задано пароль під час входу».
    let ops = result(
        call_from(
            &s,
            FAR,
            Some(&anna),
            "audit.operation.list",
            json!({"kinds": ["USERS"], "limit": 20}),
        )
        .await,
    );
    let row = ops["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["title"] == "Задано пароль під час входу")
        .unwrap_or_else(|| panic!("{ops}"))
        .clone();
    assert_eq!(row["user"]["name"], "Анна Коваль", "{row}");
}

/// In `ledgerd app` on this computer, the person at the screen sets it themselves; another computer
/// on its network counts as the network.
#[tokio::test]
async fn this_computer_of_the_app_sets_the_first_password_itself() {
    let dir = data_dir();
    let s = desktop(dir.path());
    let (base, anna) = base_with_creator(&s, "local").await;
    let oleg = colleague(&s, &anna, "Олег Петренко", json!({"password": GIVEN})).await;
    clear_password(dir.path(), &base, &oleg);
    let list = result(call_from(&s, FAR, None, "auth.user.list", json!({"baseId": base})).await);
    assert_eq!(list["canSetFirstPassword"], false, "{list}");
    let e = error(
        call_from(
            &s,
            FAR,
            None,
            "auth.password.set",
            set(&base, &oleg, "захоплення-1"),
        )
        .await,
    );
    assert_eq!(e["data"]["reason"], "ADMIN_SETS_PASSWORD", "{e}");
    let list =
        result(call_from(&s, "local", None, "auth.user.list", json!({"baseId": base})).await);
    assert_eq!(list["canSetFirstPassword"], true, "{list}");
    result(
        call_from(
            &s,
            "local",
            None,
            "auth.password.set",
            set(&base, &oleg, "олегів-пароль"),
        )
        .await,
    );
}

/// «Попросити змінити пароль під час першого входу»: the given password opens no session
/// (`PASSWORD_CHANGE_REQUIRED`). The user may change it, from the network too. The given password
/// is required and counted, and the new one must differ. After that the user's own password works,
/// the given one does not, and nobody sets it again. Without the mark, the given password logs in.
#[tokio::test]
async fn the_person_changes_the_given_password_at_the_first_login() {
    let dir = data_dir();
    let s = network(dir.path());
    let (base, anna) = base_with_creator(&s, FAR).await;
    let oleg = colleague(
        &s,
        &anna,
        "Олег Петренко",
        json!({"password": GIVEN, "mustChangePassword": true}),
    )
    .await;
    let users = result(call_from(&s, FAR, Some(&anna), "user.list", json!({})).await);
    assert!(
        users.to_string().contains("\"mustChangePassword\":true"),
        "{users}"
    );
    let login = |password: &str| json!({"baseId": base, "userId": oleg, "password": password});
    let e = error(call_from(&s, FAR, None, "auth.login", login(GIVEN)).await);
    assert_eq!(
        (e["code"].clone(), e["data"]["kind"].clone()),
        (json!(1006), json!("PASSWORD_CHANGE_REQUIRED")),
        "{e}"
    );
    // A wrong password says only «Неправильний пароль», with no hint of the mark.
    let e = error(call_from(&s, FAR, None, "auth.login", login("не-той-пароль")).await);
    assert_eq!(e["code"], 1001, "{e}");
    let change = |current: Option<&str>, new: &str| {
        let mut p = set(&base, &oleg, new);
        if let Some(c) = current {
            p["currentPassword"] = json!(c);
        }
        p
    };
    for (params, field) in [
        (change(None, "олегів-пароль"), "currentPassword"),
        (
            change(Some("не-той-пароль"), "олегів-пароль"),
            "currentPassword",
        ),
        (change(Some(GIVEN), GIVEN), "password"),
    ] {
        let e = error(call_from(&s, FAR, None, "auth.password.set", params).await);
        assert_eq!(e["code"], 1001, "{e}");
        assert!(
            e["data"]["messages"]
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["field"] == field),
            "{field}: {e}"
        );
    }
    let r = result(
        call_from(
            &s,
            FAR,
            None,
            "auth.password.set",
            change(Some(GIVEN), "олегів-пароль"),
        )
        .await,
    );
    assert_eq!(r["session"]["user"]["name"], "Олег Петренко", "{r}");
    result(call_from(&s, FAR, None, "auth.login", login("олегів-пароль")).await);
    let e = error(call_from(&s, FAR, None, "auth.login", login(GIVEN)).await);
    assert_eq!(e["code"], 1001, "{e}");
    let e = error(
        call_from(
            &s,
            FAR,
            None,
            "auth.password.set",
            change(Some("олегів-пароль"), "ще-інший-пароль"),
        )
        .await,
    );
    assert_eq!(e["data"]["kind"], "PASSWORD_ALREADY_SET", "{e}");
    let ops = result(
        call_from(
            &s,
            FAR,
            Some(&anna),
            "audit.operation.list",
            json!({"kinds": ["USERS"], "limit": 20}),
        )
        .await,
    );
    assert!(
        ops.to_string()
            .contains("Задано свій пароль під час першого входу"),
        "{ops}"
    );
    // Without the mark, the given password is the user's.
    let ira = colleague(&s, &anna, "Ірина Мельник", json!({"password": GIVEN})).await;
    result(
        call_from(
            &s,
            FAR,
            None,
            "auth.login",
            json!({"baseId": base, "userId": ira, "password": GIVEN}),
        )
        .await,
    );
}

/// The administrator sets another user's password with the mark
/// (`user.setPassword {mustChangePassword}`): login asks the user to change it, and a user's own
/// change never keeps the mark.
#[tokio::test]
async fn a_password_set_by_the_administrator_is_changed_at_the_login() {
    let dir = data_dir();
    let s = network(dir.path());
    let (base, anna) = base_with_creator(&s, FAR).await;
    let oleg = colleague(&s, &anna, "Олег Петренко", json!({"password": GIVEN})).await;
    result(
        call_from(
            &s,
            FAR,
            Some(&anna),
            "user.setPassword",
            json!({"id": oleg, "password": "новий-від-адміна", "mustChangePassword": true}),
        )
        .await,
    );
    let e = error(
        call_from(
            &s,
            FAR,
            None,
            "auth.login",
            json!({"baseId": base, "userId": oleg, "password": "новий-від-адміна"}),
        )
        .await,
    );
    assert_eq!(e["data"]["kind"], "PASSWORD_CHANGE_REQUIRED", "{e}");
    // Анна's own password with the mark is hers: nobody asks her to change it.
    let me = result(call_from(&s, FAR, Some(&anna), "auth.status.get", json!({})).await)["session"]
        ["user"]["id"]
        .clone();
    result(
        call_from(
            &s,
            FAR,
            Some(&anna),
            "user.setPassword",
            json!({"id": me, "password": "аннин-новий", "currentPassword": PASSWORD,
                   "mustChangePassword": true}),
        )
        .await,
    );
    result(
        call_from(
            &s,
            FAR,
            None,
            "auth.login",
            json!({"baseId": base, "userId": me, "password": "аннин-новий"}),
        )
        .await,
    );
}
