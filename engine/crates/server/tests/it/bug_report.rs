//! `bug.report` against a fake site backend (the builds for download: `relay`) and a fake GitHub (a
//! server of the team): the uploads to the attachment repository, the issue and its body, the
//! labels, the truncation of the body, the outbox without a token or without GitHub and its retry,
//! the validation messages, the tokens that never appear in any output, and the session mutex
//! released during the delivery.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::build_app;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{post, put};
use base64::Engine as _;
use serde_json::{Value, json};
use server::bug_report::{GithubConfig, Reporter};
use server::{AppState, AuthMode};

const ISSUES_TOKEN: &str = "ghp_ISSUES_SECRET_1234567890";
const FILES_TOKEN: &str = "github_pat_FILES_SECRET_0987654321";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDRfake-image";

/// A request the fake GitHub received.
#[derive(Debug, Clone)]
struct Seen {
    method: &'static str,
    path: String,
    auth: String,
    body: Value,
}

#[derive(Default)]
struct Fake {
    seen: Vec<Seen>,
    files: Vec<String>,
    issues: u64,
    /// The next issue creations that fail with 502.
    fail_issues: usize,
    /// GitHub refuses bodies longer than this (characters).
    body_limit: Option<usize>,
    /// The issue creation waits until the test lets it go (the mutex test).
    issue_hold: Option<Arc<tokio::sync::Notify>>,
    /// Every request gets a 401 response (a revoked token).
    unauthorized: bool,
}

#[derive(Clone)]
struct Github {
    url: String,
    state: Arc<Mutex<Fake>>,
}

impl Github {
    fn seen(&self) -> Vec<Seen> {
        self.state.lock().unwrap().seen.clone()
    }

    fn puts(&self) -> Vec<Seen> {
        self.seen()
            .into_iter()
            .filter(|s| s.method == "PUT")
            .collect()
    }

    fn issues(&self) -> Vec<Seen> {
        self.seen()
            .into_iter()
            .filter(|s| s.method == "POST")
            .collect()
    }

    fn set(&self, f: impl FnOnce(&mut Fake)) {
        f(&mut self.state.lock().unwrap());
    }

    fn config(&self) -> GithubConfig {
        GithubConfig::for_api(&self.url, ISSUES_TOKEN, FILES_TOKEN)
    }
}

fn auth(h: &HeaderMap) -> String {
    h.get("authorization")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string()
}

async fn put_file(
    State((url, s)): State<(String, Arc<Mutex<Fake>>)>,
    Path((owner, repo, path)): Path<(String, String, String)>,
    headers: HeaderMap,
    body: axum::Json<Value>,
) -> (StatusCode, axum::Json<Value>) {
    let mut f = s.lock().unwrap();
    let full = format!("/repos/{owner}/{repo}/contents/{path}");
    f.seen.push(Seen {
        method: "PUT",
        path: full,
        auth: auth(&headers),
        body: body.0,
    });
    if f.unauthorized {
        return (
            StatusCode::UNAUTHORIZED,
            axum::Json(json!({"message": "Bad credentials"})),
        );
    }
    if f.files.contains(&path) {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            axum::Json(json!({"message": "Invalid request.\n\n\"sha\" wasn't supplied."})),
        );
    }
    f.files.push(path.clone());
    (
        StatusCode::CREATED,
        axum::Json(
            json!({"content": {"html_url": format!("{url}/{owner}/{repo}/blob/main/{path}")}}),
        ),
    )
}

async fn get_file(
    State((url, _)): State<(String, Arc<Mutex<Fake>>)>,
    Path((owner, repo, path)): Path<(String, String, String)>,
) -> axum::Json<Value> {
    axum::Json(json!({"html_url": format!("{url}/{owner}/{repo}/blob/main/{path}")}))
}

async fn create_issue(
    State((url, s)): State<(String, Arc<Mutex<Fake>>)>,
    Path((owner, repo)): Path<(String, String)>,
    headers: HeaderMap,
    body: axum::Json<Value>,
) -> (StatusCode, axum::Json<Value>) {
    let len = body.0["body"]
        .as_str()
        .unwrap_or_default()
        .encode_utf16()
        .count();
    let hold = {
        let mut f = s.lock().unwrap();
        f.seen.push(Seen {
            method: "POST",
            path: format!("/repos/{owner}/{repo}/issues"),
            auth: auth(&headers),
            body: body.0,
        });
        f.issue_hold.clone()
    };
    if let Some(hold) = hold {
        hold.notified().await;
    }
    let mut f = s.lock().unwrap();
    if f.unauthorized {
        return (
            StatusCode::UNAUTHORIZED,
            axum::Json(json!({"message": "Bad credentials"})),
        );
    }
    if f.fail_issues > 0 {
        f.fail_issues -= 1;
        return (
            StatusCode::BAD_GATEWAY,
            axum::Json(json!({"message": "Server Error"})),
        );
    }
    if f.body_limit.is_some_and(|l| len > l) {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            axum::Json(
                json!({"message": "Validation Failed: body is too long (maximum is 65536 characters)"}),
            ),
        );
    }
    f.issues += 1;
    let n = f.issues;
    (
        StatusCode::CREATED,
        axum::Json(json!({"number": n, "html_url": format!("{url}/{owner}/{repo}/issues/{n}")})),
    )
}

async fn fake_github() -> Github {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let state = Arc::new(Mutex::new(Fake::default()));
    let app = Router::new()
        .route(
            "/repos/{owner}/{repo}/contents/{*path}",
            put(put_file).get(get_file),
        )
        .route("/repos/{owner}/{repo}/issues", post(create_issue))
        .layer(axum::extract::DefaultBodyLimit::disable())
        .with_state((url.clone(), state.clone()));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Github { url, state }
}

fn temp_dir() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn state_with(reporter: Reporter) -> AppState {
    let app = build_app(Some(":memory:")).expect("app");
    let conn = app.open_in_memory().expect("db");
    crate::app_client::with_admin(AppState::new(app, conn)).with_bug_reports(Arc::new(reporter))
}

async fn call(state: &AppState, params: Value) -> Value {
    let req = json!({"jsonrpc": "2.0", "id": 7, "method": "bug.report", "params": params});
    state
        .dispatch(req.to_string())
        .await
        .response
        .expect("a response")
}

fn png_base64() -> String {
    base64::engine::general_purpose::STANDARD.encode(PNG)
}

fn params() -> Value {
    json!({
        "title": "  Не проводиться реалізація  ",
        "description": "Натиснула «Провести» — помилка про контрагента, хоча його вибрано.",
        "screenshot": png_base64(),
        "labels": ["ux"],
        "context": {
            "app": {"version": "0.3.1", "build": "test"},
            "platform": "web",
            "route": "/documents/0192",
            "period": "2026-03",
            "organization": {"id": "org-1", "name": "ТОВ «Приклад»"},
            "rpcCalls": [
                {"method": "doc.save", "params": {"doc": {"type": "sale"}, "post": true},
                 "durationMs": 41, "error": {"code": 1001, "message": "Не заповнено поле «Контрагент»"}}
            ],
            "page": {"kind": "document", "title": "Реалізація РН-000012", "data": {"number": "РН-000012"}}
        }
    })
}

fn decode(content: &Value) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD
        .decode(content.as_str().unwrap())
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_report_uploads_the_files_and_creates_the_issue() {
    let gh = fake_github().await;
    let dir = temp_dir();
    let outbox = dir.path().join("bug-reports");
    let state = state_with(Reporter::new(&outbox, gh.config()));
    let v = call(&state, params()).await;
    let r = &v["result"];
    assert_eq!(r["queued"], false, "{v}");
    assert_eq!(r["number"], 1);
    assert_eq!(r["url"], format!("{}/example-org/oblik/issues/1", gh.url));
    let id = r["id"].as_str().unwrap().to_string();
    assert!(server::bug_report::is_report_id(&id), "{id}");
    let month = format!("reports/{}/{}/{id}", &id[0..4], &id[4..6]);

    let puts = gh.puts();
    assert_eq!(puts.len(), 2, "{puts:?}");
    assert_eq!(
        puts[0].path,
        format!("/repos/example-org/oblik-bug-files/contents/{month}/screenshot.png")
    );
    assert_eq!(
        puts[1].path,
        format!("/repos/example-org/oblik-bug-files/contents/{month}/context.json")
    );
    for p in &puts {
        assert_eq!(
            p.auth,
            format!("Bearer {FILES_TOKEN}"),
            "files token for files"
        );
        assert_eq!(p.body["branch"], "main");
    }
    assert_eq!(decode(&puts[0].body["content"]), PNG);
    let context: Value = serde_json::from_slice(&decode(&puts[1].body["content"])).unwrap();
    assert_eq!(context["id"], id.as_str());
    assert_eq!(context["title"], "Не проводиться реалізація");
    assert_eq!(context["source"], "APP");
    assert_eq!(context["client"]["route"], "/documents/0192");
    assert_eq!(context["server"]["appVersion"], env!("CARGO_PKG_VERSION"));
    assert_eq!(context["server"]["formatEpoch"], store::FORMAT_EPOCH);
    assert_eq!(context["server"]["mode"], "serve");
    assert_eq!(context["server"]["base"]["id"], "local");
    assert!(
        context["server"]["build"]
            .as_str()
            .is_some_and(|b| !b.is_empty())
    );
    assert!(context["server"]["logTail"].is_array());
    assert!(
        context.get("screenshot").is_none(),
        "the PNG is a file of its own"
    );

    let issues = gh.issues();
    assert_eq!(issues.len(), 1);
    let issue = &issues[0];
    assert_eq!(issue.path, "/repos/example-org/oblik/issues");
    assert_eq!(
        issue.auth,
        format!("Bearer {ISSUES_TOKEN}"),
        "issues token for issues"
    );
    assert_eq!(issue.body["title"], "[chekchek] Не проводиться реалізація");
    assert_eq!(
        issue.body["labels"],
        json!(["bug-report", "from-app", "ux"])
    );
    let body = issue.body["body"].as_str().unwrap();
    let shot = format!(
        "{}/example-org/oblik-bug-files/blob/main/{month}/screenshot.png",
        gh.url
    );
    for part in [
        "### Опис".to_string(),
        "Натиснула «Провести»".to_string(),
        "### Середовище".to_string(),
        format!("| Версія програми | {} |", env!("CARGO_PKG_VERSION")),
        format!("| Формат даних | {} |", store::FORMAT_EPOCH),
        "| Режим сервера | serve |".to_string(),
        "| Робочий період | 2026-03 |".to_string(),
        format!("![Знімок екрана]({shot}?raw=true)"),
        format!(
            "[context.json]({}/example-org/oblik-bug-files/blob/main/{month}/context.json)",
            gh.url
        ),
        "### Як відтворити".to_string(),
        "Відкрити сторінку `/documents/0192`".to_string(),
        "**помилка 1001**: Не заповнено поле «Контрагент»".to_string(),
        "<details><summary>Виклики RPC (1)</summary>".to_string(),
        "<details><summary>Відкрита сторінка: документ «Реалізація РН-000012»</summary>"
            .to_string(),
    ] {
        assert!(body.contains(&part), "no «{part}» in\n{body}");
    }
    // delivered: out of the outbox, into sent.log
    let reporter = Reporter::new(&outbox, gh.config());
    assert!(reporter.pending().is_empty());
    let sent = std::fs::read_to_string(outbox.join("sent.log")).unwrap();
    assert!(sent.contains(&id) && sent.contains("#1"), "{sent}");
}

#[tokio::test(flavor = "multi_thread")]
async fn without_tokens_the_report_waits_and_is_retried() {
    let gh = fake_github().await;
    let dir = temp_dir();
    let outbox = dir.path().join("bug-reports");
    let mut no_tokens = gh.config();
    no_tokens.issues_token = None;
    no_tokens.files_token = None;
    let state = state_with(Reporter::new(&outbox, no_tokens));
    let v = call(&state, params()).await;
    assert_eq!(v["result"]["queued"], true, "{v}");
    assert!(v["result"].get("number").is_none());
    // The dialog says why the report waits.
    assert_eq!(
        v["result"]["reason"], "на цьому сервері не задано токенів GitHub для повідомлень",
        "{v}"
    );
    let id = v["result"]["id"].as_str().unwrap().to_string();
    assert!(gh.seen().is_empty(), "nothing is sent without tokens");
    assert!(outbox.join(&id).join("context.json").is_file());
    assert!(outbox.join(&id).join("screenshot.png").is_file());

    // The next start has the tokens: the background retry delivers it.
    let reporter = Arc::new(Reporter::new(&outbox, gh.config()));
    assert_eq!(reporter.pending(), vec![id.clone()]);
    let r = reporter.clone();
    let (sent, left) = tokio::task::spawn_blocking(move || r.retry_pending())
        .await
        .unwrap();
    assert_eq!((sent, left), (1, 0));
    assert_eq!(gh.issues().len(), 1);
    assert!(reporter.pending().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn without_github_the_report_waits() {
    let dir = temp_dir();
    // Nothing listens on port 9 of the loopback.
    let cfg = GithubConfig::for_api("http://127.0.0.1:9", ISSUES_TOKEN, FILES_TOKEN);
    let state = state_with(Reporter::new(dir.path().join("bug-reports"), cfg));
    let v = call(&state, params()).await;
    assert_eq!(v["result"]["queued"], true, "{v}");
    let reason = v["result"]["reason"].as_str().unwrap_or_default();
    assert!(reason.starts_with("немає зв'язку з GitHub"), "{v}");
    let id = v["result"]["id"].as_str().unwrap();
    let progress = std::fs::read_to_string(
        dir.path()
            .join("bug-reports")
            .join(id)
            .join("progress.json"),
    )
    .unwrap();
    assert!(progress.contains("\"attempts\": 1"), "{progress}");
    assert!(progress.contains("немає зв'язку з GitHub"), "{progress}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_retry_does_not_upload_the_files_again() {
    let gh = fake_github().await;
    gh.set(|f| f.fail_issues = 1);
    let dir = temp_dir();
    let outbox = dir.path().join("bug-reports");
    let reporter = Arc::new(Reporter::new(&outbox, gh.config()));
    let state = {
        let app = build_app(Some(":memory:")).unwrap();
        let conn = app.open_in_memory().unwrap();
        crate::app_client::with_admin(AppState::new(app, conn)).with_bug_reports(reporter.clone())
    };
    let v = call(&state, params()).await;
    assert_eq!(v["result"]["queued"], true, "{v}");
    assert_eq!(
        v["result"]["reason"], "GitHub відповів 502: Server Error",
        "{v}"
    );
    assert_eq!(gh.puts().len(), 2);
    assert_eq!(gh.issues().len(), 1);

    let r = reporter.clone();
    let (sent, _) = tokio::task::spawn_blocking(move || r.retry_pending())
        .await
        .unwrap();
    assert_eq!(sent, 1);
    assert_eq!(gh.puts().len(), 2, "the uploaded files are remembered");
    assert_eq!(gh.issues().len(), 2);

    // A progress file lost after an upload: the existing file (422) counts as uploaded.
    gh.set(|f| f.fail_issues = 1);
    let v = call(&state, params()).await;
    let id = v["result"]["id"].as_str().unwrap().to_string();
    std::fs::write(outbox.join(&id).join("progress.json"), "{}").unwrap();
    let r = reporter.clone();
    let (sent, _) = tokio::task::spawn_blocking(move || r.retry_pending())
        .await
        .unwrap();
    assert_eq!(sent, 1);
    let issues = gh.issues();
    let body = issues.last().unwrap().body["body"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        body.contains(&format!("{id}/screenshot.png?raw=true")),
        "{body}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_big_context_is_cut_to_the_limit_of_github() {
    let gh = fake_github().await;
    gh.set(|f| f.body_limit = Some(65_536));
    let dir = temp_dir();
    let state = state_with(Reporter::new(dir.path().join("bug-reports"), gh.config()));
    let mut p = params();
    let calls: Vec<Value> = (0..50)
        .map(|i| json!({"method": "doc.save", "params": {"doc": {"comment": "к".repeat(20_000)}, "i": i}, "durationMs": 3}))
        .collect();
    p["context"]["rpcCalls"] = Value::Array(calls);
    p["context"]["page"]["data"] = json!({"lines": "ї".repeat(200_000)});
    let v = call(&state, p).await;
    assert_eq!(v["result"]["queued"], false, "{v}");
    let body = gh.issues()[0].body["body"].as_str().unwrap().to_string();
    assert!(body.encode_utf16().count() <= 65_536);
    assert!(
        body.contains("**обрізано**: повністю — у `context.json`"),
        "{body}"
    );
    // The full data is in context.json.
    let context: Value = serde_json::from_slice(&decode(&gh.puts()[1].body["content"])).unwrap();
    assert_eq!(context["client"]["rpcCalls"].as_array().unwrap().len(), 50);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_body_refused_as_too_long_is_sent_shorter() {
    let gh = fake_github().await;
    // A GitHub that counts more strictly than the client.
    gh.set(|f| f.body_limit = Some(40_000));
    let dir = temp_dir();
    let state = state_with(Reporter::new(dir.path().join("bug-reports"), gh.config()));
    let mut p = params();
    p["context"]["page"]["data"] = json!({"lines": "x".repeat(200_000)});
    let v = call(&state, p).await;
    assert_eq!(v["result"]["queued"], false, "{v}");
    let issues = gh.issues();
    assert_eq!(issues.len(), 2, "one refusal, one shorter body");
    assert!(
        issues[1].body["body"]
            .as_str()
            .unwrap()
            .encode_utf16()
            .count()
            <= 40_000
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn invalid_parameters_are_reported_together_in_ukrainian() {
    let gh = fake_github().await;
    let dir = temp_dir();
    let state = state_with(Reporter::new(dir.path().join("bug-reports"), gh.config()));
    let v = call(
        &state,
        json!({"title": "   ", "source": "ROBOT", "labels": ["UX!"], "description": "д".repeat(20_001)}),
    )
    .await;
    let e = &v["error"];
    assert_eq!(e["code"], 1001, "{v}");
    let messages: Vec<(String, String)> = e["data"]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            (
                m["field"].as_str().unwrap().to_string(),
                m["message"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    let of = |f: &str| {
        messages
            .iter()
            .find(|(field, _)| field == f)
            .map(|(_, m)| m.clone())
            .unwrap_or_else(|| panic!("no message of «{f}» in {messages:?}"))
    };
    assert_eq!(of("title"), "Не заповнено поле «Що сталося»");
    assert_eq!(of("context"), "Не заповнено поле «Контекст»");
    assert!(
        of("source").starts_with("Поле «Джерело»: недопустиме значення «ROBOT»"),
        "{messages:?}"
    );
    assert!(
        of("description").starts_with("Поле «Опис»: має бути не більше 20000 символів"),
        "{messages:?}"
    );
    assert!(
        of("labels[0]").contains("не відповідає формату"),
        "{messages:?}"
    );

    // Checks after the schema: the PNG and the number of labels, together.
    let mut p = params();
    p["screenshot"] = json!(base64::engine::general_purpose::STANDARD.encode(b"GIF89a"));
    p["labels"] = json!(["a", "b", "c", "d", "e", "f"]);
    let v = call(&state, p).await;
    assert_eq!(v["error"]["code"], 1001, "{v}");
    let text = v["error"]["message"].as_str().unwrap();
    assert!(
        text.contains("Поле «Знімок екрана»: очікується зображення PNG у base64"),
        "{text}"
    );
    assert!(text.contains("Поле «Мітки»: не більше 5 міток"), "{text}");
    let mut p = params();
    p["context"]["big"] = json!("x".repeat(4_300_000));
    let v = call(&state, p).await;
    let text = v["error"]["message"].as_str().unwrap();
    assert!(
        text.contains("Поле «Контекст»: завеликий обсяг (4,1 МБ), допустимо до 4 МБ"),
        "{text}"
    );
    let mut p = params();
    p["screenshot"] = json!("не base64!");
    let v = call(&state, p).await;
    assert_eq!(
        v["error"]["data"]["messages"][0]["field"], "screenshot",
        "{v}"
    );
    assert!(gh.seen().is_empty());
    assert!(
        Reporter::new(dir.path().join("bug-reports"), gh.config())
            .pending()
            .is_empty()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn tokens_never_appear_in_outputs() {
    let gh = fake_github().await;
    let dir = temp_dir();
    let outbox = dir.path().join("bug-reports");
    let state = state_with(Reporter::new(&outbox, gh.config()));
    let ok = call(&state, params()).await;
    // A revoked token: GitHub's rejection goes to the outbox and the log, without the token.
    gh.set(|f| f.unauthorized = true);
    let refused = call(&state, params()).await;
    assert_eq!(refused["result"]["queued"], true, "{refused}");
    // The reason goes to the dialog: GitHub's answer, never the token.
    let reason = refused["result"]["reason"].as_str().unwrap_or_default();
    assert!(reason.starts_with("GitHub відповів 401"), "{refused}");
    let info = state
        .dispatch(r#"{"jsonrpc":"2.0","id":1,"method":"system.info.get"}"#.into())
        .await
        .response
        .unwrap();
    let discover = state
        .dispatch(r#"{"jsonrpc":"2.0","id":1,"method":"rpc.discover"}"#.into())
        .await
        .response
        .unwrap();
    let mut texts = vec![
        ok.to_string(),
        refused.to_string(),
        info.to_string(),
        discover.to_string(),
        format!("{:?}", gh.config()),
        format!("{:?}", Reporter::new(&outbox, gh.config())),
    ];
    for s in gh.seen() {
        texts.push(s.body.to_string());
        if let Some(c) = s.body["content"].as_str() {
            texts.push(String::from_utf8_lossy(&decode(&json!(c))).into_owned());
        }
    }
    for entry in walk(&outbox) {
        texts.push(String::from_utf8_lossy(&std::fs::read(entry).unwrap()).into_owned());
    }
    for t in &texts {
        assert!(
            !t.contains(ISSUES_TOKEN) && !t.contains(FILES_TOKEN),
            "a token in {t}"
        );
        assert!(!t.contains("SECRET"), "a token in {t}");
    }
    assert!(
        texts.iter().any(|t| t.contains("Bad credentials")),
        "the refusal is recorded"
    );
    // rpc.discover publishes the method with its schema
    let m =
        engine::platform::api::openrpc::method_object(&discover["result"], "bug.report").unwrap();
    assert_eq!(m["x-module"], "server");
    assert_eq!(
        engine::platform::api::openrpc::livr_schema(m)["title"][0],
        "trim"
    );
}

fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk(&p));
        } else {
            out.push(p);
        }
    }
    out
}

/// The build decides whether a server takes reports (`bug_report::github`): with the outbox,
/// `system.info.get` says `bugReports: true`; without it (the open build names no repository of
/// reports) it says `bugReports: false`, and `bug.report` and `bug.token.get` reject with the
/// public page of issues, the one the client opens instead of its dialog (`issuesUrl`).
#[tokio::test(flavor = "multi_thread")]
async fn the_reports_are_on_only_with_the_outbox_of_the_build() {
    let rpc = |state: &AppState, method: &str, params: Value| {
        let req = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        let state = state.clone();
        async move { state.dispatch(req.to_string()).await.response.unwrap() }
    };
    let gh = fake_github().await;
    let dir = temp_dir();
    let on = state_with(Reporter::new(dir.path().join("bug-reports"), gh.config()));
    let info = rpc(&on, "system.info.get", json!({})).await;
    assert_eq!(info["result"]["bugReports"], true, "{info}");

    let app = build_app(Some(":memory:")).expect("app");
    let conn = app.open_in_memory().expect("db");
    let off = crate::app_client::with_admin(AppState::new(app, conn)).with_bug_reports_of(None);
    let info = rpc(&off, "system.info.get", json!({})).await;
    assert_eq!(info["result"]["bugReports"], false, "{info}");
    assert_eq!(info["result"]["issuesUrl"], server::issues_url());
    for (method, params) in [("bug.report", params()), ("bug.token.get", json!({}))] {
        let v = rpc(&off, method, params).await;
        let message = v["error"]["message"].as_str().unwrap_or_default();
        assert!(message.contains(server::issues_url()), "{method}: {v}");
    }
    assert!(gh.issues().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_report_needs_no_login_session() {
    let gh = fake_github().await;
    let dir = temp_dir();
    let state = state_with(Reporter::new(dir.path().join("bug-reports"), gh.config()))
        .with_auth(AuthMode::Required);
    let denied = state
        .dispatch(r#"{"jsonrpc":"2.0","id":1,"method":"doc.list","params":{"type":"sale"}}"#.into())
        .await
        .response
        .unwrap();
    assert_eq!(denied["error"]["code"], 1007, "{denied}");
    let v = call(&state, params()).await;
    assert_eq!(v["result"]["number"], 1, "{v}");
}

/// Another request is answered while a report is being delivered. GitHub holds the creation of the
/// issue until that response has arrived, so the response cannot have waited for the delivery,
/// whatever the load on the machine (with a fixed delay of the creation and one second allowed for
/// the response, the test would fail under load at the start of the delivery). A response held
/// behind the delivery would never come, and the wait limit only ends the test.
#[tokio::test(flavor = "multi_thread")]
async fn the_delivery_does_not_hold_the_session() {
    let gh = fake_github().await;
    let hold = Arc::new(tokio::sync::Notify::new());
    gh.set(|f| f.issue_hold = Some(hold.clone()));
    let dir = temp_dir();
    let state = state_with(Reporter::new(dir.path().join("bug-reports"), gh.config()));
    let s = state.clone();
    let report = tokio::spawn(async move { call(&s, params()).await });
    // Wait until GitHub is creating the issue.
    let limit = Duration::from_secs(60);
    let started = std::time::Instant::now();
    while gh.issues().is_empty() {
        assert!(
            started.elapsed() < limit,
            "the issue request has not started"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let info = tokio::time::timeout(
        limit,
        state.dispatch(r#"{"jsonrpc":"2.0","id":1,"method":"system.info.get"}"#.into()),
    )
    .await
    .expect("another request is answered while the report is being delivered");
    assert!(info.response.unwrap()["result"].is_object());
    assert!(!report.is_finished(), "the delivery waits for GitHub");
    hold.notify_one();
    let v = report.await.unwrap();
    assert_eq!(v["result"]["number"], 1, "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_batch_gets_the_result_of_the_delivery() {
    let gh = fake_github().await;
    let dir = temp_dir();
    let state = state_with(Reporter::new(dir.path().join("bug-reports"), gh.config()));
    let batch = json!([
        {"jsonrpc": "2.0", "id": "a", "method": "system.info.get"},
        {"jsonrpc": "2.0", "id": "b", "method": "bug.report", "params": params()},
    ]);
    let v = state.dispatch(batch.to_string()).await.response.unwrap();
    assert!(v[0]["result"].is_object());
    assert_eq!(v[1]["id"], "b");
    assert_eq!(v[1]["result"]["number"], 1, "{v}");
}

#[test]
fn the_cli_path_validates_and_queues() {
    let dir = temp_dir();
    let mut cfg = GithubConfig::for_api("http://127.0.0.1:9", "", "");
    cfg.issues_token = None;
    cfg.files_token = None;
    let reporter = Reporter::new(dir.path().join("bug-reports"), cfg);
    let app = build_app(None).unwrap();
    let err =
        server::usecases::bug::report::submit(&app, &reporter, json!({"context": {}})).unwrap_err();
    assert_eq!(err.code(), 1001);
    assert!(
        err.to_string().contains("Не заповнено поле «Що сталося»"),
        "{err}"
    );
    let out = server::usecases::bug::report::submit(
        &app,
        &reporter,
        json!({"title": "Агент: не відкривається звіт", "source": "AGENT", "context": {"route": "/reports/x"}}),
    )
    .unwrap();
    assert!(out.queued);
    let saved = reporter.load(&out.id).unwrap();
    assert_eq!(saved.source, server::bug_report::Source::Agent);
    assert_eq!(saved.server["mode"], "cli");
    assert_eq!(saved.all_labels(), vec!["bug-report", "from-agent"]);
}

/// What the fake backend of the site received.
#[derive(Default)]
struct Relay {
    seen: Vec<(HeaderMap, Value)>,
    /// The next answers 503 (busy).
    busy: usize,
}

async fn fake_relay() -> (String, Arc<Mutex<Relay>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/api/bug", listener.local_addr().unwrap());
    let state = Arc::new(Mutex::new(Relay::default()));
    let app = Router::new()
        .route(
            "/api/bug",
            post(
                |State(s): State<Arc<Mutex<Relay>>>, h: HeaderMap, body: axum::Json<Value>| async move {
                    let mut r = s.lock().unwrap();
                    let id = body.0["report"].clone();
                    r.seen.push((h, body.0));
                    if r.busy > 0 {
                        r.busy -= 1;
                        return (
                            StatusCode::SERVICE_UNAVAILABLE,
                            axum::Json(json!({"ok": false, "error": "busy"})),
                        );
                    }
                    (StatusCode::OK, axum::Json(json!({"ok": true, "id": id})))
                },
            ),
        )
        .layer(axum::extract::DefaultBodyLimit::disable())
        .with_state(state.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, state)
}

fn relay_state(outbox: &std::path::Path, url: &str) -> AppState {
    use server::bug_report::{Delivery, RelayConfig};
    state_with(Reporter::of(
        outbox,
        Delivery::Relay(RelayConfig::for_url(url)),
    ))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_report_goes_to_the_backend_without_any_token() {
    let (url, relay) = fake_relay().await;
    let dir = temp_dir();
    let outbox = dir.path().join("bug-reports");
    let state = relay_state(&outbox, &url);
    let mut p = params();
    p["contact"] = json!("v@example.com");
    p["includeData"] = json!(false);
    let v = call(&state, p).await;
    let r = &v["result"];
    assert_eq!(r["queued"], false, "{v}");
    assert!(
        r.get("number").is_none() && r.get("url").is_none(),
        "the backend creates the issue: {v}"
    );
    let id = r["id"].as_str().unwrap().to_string();
    let seen = relay.lock().unwrap().seen.clone();
    assert_eq!(seen.len(), 1);
    let (h, body) = &seen[0];
    assert!(h.get("authorization").is_none(), "no token of any kind");
    assert!(
        h.get("origin").is_none(),
        "the server posts it, not a browser"
    );
    assert_eq!(body["report"], id);
    assert_eq!(body["title"], "Не проводиться реалізація");
    assert_eq!(body["contact"], "v@example.com");
    assert_eq!(body["data"], false);
    assert_eq!(body["route"], "/documents/0192");
    assert_eq!(body["source"], "APP");
    assert_eq!(decode(&body["screenshot"]), PNG);
    assert_eq!(body["install"].as_str().unwrap().len(), 32);
    let log: Value = serde_json::from_str(body["log"].as_str().unwrap()).unwrap();
    let server = &log["server"];
    assert!(
        server.get("logTail").is_none(),
        "the log of the server never goes to the backend"
    );
    assert!(
        server.get("base").is_none() && server.get("user").is_none(),
        "no data without the tick"
    );
    assert!(server["appVersion"].is_string());
    // delivered: out of the outbox
    assert!(!outbox.join(&id).exists());
    // The next report comes from the same installation.
    let v = call(&state, params()).await;
    assert_eq!(v["result"]["queued"], false, "{v}");
    let seen = relay.lock().unwrap().seen.clone();
    assert_eq!(seen[1].0.get("authorization"), None);
    assert_eq!(seen[1].1["install"], seen[0].1["install"]);
    assert_eq!(
        seen[1].1["data"], true,
        "no choice of the client: as before"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_backend_busy_or_unreachable_keeps_the_report_for_later() {
    let (url, relay) = fake_relay().await;
    relay.lock().unwrap().busy = 1;
    let dir = temp_dir();
    let outbox = dir.path().join("bug-reports");
    let state = relay_state(&outbox, &url);
    let v = call(&state, params()).await;
    assert_eq!(v["result"]["queued"], true, "{v}");
    assert_eq!(
        v["result"]["reason"],
        "сервер повідомлень зайнятий, надішлемо пізніше"
    );
    let id = v["result"]["id"].as_str().unwrap().to_string();
    assert!(outbox.join(&id).join("context.json").is_file());
    let reporter = Arc::new(Reporter::of(
        &outbox,
        server::bug_report::Delivery::Relay(server::bug_report::RelayConfig::for_url(&url)),
    ));
    let r = reporter.clone();
    let (sent, left) = tokio::task::spawn_blocking(move || r.retry_pending())
        .await
        .unwrap();
    assert_eq!((sent, left), (1, 0));
    let seen = relay.lock().unwrap().seen.clone();
    assert_eq!(seen.len(), 2);
    assert_eq!(
        seen[0].1["install"], seen[1].1["install"],
        "the retry is recognised"
    );

    let down = relay_state(&dir.path().join("other"), "http://127.0.0.1:9/api/bug");
    let v = call(&down, params()).await;
    assert_eq!(v["result"]["queued"], true, "{v}");
    assert!(
        v["result"]["reason"]
            .as_str()
            .unwrap()
            .starts_with("немає зв'язку з 127.0.0.1"),
        "{v}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_tokens_of_the_person_are_not_for_the_backend() {
    let (url, _) = fake_relay().await;
    let dir = temp_dir();
    let state = relay_state(&dir.path().join("bug-reports"), &url);
    let req = json!({"jsonrpc": "2.0", "id": 1, "method": "bug.token.get", "params": {}});
    let v = state
        .dispatch(req.to_string())
        .await
        .response
        .expect("a response");
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("власні токени GitHub не потрібні"),
        "{v}"
    );
    let req = json!({"jsonrpc": "2.0", "id": 2, "method": "system.info.get", "params": {}});
    let v = state
        .dispatch(req.to_string())
        .await
        .response
        .expect("a response");
    assert_eq!(v["result"]["bugReportsVia"], "RELAY", "{v}");
}
