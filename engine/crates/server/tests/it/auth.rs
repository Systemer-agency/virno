//! Logins in the app mode: sessions per database and user, tokens in `Authorization`, the limits on
//! failed logins, no print ticket and no print endpoint, several databases at once, ending
//! sessions, and resetting a database that other users are in.

use crate::build_app;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use server::app_mode::open_state;
use server::paths::Layout;
use server::{AppState, AuthMode, Caller, OriginPolicy, router};
use tower::ServiceExt;

const PORT: u16 = 17380;

fn data_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("oblik-auth-")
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

/// A call with an optional token, from this computer.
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

#[tokio::test]
async fn auth_flow() {
    let dir = data_dir();
    let s = start(dir.path());
    // Without a token, only the login screen is available.
    let e = error(call(&s, None, "doc.list", json!({})).await);
    assert_eq!(
        (e["code"].clone(), e["data"]["kind"].clone()),
        (json!(1007), json!("NOT_LOGGED_IN"))
    );
    assert_eq!(
        result(call(&s, None, "auth.status.get", json!({})).await)["authenticated"],
        false
    );

    // The first database with its first user, logged in at once.
    let (base, anna) = base_with_user(&s, "Тест", "Анна Коваль").await;
    assert!(anna.starts_with(&format!("{base}.")));
    let st = result(call(&s, Some(&anna), "auth.status.get", json!({})).await);
    assert_eq!(st["authenticated"], true);
    assert_eq!(st["session"]["user"]["name"], "Анна Коваль");
    assert_eq!(st["mode"], "required");

    // `auth.firstUser.create` works only while the database has no users.
    let e = error(
        call(
            &s,
            None,
            "auth.firstUser.create",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "baseId": base, "name": "Хтось", "password": crate::app_client::PASSWORD}),
        )
        .await,
    );
    assert_eq!(e["code"], 1006);

    // Анна creates Олег with a password
    let oleg = result(
        call(
            &s,
            Some(&anna),
            "user.create",
            json!({"name": "Олег Петренко", "password": "секрет-1", "roles": ["administrator"]}),
        )
        .await,
    );
    let oleg_id = oleg["id"].as_str().unwrap().to_string();
    let users = result(call(&s, None, "auth.user.list", json!({"baseId": base})).await);
    assert_eq!(users["needsFirstUser"], false);
    assert_eq!(users["users"].as_array().unwrap().len(), 2);

    // A wrong password is 1001 under the field; five failures pause the login.
    let e = error(
        call(
            &s,
            None,
            "auth.login",
            json!({"baseId": base, "userId": oleg_id, "password": "не той"}),
        )
        .await,
    );
    assert_eq!(e["code"], 1001);
    assert_eq!(e["data"]["messages"][0]["field"], "password");
    for _ in 0..4 {
        call(
            &s,
            None,
            "auth.login",
            json!({"baseId": base, "userId": oleg_id, "password": "x"}),
        )
        .await;
    }
    let e = error(
        call(
            &s,
            None,
            "auth.login",
            json!({"baseId": base, "userId": oleg_id, "password": "секрет-1"}),
        )
        .await,
    );
    assert_eq!(e["code"], 1006, "{e}");
    assert!(
        e["message"]
            .as_str()
            .unwrap()
            .contains("Забагато невдалих спроб")
    );

    // Printing goes through the RPC with the token: there is no print ticket and no print endpoint,
    // with or without the token in the header.
    let e = error(call(&s, Some(&anna), "auth.printTicket.get", json!({})).await);
    assert_eq!(e["code"], -32601, "{e}");
    for uri in [
        "/print/report/trial_balance".to_string(),
        "/print/report/trial_balance?ticket=abc".to_string(),
        "/print/document/01900000-0000-7000-8000-000000000000".to_string(),
        "/print/catalog/counterparty/01900000-0000-7000-8000-000000000000".to_string(),
    ] {
        for bearer in [None, Some(format!("Bearer {anna}"))] {
            let mut req = Request::get(&uri);
            if let Some(b) = &bearer {
                req = req.header("authorization", b);
            }
            let resp = router(s.clone())
                .oneshot(req.body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::NOT_FOUND, "{uri} {bearer:?}");
        }
    }
    // The RPC with the token reaches the report (here the error is its missing parameters, not
    // 1007).
    let e = error(
        call(
            &s,
            Some(&anna),
            "print.report",
            json!({"code": "trial_balance", "params": {}}),
        )
        .await,
    );
    assert_eq!(e["code"], 1001, "{e}");

    // The token in the Authorization header of HTTP.
    let resp = router(s.clone())
        .oneshot(
            Request::post("/rpc")
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {anna}"))
                .body(Body::from(
                    json!({"jsonrpc": "2.0", "id": 1, "method": "user.list"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let v: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(result(v).as_array().unwrap().len(), 2);

    // Logout ends the session; the journal has the login and the logout.
    let log = result(
        call(
            &s,
            Some(&anna),
            "audit.operation.list",
            json!({"kinds": ["USERS"]}),
        )
        .await,
    );
    assert!(
        log["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["method"] == "auth.login")
    );
    result(call(&s, Some(&anna), "auth.logout", json!({})).await);
    let e = error(call(&s, Some(&anna), "doc.list", json!({})).await);
    assert_eq!(
        (e["code"].clone(), e["data"]["kind"].clone()),
        (json!(1007), json!("SESSION_ENDED"))
    );
}

#[tokio::test]
async fn two_bases_two_sessions() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base1, anna) = base_with_user(&s, "Альфа", "Анна Коваль").await;
    let (base2, oleg) = base_with_user(&s, "Бета", "Олег Петренко").await;
    // Each request goes to the database of its session, whichever database was opened last.
    result(
        call(&s, Some(&anna), "catalog.save", json!({"type": "counterparty", "item": {"name": "ТОВ «Альфа-контрагент»", "data": {"kind": "LEGAL"}}})).await,
    );
    let in1 = result(
        call(
            &s,
            Some(&anna),
            "catalog.list",
            json!({"type": "counterparty", "search": "Альфа-контрагент"}),
        )
        .await,
    );
    let in2 = result(
        call(
            &s,
            Some(&oleg),
            "catalog.list",
            json!({"type": "counterparty", "search": "Альфа-контрагент"}),
        )
        .await,
    );
    assert_eq!(
        (in1["total"].clone(), in2["total"].clone()),
        (json!(1), json!(0))
    );
    // A token of one database is not a session in another.
    let e = error(
        call(
            &s,
            Some(&anna),
            "infobase.backup.create",
            json!({"id": base2}),
        )
        .await,
    );
    assert_eq!(e["data"]["kind"], "WRONG_BASE");

    // A change appears only in the feed of its database.
    let cursor = |v: Value| v["cursor"].clone();
    let from1 = cursor(result(
        call(&s, Some(&anna), "changes.since", json!({})).await,
    ));
    let from2 = cursor(result(
        call(&s, Some(&oleg), "changes.since", json!({})).await,
    ));
    let beta = result(
        call(&s, Some(&oleg), "catalog.save", json!({"type": "counterparty", "item": {"name": "ТОВ «Бета-контрагент»", "data": {"kind": "LEGAL"}}})).await,
    )["id"]
        .clone();
    let in2 = result(call(&s, Some(&oleg), "changes.since", json!({"cursor": from2})).await);
    let change = in2["changes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == beta)
        .cloned()
        .unwrap_or_else(|| panic!("the change is not in the feed of its base: {in2}"));
    assert_eq!(change["by"]["name"], "Олег Петренко");
    let in1 = result(call(&s, Some(&anna), "changes.since", json!({"cursor": from1})).await);
    assert_eq!(in1["changes"], json!([]), "a change of another base: {in1}");
    let _ = base1;
}

#[tokio::test]
async fn ending_a_session_and_disabling_a_user() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna) = base_with_user(&s, "Тест", "Анна Коваль").await;
    let oleg = result(
        call(
            &s,
            Some(&anna),
            "user.create",
            json!({"name": "Олег Петренко", "password": crate::app_client::PASSWORD, "roles": ["administrator"]}),
        )
        .await,
    );
    let login = result(
        call(
            &s,
            None,
            "auth.login",
            json!({"baseId": base, "userId": oleg["id"], "password": crate::app_client::PASSWORD}),
        )
        .await,
    );
    let oleg_token = login["token"].as_str().unwrap().to_string();
    let oleg_session = login["session"]["id"].as_str().unwrap().to_string();
    let list = result(call(&s, Some(&anna), "session.list", json!({})).await);
    assert_eq!(list.as_array().unwrap().len(), 2);
    // Ending one's own session is «Вийти».
    let mine = list
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["self"] == true)
        .unwrap()["id"]
        .clone();
    assert_eq!(
        error(call(&s, Some(&anna), "session.end", json!({"id": mine})).await)["code"],
        1006
    );
    result(call(&s, Some(&anna), "session.end", json!({"id": oleg_session})).await);
    let e = error(call(&s, Some(&oleg_token), "doc.list", json!({})).await);
    assert_eq!(e["data"]["kind"], "SESSION_ENDED");
    assert_eq!(e["data"]["reason"], "ENDED_BY");
    assert_eq!(e["data"]["by"]["name"], "Анна Коваль");
    assert!(e["message"].as_str().unwrap().contains("Анна Коваль"));
    // A disabled user cannot log in and loses the sessions.
    let again = result(
        call(
            &s,
            None,
            "auth.login",
            json!({"baseId": base, "userId": oleg["id"], "password": crate::app_client::PASSWORD}),
        )
        .await,
    );
    let t2 = again["token"].as_str().unwrap().to_string();
    result(call(&s, Some(&anna), "user.disable", json!({"id": oleg["id"]})).await);
    let e = error(call(&s, Some(&t2), "doc.list", json!({})).await);
    assert_eq!(e["code"], 1007);
    let e = error(
        call(
            &s,
            None,
            "auth.login",
            json!({"baseId": base, "userId": oleg["id"], "password": crate::app_client::PASSWORD}),
        )
        .await,
    );
    assert_eq!(e["data"]["kind"], "USER_DISABLED");
}

#[tokio::test]
async fn reset_refuses_with_other_sessions_and_keeps_users() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna) = base_with_user(&s, "Тест", "Анна Коваль").await;
    let oleg = result(
        call(
            &s,
            Some(&anna),
            "user.create",
            json!({"name": "Олег Петренко", "password": "секрет-1", "roles": ["administrator"]}),
        )
        .await,
    );
    let login = result(
        call(
            &s,
            None,
            "auth.login",
            json!({"baseId": base, "userId": oleg["id"], "password": "секрет-1"}),
        )
        .await,
    );
    let oleg_token = login["token"].as_str().unwrap().to_string();
    let reset = json!({"id": base, "confirm": "тест", "mode": "empty"});
    let e = error(call(&s, Some(&anna), "infobase.reset", reset.clone()).await);
    assert_eq!(e["code"], 1006);
    assert_eq!(e["data"]["kind"], "OTHER_SESSIONS");
    assert_eq!(e["data"]["sessions"][0]["user"]["name"], "Олег Петренко");
    assert!(e["message"].as_str().unwrap().contains("Олег Петренко"));
    let mut forced = reset.clone();
    forced["force"] = json!(true);
    result(call(&s, Some(&anna), "infobase.reset", forced).await);
    // Олег's session has ended (the rebuilt database has no sessions but Анна's), and Анна still
    // works; both remain users with the same password. The rebuilt database has no row for Олег's
    // session, yet his next request says why it ended rather than «Вхід не виконано».
    let e = error(call(&s, Some(&oleg_token), "doc.list", json!({})).await);
    assert_eq!(e["code"], 1007);
    assert_eq!(e["data"]["kind"], "SESSION_ENDED", "{e}");
    assert_eq!(e["data"]["reason"], "BASE_RESET", "{e}");
    assert!(
        e["message"].as_str().unwrap().contains("базу скинуто"),
        "{e}"
    );
    let users = result(call(&s, Some(&anna), "user.list", json!({})).await);
    assert_eq!(users.as_array().unwrap().len(), 2);
    result(
        call(
            &s,
            None,
            "auth.login",
            json!({"baseId": base, "userId": oleg["id"], "password": "секрет-1"}),
        )
        .await,
    );
    // The new journal starts with the reset by Анна and is intact.
    let log = result(
        call(
            &s,
            Some(&anna),
            "audit.operation.list",
            json!({"kinds": ["BASE"]}),
        )
        .await,
    );
    let reset_op = log["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["method"] == "system.reset")
        .expect("the reset operation")
        .clone();
    assert_eq!(reset_op["user"]["name"], "Анна Коваль");
    let op = result(
        call(
            &s,
            Some(&anna),
            "audit.operation.get",
            json!({"id": reset_op["id"]}),
        )
        .await,
    );
    assert!(op["params"]["previousHead"]["hash"].is_string(), "{op}");
    assert_eq!(
        result(call(&s, Some(&anna), "audit.chain.check", json!({})).await)["ok"],
        true
    );
}

/// The journal records who ended the sessions of a deleted database: the user who deletes it (their
/// own session included), and «Система» when the call has no user (login optional), but never the
/// owner of the session, who did nothing.
#[tokio::test]
async fn the_journal_names_who_ended_the_sessions_of_a_base() {
    let dir = data_dir();
    let s = start(dir.path());
    for by_person in [true, false] {
        let s = s.clone().with_auth(AuthMode::Required);
        let (base, anna) = base_with_user(&s, "Тест", "Анна Коваль").await;
        let oleg = result(
            call(
                &s,
                Some(&anna),
                "user.create",
                json!({"name": "Олег Петренко", "password": "секрет-1", "roles": ["viewer"]}),
            )
            .await,
        );
        result(
            call(
                &s,
                None,
                "auth.login",
                json!({"baseId": base, "userId": oleg["id"], "password": "секрет-1"}),
            )
            .await,
        );
        let s = s.with_auth(AuthMode::Optional);
        let deleted = result(
            call(
                &s,
                by_person.then_some(anna.as_str()),
                "infobase.delete",
                json!({"id": base, "confirm": "Тест", "force": true}),
            )
            .await,
        );
        let file = dir
            .path()
            .join(deleted["trashPath"].as_str().unwrap())
            .join("oblik.db");
        let conn = rusqlite::Connection::open(file).unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT o.user_name, u.name, (SELECT name FROM pri_core_users WHERE id = s.ended_by)
                 FROM pri_core_audit_entries l
                 JOIN pri_core_audit_operations o ON o.id = l.op_id
                 JOIN sys_core_auth_sessions s
                   ON s.id = COALESCE(l.details ->> '$.sessionId', l.details ->> '$.after.sessionId')
                 JOIN pri_core_users u ON u.id = s.user_id
                 WHERE l.action = 'SESSION_END' ORDER BY u.name",
            )
            .unwrap();
        let ends: Vec<[String; 3]> = stmt
            .query_map([], |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?]))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        let who = if by_person {
            "Анна Коваль"
        } else {
            "Система"
        };
        assert_eq!(
            ends,
            [[who, "Анна Коваль", who], [who, "Олег Петренко", who]]
        );
    }
}

#[tokio::test]
async fn sessions_survive_a_restart() {
    let dir = data_dir();
    let (base, anna) = {
        let s = start(dir.path());
        base_with_user(&s, "Тест", "Анна Коваль").await
    };
    let s = start(dir.path());
    let st = result(call(&s, Some(&anna), "auth.status.get", json!({})).await);
    assert_eq!(st["session"]["base"]["id"], base.as_str());
    assert_eq!(
        result(call(&s, Some(&anna), "doc.list", json!({})).await)["total"],
        0
    );
}

/// Network access changes only on this computer (`server.network.set`, `server_admin+local`) and
/// only with the server administrator password: another computer gets 1007 `LOCAL_ONLY` even with
/// the right password, this computer without the password or with a wrong one gets 1007
/// `SERVER_PASSWORD`, and a session in a database grants none of it.
#[tokio::test]
async fn network_settings_change_only_locally_with_the_server_password() {
    let dir = data_dir();
    let s = start(dir.path());
    let (_, anna) = base_with_user(&s, "Тест", "Анна Коваль").await;
    let lan = Caller {
        token: Some(anna.clone()),
        peer: "192.168.1.15".into(),
        agent: String::new(),
    };
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "server.network.set",
                      "params": {"enabled": true, "serverPassword": crate::app_client::ADMIN_PASSWORD}});
    let v = s.dispatch_as(body.to_string(), lan).await.response.unwrap();
    let e = error(v);
    assert_eq!(
        (e["code"].clone(), e["data"]["reason"].clone()),
        (json!(1007), json!("LOCAL_ONLY")),
        "{e}"
    );
    for params in [
        json!({"enabled": true}),
        json!({"enabled": true, "serverPassword": "не той пароль"}),
    ] {
        let e = error(call(&s, Some(&anna), "server.network.set", params).await);
        assert_eq!(
            (e["code"].clone(), e["data"]["reason"].clone()),
            (json!(1007), json!("SERVER_PASSWORD")),
            "{e}"
        );
    }
    assert!(
        !dir.path().join("settings.json").exists()
            || !std::fs::read_to_string(dir.path().join("settings.json"))
                .unwrap()
                .contains("\"enabled\": true"),
        "nothing was changed by the refused calls"
    );
    let r = result(
        call(
            &s,
            Some(&anna),
            "server.network.set",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "enabled": true, "hostnames": ["Buh-PC"]}),
        )
        .await,
    );
    assert_eq!(r["restartRequired"], true);
    let g = result(call(&s, Some(&anna), "server.network.get", json!({})).await);
    assert_eq!(
        (g["enabled"].clone(), g["active"].clone()),
        (json!(true), json!(false))
    );
    assert_eq!(g["hostnames"], json!(["buh-pc"]));
    // Every user has a password.
    assert_eq!(g["usersWithoutPassword"], 0);
    let settings: Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("settings.json")).unwrap()).unwrap();
    assert_eq!(settings["schema"], 2);
    assert_eq!(settings["network"]["enabled"], true);
}

/// The help page «Користувачі і права», item `users-network-http`: network access is plain HTTP.
/// The server has no TLS, and the addresses it gives colleagues (the computer's IP and every name)
/// are `http://`; with HTTPS they would change, and the item must change too.
#[tokio::test]
async fn the_addresses_for_colleagues_are_plain_http() {
    let dir = data_dir();
    let s = start(dir.path());
    let (_, anna) = base_with_user(&s, "Тест", "Анна Коваль").await;
    result(
        call(
            &s,
            Some(&anna),
            "server.network.set",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "enabled": true, "hostnames": ["Buh-PC"]}),
        )
        .await,
    );
    let g = result(call(&s, Some(&anna), "server.network.get", json!({})).await);
    let addresses: Vec<&str> = g["addresses"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(
        addresses.iter().any(|a| a.starts_with("http://buh-pc:")),
        "{g}"
    );
    assert!(addresses.iter().all(|a| a.starts_with("http://")), "{g}");
}

/// A setting given by an environment variable overrides `settings.json`, `server.network.get` names
/// the variable, and the interface cannot change it: the same value passes and another one is
/// rejected on its field; `settings.json` keeps its own value.
#[tokio::test]
async fn a_network_setting_of_the_environment_is_not_changed_from_the_interface() {
    let dir = data_dir();
    let s = start(dir.path());
    let (_, anna) = base_with_user(&s, "Тест", "Анна Коваль").await;
    s.services().update_server(|i| {
        i.network_env = server::config::NetworkEnv {
            enabled: Some(true),
            hostnames: None,
            idle_hours: Some(48),
        };
    });
    let g = result(call(&s, Some(&anna), "server.network.get", json!({})).await);
    assert_eq!(
        (g["enabled"].clone(), g["idleHours"].clone()),
        (json!(true), json!(48))
    );
    assert_eq!(
        g["fixedByEnvironment"],
        json!([
            {"field": "enabled", "variable": "OBLIK_NETWORK"},
            {"field": "idleHours", "variable": "OBLIK_SESSION_IDLE_HOURS"},
        ])
    );

    // Another value for a fixed field gives the error of that field, and nothing is written.
    let e = error(
        call(
            &s,
            Some(&anna),
            "server.network.set",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "enabled": false, "hostnames": ["buh-pc"], "idleHours": 48}),
        )
        .await,
    );
    assert_eq!(e["code"], 1001, "{e}");
    let fields = e["data"].to_string();
    assert!(
        fields.contains("enabled") && fields.contains("OBLIK_NETWORK"),
        "{e}"
    );
    let e = error(
        call(
            &s,
            Some(&anna),
            "server.network.set",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "enabled": true, "idleHours": 2}),
        )
        .await,
    );
    assert!(
        e["data"].to_string().contains("OBLIK_SESSION_IDLE_HOURS"),
        "{e}"
    );
    assert!(
        !dir.path().join("settings.json").exists(),
        "a refused change writes nothing"
    );

    // The values in effect pass with a free field changed; the fixed ones stay in the file as they
    // were.
    let r = result(
        call(
            &s,
            Some(&anna),
            "server.network.set",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "enabled": true, "hostnames": ["Buh-PC"], "idleHours": 48}),
        )
        .await,
    );
    assert_eq!(r["restartRequired"], true);
    let settings: Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("settings.json")).unwrap()).unwrap();
    assert_eq!(
        settings["network"]["enabled"], false,
        "the file keeps its own"
    );
    assert_eq!(
        settings["network"]["idleHours"], 12,
        "the file keeps its own"
    );
    assert_eq!(settings["network"]["hostnames"], json!(["buh-pc"]));
    let g = result(call(&s, Some(&anna), "server.network.get", json!({})).await);
    assert_eq!(g["hostnames"], json!(["buh-pc"]));
    assert_eq!(g["idleHours"], 48);

    // Without the environment the file decides again.
    s.services()
        .update_server(|i| i.network_env = Default::default());
    let g = result(call(&s, Some(&anna), "server.network.get", json!({})).await);
    assert_eq!(
        (g["enabled"].clone(), g["idleHours"].clone()),
        (json!(false), json!(12))
    );
    assert!(g.get("fixedByEnvironment").is_none(), "{g}");
}

/// A session never outlives what the database says: disabling a user or ending a session by any
/// path (here directly in the file, not through an RPC) stops the token.
#[tokio::test]
async fn sessions_follow_the_base() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna) = base_with_user(&s, "Кеш сеансів", "Анна Коваль").await;
    result(call(&s, Some(&anna), "user.list", json!({})).await);

    // Disabled behind the server's back.
    s.with_base(&base, |conn| {
        Ok(engine::testing::unguarded(|| {
            conn.execute("UPDATE pri_core_users SET disabled = 1", [])
        })?)
    })
    .expect("disable the user");
    let e = error(call(&s, Some(&anna), "user.list", json!({})).await);
    assert_eq!(e["code"], 1007, "{e}");

    // A session ended behind the server's back.
    s.with_base(&base, |conn| {
        Ok(engine::testing::unguarded(|| {
            conn.execute("UPDATE pri_core_users SET disabled = 0", [])
        })?)
    })
    .expect("enable the user");
    let users = result(call(&s, None, "auth.user.list", json!({"baseId": base})).await);
    let anna_id = users
        .as_array()
        .or(users["users"].as_array())
        .and_then(|l| l.first())
        .map(|u| u["id"].clone())
        .expect("a user");
    let again = result(
        call(
            &s,
            None,
            "auth.login",
            json!({"baseId": base, "userId": anna_id, "password": crate::app_client::PASSWORD}),
        )
        .await,
    );
    let token = again["token"].as_str().unwrap().to_string();
    result(call(&s, Some(&token), "user.list", json!({})).await);
    s.with_base(&base, |conn| {
        Ok(conn.execute(
            "UPDATE sys_core_auth_sessions SET ended_at = '2026-11-05T12:00:00Z', end_reason = 'LOGOUT'
             WHERE ended_at IS NULL",
            [],
        )?)
    })
    .expect("end the sessions");
    let e = error(call(&s, Some(&token), "user.list", json!({})).await);
    assert_eq!(e["code"], 1007, "{e}");
}

/// Анна and Олег in one database: a second user with a session and the role «Адміністратор» (a new
/// user has no roles).
async fn two_users(s: &AppState, base_name: &str) -> (String, String, String) {
    let (base, anna) = base_with_user(s, base_name, "Анна Коваль").await;
    let oleg = result(
        call(
            s,
            Some(&anna),
            "user.create",
            json!({"name": "Олег Петренко", "password": crate::app_client::PASSWORD, "roles": ["administrator"]}),
        )
        .await,
    );
    result(
        call(
            s,
            Some(&anna),
            "access.userRoles.set",
            json!({"user": oleg["id"], "roles": ["administrator"]}),
        )
        .await,
    );
    let login = result(
        call(
            s,
            None,
            "auth.login",
            json!({"baseId": base, "userId": oleg["id"], "password": crate::app_client::PASSWORD}),
        )
        .await,
    );
    (base, anna, login["token"].as_str().unwrap().to_string())
}

/// Who has which object open: the engine's `presence.set` writes a row in the database; other users
/// see it in `changes.since {watch}` and «Хто працює» (`session.list`, `editing`); ending a session
/// removes its presence too.
#[tokio::test]
async fn presence_of_open_objects() {
    let dir = data_dir();
    let s = start(dir.path());
    let (_, anna, oleg) = two_users(&s, "Присутність").await;
    let item = result(
        call(&s, Some(&anna), "catalog.save", json!({"type": "counterparty", "item": {"name": "ТОВ «Альфа»", "data": {"kind": "LEGAL"}}})).await,
    );
    let object = format!("catalog:{}", item["id"].as_str().unwrap());
    let watch = json!({"watch": [object]});
    let users = |v: &Value| -> Vec<(String, String)> {
        v["presence"][0]["users"]
            .as_array()
            .unwrap()
            .iter()
            .map(|u| {
                (
                    u["name"].as_str().unwrap().to_string(),
                    u["mode"].as_str().unwrap().to_string(),
                )
            })
            .collect()
    };

    // A wrong object is 1001 on the field.
    let bad = error(
        call(
            &s,
            Some(&anna),
            "presence.set",
            json!({"object": "invoice:1"}),
        )
        .await,
    );
    assert_eq!(bad["code"], 1001);
    // Анна views the item through HTTP
    let ok = result(call(&s, Some(&anna), "presence.set", json!({"object": object})).await);
    assert_eq!(ok["ok"], true);
    // Олег edits it
    result(
        call(
            &s,
            Some(&oleg),
            "presence.set",
            json!({"object": object, "mode": "edit"}),
        )
        .await,
    );
    let seen = result(call(&s, Some(&anna), "changes.since", watch.clone()).await);
    assert_eq!(seen["presence"][0]["object"], object.as_str());
    assert_eq!(
        users(&seen),
        [
            ("Анна Коваль".to_string(), "view".to_string()),
            ("Олег Петренко".to_string(), "edit".to_string())
        ]
    );

    // «Хто працює»: what each session has open, with the label of the object
    let list = result(call(&s, Some(&anna), "session.list", json!({})).await);
    let row = |name: &str| {
        list.as_array()
            .unwrap()
            .iter()
            .find(|r| r["user"]["name"] == name)
            .expect("the session")
            .clone()
    };
    let oleg_row = row("Олег Петренко");
    assert_eq!(oleg_row["editing"][0]["object"], object.as_str());
    assert_eq!(oleg_row["editing"][0]["mode"], "edit");
    assert_eq!(oleg_row["editing"][0]["label"], "Контрагент: ТОВ «Альфа»");
    assert_eq!(row("Анна Коваль")["editing"][0]["mode"], "view");

    // Олег logs out, and his presence goes with the session.
    result(call(&s, Some(&oleg), "auth.logout", json!({})).await);
    let seen = result(call(&s, Some(&anna), "changes.since", watch.clone()).await);
    assert_eq!(
        users(&seen),
        [("Анна Коваль".to_string(), "view".to_string())]
    );

    // Анна closes the card
    result(call(&s, Some(&anna), "presence.set", json!({})).await);
    let seen = result(call(&s, Some(&anna), "changes.since", watch).await);
    assert_eq!(seen["presence"][0]["users"], json!([]));
    let list = result(call(&s, Some(&anna), "session.list", json!({})).await);
    assert!(
        list.as_array()
            .unwrap()
            .iter()
            .all(|r| r["editing"] == json!([])),
        "{list}"
    );
}

/// Only a human user logs in with a password and is listed on the login screen (an allow-list of
/// `users.kind`): a row of another kind, which this version does not write (`users.kind` is
/// `SYSTEM` or `PERSON`) and which was put into the database by hand, does not log in, even with
/// its right password.
#[tokio::test]
async fn a_user_of_another_kind_does_not_log_in() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna) = base_with_user(&s, "Види", "Анна Коваль").await;
    let oleg = result(
        call(
            &s,
            Some(&anna),
            "user.create",
            json!({"name": "Олег Петренко", "password": "секрет-1", "roles": ["administrator"]}),
        )
        .await,
    );
    let oleg_id = oleg["id"].as_str().unwrap().to_string();
    let conn = rusqlite::Connection::open(Layout::new(dir.path()).base_file(&base)).unwrap();
    conn.execute_batch("PRAGMA ignore_check_constraints = ON;")
        .unwrap();
    conn.execute(
        "UPDATE pri_core_users SET kind = 'AGENT' WHERE id = ?1",
        [&oleg_id],
    )
    .unwrap();
    drop(conn);
    let e = error(
        call(
            &s,
            None,
            "auth.login",
            json!({"baseId": base, "userId": oleg_id, "password": "секрет-1"}),
        )
        .await,
    );
    assert_eq!(e["data"]["kind"], "UNKNOWN_USER", "{e}");
    let users = result(call(&s, None, "auth.user.list", json!({"baseId": base})).await);
    let names: Vec<&str> = users["users"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|u| u["name"].as_str())
        .collect();
    assert_eq!(names, ["Анна Коваль"], "{users}");
}
