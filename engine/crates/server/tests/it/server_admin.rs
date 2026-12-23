//! The server administrator and the password for server actions: it is set on first start only on
//! this computer; a database role never replaces it, and no server action runs without it. An
//! address that guesses it is paused. The catalog stores its argon2id hash, never the password. The
//! server journal records every action and every wrong password. A database nobody can enter is
//! deleted with the password. A user without a password sets one before login, and sessions that
//! came with a copy end. One test per boundary.

use crate::build_app;
use serde_json::{Value, json};
use server::app_mode::{ServerConfig, open_state, server_state};
use server::catalog::journal::{Action, Outcome};
use server::paths::Layout;
use server::{AppState, AuthMode, Caller, OriginPolicy};

use crate::app_client::{ADMIN_PASSWORD, PASSWORD};

const PORT: u16 = 17380;
/// An address of another computer of the network (RFC 5737).
const FAR: &str = "192.0.2.10";

fn data_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("oblik-server-admin-")
        .tempdir()
        .expect("temporary data directory")
}

/// `ledgerd app` without `OBLIK_SERVER_ADMIN_PASSWORD`: the first start.
fn desktop(dir: &std::path::Path) -> AppState {
    open_state(
        build_app(None).expect("app"),
        Layout::new(dir),
        None,
        OriginPolicy::own_origin(PORT),
        PORT,
    )
    .expect("app mode state")
    .with_auth(AuthMode::Required)
}

/// `ledgerd serve --data-dir` without the variable: the loopback is not «this computer».
fn server(dir: &std::path::Path) -> AppState {
    server_state(
        build_app(None).expect("app"),
        Layout::new(dir),
        &ServerConfig {
            port: 8080,
            ..ServerConfig::default()
        },
    )
    .expect("server state")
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

async fn call(state: &AppState, token: Option<&str>, method: &str, params: Value) -> Value {
    call_from(state, "local", token, method, params).await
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

#[track_caller]
fn reason(e: &Value) -> (Value, Value) {
    (e["code"].clone(), e["data"]["reason"].clone())
}

/// A new empty database with its first user logged in: `(base id, token)`.
async fn base_with_user(state: &AppState, name: &str, user: &str) -> (String, String) {
    let r = result(
        call(
            state,
            None,
            "infobase.create",
            json!({"serverPassword": ADMIN_PASSWORD, "name": name, "template": "empty",
                   "firstUser": {"name": user, "password": PASSWORD}}),
        )
        .await,
    );
    (
        r["id"].as_str().unwrap().to_string(),
        r["token"].as_str().unwrap().to_string(),
    )
}

/// The server journal of a data directory.
fn journal(dir: &std::path::Path) -> Vec<server::catalog::journal::Row> {
    let catalog = server::catalog::Catalog::open_file(&Layout::new(dir).catalog_file()).unwrap();
    catalog.read(server::catalog::journal::list).unwrap()
}

/// What the catalog keeps of the password: `(hash, set_via)`.
fn stored(dir: &std::path::Path) -> Option<(String, String)> {
    let catalog = server::catalog::Catalog::open_file(&Layout::new(dir).catalog_file()).unwrap();
    catalog
        .read(server::catalog::admin::stored)
        .unwrap()
        .map(|s| (s.password_hash, s.set_via))
}

/// First start: no server action before the password is set, and only this computer sets the first
/// one. A second «first» one needs the current password. The catalog keeps the argon2id hash and
/// the journal records that it was set; neither holds the password itself.
#[tokio::test]
async fn the_first_start_sets_the_password_on_this_computer_only() {
    let dir = data_dir();
    let s = desktop(dir.path());
    let st = result(call(&s, None, "auth.status.get", json!({})).await);
    assert_eq!(
        st["serverAdmin"],
        json!({"passwordSet": false, "source": null, "setAt": null, "canSetFirst": true}),
        "{st}"
    );
    // Another computer of the network: not the first start.
    let far = result(call_from(&s, FAR, None, "auth.status.get", json!({})).await);
    assert_eq!(far["serverAdmin"]["canSetFirst"], false, "{far}");
    // No database can be created before the password is set, whatever is given.
    for password in [None, Some(ADMIN_PASSWORD)] {
        let mut params = json!({"name": "Перша", "template": "empty"});
        if let Some(p) = password {
            params["serverPassword"] = json!(p);
        }
        let e = error(call(&s, None, "infobase.create", params).await);
        assert_eq!(
            reason(&e),
            (json!(1007), json!("SERVER_PASSWORD_NOT_SET")),
            "{e}"
        );
        assert!(
            e["message"].as_str().unwrap().contains("першого запуску"),
            "{e}"
        );
    }
    // Another computer does not set the first one.
    let e = error(
        call_from(
            &s,
            FAR,
            None,
            "server.adminPassword.set",
            json!({"password": "чужий-пароль"}),
        )
        .await,
    );
    assert_eq!(
        reason(&e),
        (json!(1007), json!("SERVER_PASSWORD_NOT_SET")),
        "{e}"
    );
    // The message says to open the program there and says nothing about the variables of a server.
    assert!(
        e["message"]
            .as_str()
            .unwrap()
            .contains("запустіть там програму"),
        "{e}"
    );
    // A short one is refused on its field.
    let e = error(
        call(
            &s,
            None,
            "server.adminPassword.set",
            json!({"password": "123"}),
        )
        .await,
    );
    assert_eq!(e["code"], 1001, "{e}");
    result(
        call(
            &s,
            None,
            "server.adminPassword.set",
            json!({"password": ADMIN_PASSWORD}),
        )
        .await,
    );
    let st = result(call(&s, None, "auth.status.get", json!({})).await);
    assert_eq!(st["serverAdmin"]["passwordSet"], true, "{st}");
    assert_eq!(st["serverAdmin"]["source"], "CATALOG", "{st}");
    assert_eq!(st["serverAdmin"]["canSetFirst"], false, "{st}");
    // A second «first» one now needs the current password.
    let e = error(
        call(
            &s,
            None,
            "server.adminPassword.set",
            json!({"password": "другий-пароль"}),
        )
        .await,
    );
    assert_eq!(reason(&e), (json!(1007), json!("SERVER_PASSWORD")), "{e}");
    let (hash, via) = stored(dir.path()).unwrap();
    assert!(hash.starts_with("$argon2id$"), "{hash}");
    assert!(!hash.contains(ADMIN_PASSWORD));
    assert_eq!(via, "UI");
    // A change with the current one.
    result(
        call(
            &s,
            None,
            "server.adminPassword.set",
            json!({"password": "новий-пароль-сервера", "serverPassword": ADMIN_PASSWORD}),
        )
        .await,
    );
    let e = error(
        call(
            &s,
            None,
            "infobase.create",
            json!({"serverPassword": ADMIN_PASSWORD, "name": "Перша", "template": "empty"}),
        )
        .await,
    );
    assert_eq!(reason(&e), (json!(1007), json!("SERVER_PASSWORD")), "{e}");
    result(
        call(
            &s,
            None,
            "infobase.create",
            json!({"serverPassword": "новий-пароль-сервера", "name": "Перша", "template": "empty"}),
        )
        .await,
    );
    drop(s);
    let rows = journal(dir.path());
    let set: Vec<_> = rows
        .iter()
        .filter(|r| r.event.action == Action::AdminPasswordSet)
        .collect();
    assert_eq!(set.len(), 2, "{rows:#?}");
    assert_eq!(set[0].event.details.as_ref().unwrap()["first"], true);
    // The journal and the catalog never hold the password.
    let catalog = std::fs::read(Layout::new(dir.path()).catalog_file()).unwrap();
    for secret in [ADMIN_PASSWORD, "новий-пароль-сервера"] {
        assert!(
            !catalog
                .windows(secret.len())
                .any(|w| w == secret.as_bytes()),
            "the catalog holds the password «{secret}»"
        );
    }
}

/// With `serve --data-dir` a proxy's loopback is not this computer: the first password comes only
/// from the environment variable or the console, and the rejection says how.
#[tokio::test]
async fn the_server_behind_a_proxy_takes_no_first_password_from_a_call() {
    let dir = data_dir();
    let s = server(dir.path());
    let st = result(call(&s, None, "auth.status.get", json!({})).await);
    assert_eq!(st["serverAdmin"]["canSetFirst"], false, "{st}");
    for peer in ["local", FAR] {
        let e = error(
            call_from(
                &s,
                peer,
                None,
                "server.adminPassword.set",
                json!({"password": ADMIN_PASSWORD}),
            )
            .await,
        );
        assert_eq!(
            reason(&e),
            (json!(1007), json!("SERVER_PASSWORD_NOT_SET")),
            "{e}"
        );
        let e = error(
            call_from(
                &s,
                peer,
                None,
                "infobase.create",
                json!({"serverPassword": ADMIN_PASSWORD, "name": "Перша", "template": "empty"}),
            )
            .await,
        );
        let text = e["message"].as_str().unwrap();
        assert!(
            text.contains("OBLIK_SERVER_ADMIN_PASSWORD")
                && text.contains("ledgerd server set-admin-password"),
            "{e}"
        );
    }
    assert_eq!(stored(dir.path()), None);
}

/// A password of the environment acts while it is set, the program does not
/// change it and does not write it into the catalog.
#[tokio::test]
async fn a_password_of_the_environment_acts_and_is_not_changed() {
    let dir = data_dir();
    let s = crate::app_client::with_admin(desktop(dir.path()));
    let st = result(call(&s, None, "auth.status.get", json!({})).await);
    assert_eq!(st["serverAdmin"]["source"], "ENVIRONMENT", "{st}");
    let e = error(
        call(
            &s,
            None,
            "server.adminPassword.set",
            json!({"password": "інший-пароль", "serverPassword": ADMIN_PASSWORD}),
        )
        .await,
    );
    assert_eq!(
        (e["code"].clone(), e["data"]["kind"].clone()),
        (json!(1006), json!("FIXED_BY_ENVIRONMENT")),
        "{e}"
    );
    base_with_user(&s, "Перша", "Анна Коваль").await;
    drop(s);
    assert_eq!(stored(dir.path()), None, "the variable is never written");
}

/// Guessing: after five wrong passwords from an address it is paused, even for the right password.
/// The count is shared by all processes, kept in the catalog per network (/24, /64), and another
/// network is not paused. Each wrong password is a `REFUSED` journal row; the right one clears the
/// count.
#[tokio::test]
async fn an_address_that_guesses_is_paused() {
    let dir = data_dir();
    let s = crate::app_client::with_admin(desktop(dir.path()));
    let create =
        |password: &str| json!({"serverPassword": password, "name": "Перша", "template": "empty"});
    for n in 0..5 {
        let e = error(
            call_from(
                &s,
                FAR,
                None,
                "infobase.create",
                create(&format!("спроба-{n}")),
            )
            .await,
        );
        assert_eq!(reason(&e), (json!(1007), json!("SERVER_PASSWORD")), "{e}");
    }
    let e = error(call_from(&s, FAR, None, "infobase.create", create(ADMIN_PASSWORD)).await);
    assert_eq!(e["code"], 1006, "the right one waits too: {e}");
    assert!(
        e["message"].as_str().unwrap().contains("Спробуйте через"),
        "{e}"
    );
    // The pause lives in the catalog: another process of the directory sees it.
    let other = crate::app_client::with_admin(desktop(dir.path()));
    let e = error(call_from(&other, FAR, None, "infobase.create", create(ADMIN_PASSWORD)).await);
    assert_eq!(e["code"], 1006, "{e}");
    drop(other);
    // The count is per network: a neighbour in the same /24 waits too, an address on another
    // network is not paused, and its right password is not counted.
    let e = error(
        call_from(
            &s,
            "192.0.2.77",
            None,
            "infobase.create",
            create(ADMIN_PASSWORD),
        )
        .await,
    );
    assert_eq!(e["code"], 1006, "the same /24: {e}");
    let other_peer = "198.51.100.11";
    result(
        call_from(
            &s,
            other_peer,
            None,
            "infobase.create",
            create(ADMIN_PASSWORD),
        )
        .await,
    );
    drop(s);
    let rows = journal(dir.path());
    let refused: Vec<_> = rows
        .iter()
        .filter(|r| r.event.outcome == Outcome::Refused)
        .collect();
    assert_eq!(refused.len(), 5, "only the wrong passwords: {rows:#?}");
    for r in &refused {
        assert_eq!(r.event.action, Action::BaseCreated);
        assert_eq!(r.event.peer.as_deref(), Some(FAR));
        let details = r.event.details.as_ref().unwrap().to_string();
        assert!(details.contains("SERVER_PASSWORD"), "{details}");
        assert!(
            !details.contains("спроба-"),
            "no password in the journal: {details}"
        );
    }
    assert!(
        rows.iter()
            .any(|r| r.event.action == Action::BaseCreated && r.event.outcome == Outcome::Done)
    );
}

/// The server administrator deletes (or resets) a database nobody can enter, with the password and
/// without a session in it. A wrong password deletes nothing, and the journal says the server
/// administrator did it.
#[tokio::test]
async fn a_base_nobody_can_enter_is_deleted_by_the_password() {
    let dir = data_dir();
    let s = crate::app_client::with_admin(desktop(dir.path()));
    let (_, ivan) = base_with_user(&s, "ТОВ «Бета»", "Іван Мельник").await;
    let bare = result(
        call(
            &s,
            None,
            "infobase.create",
            json!({"serverPassword": ADMIN_PASSWORD, "name": "Без людей", "template": "empty"}),
        )
        .await,
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    let delete = |password: Option<&str>| {
        let mut p = json!({"id": bare, "confirm": "Без людей"});
        if let Some(password) = password {
            p["serverPassword"] = json!(password);
        }
        p
    };
    // Without a session in it or the password, nothing happens.
    let e = error(call(&s, None, "infobase.delete", delete(None)).await);
    assert_eq!(e["code"], 1007, "{e}");
    let e = error(call(&s, Some(&ivan), "infobase.delete", delete(None)).await);
    assert_eq!(e["data"]["kind"], "WRONG_BASE", "{e}");
    let e = error(
        call(
            &s,
            Some(&ivan),
            "infobase.delete",
            delete(Some("не той пароль")),
        )
        .await,
    );
    assert_eq!(reason(&e), (json!(1007), json!("SERVER_PASSWORD")), "{e}");
    assert!(Layout::new(dir.path()).base_file(&bare).is_file());
    // the reset too
    result(
        call(
            &s,
            Some(&ivan),
            "infobase.reset",
            json!({"id": bare, "confirm": "Без людей", "mode": "empty",
                   "serverPassword": ADMIN_PASSWORD}),
        )
        .await,
    );
    // From the login screen, where databases are managed, the password alone is enough without any
    // session; without it nothing happens.
    let e = error(
        call(
            &s,
            None,
            "infobase.reset",
            json!({"id": bare, "confirm": "Без людей", "mode": "empty"}),
        )
        .await,
    );
    assert_eq!(e["code"], 1007, "{e}");
    result(
        call_from(
            &s,
            FAR,
            None,
            "infobase.reset",
            json!({"id": bare, "confirm": "Без людей", "mode": "empty",
                   "serverPassword": ADMIN_PASSWORD}),
        )
        .await,
    );
    let del = result(
        call_from(
            &s,
            FAR,
            None,
            "infobase.delete",
            delete(Some(ADMIN_PASSWORD)),
        )
        .await,
    );
    assert!(
        del["trashPath"].as_str().unwrap().starts_with("trash/"),
        "{del}"
    );
    let list = result(call(&s, Some(&ivan), "infobase.list", json!({})).await);
    assert!(
        list["bases"]
            .as_array()
            .unwrap()
            .iter()
            .all(|b| b["id"] != json!(bare)),
        "{list}"
    );
    drop(s);
    let rows = journal(dir.path());
    let done: Vec<_> = rows
        .iter()
        .filter(|r| {
            matches!(r.event.action, Action::BaseDeleted | Action::BaseReset)
                && r.event.outcome == Outcome::Done
        })
        .collect();
    assert_eq!(done.len(), 3, "{rows:#?}");
    for r in done {
        assert_eq!(
            r.event.details.as_ref().unwrap()["serverAdmin"],
            true,
            "{r:?}"
        );
    }
}

/// Nobody can log into a database of another version (its migrations differ from this build's: an
/// older epoch after the epoch 8 release), and the server administrator deletes it without
/// migrating it.
#[tokio::test]
async fn a_base_of_another_version_is_deleted_by_the_password() {
    let dir = data_dir();
    let id = {
        let s = crate::app_client::with_admin(desktop(dir.path()));
        let (id, _) = base_with_user(&s, "Стара", "Анна Коваль").await;
        id
    };
    {
        let conn = rusqlite::Connection::open(Layout::new(dir.path()).base_file(&id)).unwrap();
        conn.execute(
            "INSERT INTO sys_core_migrations(id) VALUES ('9999_newer_version')",
            [],
        )
        .unwrap();
    }
    let s = crate::app_client::with_admin(desktop(dir.path()));
    let del = result(
        call_from(
            &s,
            FAR,
            None,
            "infobase.delete",
            json!({"id": id, "confirm": "Стара", "force": true, "serverPassword": ADMIN_PASSWORD}),
        )
        .await,
    );
    assert!(
        del["trashPath"].as_str().unwrap().starts_with("trash/"),
        "{del}"
    );
    assert!(!Layout::new(dir.path()).base_file(&id).exists());
}

/// `server.journal.list`: the journal of the server, by the password only, the newest first,
/// page by page.
#[tokio::test]
async fn the_journal_of_the_server_is_read_by_the_password() {
    let dir = data_dir();
    let s = crate::app_client::with_admin(desktop(dir.path()));
    let (_, anna) = base_with_user(&s, "Перша", "Анна Коваль").await;
    base_with_user(&s, "Друга", "Олег Петренко").await;
    for params in [json!({}), json!({"serverPassword": "не той пароль"})] {
        let e = error(call(&s, Some(&anna), "server.journal.list", params).await);
        assert_eq!(reason(&e), (json!(1007), json!("SERVER_PASSWORD")), "{e}");
    }
    let page = result(
        call(
            &s,
            None,
            "server.journal.list",
            json!({"serverPassword": ADMIN_PASSWORD, "limit": 2}),
        )
        .await,
    );
    let items = page["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{page}");
    // Newest first: the wrong password just now (with the session's user), then the second
    // database.
    assert_eq!(
        (items[0]["action"].clone(), items[0]["outcome"].clone()),
        (json!("JOURNAL_READ"), json!("REFUSED")),
        "{page}"
    );
    assert_eq!(items[0]["user"]["name"], "Анна Коваль", "{page}");
    assert_eq!(items[1]["baseName"], "Друга", "{page}");
    assert_eq!(items[1]["action"], "BASE_CREATED");
    assert_eq!(items[1]["outcome"], "DONE");
    let before = page["nextBefore"].clone();
    assert!(before.is_i64(), "{page}");
    let older = result(
        call(
            &s,
            None,
            "server.journal.list",
            json!({"serverPassword": ADMIN_PASSWORD, "limit": 2, "before": before}),
        )
        .await,
    );
    let items = older["items"].as_array().unwrap();
    assert!(
        items.iter().all(|i| i["id"].as_i64() < before.as_i64()),
        "{older}"
    );
    assert!(
        items
            .iter()
            .any(|i| i["action"] == "BASE_CREATED" && i["baseName"] == "Перша")
    );
}

/// A login always takes a password: a user without one gets `PASSWORD_NOT_SET` and sets it once
/// with `auth.password.set`. The database journal says «Задано пароль під час входу», and nobody
/// can take over a user who has a password.
#[tokio::test]
async fn a_person_without_a_password_sets_it_before_the_login() {
    let dir = data_dir();
    let s = crate::app_client::with_admin(desktop(dir.path()));
    let (base, anna) = base_with_user(&s, "Перша", "Анна Коваль").await;
    // A user without a password exists only in a database created before passwords were required
    // (`user.create` requires one), so the test makes one by editing the database file.
    let oleg = result(
        call(
            &s,
            Some(&anna),
            "user.create",
            json!({"name": "Олег Петренко", "password": "пароль-від-анни", "roles": ["administrator"]}),
        )
        .await,
    );
    let oleg_id = oleg["id"].as_str().unwrap().to_string();
    crate::first_password::clear_password(dir.path(), &base, &oleg_id);
    let e = error(
        call(
            &s,
            None,
            "auth.login",
            json!({"baseId": base, "userId": oleg_id, "password": "будь-що"}),
        )
        .await,
    );
    assert_eq!(
        (e["code"].clone(), e["data"]["kind"].clone()),
        (json!(1006), json!("PASSWORD_NOT_SET")),
        "{e}"
    );
    let set = |password: &str| json!({"baseId": base, "userId": oleg_id, "password": password});
    let e = error(call(&s, None, "auth.password.set", set("123")).await);
    assert_eq!(e["code"], 1001, "{e}");
    let first = result(call(&s, None, "auth.password.set", set("олегів-пароль")).await);
    assert!(
        first["token"]
            .as_str()
            .unwrap()
            .starts_with(&format!("{base}."))
    );
    assert_eq!(first["session"]["user"]["hasPassword"], true, "{first}");
    // Once only: then it is a login with that password.
    let e = error(call(&s, None, "auth.password.set", set("чужий-пароль")).await);
    assert_eq!(
        (e["code"].clone(), e["data"]["kind"].clone()),
        (json!(1006), json!("PASSWORD_ALREADY_SET")),
        "{e}"
    );
    result(
        call(
            &s,
            None,
            "auth.login",
            json!({"baseId": base, "userId": oleg_id, "password": "олегів-пароль"}),
        )
        .await,
    );
    // Анна (she has a password) cannot be taken over either
    let anna_id =
        result(call(&s, Some(&anna), "auth.status.get", json!({})).await)["session"]["user"]["id"]
            .clone();
    let e = error(
        call(
            &s,
            None,
            "auth.password.set",
            json!({"baseId": base, "userId": anna_id, "password": "чужий-пароль"}),
        )
        .await,
    );
    assert_eq!(e["data"]["kind"], "PASSWORD_ALREADY_SET", "{e}");
    let ops = result(
        call(
            &s,
            Some(&anna),
            "audit.operation.list",
            json!({"kinds": ["USERS"], "limit": 20}),
        )
        .await,
    );
    let titles = ops.to_string();
    assert!(titles.contains("Задано пароль під час входу"), "{ops}");
    // A password cannot be cleared.
    let e = error(call(&s, Some(&anna), "user.setPassword", json!({"id": oleg_id})).await);
    assert_eq!(e["code"], 1001, "{e}");
}

/// Sessions that came with a copy end; otherwise a copy with the same id would accept the tokens
/// the lost server issued.
#[tokio::test(flavor = "multi_thread")]
async fn the_sessions_of_an_adopted_copy_end() {
    let first = data_dir();
    let s = crate::app_client::with_admin(desktop(first.path()));
    let (base, anna) = base_with_user(&s, "Перша", "Анна Коваль").await;
    result(call(&s, Some(&anna), "auth.status.get", json!({})).await);
    let copy = first.path().join("copy.db");
    {
        let file = Layout::new(first.path()).base_file(&base);
        let conn = rusqlite::Connection::open(file).unwrap();
        conn.execute("VACUUM INTO ?1", [copy.to_str().unwrap()])
            .unwrap();
    }
    drop(s);
    // The server is lost, and another data directory takes the copy under the same id.
    let second = data_dir();
    let layout = Layout::new(second.path());
    layout.create().unwrap();
    let catalog = server::catalog::Catalog::open(&layout).unwrap();
    let adopted = server::catalog::adopt::adopt_file(&catalog, &layout, &copy).unwrap();
    assert_eq!(adopted.id, base);
    drop(catalog);
    let s = crate::app_client::with_admin(desktop(second.path()));
    let e = error(call(&s, Some(&anna), "doc.list", json!({})).await);
    assert_eq!(
        (
            e["code"].clone(),
            e["data"]["kind"].clone(),
            e["data"]["reason"].clone()
        ),
        (json!(1007), json!("SESSION_ENDED"), json!("BASE_ADOPTED")),
        "{e}"
    );
}

/// `system.info.get` reveals the location of the database file only to this computer.
#[tokio::test]
async fn the_file_of_a_base_is_told_only_to_this_computer() {
    let dir = data_dir();
    let s = crate::app_client::with_admin(desktop(dir.path()));
    let (_, anna) = base_with_user(&s, "Перша", "Анна Коваль").await;
    let here = result(call(&s, Some(&anna), "system.info.get", json!({})).await);
    assert!(here["dataDirRelativePath"].is_string(), "{here}");
    let far = result(call_from(&s, FAR, Some(&anna), "system.info.get", json!({})).await);
    assert_eq!(
        (far["dataDirRelativePath"].clone(), far["dbPath"].clone()),
        (Value::Null, Value::Null),
        "{far}"
    );
    assert_eq!(far["baseName"], "Перша");
}

/// Every method that takes the server administrator password names its server journal row,
/// publishes `serverPassword` and is never available to an agent.
#[tokio::test]
async fn every_action_of_the_server_names_its_journal_row() {
    use server::usecases::{ServerAccess, journal_action, methods};
    let dir = data_dir();
    let s = desktop(dir.path());
    let discover = result(call(&s, None, "rpc.discover", json!({})).await);
    for m in methods() {
        let by_password = matches!(
            m.ext().access,
            ServerAccess::ServerAdmin(_)
                | ServerAccess::InBaseOrServerAdmin(_)
                | ServerAccess::ServerSetup
                | ServerAccess::FirstPassword(_)
        );
        assert_eq!(
            journal_action(m.name()).is_some(),
            by_password,
            "{}",
            m.name()
        );
        let method = engine::platform::api::openrpc::method_object(&discover, m.name()).unwrap();
        let input = engine::platform::api::openrpc::livr_schema(method);
        assert_eq!(
            input.get("serverPassword").is_some(),
            by_password,
            "{}: {input}",
            m.name()
        );
    }
}
