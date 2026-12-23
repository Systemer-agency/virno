//! App mode over a data directory: the database registry, backups, a reset only after confirming
//! the name, and data that survives restarts.
//!
//! A «restart» drops the server state (checkpointing and closing the connection) and opens the same
//! data directory again, exactly as `ledgerd app` does at startup. The process-level restart (a
//! real `ledgerd`, Ctrl+C and kill -9) is in `edition/tests/app_process.rs`.
//!
//! The server has no current database: a call's database comes from its token. The [`Client`] in
//! these tests works in one database at a time: it logs in to a database it creates or enters and
//! sends that token, as the program does.

use crate::build_app;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use server::app_mode::open_state;
use server::paths::Layout;
use server::{AppState, OriginPolicy, WebSource, router};
use tower::ServiceExt;

const PORT: u16 = 17380;

/// A data directory under `$TMPDIR` (never `/tmp`: the Makefile points TMPDIR to the home).
fn data_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("oblik-infobase-")
        .tempdir()
        .expect("temporary data directory")
}

use super::app_client::{Client, restart, rpc};

fn start(dir: &std::path::Path) -> Client {
    Client::new(crate::app_client::with_admin(
        open_state(
            build_app(None).expect("app"),
            Layout::new(dir),
            None,
            OriginPolicy::own_origin(PORT),
            PORT,
        )
        .expect("app mode state"),
    ))
}

#[track_caller]
fn result(v: Value) -> Value {
    assert!(v.get("error").is_none(), "unexpected error: {v:#}");
    v["result"].clone()
}

async fn ok(state: &Client, method: &str, params: Value) -> Value {
    result(rpc(state, method, params).await)
}

async fn err(state: &Client, method: &str, params: Value) -> Value {
    let v = rpc(state, method, params).await;
    assert!(v.get("result").is_none(), "{method} must fail: {v:#}");
    v["error"].clone()
}

async fn http(
    state: &AppState,
    req: Request<Body>,
) -> (StatusCode, Vec<u8>, axum::http::HeaderMap) {
    let resp = router(state.clone()).oneshot(req).await.unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = resp
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    (status, bytes, headers)
}

fn post_rpc(body: Value, origin: Option<&str>) -> Request<Body> {
    let mut b = Request::builder()
        .method("POST")
        .uri("/rpc")
        .header("content-type", "application/json");
    if let Some(o) = origin {
        b = b.header("origin", o);
    }
    b.body(Body::from(body.to_string())).unwrap()
}

/// An organization with a valid EDRPOU (14360570) and two posted manual
/// operations: the registered capital paid to the current account (Дт 311 Кт 401 150 000,00)
/// and an administrative expense (Дт 92 Кт 311 1 000,00).
async fn org_with_two_documents(state: &Client) -> Value {
    let org = ok(
        state,
        "catalog.save",
        json!({"type": "organization", "item": {"name": "ТОВ «Тест збереження»", "data": {
            "edrpou": "14360570", "vatPayer": false, "taxSystem": "GENERAL"}}}),
    )
    .await["id"]
        .clone();
    // 311 moves the money register: the entries name the bank account (stage 2)
    let bank = ok(
        state,
        "catalog.save",
        json!({"type": "bank_account", "item": {"name": "Поточний рахунок", "data": {
            "org": org, "iban": "UA933000010000026001000000001", "kind": "CURRENT"}}}),
    )
    .await["id"]
        .clone();
    for (date, entry) in [
        (
            "2026-01-10",
            json!({"dr": "311", "drSub1": bank, "cr": "401", "amount": "150000.00"}),
        ),
        (
            "2026-01-15",
            json!({"dr": "92", "cr": "311", "crSub1": bank, "amount": "1000.00"}),
        ),
    ] {
        ok(
            state,
            "doc.save",
            json!({"doc": {"type": "manual_operation", "org": org, "date": date, "header": {},
                "comment": "Перевірка збереження",
                "tables": {"entries": [entry]}}, "post": true}),
        )
        .await;
    }
    org
}

async fn doc_total(state: &Client) -> i64 {
    ok(state, "doc.list", json!({})).await["total"]
        .as_i64()
        .expect("total")
}

/// The closing debit balance of an account in the trial balance for January 2026.
async fn close_dr(state: &Client, org: &Value, account: &str) -> String {
    let tb = ok(
        state,
        "report.run",
        json!({"code": "trial_balance", "params": {"org": org, "from": "2026-01-01", "to": "2026-01-31"}}),
    )
    .await;
    fn find<'a>(rows: &'a [Value], account: &str) -> Option<&'a Value> {
        rows.iter().find_map(|r| {
            if r["cells"]["account"] == account {
                Some(r)
            } else {
                find(
                    r["children"].as_array().map_or(&[][..], Vec::as_slice),
                    account,
                )
            }
        })
    }
    let row = find(tb["rows"].as_array().expect("rows"), account)
        .unwrap_or_else(|| panic!("account {account} in the trial balance: {tb:#}"));
    row["cells"]["closeDr"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The database registry as the data directory's catalog stores it (through a separate connection,
/// as another process would read it).
fn registry(dir: &std::path::Path) -> Value {
    let catalog =
        server::catalog::Catalog::open_file(&Layout::new(dir).catalog_file()).expect("the catalog");
    serde_json::to_value(catalog.registry().expect("the registry")).expect("JSON")
}

fn backups(dir: &std::path::Path, id: &str) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir.join("backups").join(id))
        .map(|d| {
            d.filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// On first start there is no database: metadata works, and data requests need a login (the
/// database comes from the token).
#[tokio::test]
async fn first_start_has_no_base() {
    let dir = data_dir();
    let state = start(dir.path());
    let list = ok(&state, "infobase.list", json!({})).await;
    assert!(list.get("current").is_none(), "no current base: {list}");
    assert_eq!(list["bases"], json!([]));
    assert_eq!(
        registry(dir.path())["bases"],
        json!([]),
        "no base is created by itself"
    );
    assert!(
        dir.path().join("catalog.db").is_file(),
        "the catalog is made at the first start"
    );
    for sub in ["bases", "backups", "trash", "logs"] {
        assert!(dir.path().join(sub).is_dir(), "{sub}");
    }
    // The client builds its screens before any database exists.
    let types = ok(&state, "meta.documentTypes", json!({})).await;
    assert!(types.as_array().is_some_and(|a| !a.is_empty()) || types.is_object());
    let e = err(&state, "doc.list", json!({})).await;
    assert_eq!(e["code"], 1007);
    assert_eq!(e["data"]["kind"], "NOT_LOGGED_IN");
    // `system.reset` is disabled in app mode even before login (-32601, as the release smoke test
    // checks). The mode is public anyway (`system.info.get`), so the rejection reveals nothing
    // more.
    let e = err(&state, "system.reset", json!({})).await;
    assert_eq!(e["code"], -32601, "{e:#}");
    let info = ok(&state, "system.info.get", json!({})).await;
    assert_eq!(info["mode"], "app");
    assert_eq!(info["baseId"], Value::Null);
    assert_eq!(info["releasesUrl"], json!(server::releases_url()));
    assert_eq!(info["build"], server::BUILD);
    // The server methods are in the OpenRPC document, with their LIVR rules; one document per
    // build, so the modes are data: system.reset exists only in serve, infobase.* only here.
    let discover = ok(&state, "rpc.discover", json!({})).await;
    assert_eq!(
        discover["openrpc"],
        engine::platform::api::openrpc::OPENRPC_VERSION
    );
    let method = |name: &str| {
        engine::platform::api::openrpc::method_object(&discover, name)
            .unwrap_or_else(|| panic!("{name} is discovered"))
            .clone()
    };
    // The server has no current database to switch.
    assert!(
        engine::platform::api::openrpc::method_object(&discover, "infobase.open").is_none(),
        "infobase.open is gone"
    );
    let create = method("infobase.create");
    assert_eq!(create["x-module"], "server");
    assert_eq!(create["x-serverModes"], json!(["APP"]));
    let input = engine::platform::api::openrpc::livr_schema(&create);
    assert!(input["name"].is_array(), "{create:#}");
    assert_eq!(method("system.reset")["x-serverModes"], json!(["SERVE"]));
    // `server.shutdown` exists only in `ledgerd app` (the profile `server` answers -32601)
    assert_eq!(
        method("server.shutdown")["x-serverModes"],
        json!(["DESKTOP"])
    );
    let templates = ok(&state, "infobase.template.list", json!({})).await;
    let trade = &templates.as_array().unwrap()[0];
    assert_eq!(trade["code"], "demo_trade");
    assert_eq!(trade["available"], true);
    assert!(!trade["years"].as_array().unwrap().is_empty());
    // Every unavailable template gives its reason (from the demo module or the server's own list).
    for t in templates.as_array().unwrap() {
        if t["available"] == false {
            assert!(t["reason"].as_str().is_some_and(|r| !r.is_empty()), "{t:#}");
        }
    }
}

/// All field errors of a request at once, as error 1001 with field paths.
#[tokio::test]
async fn create_reports_every_invalid_field() {
    let dir = data_dir();
    let state = start(dir.path());
    let e = err(
        &state,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "  ", "year": "abc"}),
    )
    .await;
    assert_eq!(e["code"], 1001);
    let fields: Vec<&str> = e["data"]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap())
        .collect();
    assert_eq!(fields.len(), 3, "{e:#}");
    for f in ["name", "template", "year"] {
        assert!(fields.contains(&f), "{f}: {e:#}");
    }
    let long = "Б".repeat(101);
    let e = err(
        &state,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": long, "template": "empty"}),
    )
    .await;
    assert_eq!(e["data"]["messages"][0]["field"], "name");
    let e = err(
        &state,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "А", "template": "demo_unknown"}),
    )
    .await;
    assert_eq!(e["data"]["messages"][0]["field"], "template");
    assert!(
        e["message"]
            .as_str()
            .unwrap()
            .contains("недопустиме значення «demo_unknown»"),
        "{e:#}"
    );
    // A template the demo module marks unavailable is rejected with the reason.
    let templates = ok(&state, "infobase.template.list", json!({})).await;
    if let Some(off) = templates
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["available"] == false)
    {
        let e = err(
            &state,
            "infobase.create",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "А", "template": off["code"]}),
        )
        .await;
        assert_eq!(e["data"]["messages"][0]["field"], "template");
        assert!(
            e["message"]
                .as_str()
                .unwrap()
                .contains(off["reason"].as_str().unwrap()),
            "{e:#}"
        );
    }
    // The current year is never offered for a demo.
    let e = err(
        &state,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "А", "template": "demo_trade", "year": 2040}),
    )
    .await;
    assert_eq!(e["data"]["messages"][0]["field"], "year");
    assert_eq!(
        ok(&state, "infobase.list", json!({})).await["bases"],
        json!([])
    );
}

/// Data survives restarts. A reset requires the database name and makes a backup first, and a
/// restore brings the data back.
#[tokio::test]
async fn reset_only_with_confirmation_and_data_survives_restarts() {
    let dir = data_dir();
    let state = start(dir.path());
    let id = ok(
        &state,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Моя тестова ТОВ", "template": "empty"}),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(id.starts_with("moia-testova-tov-"), "{id}");
    let reg = registry(dir.path());
    assert!(reg.get("current").is_none(), "{reg}");
    assert!(reg["bases"][0]["lastOpenedAt"].is_string(), "{reg}");
    assert_eq!(reg["bases"][0]["template"], "empty");
    assert_eq!(reg["bases"][0]["file"], format!("bases/{id}/oblik.db"));
    let org = org_with_two_documents(&state).await;
    assert_eq!(doc_total(&state).await, 2);
    // Дт 311: 150 000,00 − 1 000,00 = 149 000,00.
    assert_eq!(close_dr(&state, &org, "311").await, "149000.00");

    // After a restart the database, documents and balances are the same, and the session survives.
    let state = restart(state, || start(dir.path()));
    let list = ok(&state, "infobase.list", json!({})).await;
    assert_eq!(list["bases"][0]["id"], id.as_str());
    assert_eq!(doc_total(&state).await, 2);
    assert_eq!(close_dr(&state, &org, "311").await, "149000.00");
    let docs = ok(&state, "doc.list", json!({})).await;
    assert!(
        docs["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|d| d["status"] == "POSTED"),
        "{docs:#}"
    );

    // A wrong confirmation changes nothing and makes no backup.
    let copies = backups(dir.path(), &id);
    let e = err(
        &state,
        "infobase.reset",
        json!({"id": id, "confirm": "Моя тестова", "mode": "empty"}),
    )
    .await;
    assert_eq!(e["code"], 1001);
    assert_eq!(e["data"]["messages"][0]["field"], "confirm");
    assert!(
        e["message"]
            .as_str()
            .unwrap()
            .contains("Назва не збігається"),
        "{e:#}"
    );
    assert_eq!(doc_total(&state).await, 2);
    assert_eq!(backups(dir.path(), &id), copies);

    // `system.reset` does not exist in the app mode.
    let e = err(&state, "system.reset", json!({})).await;
    assert_eq!(e["code"], -32601);
    assert_eq!(doc_total(&state).await, 2);

    // Case and surrounding spaces do not matter.
    let reset = ok(
        &state,
        "infobase.reset",
        json!({"id": id, "confirm": "  моя тестова тов ", "mode": "empty"}),
    )
    .await;
    let backup = reset["backup"].as_str().unwrap().to_string();
    assert!(backup.ends_with("_before-reset.db"), "{backup}");
    assert!(backups(dir.path(), &id).contains(&backup));
    // The copy has the two documents.
    let copy =
        rusqlite::Connection::open(dir.path().join("backups").join(&id).join(&backup)).unwrap();
    let n: i64 = copy
        .query_row("SELECT COUNT(*) FROM pri_core_documents", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 2);
    drop(copy);
    // The database is empty, but the chart of accounts and the parameters are present.
    assert_eq!(doc_total(&state).await, 0);
    let orgs = ok(&state, "catalog.list", json!({"type": "organization"})).await;
    assert_eq!(orgs["total"], 0);
    let accounts = ok(&state, "meta.accounts", json!({})).await;
    assert!(
        accounts.as_array().map_or(
            accounts["accounts"].as_array().map_or(0, Vec::len),
            Vec::len
        ) > 0,
        "the chart of accounts stays"
    );

    // A restart does not bring anything back by itself.
    let state = restart(state, || start(dir.path()));
    assert_eq!(doc_total(&state).await, 0);

    // The restore needs the name too, and backs up the current state first.
    let e = err(
        &state,
        "infobase.restore",
        json!({"id": id, "backup": backup, "confirm": "інша"}),
    )
    .await;
    assert_eq!(e["code"], 1001);
    let restored = ok(
        &state,
        "infobase.restore",
        json!({"id": id, "backup": backup, "confirm": "Моя тестова ТОВ"}),
    )
    .await;
    assert!(
        restored["backup"]
            .as_str()
            .unwrap()
            .ends_with("_before-restore.db"),
        "{restored:#}"
    );
    assert_eq!(doc_total(&state).await, 2);
    assert_eq!(close_dr(&state, &org, "311").await, "149000.00");
    let all = ok(&state, "infobase.backup.list", json!({"id": id})).await;
    let reasons: Vec<&str> = all["backups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["reason"].as_str().unwrap())
        .collect();
    assert!(
        reasons.contains(&"before-reset") && reasons.contains(&"before-restore"),
        "{reasons:?}"
    );
    let e = err(
        &state,
        "infobase.restore",
        json!({"id": id, "backup": "../../bases.json", "confirm": "Моя тестова ТОВ"}),
    )
    .await;
    assert_eq!(e["data"]["messages"][0]["field"], "backup");
}

/// A reset logs the event, with its backup, in `pri_core_audit_entries` of the new database.
#[tokio::test]
async fn reset_is_written_to_the_audit_log() {
    let dir = data_dir();
    let state = start(dir.path());
    let id = ok(
        &state,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Аудит", "template": "empty"}),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_string();
    let backup = ok(
        &state,
        "infobase.reset",
        json!({"id": id, "confirm": "аудит", "mode": "empty"}),
    )
    .await["backup"]
        .as_str()
        .unwrap()
        .to_string();
    drop(state);
    let db =
        rusqlite::Connection::open(dir.path().join("bases").join(&id).join("oblik.db")).unwrap();
    let details: String = db
        .query_row(
            "SELECT details FROM pri_core_audit_entries WHERE action = 'RESET' AND entity = 'BASE'
               AND json_extract(details, '$.fromBackup') IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let details: Value = serde_json::from_str(&details).unwrap();
    assert_eq!(details["fromBackup"], backup.as_str());
}

/// DNS rebinding: app mode accepts only its own origin and host.
#[tokio::test]
async fn only_the_own_origin_and_host_are_accepted() {
    let dir = data_dir();
    let state = start(dir.path());
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "infobase.list"});
    let (status, _, _) = http(
        &state,
        post_rpc(body.clone(), Some("http://127.0.0.1:5000")),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _, _) = http(
        &state,
        post_rpc(body.clone(), Some("http://localhost:17381")),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _, _) = http(
        &state,
        post_rpc(body.clone(), Some("http://127.0.0.1:17380")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = http(&state, post_rpc(body.clone(), None)).await;
    assert_eq!(status, StatusCode::OK);
    let req = Request::builder()
        .uri("/health")
        .header("host", "evil.example:17380")
        .body(Body::empty())
        .unwrap();
    let (status, _, _) = http(&state, req).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let req = Request::builder()
        .uri("/health")
        .header("host", "127.0.0.1:17380")
        .body(Body::empty())
        .unwrap();
    let (status, bytes, _) = http(&state, req).await;
    assert_eq!(status, StatusCode::OK);
    let health: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(health["app"], "oblik");
    assert_eq!(health["instanceId"], state.instance_id());
}

/// Several databases: creating one switches nobody, their data stays separate, and rename, copy and
/// delete follow the rules (deletion requires the name, makes a backup and moves the database to
/// the trash).
#[tokio::test]
async fn several_bases_switch_copy_rename_delete() {
    let dir = data_dir();
    let state = start(dir.path());
    let a = ok(
        &state,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "База А", "template": "empty"}),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_string();
    org_with_two_documents(&state).await;
    let out = state
        .dispatch(
            json!({"jsonrpc": "2.0", "id": 1, "method": "infobase.create",
                   "params": {"name": "База Б", "template": "empty",
                              "serverPassword": crate::app_client::ADMIN_PASSWORD}})
            .to_string(),
        )
        .await;
    let b = out.response.unwrap()["result"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    // A new database switches no client, since there is no current database to change.
    assert!(
        out.changes.iter().all(|c| c.entity != "*"),
        "{:?}",
        out.changes
    );
    assert_eq!(doc_total(&state).await, 2, "the client still works in А");
    state.enter(&b).await;
    assert_eq!(doc_total(&state).await, 0, "the new base is empty");

    // A name is unique ignoring case.
    let e = err(
        &state,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "база а", "template": "empty"}),
    )
    .await;
    assert_eq!(e["data"]["messages"][0]["field"], "name");
    let e = err(
        &state,
        "infobase.rename",
        json!({"id": b, "name": "БАЗА А"}),
    )
    .await;
    assert_eq!(e["code"], 1001);
    ok(
        &state,
        "infobase.rename",
        json!({"id": b, "name": "База Б (тест)"}),
    )
    .await;

    // Switching means the client logs in to another database.
    state.enter(&a).await;
    assert_eq!(doc_total(&state).await, 2);
    let info = ok(&state, "system.info.get", json!({})).await;
    assert_eq!(info["baseId"], a.as_str());
    assert_eq!(info["baseName"], "База А");
    assert_eq!(info["dataDirRelativePath"], format!("bases/{a}/oblik.db"));
    let root = dir.path().display().to_string();
    assert!(
        !info.to_string().contains(&root),
        "no absolute path: {info}"
    );

    // A copy of the open database has its documents.
    let c = ok(&state, "infobase.copy", json!({"id": a, "name": "Копія А"})).await["id"]
        .as_str()
        .unwrap()
        .to_string();
    state.enter(&c).await;
    assert_eq!(doc_total(&state).await, 2);
    assert_eq!(registry(dir.path())["bases"].as_array().unwrap().len(), 3);

    // Deletion requires a session in the database and the database's name.
    let e = err(
        &state,
        "infobase.delete",
        json!({"id": a, "confirm": "база а"}),
    )
    .await;
    assert_eq!(e["data"]["kind"], "WRONG_BASE", "{e}");
    state.enter(&a).await;
    let e = err(
        &state,
        "infobase.delete",
        json!({"id": a, "confirm": "Копія А"}),
    )
    .await;
    assert_eq!(e["code"], 1001);
    let del = ok(
        &state,
        "infobase.delete",
        json!({"id": a, "confirm": "база а"}),
    )
    .await;
    let trash = del["trashPath"].as_str().unwrap();
    assert!(trash.starts_with(&format!("trash/{a}-")), "{trash}");
    assert!(dir.path().join(trash).join("oblik.db").is_file());
    assert!(!dir.path().join("bases").join(&a).exists());
    assert!(
        backups(dir.path(), &a)
            .iter()
            .any(|f| f.ends_with("_before-delete.db"))
    );
    let list = ok(&state, "infobase.list", json!({})).await;
    let ids: Vec<&str> = list["bases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["id"].as_str().unwrap())
        .collect();
    assert!(!ids.contains(&a.as_str()));
    let e = err(&state, "auth.user.list", json!({"baseId": a})).await;
    assert_eq!(e["code"], 1004);
    // The registry shows sizes and the time of the last login.
    let copy = list["bases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"] == c.as_str())
        .unwrap()
        .clone();
    assert!(copy.get("current").is_none(), "{copy}");
    assert!(copy["lastOpenedAt"].is_string(), "{copy}");
    assert!(copy["sizeBytes"].as_u64().unwrap() > 0);
    // A manual backup.
    state.enter(&b).await;
    let file = ok(&state, "infobase.backup.create", json!({"id": b})).await["file"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(file.ends_with("_manual.db"), "{file}");
}

/// The help «Користувачі і права», item `users-roles-file`, says that rights guard the data only
/// inside the program: a database file and its backup are plain, unencrypted SQLite, so whoever
/// reads the file reads the books regardless of the rights. An encrypted file (SQLCipher or
/// another) would no longer start with the SQLite header, and the item would have to change.
#[tokio::test]
async fn the_file_of_a_base_and_its_backup_are_not_encrypted() {
    let dir = data_dir();
    let state = start(dir.path());
    let id = ok(
        &state,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Файл без шифру", "template": "empty"}),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_string();
    state.enter(&id).await;
    ok(&state, "infobase.backup.create", json!({"id": id})).await;
    let copies = backups(dir.path(), &id);
    assert!(
        copies.iter().any(|f| f.ends_with("_manual.db")),
        "{copies:?}"
    );
    let files = std::iter::once(dir.path().join("bases").join(&id).join("oblik.db")).chain(
        copies
            .iter()
            .map(|f| dir.path().join("backups").join(&id).join(f)),
    );
    for file in files {
        let bytes = std::fs::read(&file).unwrap();
        assert_eq!(
            bytes.get(..16),
            Some(&b"SQLite format 3\0"[..]),
            "{} is not a plain SQLite file",
            file.display()
        );
    }
}

/// The name the user types becomes the database name, for any template. Several databases from one
/// template get their own ids and directories (a slug of the typed name, never of the template,
/// plus four random digits), and a name already taken is rejected under «name» with «уже є»,
/// ignoring case and spaces.
#[tokio::test]
async fn the_typed_name_names_the_base_whatever_the_template() {
    let dir = data_dir();
    let state = start(dir.path());
    let create = |name: &'static str, template: &'static str| {
        let state = &state;
        async move {
            rpc(
                state,
                "infobase.create",
                json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": name, "template": template}),
            )
            .await
        }
    };
    let demo = result(create("Демо: ТОВ «Приклад Трейд» (торгівля)", "empty").await)["id"]
        .as_str()
        .unwrap()
        .to_string();
    // The same name again, with any template, is rejected on the field and nothing is created.
    for (name, template) in [
        ("Демо: ТОВ «Приклад Трейд» (торгівля)", "empty"),
        ("  демо:  тов «приклад трейд» (ТОРГІВЛЯ) ", "demo_trade"),
    ] {
        let e = create(name, template).await["error"].clone();
        assert_eq!(e["code"], 1001, "{e}");
        assert_eq!(e["data"]["messages"][0]["field"], "name", "{e}");
        let msg = e["data"]["messages"][0]["message"].as_str().unwrap();
        assert!(msg.contains("уже є"), "{msg}");
    }
    assert_eq!(registry(dir.path())["bases"].as_array().unwrap().len(), 1);

    // Three more databases of the same template, created one after another, each under its typed
    // name. Two names with the same slug still get two ids.
    let mut ids = vec![demo];
    for name in ["Друга база", "  Третя база  ", "Друга база!"] {
        let id = result(create(name, "empty").await)["id"]
            .as_str()
            .unwrap()
            .to_string();
        let (slug, hex) = id.rsplit_once('-').unwrap();
        assert_eq!(slug, server::slug::slugify(name), "{id}");
        assert_eq!(hex.len(), 4, "{id}");
        assert!(!ids.contains(&id), "{id} reused");
        ids.push(id);
    }
    let reg = registry(dir.path());
    let names: Vec<&str> = reg["bases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "Демо: ТОВ «Приклад Трейд» (торгівля)",
            "Друга база",
            "Третя база",
            "Друга база!"
        ]
    );
    for id in &ids {
        assert!(
            dir.path().join("bases").join(id).join("oblik.db").is_file(),
            "{id}"
        );
    }
    assert!(reg.get("current").is_none(), "{reg}");
    assert!(
        reg["bases"]
            .as_array()
            .unwrap()
            .iter()
            .all(|b| b["lastOpenedAt"].is_string()),
        "a creation counts as an opening: {reg}"
    );
}

/// A database from a newer program version (with a migration this binary does not know) is not
/// opened: the file is left untouched and another database can be used.
#[tokio::test]
async fn a_base_of_a_newer_version_is_refused() {
    let dir = data_dir();
    let state = start(dir.path());
    let id = ok(
        &state,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Нова версія", "template": "empty"}),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_string();
    drop(state);
    let file = dir.path().join("bases").join(&id).join("oblik.db");
    {
        let db = rusqlite::Connection::open(&file).unwrap();
        db.execute(
            "INSERT INTO sys_core_migrations(id) VALUES ('zz_999_from_the_future')",
            [],
        )
        .unwrap();
    }
    let size = std::fs::metadata(&file).unwrap().len();
    let state = start(dir.path());
    // Not opened at start-up; the list still shows it, the login screen tells why.
    let list = ok(&state, "infobase.list", json!({})).await;
    assert_eq!(list["bases"][0]["id"], id.as_str());
    let e = err(&state, "auth.user.list", json!({"baseId": id})).await;
    assert_eq!(e["code"], 1006);
    let msg = e["message"].as_str().unwrap();
    assert!(msg.contains("новішою версією"), "{msg}");
    assert!(msg.contains("zz_999_from_the_future"), "{msg}");
    drop(state);
    let db = rusqlite::Connection::open(&file).unwrap();
    let n: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM sys_core_migrations WHERE id = 'zz_999_from_the_future'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 1);
    assert!(std::fs::metadata(&file).unwrap().len() >= size);
}

/// A database in an older data format (`PRAGMA user_version` below `store::FORMAT_EPOCH`; release
/// 0.4.0 renamed the enum values) is rejected on open and left unchanged. No migration converts it:
/// the user creates a new database.
#[tokio::test]
async fn a_base_of_an_older_format_is_refused_and_left_unchanged() {
    let dir = data_dir();
    let state = start(dir.path());
    let id = ok(
        &state,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Старий формат", "template": "empty"}),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_string();
    drop(state);
    let file = dir.path().join("bases").join(&id).join("oblik.db");
    {
        let db = rusqlite::Connection::open(&file).unwrap();
        let applied: i64 = db
            .query_row("SELECT COUNT(*) FROM sys_core_migrations", [], |r| r.get(0))
            .unwrap();
        assert!(applied > 0, "a created base has applied migrations");
        db.execute_batch("PRAGMA user_version = 0").unwrap();
    }
    let before = std::fs::read(&file).unwrap();
    let state = start(dir.path());
    // Not opened at start-up; the list still shows it.
    let list = ok(&state, "infobase.list", json!({})).await;
    assert!(
        list["bases"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["id"] == id.as_str()),
        "{list}"
    );
    let e = err(&state, "auth.user.list", json!({"baseId": id})).await;
    assert_eq!(e["code"], 1006);
    let msg = e["message"].as_str().unwrap();
    assert!(msg.contains("Створіть нову базу"), "{msg}");
    assert!(msg.contains("Старий формат"), "{msg}");
    drop(state);
    assert_eq!(
        std::fs::read(&file).unwrap(),
        before,
        "the refused base is not changed"
    );
    let db = rusqlite::Connection::open(&file).unwrap();
    let epoch: i64 = db
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(epoch, 0);
    assert!(
        !backups(dir.path(), &id)
            .iter()
            .any(|f| f.contains("_before-upgrade-")),
        "no upgrade backup for a refused base"
    );
}

/// For a database of an older epoch, built by migrations this build does not know (an epoch 7
/// database opened by the build with the epoch 8 base schema, whose migration ids are new), the
/// epoch is checked first, so the list and the login screen say «створіть нову базу», not «створено
/// новішою версією», and the file is left unchanged.
#[tokio::test]
async fn an_older_base_with_other_migration_ids_is_told_to_make_a_new_base() {
    let dir = data_dir();
    let state = start(dir.path());
    let id = ok(
        &state,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Попередня епоха", "template": "empty"}),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_string();
    drop(state);
    let file = dir.path().join("bases").join(&id).join("oblik.db");
    {
        let db = rusqlite::Connection::open(&file).unwrap();
        db.execute(
            "INSERT INTO sys_core_migrations(id) VALUES ('engine_001_core_of_an_older_epoch')",
            [],
        )
        .unwrap();
        db.execute_batch(&format!(
            "PRAGMA user_version = {}",
            store::FORMAT_EPOCH - 1
        ))
        .unwrap();
    }
    let before = std::fs::read(&file).unwrap();
    let state = start(dir.path());
    let e = err(&state, "auth.user.list", json!({"baseId": id})).await;
    assert_eq!(e["code"], 1006);
    let msg = e["message"].as_str().unwrap();
    assert!(msg.contains("Створіть нову базу"), "{msg}");
    assert!(!msg.contains("новішою версією"), "{msg}");
    drop(state);
    assert_eq!(
        std::fs::read(&file).unwrap(),
        before,
        "the refused base is not changed"
    );
}

/// A database whose format epoch is newer than the build's (made by a later release and opened by
/// this one from the shared data directory) is rejected because of its epoch, even with migrations
/// this build knows: «базу створено новішою версією програми (формат N)», not «створіть нову базу».
/// The file is left unchanged.
#[tokio::test]
async fn a_base_of_a_newer_format_is_refused_and_left_unchanged() {
    let dir = data_dir();
    let state = start(dir.path());
    let id = ok(
        &state,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Новіший формат", "template": "empty"}),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_string();
    drop(state);
    let file = dir.path().join("bases").join(&id).join("oblik.db");
    let newer = store::FORMAT_EPOCH + 1;
    {
        let db = rusqlite::Connection::open(&file).unwrap();
        db.execute_batch(&format!("PRAGMA user_version = {newer}"))
            .unwrap();
    }
    let before = std::fs::read(&file).unwrap();
    let state = start(dir.path());
    let e = err(&state, "auth.user.list", json!({"baseId": id})).await;
    assert_eq!(e["code"], 1006);
    let msg = e["message"].as_str().unwrap();
    assert!(
        msg.contains(&format!(
            "Базу створено новішою версією програми (формат {newer}"
        )),
        "{msg}"
    );
    assert!(msg.contains("Новіший формат"), "{msg}");
    assert!(!msg.contains("Створіть нову базу"), "{msg}");
    drop(state);
    assert_eq!(
        std::fs::read(&file).unwrap(),
        before,
        "the refused base is not changed"
    );
    assert!(
        !backups(dir.path(), &id)
            .iter()
            .any(|f| f.contains("_before-upgrade-")),
        "no upgrade backup for a refused base"
    );
}

/// A database of this format epoch made by an earlier test build, before the epoch's format was
/// frozen (0.22.0 databases: migration ids this build knows, but no `sys_core_modules` and a
/// different revision). Its tables are compared with those its migrations create in this build
/// (`App::schema_drift`), and the database is rejected with a user-facing message containing no
/// SQLite error, before anything is written. There is no background upgrade and no «перед
/// оновленням» copy, and the file is left unchanged (no migrations within the epoch until the
/// freeze).
#[tokio::test]
async fn a_base_of_an_earlier_test_build_of_the_epoch_is_refused_and_left_unchanged() {
    let dir = data_dir();
    let state = start(dir.path());
    let id = ok(
        &state,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Тестова збірка", "template": "empty"}),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_string();
    drop(state);
    let file = dir.path().join("bases").join(&id).join("oblik.db");
    {
        // Simulates what an earlier build of the epoch left behind: a table its base migration did
        // not create yet, and its own revision (here none, as after `derived clear`).
        let db = rusqlite::Connection::open(&file).unwrap();
        db.execute_batch(
            "DROP TABLE sys_core_modules;
             DELETE FROM sys_core_base_meta WHERE key = 'revision';",
        )
        .unwrap();
    }
    let before = std::fs::read(&file).unwrap();
    let state = start(dir.path());
    let e = err(&state, "auth.user.list", json!({"baseId": id})).await;
    assert_eq!(e["code"], 1006, "{e}");
    let msg = e["message"].as_str().unwrap();
    assert!(msg.contains("«Тестова збірка»"), "{msg}");
    assert!(
        msg.contains("Базу створено попередньою тестовою версією програми"),
        "{msg}"
    );
    assert!(msg.contains("Дані в базі не змінено"), "{msg}");
    assert!(msg.contains("Створіть нову базу"), "{msg}");
    // The technical cause is for the journal of the server only.
    for technical in ["sys_core_modules", "no such table", "схеми", "оновити"] {
        assert!(!msg.contains(technical), "{technical}: {msg}");
    }
    // A second open gives the same answer.
    let again = err(&state, "auth.user.list", json!({"baseId": id})).await;
    assert_eq!(again["message"], e["message"]);
    drop(state);
    assert_eq!(
        std::fs::read(&file).unwrap(),
        before,
        "the refused base is not changed"
    );
    assert!(
        !backups(dir.path(), &id)
            .iter()
            .any(|f| f.contains("_before-upgrade-")),
        "no upgrade backup for a refused base"
    );
}

/// A database created before a new migration existed gets a `before-upgrade` backup before the
/// migration runs.
#[tokio::test]
async fn an_upgrade_is_preceded_by_a_backup() {
    struct Extra;
    impl engine::Module for Extra {
        fn manifest(&self) -> engine::Manifest {
            engine::Manifest::new("fprobe", "fprobe")
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
        }
        fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
            const TABLES: &[engine::storage::Table] =
                &[engine::table! { tier: Primary, owner: fprobe, entity: upgrade_probes }];
            const MIGRATIONS: &[engine::Migration] = &[engine::Migration::new(
                "fprobe_e9_001",
                "CREATE TABLE pri_fprobe_upgrade_probes(x INTEGER);",
            )];
            m.tables(TABLES);
            m.migrations(MIGRATIONS);
        }
    }
    let dir = data_dir();
    let state = start(dir.path());
    let id = ok(
        &state,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Оновлення", "template": "empty"}),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_string();
    drop(state);
    // The «new version» has the same modules and one extra migration.
    let newer = crate::app_builder().module(Extra).build().unwrap();
    let state = crate::app_client::with_admin(
        open_state(
            newer,
            Layout::new(dir.path()),
            None,
            OriginPolicy::own_origin(PORT),
            PORT,
        )
        .unwrap(),
    );
    // The first request to the database opens (and upgrades) it.
    let users = state
        .dispatch(
            json!({"jsonrpc": "2.0", "id": 1, "method": "auth.user.list",
                   "params": {"baseId": id}})
            .to_string(),
        )
        .await
        .response
        .unwrap();
    assert!(users.get("result").is_some(), "{users}");
    let copies = backups(dir.path(), &id);
    assert!(
        copies.iter().any(|f| f.contains("_before-upgrade-")),
        "{copies:?}"
    );
    drop(state);
    // Back on the older binary, the database now has an unknown migration and is rejected.
    let state = start(dir.path());
    let e = err(&state, "auth.user.list", json!({"baseId": id})).await;
    assert!(
        e["message"].as_str().unwrap().contains("новішою версією"),
        "{e}"
    );
}

/// The help «Можливості програми» and the web client are served by the same port.
#[tokio::test]
async fn help_and_web_client_are_served() {
    let dir = data_dir();
    let web = data_dir();
    std::fs::write(web.path().join("index.html"), "<!doctype html><p>Облік</p>").unwrap();
    std::fs::create_dir_all(web.path().join("canvaskit")).unwrap();
    std::fs::write(web.path().join("canvaskit/canvaskit.wasm"), b"\0asm").unwrap();
    let state = start(dir.path()).with_web_source(WebSource::Dir(web.path().to_path_buf()));
    let get = |uri: &str| Request::builder().uri(uri).body(Body::empty()).unwrap();

    let (status, bytes, headers) = http(&state, get("/")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["cache-control"], "no-cache");
    assert!(String::from_utf8(bytes).unwrap().contains("Облік"));
    let (status, _, headers) = http(&state, get("/canvaskit/canvaskit.wasm")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["content-type"], "application/wasm");
    let (status, _, _) = http(&state, get("/missing.js")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = http(&state, get("/../Cargo.toml")).await;
    assert_ne!(status, StatusCode::OK);

    let (status, bytes, _) = http(&state, get("/help/index.json")).await;
    assert_eq!(status, StatusCode::OK);
    let index: Value = serde_json::from_slice(&bytes).unwrap();
    let admin = index
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "admin")
        .expect("19-admin.md is in the index")
        .clone();
    assert_eq!(admin["file"], "19-admin.md");
    let headings: Vec<&str> = admin["headings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["text"].as_str().unwrap())
        .collect();
    assert!(
        headings.contains(&"Як перевірити результат"),
        "{headings:?}"
    );
    // Pages listed in index.yaml but not written yet are «planned».
    assert!(
        index
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["status"].is_string())
    );
    let (status, bytes, headers) = http(&state, get("/help/admin.md")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["content-type"], "text/markdown; charset=utf-8");
    assert!(
        String::from_utf8(bytes)
            .unwrap()
            .contains("## Обмеження і спрощення")
    );
    let (status, _, _) = http(&state, get("/help/nope.md")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // The search synonyms are the file of engine/docs/help (404 while it is not written).
    let (status, _, headers) = http(&state, get("/help/synonyms.yaml")).await;
    match server::help::synonyms() {
        Some(_) => {
            assert_eq!(status, StatusCode::OK);
            assert_eq!(headers["content-type"], "text/yaml; charset=utf-8");
        }
        None => assert_eq!(status, StatusCode::NOT_FOUND),
    }

    // Without a client the root explains how to get one.
    let state = start(dir.path()).with_web_source(WebSource::Dir(dir.path().join("none")));
    let (status, bytes, _) = http(&state, get("/")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        String::from_utf8(bytes)
            .unwrap()
            .contains("Веб-клієнт не вбудовано")
    );
}

/// Golden: the trading company's demo database for 2025 survives a restart.
#[tokio::test]
async fn demo_trade_base_for_2025_survives_a_restart() {
    let dir = data_dir();
    let state = start(dir.path());
    let id = ok(
        &state,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Демо: ТОВ «Приклад Трейд» (торгівля)", "template": "demo_trade", "year": 2025}),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (slug, hex) = id.rsplit_once('-').unwrap();
    assert_eq!(slug, "demo-tov-pryklad-treid-torhivlia");
    assert!(
        hex.len() == 4 && hex.bytes().all(|b| b.is_ascii_hexdigit()),
        "{id}"
    );
    let reg = registry(dir.path());
    assert_eq!(reg["bases"].as_array().unwrap().len(), 1);
    assert_eq!(reg["bases"][0]["template"], "demo_trade");
    assert_eq!(reg["bases"][0]["templateYear"], 2025);
    assert!(
        dir.path()
            .join("bases")
            .join(&id)
            .join("oblik.db")
            .is_file()
    );
    let total = doc_total(&state).await;
    // 341; the tea returned to «Солодкий світ» on 3 September gets the supplier's adjustment and
    // the tax invoice on the advance (+2); sick pay from the 6th day is accrued by the employer at
    // the expense of the Pension Fund, which funds it on the заява-розрахунок, with the bank
    // receipt Дт 311 Кт 378 of 24 November (ст. 26 Закону № 1105-XIV: +1); the year's staffing
    // table, approved on the day of the opening balances (+1); January wages are paid by a «Виплата
    // зарплати» on 5 February, and the four transfers of the bank statement are recognized as
    // already entered instead of four «Списання з банківського рахунку» (+1 − 4). The car in the
    // opening balances on 31.12.2024 comes with 264 000,00 of accumulated depreciation (33 months;
    // the plan gives 21 × 8 000,00 = 168 000,00). That is a historical fact; 2025 is depreciated by
    // 8 000,00 a month, and the sale of 20 October for 200 000,00 is not below the residual value
    // (480 000 − 264 000 − 9 × 8 000 = 144 000,00), so there is no tax invoice of type 15 for the
    // minimum base: −1 (with depreciation stalled until the plan reached 264 000,00, the sale would
    // be below a residual value of 216 000,00). The June sugar shortage beyond the norms has its
    // consolidated tax invoice of type 13 (п. 198.5 ПКУ: +1); the opening vacation balances on the
    // day of the opening balances (+1); the HR officer keeps the military registration of the
    // employees (Порядок № 1487): the notice of the driver's hire to the ТЦК on 9 February (абз. 5
    // п. 34) and, in October, the internal check of the lists and the reconciliation with the ТЦК
    // (абз. 13 п. 34): +3
    assert_eq!(
        total, 346,
        "demo.seed of the trading company has 346 documents"
    );
    let org =
        ok(&state, "catalog.list", json!({"type": "organization"})).await["items"][0]["id"].clone();
    let status = ok(
        &state,
        "closing.month.list",
        json!({"org": org, "year": 2025}),
    )
    .await;
    let closed = |s: &Value| {
        s["months"]
            .as_array()
            .map(|m| m.iter().filter(|m| m["status"] == "CLOSED").count())
            .unwrap_or(0)
    };
    assert_eq!(closed(&status), 12, "{status:#}");
    // The client opens on December of the demo year with its organization.
    let prefs = ok(&state, "ui.prefs.get", json!({})).await["values"].clone();
    assert_eq!(prefs["workingPeriod"], "2025-12", "{prefs:#}");
    assert_eq!(prefs["selectedOrg"], org);

    let state = restart(state, || start(dir.path()));
    assert_eq!(
        ok(&state, "infobase.list", json!({})).await["bases"][0]["id"],
        id.as_str()
    );
    assert_eq!(doc_total(&state).await, total);
    let again = ok(
        &state,
        "closing.month.list",
        json!({"org": org, "year": 2025}),
    )
    .await;
    assert_eq!(again, status);
    let prefs = ok(&state, "ui.prefs.get", json!({})).await["values"].clone();
    assert_eq!(prefs["workingPeriod"], "2025-12");
    assert_eq!(prefs["selectedOrg"], org);
}

/// Without reference data packs (a build from the code, with no pack next to it), a demo database
/// is rejected before anything is created, with what to do; once a pack is there, the same server
/// creates it.
#[tokio::test]
async fn a_demo_base_without_reference_data_is_refused_before_it_is_begun() {
    use engine::platform::reference::PackStore;
    let dir = data_dir();
    let state = start(dir.path());
    // The server read its places at the start (a build of the tests falls back to the test pack).
    state
        .app()
        .set_reference_packs(std::sync::Arc::new(PackStore::empty()));
    let templates = ok(&state, "infobase.template.list", json!({})).await;
    let codes: Vec<String> = templates
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            assert_eq!(t["available"], false, "{t:#}");
            let why = t["reason"].as_str().unwrap();
            assert!(
                why.starts_with("Для демо-бази потрібні довідкові дані")
                    && why.contains(".oblikdata"),
                "{why}"
            );
            t["code"].as_str().unwrap().to_string()
        })
        .collect();
    assert_eq!(codes.len(), 5);
    let create = |params: Value| {
        let mut all = json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Демо"});
        all.as_object_mut()
            .unwrap()
            .extend(params.as_object().unwrap().clone());
        all
    };
    for code in &codes {
        for params in [
            json!({"template": code}),
            json!({"template": code, "volume": "SMOKE", "through": "2026-01"}),
        ] {
            let e = err(&state, "infobase.create", create(params)).await;
            let m = &e["data"]["messages"][0];
            assert_eq!(
                (e["code"].clone(), m["field"].clone()),
                (json!(1001), json!("template"))
            );
            assert!(
                m["message"]
                    .as_str()
                    .unwrap()
                    .starts_with("Для демо-бази потрібні довідкові дані"),
                "{code}: {e:#}"
            );
        }
    }
    let left = std::fs::read_dir(dir.path().join("bases")).map_or(0, Iterator::count);
    assert_eq!(left, 0, "nothing is begun: no folder of a base");

    // An empty database needs no pack; resetting it to a demo company is rejected and leaves the
    // database untouched.
    let id = ok(
        &state,
        "infobase.create",
        create(json!({"template": "empty"})),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_string();
    state.enter(&id).await;
    let e = err(
        &state,
        "infobase.reset",
        json!({"id": id, "confirm": "Демо", "mode": "template", "template": "demo_fop3"}),
    )
    .await;
    assert_eq!(e["data"]["messages"][0]["field"], "template", "{e:#}");
    let copies = ok(&state, "infobase.backup.list", json!({"id": id})).await;
    assert!(
        !copies.to_string().contains("before"),
        "no copy was made for the reset: {copies:#}"
    );

    // The pack is provided (as «Завантажити пакет з файлу» does) without restarting the server.
    state.app().set_reference_packs(PackStore::test());
    let templates = ok(&state, "infobase.template.list", json!({})).await;
    assert!(
        templates
            .as_array()
            .unwrap()
            .iter()
            .all(|t| t["available"] == true)
    );
    let mut params = create(json!({"template": "demo_fop3", "year": 2025, "through": "2025-01"}));
    params["name"] = json!("Демо ФОП");
    ok(&state, "infobase.create", params).await;
}
