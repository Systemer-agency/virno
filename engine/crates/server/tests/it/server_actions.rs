//! Security holes in server actions: an action on a database needs a session in **that** database;
//! before login the database list shows the data directory and files only to this computer; and
//! whoever reaches the server first cannot create the first user of a database without users (that
//! takes the server administrator password). Each test reproduces one hole.

use crate::build_app;
use serde_json::{Value, json};
use server::app_mode::{ServerConfig, open_state, server_state};
use server::paths::Layout;
use server::{AppState, AuthMode, Caller, OriginPolicy};

const PORT: u16 = 17380;
/// An address of another computer of the network (RFC 5737).
const FAR: &str = "192.0.2.10";

fn data_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("oblik-server-actions-")
        .tempdir()
        .expect("temporary data directory")
}

/// `ledgerd app`: the accountant's computer, login required.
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

/// `ledgerd serve --data-dir`: the loopback is not «this computer».
fn server(dir: &std::path::Path) -> AppState {
    crate::app_client::with_admin(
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

/// A new empty database with its first user logged in: `(base id, token)`.
async fn base_with_user(state: &AppState, name: &str, user: &str) -> (String, String) {
    let r = result(
        call(
            state,
            None,
            "infobase.create",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": name, "template": "empty", "firstUser": {"name": user, "password": crate::app_client::PASSWORD}}),
        )
        .await,
    );
    (
        r["id"].as_str().unwrap().to_string(),
        r["token"].as_str().unwrap().to_string(),
    )
}

/// The ids of the databases in the registry.
async fn ids(state: &AppState, token: &str) -> Vec<String> {
    result(call(state, Some(token), "infobase.list", json!({})).await)["bases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["id"].as_str().unwrap().to_string())
        .collect()
}

#[track_caller]
fn assert_wrong_base(e: &Value) {
    assert_eq!(
        (e["code"].clone(), e["data"]["kind"].clone()),
        (json!(1007), json!("WRONG_BASE")),
        "{e:#}"
    );
    let text = e["message"].as_str().unwrap();
    assert!(text.contains("увійдіть у неї"), "{text}");
}

/// Two databases, each with its own user: `(alfa, olena's token, beta, ivan's token)`.
async fn two_bases(s: &AppState) -> (String, String, String, String) {
    let (alfa, olena) = base_with_user(s, "ТОВ «Альфа»", "Олена Шевчук").await;
    let (beta, ivan) = base_with_user(s, "ТОВ «Бета»", "Іван Мельник").await;
    (alfa, olena, beta, ivan)
}

/// `infobase.delete` must not accept a session of **any** database, or a user of «Бета» could
/// delete «Альфа», where nobody gave them any rights. Such a call gets 1007 `WRONG_BASE`, and
/// «Альфа» stays.
#[tokio::test]
async fn a_session_of_another_base_does_not_delete_this_one() {
    let dir = data_dir();
    let s = desktop(dir.path());
    let (alfa, olena, _beta, ivan) = two_bases(&s).await;
    let e = error(
        call(
            &s,
            Some(&ivan),
            "infobase.delete",
            json!({"id": alfa, "confirm": "ТОВ «Альфа»", "force": true}),
        )
        .await,
    );
    assert_wrong_base(&e);
    assert!(ids(&s, &olena).await.contains(&alfa));
    assert!(Layout::new(dir.path()).base_file(&alfa).is_file());
    // Олена's session in «Альфа» was not ended by the attempt
    let st = result(call(&s, Some(&olena), "auth.status.get", json!({})).await);
    assert_eq!(st["authenticated"], true, "{st}");

    // Her own session deletes her database and ends with it.
    let del = result(
        call(
            &s,
            Some(&olena),
            "infobase.delete",
            json!({"id": alfa, "confirm": "ТОВ «Альфа»"}),
        )
        .await,
    );
    assert!(
        del["trashPath"]
            .as_str()
            .unwrap()
            .starts_with(&format!("trash/{alfa}-")),
        "{del}"
    );
    assert!(!ids(&s, &ivan).await.contains(&alfa));
    let st = result(call(&s, Some(&olena), "auth.status.get", json!({})).await);
    assert_eq!(st["authenticated"], false, "{st}");
}

/// `infobase.copy` must check the session of the source, or a user of «Бета» could copy «Альфа»
/// (its documents and users) into their own database.
#[tokio::test]
async fn a_session_of_another_base_does_not_copy_this_one() {
    let dir = data_dir();
    let s = desktop(dir.path());
    let (alfa, olena, _beta, ivan) = two_bases(&s).await;
    let before = ids(&s, &olena).await;
    let e = error(
        call(
            &s,
            Some(&ivan),
            "infobase.copy",
            json!({"id": alfa, "name": "Копія чужої бази"}),
        )
        .await,
    );
    assert_wrong_base(&e);
    assert_eq!(ids(&s, &olena).await, before, "no copy was made");
    // A session of the source database copies it.
    let copy = result(
        call(
            &s,
            Some(&olena),
            "infobase.copy",
            json!({"id": alfa, "name": "Альфа (навчальна)"}),
        )
        .await,
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(ids(&s, &olena).await.contains(&copy));
}

/// `infobase.backup.list` must check the session, or a user of «Бета» could see the backups of
/// «Альфа» (their names carry the time of each one).
#[tokio::test]
async fn a_session_of_another_base_does_not_list_the_backups_of_this_one() {
    let dir = data_dir();
    let s = desktop(dir.path());
    let (alfa, olena, _beta, ivan) = two_bases(&s).await;
    result(
        call(
            &s,
            Some(&olena),
            "infobase.backup.create",
            json!({"id": alfa}),
        )
        .await,
    );
    let e = error(call(&s, Some(&ivan), "infobase.backup.list", json!({"id": alfa})).await);
    assert_wrong_base(&e);
    let own = result(
        call(
            &s,
            Some(&olena),
            "infobase.backup.list",
            json!({"id": alfa}),
        )
        .await,
    );
    // The manual copy is among the reasons.
    let reasons: Vec<&str> = own["backups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["reason"].as_str().unwrap())
        .collect();
    assert!(reasons.contains(&"manual"), "{own}");
}

/// Before login anyone can see the database names, but only this computer sees the data directory
/// and the database files, not another computer on the network, nor a client of `serve --data-dir`
/// (where the loopback is just an address).
#[tokio::test]
async fn the_list_shows_the_data_directory_and_the_files_only_to_this_computer() {
    let dir = data_dir();
    let s = desktop(dir.path());
    let (alfa, _olena, _beta, ivan) = two_bases(&s).await;
    let here = result(call(&s, None, "infobase.list", json!({})).await);
    assert!(here["dataDir"].is_string(), "{here}");
    assert_eq!(
        here["bases"][0]["file"],
        format!("bases/{alfa}/oblik.db"),
        "{here}"
    );

    for token in [None, Some(ivan.as_str())] {
        let far = result(call_from(&s, FAR, token, "infobase.list", json!({})).await);
        assert_hides_the_paths(&far, &["ТОВ «Альфа»", "ТОВ «Бета»"]);
    }

    let sdir = data_dir();
    let srv = server(sdir.path());
    base_with_user(&srv, "ТОВ «Гамма»", "Ганна Бондар").await;
    // Even a caller that says «local» (a proxy on the same machine) is not this computer there.
    let listed = result(call(&srv, None, "infobase.list", json!({})).await);
    assert_hides_the_paths(&listed, &["ТОВ «Гамма»"]);
}

#[track_caller]
fn assert_hides_the_paths(list: &Value, names: &[&str]) {
    assert!(list.get("dataDir").is_none(), "{list}");
    let bases = list["bases"].as_array().unwrap();
    let mut listed: Vec<&str> = bases.iter().map(|b| b["name"].as_str().unwrap()).collect();
    listed.sort_unstable();
    assert_eq!(listed, names, "{list}");
    for b in bases {
        assert!(b.get("file").is_none(), "{b}");
        assert!(b["id"].is_string() && b["sizeBytes"].is_u64(), "{b}");
    }
}

/// Otherwise an anonymous call from anywhere could create the first user of a database without
/// users, with the rights of the database's «Адміністратор». It is a server action: it needs the
/// server administrator password from any computer and in every profile, and a session of another
/// database allows nothing.
#[tokio::test]
async fn only_the_administrator_of_the_server_creates_the_first_user_of_a_base() {
    use crate::app_client::{ADMIN_PASSWORD, PASSWORD};
    let dir = data_dir();
    let s = desktop(dir.path());
    let (_alfa, _olena, _beta, ivan) = two_bases(&s).await;
    let bare = result(
        call(
            &s,
            Some(&ivan),
            "infobase.create",
            json!({"serverPassword": ADMIN_PASSWORD, "name": "Без людей", "template": "empty"}),
        )
        .await,
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    // No password or a wrong one, from this computer or another, with or without a session of
    // another database.
    for (peer, token, password) in [
        ("local", None, None),
        ("local", Some(ivan.as_str()), None),
        (FAR, None, Some("не той пароль")),
        (FAR, Some(ivan.as_str()), Some("не той пароль")),
    ] {
        let mut params = json!({"baseId": bare, "name": "Сторонній", "password": PASSWORD});
        if let Some(p) = password {
            params["serverPassword"] = json!(p);
        }
        let e = error(call_from(&s, peer, token, "auth.firstUser.create", params).await);
        assert_server_password(&e, "auth.firstUser.create");
    }
    let users = result(call(&s, None, "auth.user.list", json!({"baseId": bare})).await);
    assert_eq!(users["needsFirstUser"], true, "{users}");
    // The password, from another computer of the network too: not a privilege of this one.
    let first = result(
        call_from(
            &s,
            FAR,
            None,
            "auth.firstUser.create",
            json!({"serverPassword": ADMIN_PASSWORD, "baseId": bare, "name": "Марія Литвин", "password": PASSWORD}),
        )
        .await,
    );
    assert_eq!(first["session"]["user"]["name"], "Марія Литвин", "{first}");
    // The user gets a password immediately, since there is no login without one.
    let e = error(
        call(
            &s,
            None,
            "auth.firstUser.create",
            json!({"serverPassword": ADMIN_PASSWORD, "baseId": bare, "name": "Без пароля"}),
        )
        .await,
    );
    assert_eq!(e["code"], 1001, "{e}");

    // With `serve --data-dir` the loopback is not this computer, and the password requirement is
    // the same.
    let sdir = data_dir();
    let srv = server(sdir.path());
    base_with_user(&srv, "ТОВ «Гамма»", "Ганна Бондар").await;
    let bare = result(
        call(
            &srv,
            None,
            "infobase.create",
            json!({"serverPassword": ADMIN_PASSWORD, "name": "Без людей", "template": "empty"}),
        )
        .await,
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    for peer in ["local", FAR] {
        let e = error(
            call_from(
                &srv,
                peer,
                None,
                "auth.firstUser.create",
                json!({"baseId": bare, "name": "Сторонній", "password": PASSWORD}),
            )
            .await,
        );
        assert_server_password(&e, "auth.firstUser.create");
    }
    let first = result(
        call_from(
            &srv,
            FAR,
            None,
            "auth.firstUser.create",
            json!({"serverPassword": ADMIN_PASSWORD, "baseId": bare, "name": "Оператор", "password": PASSWORD}),
        )
        .await,
    );
    assert_eq!(first["session"]["user"]["name"], "Оператор", "{first}");
}

/// 1007 `FORBIDDEN` with `reason: SERVER_PASSWORD` of `method`.
#[track_caller]
pub fn assert_server_password(e: &Value, method: &str) {
    assert_eq!(
        (
            e["code"].clone(),
            e["data"]["kind"].clone(),
            e["data"]["reason"].clone(),
            e["data"]["method"].clone()
        ),
        (
            json!(1007),
            json!("FORBIDDEN"),
            json!("SERVER_PASSWORD"),
            json!(method)
        ),
        "{e:#}"
    );
}
