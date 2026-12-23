//! HTTP transport of `ledgerd` (there is no WebSocket: `there_is_no_websocket`).

use crate::build_app;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use server::{AppState, open_db, router};
use tower::ServiceExt;

fn state() -> AppState {
    let app = build_app(Some(":memory:")).expect("app");
    let conn = app.open_in_memory().expect("db");
    crate::app_client::with_admin(AppState::new(app, conn))
}

async fn post_rpc(state: &AppState, body: &str) -> (StatusCode, Option<Value>) {
    let resp = router(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/rpc")
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let v = if bytes.is_empty() {
        None
    } else {
        Some(serde_json::from_slice(&bytes).unwrap())
    };
    (status, v)
}

#[tokio::test]
async fn health_reports_version() {
    let resp = router(state())
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let v: Value =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(v["status"], "ok");
    assert_eq!(v["version"], env!("CARGO_PKG_VERSION"));
}

/// Every response (API, help, client pages, rejections) forbids framing by another site and type
/// sniffing.
#[tokio::test]
async fn every_answer_forbids_frames_and_sniffing() {
    let state = state();
    for (method, uri, body) in [
        ("GET", "/health", ""),
        (
            "POST",
            "/rpc",
            r#"{"jsonrpc":"2.0","id":1,"method":"rpc.discover"}"#,
        ),
        ("GET", "/help/index.json", ""),
        ("GET", "/", ""),
        ("GET", "/no-such-file.js", ""),
    ] {
        let resp = router(state.clone())
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(uri)
                    .header("content-type", "application/json")
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        let h = resp.headers();
        assert_eq!(h["x-frame-options"], "DENY", "{uri}");
        assert_eq!(
            h["content-security-policy"], "frame-ancestors 'none'",
            "{uri}"
        );
        assert_eq!(h["x-content-type-options"], "nosniff", "{uri}");
    }
}

/// `/health` answers without a login. When a step of a repost exceeds its class budget, its most
/// expensive document (kind, date and id, which are database data) is named only in the server log.
/// `/health` reports the method, the class and the times, and, for a part of a demo template, its
/// label (the program's own); here there is none.
#[tokio::test]
async fn health_names_no_data_of_a_base_after_a_step_over_its_budget() {
    use engine::platform::steps::{Unit, holds};
    use std::time::Duration;
    let doc = engine::prelude::Id::new().to_string();
    // The unit as the repost names it (`WriteCtx::repost`, `steps::note_unit`).
    let unit = Unit {
        label: format!("«Нарахування зарплати» від 2026-01-31 ({doc})"),
        part: None,
        took: Duration::from_millis(2_500),
    };
    let step = engine::usecase::Hold::Step;
    assert!(holds::note_step(
        "doc.repost",
        step,
        Duration::from_secs(9),
        Some(&unit)
    ));
    let resp = router(state())
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let text = String::from_utf8(
        resp.into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec(),
    )
    .unwrap();
    for data in [doc.as_str(), "2026-01-31", "Нарахування"] {
        assert!(!text.contains(data), "{data} in /health: {text}");
    }
    let v: Value = serde_json::from_str(&text).unwrap();
    let over = &v["service"]["holds"]["lastOver"];
    let mut keys: Vec<&str> = over
        .as_object()
        .unwrap_or_else(|| panic!("{over:#}"))
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["budgetMs", "hold", "method", "ms", "part", "unitMs"],
        "{over:#}"
    );
    assert_eq!(over["method"], "doc.repost", "{over:#}");
    assert_eq!(over["part"], Value::Null, "{over:#}");
}

#[tokio::test]
async fn rpc_single_batch_and_notification() {
    let s = state();
    let (status, v) = post_rpc(&s, r#"{"jsonrpc":"2.0","method":"system.info.get","id":1}"#).await;
    assert_eq!(status, StatusCode::OK);
    let v = v.unwrap();
    let modules: Vec<&str> = v["result"]["modules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["code"].as_str().unwrap())
        .collect();
    assert_eq!(
        modules,
        vec![
            "engine",
            "print",
            "regforms",
            "trade",
            "inventory",
            "production",
            "retail",
            "cash",
            "vat",
            "assets",
            "payroll",
            "fop",
            "finance",
            "localtax",
            "fuel",
            "consignment",
            "statements",
            "closing",
            "demo",
            "migration"
        ]
    );
    let (_, v) = post_rpc(
        &s,
        r#"[{"jsonrpc":"2.0","method":"meta.documentTypes","id":1},{"jsonrpc":"2.0","method":"catalog.list","params":{"type":"organization"},"id":2}]"#,
    )
    .await;
    let v = v.unwrap();
    assert_eq!(v[0]["id"], 1);
    assert!(
        v[0]["result"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "opening_balance")
    );
    assert_eq!(v[1]["result"]["total"], 0);
    let (status, v) = post_rpc(&s, r#"{"jsonrpc":"2.0","method":"system.info.get"}"#).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(v.is_none());
    let (status, v) = post_rpc(&s, "garbage").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v.unwrap()["error"]["code"], -32700);
}

/// The client's «Про програму»: the version, build, data format and new-versions page come from
/// `system.info.get`, so the address can change without rebuilding the client. The build sets the
/// new-versions page and the report repositories. The open build (a test build is one,
/// `bug_report::github` `test_builds_carry_no_tokens`) names none: no link to releases and no
/// report repositories of its own, only the public issues page.
#[tokio::test]
async fn system_info_reports_the_program_and_the_releases_page() {
    let s = state();
    let (_, v) = post_rpc(&s, r#"{"jsonrpc":"2.0","method":"system.info.get","id":1}"#).await;
    let info = &v.unwrap()["result"];
    assert_eq!(info["releasesUrl"], json!(server::releases_url()));
    assert_eq!(info["releasesUrl"], Value::Null, "the open build");
    assert_eq!(info["bugReports"], false, "{info}");
    assert_eq!(info["issuesUrl"], server::PUBLIC_ISSUES_URL);
    assert_eq!(info["appVersion"], env!("CARGO_PKG_VERSION"));
    assert_eq!(info["build"], server::BUILD);
    assert_eq!(info["formatEpoch"], store::FORMAT_EPOCH);
}

async fn preflight(state: &AppState, origin: &str) -> axum::response::Response {
    router(state.clone())
        .oneshot(
            Request::builder()
                .method("OPTIONS")
                .uri("/rpc")
                .header("origin", origin)
                .header("access-control-request-method", "POST")
                .header("access-control-request-headers", "content-type")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap()
}

async fn post_from(
    state: &AppState,
    origin: Option<&str>,
    content_type: &str,
    body: &str,
) -> (StatusCode, Value) {
    let mut req = Request::builder()
        .method("POST")
        .uri("/rpc")
        .header("content-type", content_type);
    if let Some(o) = origin {
        req = req.header("origin", o);
    }
    let resp = router(state.clone())
        .oneshot(req.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn cors_answers_only_local_and_configured_origins() {
    let s = state();
    let resp = preflight(&s, "http://localhost:5000").await;
    assert!(resp.status().is_success());
    assert_eq!(
        resp.headers()["access-control-allow-origin"],
        "http://localhost:5000"
    );
    let resp = preflight(&s, "https://evil.example").await;
    assert!(resp.headers().get("access-control-allow-origin").is_none());
    // a configured origin
    let app = build_app(Some(":memory:")).expect("app");
    let conn = app.open_in_memory().expect("db");
    let s = AppState::with_origins(
        app,
        conn,
        server::OriginPolicy::with_origins(["https://books.example.com"]),
    );
    let resp = preflight(&s, "https://books.example.com").await;
    assert_eq!(
        resp.headers()["access-control-allow-origin"],
        "https://books.example.com"
    );
}

#[tokio::test]
async fn foreign_pages_cannot_call_rpc() {
    let s = state();
    let info = r#"{"jsonrpc":"2.0","method":"system.info.get","id":1}"#;
    // A foreign origin is rejected before the dispatcher.
    let (status, v) = post_from(&s, Some("https://evil.example"), "application/json", info).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(v["error"]["code"], -32600);
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("--allow-origin")
    );
    // A "simple" cross-site request (text/plain, no preflight) cannot reset the books.
    let reset = r#"{"jsonrpc":"2.0","method":"system.reset","id":1}"#;
    let (status, v) = post_from(&s, None, "text/plain", reset).await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("application/json")
    );
    // Local pages and clients without Origin work.
    let (status, v) = post_from(
        &s,
        Some("http://127.0.0.1:5000"),
        "application/json; charset=utf-8",
        info,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(v["result"]["version"].is_string());
    let (status, _) = post_from(&s, None, "application/json", info).await;
    assert_eq!(status, StatusCode::OK);
}

/// There is no WebSocket (`st-ws-off`): `GET /ws`, an upgrade too, is an unknown address of the web
/// client, and the OpenRPC document names neither a socket nor `auth.attach` nor `notify.*`.
#[tokio::test]
async fn there_is_no_websocket() {
    let s = state();
    let resp = router(s.clone())
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/ws")
                .header("connection", "upgrade")
                .header("upgrade", "websocket")
                .header("sec-websocket-version", "13")
                .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);

    let (_, v) = post_rpc(&s, r#"{"jsonrpc":"2.0","method":"rpc.discover","id":1}"#).await;
    let doc = &v.unwrap()["result"];
    assert!(doc.get("x-notifications").is_none());
    let servers: Vec<&str> = doc["servers"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|s| s["url"].as_str())
        .collect();
    assert!(servers.iter().all(|u| u.starts_with("http")), "{servers:?}");
    let names: Vec<&str> = doc["methods"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["name"].as_str())
        .collect();
    assert!(names.contains(&"changes.since"));
    assert!(
        !names
            .iter()
            .any(|n| *n == "auth.attach" || n.starts_with("notify.")),
        "{names:?}"
    );
    let text = doc.to_string();
    assert!(!text.contains("/ws"), "the document names a socket");
}

/// The database's change feed carries what `notify.changed` reports: a change made over HTTP is in
/// the next `changes.since`, with its author («Система» for a request without a session).
#[tokio::test]
async fn a_change_over_http_is_in_the_feed() {
    let s = state();
    let poll = |cursor: Option<i64>| {
        let mut params = json!({});
        if let Some(c) = cursor {
            params["cursor"] = json!(c);
        }
        json!({"jsonrpc": "2.0", "method": "changes.since", "id": 2, "params": params}).to_string()
    };
    let (_, v) = post_rpc(&s, &poll(None)).await;
    let first = v.unwrap()["result"].clone();
    assert_eq!(first["changes"], json!([]));
    let (_, v) = post_rpc(
        &s,
        &json!({"jsonrpc": "2.0", "method": "catalog.save", "id": 1,
                "params": {"type": "counterparty", "item": {"name": "Альфа", "data": {"kind": "LEGAL"}}}})
        .to_string(),
    )
    .await;
    let id = v.unwrap()["result"]["id"].clone();
    let (_, v) = post_rpc(&s, &poll(first["cursor"].as_i64())).await;
    let next = v.unwrap()["result"].clone();
    let change = next["changes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == id)
        .cloned()
        .unwrap_or_else(|| panic!("the change of {id} is not in the feed: {next}"));
    assert_eq!(
        (&change["entity"], &change["action"]),
        (&json!("CATALOG"), &json!("SAVED"))
    );
    assert_eq!(change["by"]["name"], "Система");
    assert!(next["cursor"].as_i64() > first["cursor"].as_i64());
}

#[test]
fn file_database_is_created_and_reopened() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested").join("ledger.db");
    let app = build_app(Some(&path.display().to_string())).unwrap();
    {
        let mut conn = open_db(&app, &path).unwrap();
        let v = server::call_once(&app, &mut conn, "catalog.list", json!({"type": "currency"}))
            .unwrap();
        assert_eq!(v["total"], 3);
        server::call_once(
            &app,
            &mut conn,
            "catalog.save",
            json!({"type": "organization", "item": {"name": "ТОВ", "data": {"edrpou": "12345678"}}}),
        )
        .unwrap();
    }
    // Reopening does not seed twice and keeps data.
    let mut conn = open_db(&app, &path).unwrap();
    let v =
        server::call_once(&app, &mut conn, "catalog.list", json!({"type": "currency"})).unwrap();
    assert_eq!(v["total"], 3);
    let v = server::call_once(
        &app,
        &mut conn,
        "catalog.list",
        json!({"type": "organization"}),
    )
    .unwrap();
    assert_eq!(v["total"], 1);
    let info = server::call_once(&app, &mut conn, "system.info.get", json!({})).unwrap();
    assert_eq!(info["dbPath"], path.display().to_string());
}
