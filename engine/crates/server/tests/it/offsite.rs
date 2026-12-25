//! The copies outside the server (`OBLIK_OFFSITE_STATUS`, `server::offsite`): the program
//! administrator sees their whole state, the administrator of a database its own copy only, and a
//! server without the variable says nothing about them.

use serde_json::{Value, json};
use server::app_mode::{ServerConfig, server_state};
use server::paths::Layout;
use server::{AppState, Caller};

use crate::app_client::{ADMIN_PASSWORD, PASSWORD, with_admin};
use crate::build_app;

fn server(dir: &std::path::Path, status: Option<&std::path::Path>) -> AppState {
    with_admin(
        server_state(
            build_app(None).expect("app"),
            Layout::new(dir),
            &ServerConfig {
                port: 8080,
                offsite_status: status.map(std::path::Path::to_path_buf),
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
        ..Caller::local()
    };
    let answer: Value = state
        .dispatch_as(body.to_string(), caller)
        .await
        .response
        .expect("a response");
    assert!(
        answer.get("error").is_none(),
        "unexpected error: {answer:#}"
    );
    answer["result"].clone()
}

/// A new database `name`: `(id, token)` of its administrator.
async fn base(state: &AppState, name: &str) -> (String, String) {
    let params = json!({"serverPassword": ADMIN_PASSWORD, "name": name, "template": "empty",
                        "firstUser": {"name": "Анна", "password": PASSWORD}});
    let r = call(state, None, "infobase.create", params).await;
    let text = |key: &str| r[key].as_str().unwrap().to_string();
    (text("id"), text("token"))
}

#[tokio::test(flavor = "multi_thread")]
async fn each_administrator_sees_their_part_of_the_copies_outside() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let status = outside.path().join("status.json");
    let s = server(dir.path(), Some(&status));
    let (own, token) = base(&s, "Ромашка").await;
    let (other, _) = base(&s, "Волошка").await;

    // Nothing has reported yet: that is said, not passed over in silence.
    let list = call(&s, Some(&token), "infobase.backup.list", json!({"id": own})).await;
    assert_eq!(
        list["offsite"],
        json!({"state": "UNKNOWN", "successAt": null, "file": null})
    );

    let now = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let report = json!({
        "state": "FAILED", "attemptAt": now, "successAt": now,
        "error": "сховище копій не відповідає", "everyMinutes": 60,
        "snapshots": 4, "bytes": 1024,
        "copies": {&own: "2026-11-02_09-00-00_daily.db", &other: "2026-11-01_08-00-00_daily.db"},
    });
    std::fs::write(&status, report.to_string()).unwrap();

    let all = call(
        &s,
        None,
        "infobase.listAll",
        json!({"serverPassword": ADMIN_PASSWORD}),
    )
    .await;
    assert_eq!(all["bases"].as_array().unwrap().len(), 2, "{all}");
    let offsite = &all["offsite"];
    assert_eq!(offsite["state"], "FAILED", "{all}");
    assert_eq!(offsite["error"], "сховище копій не відповідає", "{all}");
    assert_eq!(offsite["snapshots"], 4, "{all}");

    // The administrator of a database gets neither the reason nor the copies of others.
    let list = call(&s, Some(&token), "infobase.backup.list", json!({"id": own})).await;
    assert_eq!(
        list["offsite"],
        json!({"state": "FAILED", "successAt": now, "file": "2026-11-02_09-00-00_daily.db"})
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_without_copies_outside_does_not_mention_them() {
    let dir = tempfile::tempdir().unwrap();
    let s = server(dir.path(), None);
    let (own, token) = base(&s, "Ромашка").await;
    let list = call(&s, Some(&token), "infobase.backup.list", json!({"id": own})).await;
    assert!(list.get("offsite").is_none(), "{list}");
    let all = call(
        &s,
        None,
        "infobase.listAll",
        json!({"serverPassword": ADMIN_PASSWORD}),
    )
    .await;
    assert!(all.get("offsite").is_none(), "{all}");
}
