//! Agent tokens on the server: the bearer token a user issued for herself (the agent acts on her
//! behalf) over HTTP in the app mode; the token of an agent user kept in a database of an older
//! format; the single dispatcher check for the server's own methods; the strict params; the token
//! together with its database; `server.agentSetup.get`, only for a human user, never in the journal
//! of changes or in a bug report, with no agent channel in the open build; and the ratchet that the
//! strict params never reject a call the accounting scenarios make.

use crate::build_app;
use axum::body::Body;
use axum::http::Request;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use server::app_mode::open_state;
use server::paths::Layout;
use server::{AppState, AuthMode, Caller, OriginPolicy, router};
use tower::ServiceExt;

const PORT: u16 = 17380;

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

#[track_caller]
fn error(v: Value) -> Value {
    assert!(v.get("result").is_none(), "an error expected: {v:#}");
    v["error"].clone()
}

/// `POST /rpc` through the router with `Authorization: Bearer <token>`.
async fn http(state: &AppState, token: &str, method: &str, params: Value) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let resp = router(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/rpc")
                .header("host", format!("127.0.0.1:{PORT}"))
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

/// A database with Анна logged in and an agent token with `access` that she issued for herself:
/// `(base, Анна's session token, Анна's id, agent token)`.
async fn base_with_agent(s: &AppState, access: &str) -> (String, String, String, String) {
    let r = result(
        call(
            s,
            None,
            "infobase.create",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Агенти", "template": "empty", "firstUser": {"name": "Анна Коваль", "password": crate::app_client::PASSWORD}}),
        )
        .await,
    );
    let base = r["id"].as_str().unwrap().to_string();
    let anna = r["token"].as_str().unwrap().to_string();
    let issued = result(
        call(
            s,
            Some(&anna),
            "user.agentToken.create",
            json!({"label": "тест", "access": access}),
        )
        .await,
    );
    let anna_id = issued["user"]["id"].as_str().unwrap().to_string();
    let token = issued["token"].as_str().unwrap().to_string();
    (base, anna, anna_id, token)
}

#[tokio::test]
async fn agent_token_over_http_with_one_check_for_every_method() {
    let dir = tempfile::Builder::new()
        .prefix("oblik-agents-")
        .tempdir()
        .unwrap();
    let s = start(dir.path());
    let (base, anna, anna_id, token) = base_with_agent(&s, "READ").await;
    // The token carries its database, like a login token; the database keeps only a hash of the
    // secret.
    assert!(token.starts_with(&format!("{base}.agt_")), "{token}");

    // HTTP with the bearer token: reading works, on Анна's behalf
    let list = result(http(&s, &token, "catalog.list", json!({"type": "counterparty"})).await);
    assert!(list["total"].as_i64().unwrap() >= 1);
    let st = result(http(&s, &token, "auth.status.get", json!({})).await);
    assert_eq!(st["session"]["user"]["name"], "Анна Коваль", "{st}");
    // What the token may do (for the adapter, which offers `call` only to a token that writes) and
    // the roles of its user in the database. The agent never has more than Анна, and a user's
    // session has no grant.
    assert_eq!(
        st["agent"],
        json!({"access": "READ", "roles": [{"code": "administrator", "label": "Адміністратор"}]}),
        "{st}"
    );
    let st = result(call(&s, Some(&anna), "auth.status.get", json!({})).await);
    assert!(st.get("agent").is_none(), "{st}");

    // Writing, the server's administration and an action outside the program: FORBIDDEN.
    for (method, params) in [
        (
            "catalog.save",
            json!({"type": "counterparty", "item": {"name": "ТОВ «Бета»"}}),
        ),
        (
            "infobase.create",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Ще одна", "template": "empty"}),
        ),
        ("server.shutdown", json!({})),
        ("session.end", json!({"id": "x"})),
        ("user.agentToken.list", json!({})),
    ] {
        let e = error(http(&s, &token, method, params).await);
        assert_eq!(
            (e["code"].clone(), e["data"]["kind"].clone()),
            (json!(1007), json!("FORBIDDEN")),
            "{method}: {e}"
        );
    }
    // Strict params on a method of the server too.
    let e = error(http(&s, &token, "infobase.list", json!({"filter": 1})).await);
    assert_eq!(e["code"], 1001);
    assert_eq!(e["data"]["messages"][0]["code"], "UNKNOWN_FIELD", "{e}");
    // Without a token too: the unknown key comes in one response with the other field errors, and
    // the closest name is suggested.
    let e = error(call(&s, None, "auth.user.list", json!({"baseID": base})).await);
    assert_eq!(e["code"], 1001, "{e}");
    let messages = e["data"]["messages"].as_array().unwrap();
    assert_eq!(
        (&messages[0]["field"], &messages[0]["code"]),
        (&json!("baseID"), &json!("UNKNOWN_FIELD")),
        "{e}"
    );
    assert_eq!(messages[0]["params"]["suggestions"][0], "baseId", "{e}");
    assert!(
        messages.iter().any(|m| m["field"] == "baseId"),
        "the error of the known field comes too: {e}"
    );
    // `serverPassword` sent to a method that does not take it is an unknown key too: the dispatcher
    // takes it out of the params of every server method, so without this check it would be dropped
    // unnoticed.
    let e = error(call(&s, None, "auth.status.get", json!({"serverPassword": "x"})).await);
    assert_eq!(e["code"], 1001, "{e}");
    assert_eq!(
        (
            &e["data"]["messages"][0]["field"],
            &e["data"]["messages"][0]["code"]
        ),
        (&json!("serverPassword"), &json!("UNKNOWN_FIELD")),
        "{e}"
    );

    // No user of an agent: the login screen shows the people only.
    let users = result(call(&s, None, "auth.user.list", json!({"baseId": base})).await);
    let names: Vec<&str> = users["users"]
        .as_array()
        .unwrap()
        .iter()
        .map(|u| u["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Анна Коваль"]);

    // A forged secret and a token of another shape: 1007 NOT_LOGGED_IN.
    let forged = format!("{}{}", &token[..token.len() - 4], "0000");
    let e = error(http(&s, &forged, "catalog.list", json!({"type": "counterparty"})).await);
    assert_eq!(e["data"]["kind"], "NOT_LOGGED_IN", "{e}");

    // The journal: the agent's calls are not journaled (it only read), Анна's issue is.
    let ops = result(
        call(
            &s,
            Some(&anna),
            "audit.operation.list",
            json!({"actorKind": "PERSON", "entityId": anna_id}),
        )
        .await,
    );
    assert!(
        ops["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|o| o["title"] == "Видано токен агента «Анна Коваль»"),
        "{ops}"
    );
    let agent_ops = result(
        call(
            &s,
            Some(&anna),
            "audit.operation.list",
            json!({"actorKind": "AGENT"}),
        )
        .await,
    );
    assert_eq!(agent_ops["items"], json!([]), "{agent_ops}");

    // revoked: the next call is 1007 SESSION_ENDED
    let id =
        result(call(&s, Some(&anna), "user.agentToken.list", json!({})).await)["items"][0]["id"]
            .clone();
    result(call(&s, Some(&anna), "user.agentToken.revoke", json!({"id": id})).await);
    let e = error(http(&s, &token, "catalog.list", json!({"type": "counterparty"})).await);
    assert_eq!(e["data"]["kind"], "SESSION_ENDED", "{e}");
    assert_eq!(e["data"]["reason"], "TOKEN_REVOKED");
}

#[tokio::test]
async fn a_write_token_writes_once_per_request_id_and_journals_the_agent() {
    let dir = tempfile::Builder::new()
        .prefix("oblik-agents-")
        .tempdir()
        .unwrap();
    let s = start(dir.path());
    let (_, anna, _, token) = base_with_agent(&s, "WRITE").await;
    let params = json!({"type": "counterparty", "requestId": "r-1",
                        "item": {"name": "ТОВ «Бета»", "data": {"kind": "LEGAL", "edrpou": "42000021"}}});
    let first = result(http(&s, &token, "catalog.save", params.clone()).await);
    let again = result(http(&s, &token, "catalog.save", params.clone()).await);
    assert_eq!(first["id"], again["id"]);
    // The same `requestId` for another call: the pinned sample of the kit, which the tests of the
    // kit and of the service next to the program read too, so a change on one side alone fails the
    // tests.
    let mut other = params;
    other["item"]["name"] = json!("ТОВ «Гамма»");
    let reused = error(http(&s, &token, "catalog.save", other).await);
    let sample = rpc_kit::call::REQUEST_ID_REUSED_SAMPLE
        .trim()
        .replace("<REQUEST_ID>", "r-1")
        .replace("<METHOD>", "catalog.save");
    assert_eq!(reused.to_string(), sample);
    let ops = result(
        call(
            &s,
            Some(&anna),
            "audit.operation.list",
            json!({"actorKind": "AGENT"}),
        )
        .await,
    );
    assert_eq!(ops["items"].as_array().unwrap().len(), 1, "{ops}");
    assert_eq!(ops["items"][0]["requestId"], "r-1");
    // On Анна's behalf, marked «через ШІ-агента».
    assert_eq!(ops["items"][0]["user"]["kind"], "AGENT");
    assert_eq!(ops["items"][0]["user"]["name"], "Анна Коваль");
    let op = result(
        call(
            &s,
            Some(&anna),
            "audit.operation.get",
            json!({"id": ops["items"][0]["id"]}),
        )
        .await,
    );
    assert!(
        op["sessionId"]
            .as_str()
            .unwrap()
            .starts_with("agent-token:"),
        "{op}"
    );
}

/// Every string of a JSON value.
fn strings(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Array(a) => a.iter().for_each(|x| strings(x, out)),
        Value::Object(m) => m.values().for_each(|x| strings(x, out)),
        _ => {}
    }
}

/// `server.agentSetup.get` gives a user at this computer the real address and the executable, never
/// to an agent token and never without a session. The path of the executable (it contains the OS
/// user name) stays out of the journal of changes, the log and bug reports.
#[tokio::test]
async fn agent_setup_is_for_a_person_and_leaves_no_trace() {
    const LISTENS_ON: u16 = 17384;
    const EXECUTABLE: &str = "/opt/oblik-test-7c1f/bin/ledgerd";
    const DATA_DIR: &str = "/srv/oblik-test-91d2/data";
    let dir = tempfile::Builder::new()
        .prefix("oblik-agents-")
        .tempdir()
        .unwrap();
    // The reports are queued and never sent: there are no tokens, and nothing listens on the
    // address.
    let github = server::bug_report::GithubConfig {
        issues_token: None,
        files_token: None,
        ..server::bug_report::GithubConfig::for_api("http://127.0.0.1:9", "", "")
    };
    let outbox = dir.path().join("bug-reports");
    let s = start(dir.path())
        .with_port(LISTENS_ON)
        .with_executable(EXECUTABLE)
        .with_agent_data_dir(DATA_DIR)
        .with_bug_reports(std::sync::Arc::new(server::bug_report::Reporter::new(
            &outbox, github,
        )));
    let (_, anna, _, token) = base_with_agent(&s, "WRITE").await;

    // A user at this computer gets the port the server really listens on (not the default one) and
    // the executable.
    let setup = result(call(&s, Some(&anna), "server.agentSetup.get", json!({})).await);
    assert_eq!(
        setup,
        json!({"rpcUrl": format!("http://127.0.0.1:{LISTENS_ON}/rpc"),
               // A build without channels of agents: the address of the API only.
               "channels": [],
               "executable": EXECUTABLE, "dataDir": DATA_DIR, "local": true})
    );
    // A user on the local network gets the address there and no path of this computer.
    let remote = Caller {
        token: Some(anna.clone()),
        peer: "192.0.2.44".into(),
        ..Caller::local()
    };
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "server.agentSetup.get", "params": {}});
    let far = result(
        s.dispatch_as(body.to_string(), remote)
            .await
            .response
            .unwrap(),
    );
    assert_eq!(far["executable"], Value::Null, "{far}");
    assert_eq!(far["dataDir"], Value::Null, "{far}");
    assert_eq!(far["local"], false);
    assert!(
        far["rpcUrl"]
            .as_str()
            .unwrap()
            .ends_with(&format!(":{LISTENS_ON}/rpc")),
        "{far}"
    );
    assert_eq!(far["channels"], json!([]), "{far}");

    // Never an agent, whatever its token; never without a session.
    let e = error(http(&s, &token, "server.agentSetup.get", json!({})).await);
    assert_eq!(
        (e["code"].clone(), e["data"]["reason"].clone()),
        (json!(1007), json!("ADMIN")),
        "{e}"
    );
    let e = error(call(&s, None, "server.agentSetup.get", json!({})).await);
    assert_eq!(e["data"]["kind"], "NOT_LOGGED_IN", "{e}");

    // Without the overrides: the path of the running process and the data directory the program
    // runs on, the one whose lock file a `ledgerd` command reads (`OBLIK_DATA_DIR`).
    let own_dir = tempfile::tempdir().unwrap();
    let own = start(own_dir.path()).with_port(LISTENS_ON);
    let created = result(
        call(
            &own,
            None,
            "infobase.create",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Своя", "template": "empty", "firstUser": {"name": "Ірина", "password": crate::app_client::PASSWORD}}),
        )
        .await,
    );
    let own_setup = result(
        call(
            &own,
            created["token"].as_str(),
            "server.agentSetup.get",
            json!({}),
        )
        .await,
    );
    assert_eq!(
        own_setup["executable"],
        json!(std::env::current_exe().unwrap().display().to_string())
    );
    assert_eq!(
        own_setup["dataDir"],
        json!(own_dir.path().display().to_string())
    );
    // `ledgerd serve` has one database file and no data directory, so an agent program that starts
    // a command then carries the address.
    let single = crate::app_client::with_admin(AppState::new(
        build_app(Some(":memory:")).expect("app"),
        build_app(Some(":memory:"))
            .expect("app")
            .open_in_memory()
            .expect("db"),
    ))
    .with_port(LISTENS_ON);
    let single_setup = result(call(&single, None, "server.agentSetup.get", json!({})).await);
    assert_eq!(single_setup["dataDir"], Value::Null, "{single_setup}");
    assert_eq!(single_setup["channels"], json!([]), "{single_setup}");

    // The journal of changes: reading the setup wrote nothing, and no record has the path.
    let ops = result(call(&s, Some(&anna), "audit.operation.list", json!({})).await);
    let mut journal = Vec::new();
    strings(&ops, &mut journal);
    for op in ops["items"].as_array().unwrap() {
        assert_ne!(op["method"], "server.agentSetup.get", "{op}");
        let full = result(
            call(
                &s,
                Some(&anna),
                "audit.operation.get",
                json!({"id": op["id"]}),
            )
            .await,
        );
        strings(&full, &mut journal);
    }
    assert!(!journal.is_empty());
    assert!(
        journal
            .iter()
            .all(|t| !t.contains(EXECUTABLE) && !t.contains(DATA_DIR)),
        "the journal of changes names the executable or the data directory"
    );

    // A bug report sent right after: what the server adds to it (the tail of its log, the database,
    // the user) does not contain the path either.
    let report = call(
        &s,
        Some(&anna),
        "bug.report",
        json!({"title": "Після підключення агента", "context": {"route": "/admin/users"}}),
    )
    .await;
    let report = result(report);
    assert_eq!(report["queued"], true, "{report}");
    let mut saved = String::new();
    let mut dirs = vec![outbox.clone()];
    while let Some(d) = dirs.pop() {
        for entry in std::fs::read_dir(&d).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            } else if let Ok(text) = std::fs::read_to_string(&path) {
                saved.push_str(&text);
            }
        }
    }
    assert!(
        saved.contains("Після підключення агента"),
        "the report is saved"
    );
    assert!(
        saved.contains("appVersion"),
        "with the context of the server"
    );
    assert!(
        !saved.contains(EXECUTABLE) && !saved.contains(DATA_DIR),
        "the bug report names the executable or the data directory"
    );
    assert!(
        server::logging::tail(10_000)
            .iter()
            .all(|line| !line.contains(EXECUTABLE) && !line.contains(DATA_DIR)),
        "the log names the executable or the data directory"
    );
}

/// Replaces the database in front of the secret of a token with `base`.
fn token_of(base: &str, token: &str) -> String {
    let (_, secret) = token.split_once('.').expect("a token carries its base");
    format!("{base}.{secret}")
}

/// A copy of a database takes neither the sessions nor the agent tokens of its source: they are
/// issued, ended and revoked there.
#[tokio::test]
async fn a_copy_of_a_base_takes_no_token_of_its_source() {
    let dir = tempfile::Builder::new()
        .prefix("oblik-agents-")
        .tempdir()
        .unwrap();
    let s = start(dir.path());
    let (base, anna, _, token) = base_with_agent(&s, "READ").await;
    let copy = result(
        call(
            &s,
            Some(&anna),
            "infobase.copy",
            json!({"id": base, "name": "Копія"}),
        )
        .await,
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    for t in [&anna, &token] {
        let e = error(
            call(
                &s,
                Some(&token_of(&copy, t)),
                "catalog.list",
                json!({"type": "counterparty"}),
            )
            .await,
        );
        assert_eq!(e["code"], 1007, "{e}");
        // the source keeps them
        result(call(&s, Some(t), "catalog.list", json!({"type": "counterparty"})).await);
    }
    // The users of the source sign in to the copy with their passwords.
    let session = result(
        call(
            &s,
            None,
            "auth.login",
            json!({"baseId": copy, "userId": result(call(&s, Some(&anna), "auth.status.get", json!({})).await)["session"]["user"]["id"], "password": crate::app_client::PASSWORD}),
        )
        .await,
    );
    assert!(session["token"].is_string(), "{session}");
}

/// A restore keeps withdrawn whatever the database has withdrawn since the backup: a revoked agent
/// token stays revoked and a disabled user stays disabled; a token that is live now stays live.
#[tokio::test]
async fn a_restore_gives_back_no_revoked_token_and_no_disabled_person() {
    let dir = tempfile::Builder::new()
        .prefix("oblik-agents-")
        .tempdir()
        .unwrap();
    let s = start(dir.path());
    let (base, anna, _, revoked) = base_with_agent(&s, "READ").await;
    let kept = result(
        call(
            &s,
            Some(&anna),
            "user.agentToken.create",
            json!({"label": "лишається", "access": "READ"}),
        )
        .await,
    )["token"]
        .as_str()
        .unwrap()
        .to_string();
    let oleg = result(
        call(
            &s,
            Some(&anna),
            "user.create",
            json!({"name": "Олег Петренко", "password": crate::app_client::PASSWORD, "roles": ["administrator"]}),
        )
        .await,
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    let backup = result(
        call(
            &s,
            Some(&anna),
            "infobase.backup.create",
            json!({"id": base}),
        )
        .await,
    )["file"]
        .as_str()
        .unwrap()
        .to_string();
    let tokens = result(call(&s, Some(&anna), "user.agentToken.list", json!({})).await);
    let id = tokens
        .as_array()
        .or_else(|| tokens["items"].as_array())
        .unwrap()
        .iter()
        .find(|t| t["label"] == "тест")
        .unwrap()["id"]
        .clone();
    result(call(&s, Some(&anna), "user.agentToken.revoke", json!({"id": id})).await);
    result(call(&s, Some(&anna), "user.disable", json!({"id": oleg})).await);
    result(
        call(
            &s,
            Some(&anna),
            "infobase.restore",
            json!({"id": base, "backup": backup, "confirm": "Агенти", "force": true}),
        )
        .await,
    );
    let list = json!({"type": "counterparty"});
    let e = error(call(&s, Some(&revoked), "catalog.list", list.clone()).await);
    assert_eq!(e["code"], 1007, "{e}");
    result(call(&s, Some(&kept), "catalog.list", list).await);
    let e = error(
        call(
            &s,
            None,
            "auth.login",
            json!({"baseId": base, "userId": oleg, "password": crate::app_client::PASSWORD}),
        )
        .await,
    );
    assert_eq!(e["code"], 1007, "{e}");
}

/// In the restored database, users have their current roles: a role removed since the copy was made
/// does not come back, least of all the right to manage users.
#[tokio::test]
async fn a_restore_gives_back_no_role_taken_since_the_copy() {
    let dir = tempfile::Builder::new()
        .prefix("oblik-agents-")
        .tempdir()
        .unwrap();
    let s = start(dir.path());
    let (base, anna, first, _) = base_with_agent(&s, "READ").await;
    let person = async |token: &str, name: &str, role: &str| {
        result(
            call(
                &s,
                Some(token),
                "user.create",
                json!({"name": name, "password": crate::app_client::PASSWORD, "roles": [role]}),
            )
            .await,
        )["id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let login = async |user: &str| {
        result(
            call(
                &s,
                None,
                "auth.login",
                json!({"baseId": base, "userId": user, "password": crate::app_client::PASSWORD}),
            )
            .await,
        )["token"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let roles = async |token: &str, user: &str| -> Vec<String> {
        result(
            call(
                &s,
                Some(token),
                "access.effective.get",
                json!({"user": user}),
            )
            .await,
        )["roles"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["code"].as_str().unwrap().to_string())
            .collect()
    };
    let restore = async |token: &str, backup: &Value| {
        result(
            call(
                &s,
                Some(token),
                "infobase.restore",
                json!({"id": base, "backup": backup, "confirm": "Агенти", "force": true}),
            )
            .await,
        )
    };
    let oleg = person(&anna, "Олег Петренко", "administrator").await;
    let olha = person(&anna, "Ольга Савчук", "accountant").await;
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
    let set = async |token: &str, user: &str, roles: Value| {
        result(
            call(
                &s,
                Some(token),
                "access.userRoles.set",
                json!({"user": user, "roles": roles}),
            )
            .await,
        )
    };
    set(&anna, &oleg, json!(["viewer"])).await;
    set(&anna, &olha, json!([])).await;
    restore(&anna, &backup).await;
    assert_eq!(roles(&anna, &first).await, ["administrator"]);
    assert_eq!(roles(&anna, &oleg).await, ["viewer"]);
    assert!(roles(&anna, &olha).await.is_empty());

    // Restored by a user created after the copy: she keeps her role, and anyone who has lost theirs
    // since then stays without it.
    let ira = person(&anna, "Ірина Мельник", "administrator").await;
    let ira_token = login(&ira).await;
    set(&ira_token, &first, json!(["accountant"])).await;
    restore(&ira_token, &backup).await;
    assert_eq!(roles(&ira_token, &ira).await, ["administrator"]);
    assert_eq!(roles(&ira_token, &first).await, ["accountant"]);
}

/// Every call of the accounting scenarios (`engine/docs/api/examples`) passes the strict params
/// check: it reports no false `UNKNOWN_FIELD` on the committed examples for a parameter a method
/// really takes, and the examples pass no parameter a method does not take.
#[test]
fn examples_pass_the_strict_params() {
    let app = build_app(None).expect("app");
    let mut problems = Vec::new();
    for (method, file) in server::api::EXAMPLES {
        let file: Value = serde_json::from_str(file).unwrap();
        let Some(info) = app.rpc_method(method).map(|m| m.info().clone()) else {
            continue;
        };
        // The successful calls: an error example may show an unknown parameter on purpose.
        for ex in file["examples"].as_array().into_iter().flatten() {
            let params: serde_json::Map<String, Value> = ex["params"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| Some((p["name"].as_str()?.to_string(), p["value"].clone())))
                .collect();
            if let Err(e) =
                engine::platform::api::access::check_params(&info, &Value::Object(params))
            {
                problems.push(format!("{method} «{}»: {e}", ex["name"]));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
