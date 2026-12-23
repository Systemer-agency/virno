//! The change feed and presence through the server. A reset, a restore and a copy give the database
//! a new generation, so a client polling `changes.since` starts over (`reset: true`).
//! `changes.since` reports the build of this binary, and a session that ends (through `session.end`
//! or a disabled user) takes its presence with it. The engine's rules are tested in
//! `engine::it change_feed::`.

use crate::build_app;
use serde_json::{Value, json};
use server::app_mode::open_state;
use server::paths::Layout;
use server::{AppState, AuthMode, Caller, OriginPolicy};

const PORT: u16 = 17380;

fn data_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("oblik-feed-")
        .tempdir()
        .expect("temporary data directory")
}

fn start(dir: &std::path::Path) -> AppState {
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

async fn call(state: &AppState, token: Option<&str>, method: &str, params: Value) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let caller = Caller {
        token: token.map(str::to_string),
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

/// A new empty database `name` with its first user logged in: `(base id, token)`.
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

/// A logged-in user in the database of `token`, with the role «Адміністратор» (a new user has no
/// roles): `(user id, token)`.
async fn colleague(s: &AppState, base: &str, token: &str, name: &str) -> (Value, String) {
    let user = result(
        call(
            s,
            Some(token),
            "user.create",
            json!({"name": name, "password": crate::app_client::PASSWORD, "roles": ["administrator"]}),
        )
        .await,
    );
    result(
        call(
            s,
            Some(token),
            "access.userRoles.set",
            json!({"user": user["id"], "roles": ["administrator"]}),
        )
        .await,
    );
    let login = result(
        call(
            s,
            None,
            "auth.login",
            json!({"baseId": base, "userId": user["id"], "password": crate::app_client::PASSWORD}),
        )
        .await,
    );
    (
        user["id"].clone(),
        login["token"].as_str().unwrap().to_string(),
    )
}

/// Polls with `token`, continuing from `from` (`generation`, `cursor`).
async fn poll(s: &AppState, token: &str, from: &Value) -> Value {
    result(
        call(
            s,
            Some(token),
            "changes.since",
            json!({"generation": from["generation"], "cursor": from["cursor"]}),
        )
        .await,
    )
}

#[tokio::test]
async fn a_reset_a_restore_and_a_copy_start_the_polling_over() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna) = base_with_user(&s, "Стрічка", "Анна Коваль").await;
    let first = result(call(&s, Some(&anna), "changes.since", json!({})).await);
    assert_eq!(first["reset"], false);
    assert_eq!(
        first["build"],
        server::BUILD,
        "the build of this binary, as /health"
    );
    // An accountant's change arrives with its author.
    result(
        call(&s, Some(&anna), "catalog.save", json!({"type": "counterparty", "item": {"name": "ТОВ «Стрічка»", "data": {"kind": "LEGAL"}}})).await,
    );
    let next = poll(&s, &anna, &first).await;
    assert_eq!(next["reset"], false);
    let saved = next["changes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["entity"] == "CATALOG")
        .expect("the saved counterparty")
        .clone();
    assert_eq!(saved["by"]["name"], "Анна Коваль");

    // A restore: a new generation, «*» in the feed of the restored file.
    let backup = result(
        call(
            &s,
            Some(&anna),
            "infobase.backup.create",
            json!({"id": base}),
        )
        .await,
    )["file"]
        .clone();
    result(
        call(
            &s,
            Some(&anna),
            "infobase.restore",
            json!({"id": base, "backup": backup, "confirm": "Стрічка"}),
        )
        .await,
    );
    let restored = poll(&s, &anna, &next).await;
    assert_eq!(restored["reset"], true, "{restored}");
    assert_ne!(restored["generation"], next["generation"]);
    let star = result(
        call(
            &s,
            Some(&anna),
            "changes.since",
            json!({"generation": restored["generation"], "cursor": 0}),
        )
        .await,
    );
    let last = star["changes"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(
        (&last["entity"], &last["action"]),
        (&json!("*"), &json!("RESTORED"))
    );

    // A reset: a new generation again.
    result(
        call(
            &s,
            Some(&anna),
            "infobase.reset",
            json!({"id": base, "confirm": "Стрічка", "mode": "empty"}),
        )
        .await,
    );
    let reset = poll(&s, &anna, &restored).await;
    assert_eq!(reset["reset"], true, "{reset}");
    assert_ne!(reset["generation"], restored["generation"]);

    // A copy is a separate database with its own generation.
    let copy = result(
        call(
            &s,
            Some(&anna),
            "infobase.copy",
            json!({"id": base, "name": "Стрічка: копія"}),
        )
        .await,
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    let users = result(call(&s, None, "auth.user.list", json!({"baseId": copy})).await);
    let login = result(
        call(
            &s,
            None,
            "auth.login",
            json!({"baseId": copy, "userId": users["users"][0]["id"], "password": crate::app_client::PASSWORD}),
        )
        .await,
    );
    let in_copy = login["token"].as_str().unwrap().to_string();
    let polled = result(call(&s, Some(&in_copy), "changes.since", json!({})).await);
    assert_ne!(polled["generation"], reset["generation"]);
}

#[tokio::test]
async fn a_session_that_ends_takes_its_presence_along() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna) = base_with_user(&s, "Присутні", "Анна Коваль").await;
    let (oleg_id, oleg) = colleague(&s, &base, &anna, "Олег Петренко").await;
    let (_, ira) = colleague(&s, &base, &anna, "Ірина Гнатюк").await;
    let item = result(
        call(&s, Some(&anna), "catalog.save", json!({"type": "counterparty", "item": {"name": "ТОВ «Присутні»", "data": {"kind": "LEGAL"}}})).await,
    );
    let object = format!("catalog:{}", item["id"].as_str().unwrap());
    for token in [&oleg, &ira] {
        result(call(&s, Some(token), "presence.set", json!({"object": object})).await);
    }
    let names = |v: Value| -> Vec<String> {
        v["presence"][0]["users"]
            .as_array()
            .unwrap()
            .iter()
            .map(|u| u["name"].as_str().unwrap().to_string())
            .collect()
    };
    let watch = json!({"watch": [object]});
    let seen = result(call(&s, Some(&anna), "changes.since", watch.clone()).await);
    assert_eq!(names(seen), ["Ірина Гнатюк", "Олег Петренко"]);
    // Анна ends Ірина's session («Хто працює» → «Завершити сеанс»)
    let list = result(call(&s, Some(&anna), "session.list", json!({})).await);
    let ira_session = list
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["user"]["name"] == "Ірина Гнатюк")
        .expect("Ірина's session")["id"]
        .clone();
    result(call(&s, Some(&anna), "session.end", json!({"id": ira_session})).await);
    let seen = result(call(&s, Some(&anna), "changes.since", watch.clone()).await);
    assert_eq!(names(seen), ["Олег Петренко"]);
    // Олег is disabled: his sessions end, his presence with them
    result(call(&s, Some(&anna), "user.disable", json!({"id": oleg_id})).await);
    let seen = result(call(&s, Some(&anna), "changes.since", watch).await);
    assert_eq!(names(seen), Vec::<String>::new());
}
