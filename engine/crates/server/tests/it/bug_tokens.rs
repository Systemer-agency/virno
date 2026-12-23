//! A user's own GitHub tokens for bug reports, tested against a fake GitHub: `bug.token.set` saves
//! them in `secrets.json` (0600) and checks them; the login of the token owner is kept and shown; a
//! report is sent with the user's issues token and the program's files token; `bug.token.check`
//! explains typical failures and names the step of the hint; `bug.token.reset` returns to the
//! program's tokens; the tokens survive a new database and stay out of the databases, the backups,
//! the copies, the outbox and every response; only a user on this computer can change them.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use crate::build_app;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use serde_json::{Value, json};
use server::app_mode::open_state;
use server::bug_report::{GithubConfig, Reporter};
use server::paths::Layout;
use server::{AppState, AuthMode, Caller, OriginPolicy};

/// The program's tokens (as built into a release).
const PROGRAM_ISSUES: &str = "ghp_PROGRAM_ISSUES_SECRET_1111";
const PROGRAM_FILES: &str = "ghp_PROGRAM_FILES_SECRET_22222";
/// A classic token with `repo` of a collaborator of both repositories.
const CLASSIC: &str = "ghp_TESTER_CLASSIC_SECRET_0001";
/// A classic token without `repo`.
const NO_SCOPE: &str = "ghp_TESTER_NOSCOPE_SECRET_0002";
/// A classic token of a person who is not a collaborator.
const STRANGER: &str = "ghp_STRANGER_SECRET_000000003";
/// A collaborator with read access only.
const READER: &str = "ghp_READER_SECRET_00000000004";
/// A fine-grained token of a collaborator: GitHub does not show it the repositories.
const FINE: &str = "github_pat_FINE_SECRET_0000005";
/// A fine-grained token that sees the repositories but lacks the permission.
const FINE_NO_PERMISSION: &str = "github_pat_FINE_NOPERM_SECRET_6";
/// Revoked or expired: 401.
const EXPIRED: &str = "ghp_EXPIRED_SECRET_0000000007";

const ALL: &[&str] = &[
    PROGRAM_ISSUES,
    PROGRAM_FILES,
    CLASSIC,
    NO_SCOPE,
    STRANGER,
    READER,
    FINE,
    FINE_NO_PERMISSION,
    EXPIRED,
];

struct Who {
    login: &'static str,
    /// The `X-OAuth-Scopes` of a classic token; `None` for a fine-grained one.
    scopes: Option<&'static str>,
    sees_repos: bool,
    push: bool,
    permitted: bool,
}

fn who(token: &str) -> Option<Who> {
    let w = |login, scopes, sees_repos, push, permitted| {
        Some(Who {
            login,
            scopes,
            sees_repos,
            push,
            permitted,
        })
    };
    match token {
        PROGRAM_ISSUES | PROGRAM_FILES => w("oblik-bot", Some("repo"), true, true, true),
        CLASSIC => w("tester-olena", Some("repo, read:user"), true, true, true),
        NO_SCOPE => w("tester-olena", Some("read:user"), true, true, true),
        STRANGER => w("stranger", Some("repo"), false, true, true),
        READER => w("reader", Some("repo"), true, false, true),
        FINE => w("tester-olena", None, false, true, true),
        FINE_NO_PERMISSION => w("tester-olena", None, true, true, false),
        _ => None,
    }
}

/// What the fake GitHub saw: `(method, path, token)`.
type Seen = Arc<Mutex<Vec<(String, String, String)>>>;

#[derive(Clone)]
struct Fake {
    url: String,
    seen: Seen,
}

fn token_of(h: &HeaderMap) -> String {
    h.get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or_default()
        .to_string()
}

fn json_response(status: StatusCode, v: Value) -> Response {
    (status, axum::Json(v)).into_response()
}

fn bad_credentials() -> Response {
    json_response(
        StatusCode::UNAUTHORIZED,
        json!({"message": "Bad credentials"}),
    )
}

async fn user(State((_, seen)): State<(String, Seen)>, h: HeaderMap) -> Response {
    let token = token_of(&h);
    seen.lock()
        .unwrap()
        .push(("GET".into(), "/user".into(), token.clone()));
    let Some(w) = who(&token) else {
        return bad_credentials();
    };
    let mut r = json_response(StatusCode::OK, json!({"login": w.login, "id": 1}));
    if let Some(s) = w.scopes {
        r.headers_mut()
            .insert("x-oauth-scopes", HeaderValue::from_static(s));
    }
    r
}

async fn repo(
    State((_, seen)): State<(String, Seen)>,
    Path((owner, name)): Path<(String, String)>,
    h: HeaderMap,
) -> Response {
    let token = token_of(&h);
    seen.lock().unwrap().push((
        "GET".into(),
        format!("/repos/{owner}/{name}"),
        token.clone(),
    ));
    match who(&token) {
        None => bad_credentials(),
        Some(w) if !w.sees_repos => {
            json_response(StatusCode::NOT_FOUND, json!({"message": "Not Found"}))
        }
        Some(w) => json_response(
            StatusCode::OK,
            json!({"full_name": format!("{owner}/{name}"), "private": true, "has_issues": true,
                   "permissions": {"pull": true, "push": w.push, "admin": false}}),
        ),
    }
}

async fn probe(h: HeaderMap) -> Response {
    match who(&token_of(&h)) {
        None => bad_credentials(),
        Some(w) if !w.permitted => json_response(
            StatusCode::FORBIDDEN,
            json!({"message": "Resource not accessible by personal access token"}),
        ),
        Some(_) => json_response(StatusCode::OK, json!([])),
    }
}

async fn put_file(
    State((url, seen)): State<(String, Seen)>,
    Path((owner, name, path)): Path<(String, String, String)>,
    h: HeaderMap,
) -> Response {
    seen.lock().unwrap().push((
        "PUT".into(),
        format!("/repos/{owner}/{name}/contents/{path}"),
        token_of(&h),
    ));
    json_response(
        StatusCode::CREATED,
        json!({"content": {"html_url": format!("{url}/{owner}/{name}/blob/main/{path}")}}),
    )
}

async fn create_issue(
    State((url, seen)): State<(String, Seen)>,
    Path((owner, name)): Path<(String, String)>,
    h: HeaderMap,
) -> Response {
    seen.lock().unwrap().push((
        "POST".into(),
        format!("/repos/{owner}/{name}/issues"),
        token_of(&h),
    ));
    json_response(
        StatusCode::CREATED,
        json!({"number": 5, "html_url": format!("{url}/{owner}/{name}/issues/5")}),
    )
}

async fn fake_github() -> Fake {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let seen: Seen = Arc::default();
    let app = Router::new()
        .route("/user", get(user))
        .route("/repos/{owner}/{repo}", get(repo))
        .route(
            "/repos/{owner}/{repo}/issues",
            get(probe).post(create_issue),
        )
        .route("/repos/{owner}/{repo}/commits", get(probe))
        .route("/repos/{owner}/{repo}/contents/{*path}", put(put_file))
        .with_state((url.clone(), seen.clone()));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Fake { url, seen }
}

impl Fake {
    fn config(&self) -> GithubConfig {
        GithubConfig::for_api(&self.url, PROGRAM_ISSUES, PROGRAM_FILES)
    }

    /// The token each kind of request carried: `(method, path prefix) → token`.
    fn tokens(&self) -> BTreeMap<String, String> {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .filter(|(m, _, _)| m != "GET")
            .map(|(m, p, t)| {
                let what = if p.contains("/contents/") {
                    "files"
                } else {
                    "issue"
                };
                (format!("{m} {what}"), t.clone())
            })
            .collect()
    }
}

/// `ledgerd serve` with the outbox and `secrets.json` in `dir`.
fn serve_state(dir: &std::path::Path, cfg: GithubConfig) -> AppState {
    let app = build_app(Some(":memory:")).expect("app");
    let conn = app.open_in_memory().expect("db");
    let reporter =
        Reporter::new(dir.join("bug-reports"), cfg).with_user_tokens(dir.join("secrets.json"));
    crate::app_client::with_admin(AppState::new(app, conn)).with_bug_reports(Arc::new(reporter))
}

async fn call_as(state: &AppState, caller: Caller, method: &str, params: Value) -> Value {
    let req = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    state
        .dispatch_as(req.to_string(), caller)
        .await
        .response
        .expect("a response")
}

async fn call(state: &AppState, method: &str, params: Value) -> Value {
    call_as(state, Caller::local(), method, params).await
}

#[track_caller]
fn result(v: &Value) -> Value {
    assert!(v.get("error").is_none(), "unexpected error: {v:#}");
    v["result"].clone()
}

#[track_caller]
fn no_secret(text: &str) {
    for t in ALL {
        assert!(!text.contains(t), "a token leaked: {text}");
    }
}

/// Every file under `dir` (recursively) as bytes.
fn files_under(dir: &std::path::Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(files_under(&p));
        } else if let Ok(bytes) = std::fs::read(&p) {
            out.push((p, bytes));
        }
    }
    out
}

fn contains(hay: &[u8], needle: &str) -> bool {
    hay.windows(needle.len()).any(|w| w == needle.as_bytes())
}

#[tokio::test(flavor = "multi_thread")]
async fn own_issues_token_is_saved_checked_and_used_for_the_issue_only() {
    let gh = fake_github().await;
    let dir = tempfile::tempdir().unwrap();
    let state = serve_state(dir.path(), gh.config());

    // Nothing from the user yet: the program's tokens, and no known author.
    let before = result(&call(&state, "bug.token.get", json!({})).await);
    assert_eq!(before["issues"]["source"], "BUILT_IN", "{before}");
    assert_eq!(before["issues"]["configured"], false);
    assert_eq!(before["issues"]["builtIn"], true);
    assert_eq!(before["repo"], server::bug_report::github::EXAMPLE_REPO);
    assert_eq!(
        before["filesRepo"],
        server::bug_report::github::EXAMPLE_FILES_REPO
    );
    assert_eq!(before["canChange"], true);
    assert!(before.get("author").is_none());

    let v = call(
        &state,
        "bug.token.set",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "issuesToken": format!("  {CLASSIC} ")}),
    )
    .await;
    no_secret(&v.to_string());
    let r = result(&v);
    assert_eq!(r["issues"]["ok"], true, "{r}");
    assert_eq!(r["issues"]["login"], "tester-olena");
    assert!(
        r.get("files").is_none(),
        "only the given token is checked: {r}"
    );
    assert_eq!(r["state"]["author"], "tester-olena");
    assert_eq!(r["state"]["issues"]["source"], "USER");
    assert_eq!(r["state"]["issues"]["last4"], "0001");
    assert!(r["state"]["issues"]["checkedAt"].is_string());
    assert_eq!(r["state"]["files"]["source"], "BUILT_IN");

    let path = dir.path().join("secrets.json");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{mode:o}");
    }
    let saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["bugReport"]["issues"]["login"], "tester-olena");

    // The state is the same after a restart of the server (a new state over the same files).
    let again = serve_state(dir.path(), gh.config());
    let st = result(&call(&again, "bug.token.get", json!({})).await);
    no_secret(&st.to_string());
    assert_eq!(st["author"], "tester-olena");

    // A report: the issue is under the user's name, and the files go with the program's token.
    let report = call(
        &again,
        "bug.report",
        json!({"title": "Не друкується акт", "context": {"route": "/documents"}}),
    )
    .await;
    no_secret(&report.to_string());
    assert_eq!(result(&report)["queued"], false, "{report}");
    let used = gh.tokens();
    assert_eq!(used["POST issue"], CLASSIC, "{used:?}");
    assert_eq!(used["PUT files"], PROGRAM_FILES, "{used:?}");
    // Nothing in the outbox or its log carries a token.
    for (p, bytes) in files_under(&dir.path().join("bug-reports")) {
        for t in ALL {
            assert!(!contains(&bytes, t), "{t} in {}", p.display());
        }
    }

    // With both of the user's own tokens, the files go with the user's token too.
    result(
        &call(
            &again,
            "bug.token.set",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "filesToken": CLASSIC}),
        )
        .await,
    );
    gh.seen.lock().unwrap().clear();
    result(
        &call(
            &again,
            "bug.report",
            json!({"title": "Ще одна", "context": {}, "screenshot": "iVBORw0KGgo="}),
        )
        .await,
    );
    let used = gh.tokens();
    assert_eq!(used["PUT files"], CLASSIC, "{used:?}");

    // reset: the program's tokens again, the file is gone
    let reset = result(
        &call(
            &again,
            "bug.token.reset",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD}),
        )
        .await,
    );
    assert_eq!(reset["issues"]["source"], "BUILT_IN");
    assert_eq!(reset["files"]["source"], "BUILT_IN");
    assert!(!path.exists());
    gh.seen.lock().unwrap().clear();
    result(
        &call(
            &again,
            "bug.report",
            json!({"title": "Третя", "context": {}}),
        )
        .await,
    );
    assert_eq!(gh.tokens()["POST issue"], PROGRAM_ISSUES);

    // The database journal names the change, never the value.
    let journal = call(&again, "audit.operation.list", json!({})).await;
    let text = journal.to_string();
    no_secret(&text);
    assert!(text.contains("bug.token.set"), "{text}");
    assert!(text.contains("bug.token.reset"), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_check_says_what_to_fix_and_which_step_of_the_hint() {
    let gh = fake_github().await;
    let dir = tempfile::tempdir().unwrap();
    let state = serve_state(dir.path(), gh.config());
    let check = |token: &'static str, field: &'static str| {
        let state = state.clone();
        async move {
            let v = call(&state, "bug.token.check", json!({ field: token })).await;
            no_secret(&v.to_string());
            let kind = if field == "issuesToken" {
                "issues"
            } else {
                "files"
            };
            result(&v)[kind].clone()
        }
    };
    let ok = check(CLASSIC, "filesToken").await;
    assert_eq!(ok["ok"], true, "{ok}");
    assert_eq!(ok["login"], "tester-olena");

    let cases: &[(&str, &str, &str, u64, &str)] = &[
        (
            EXPIRED,
            "issuesToken",
            "INVALID",
            2,
            "прострочений, відкликаний",
        ),
        (NO_SCOPE, "issuesToken", "NO_SCOPE", 4, "«repo»"),
        (
            STRANGER,
            "issuesToken",
            "NO_REPO_ACCESS",
            1,
            "запрошення співавтора",
        ),
        (READER, "filesToken", "READ_ONLY", 1, "лише читати"),
        (FINE, "issuesToken", "FINE_GRAINED", 2, "токен classic"),
        (
            FINE_NO_PERMISSION,
            "filesToken",
            "NO_PERMISSION",
            2,
            "Contents: Read and write",
        ),
    ];
    for (token, field, code, step, text) in cases {
        let r = check(token, field).await;
        assert_eq!(r["ok"], false, "{token}: {r}");
        assert_eq!(r["code"], *code, "{token}: {r}");
        assert_eq!(r["step"], *step, "{token}: {r}");
        let message = r["message"].as_str().unwrap();
        assert!(message.contains(text), "{token}: {message}");
        assert!(
            message.contains("підказки «Як створити токен»"),
            "{message}"
        );
    }
    let r = check(STRANGER, "filesToken").await;
    assert!(
        r["message"]
            .as_str()
            .unwrap()
            .contains("example-org/oblik-bug-files"),
        "{r}"
    );
    // Checking given tokens saves nothing.
    assert!(!dir.path().join("secrets.json").exists());
    // Nothing saved and nothing given: a clear rejection.
    let e = call(&state, "bug.token.check", json!({})).await;
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Немає ваших токенів"),
        "{e}"
    );

    // A saved token that fails is kept with its error, and the report says it was the user's own
    // token.
    let v = result(
        &call(
            &state,
            "bug.token.set",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "issuesToken": EXPIRED}),
        )
        .await,
    );
    assert_eq!(v["issues"]["code"], "INVALID");
    assert_eq!(v["state"]["issues"]["source"], "USER");
    assert!(v["state"].get("author").is_none(), "{v}");
    assert!(
        v["state"]["issues"]["checkError"]
            .as_str()
            .unwrap()
            .contains("401")
    );
    // Re-checking the saved one records the time again.
    let again = result(&call(&state, "bug.token.check", json!({})).await);
    assert_eq!(again["issues"]["code"], "INVALID", "{again}");
}

#[tokio::test(flavor = "multi_thread")]
async fn without_github_the_check_says_so_and_keeps_the_login() {
    let gh = fake_github().await;
    let dir = tempfile::tempdir().unwrap();
    let state = serve_state(dir.path(), gh.config());
    result(
        &call(
            &state,
            "bug.token.set",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "issuesToken": CLASSIC}),
        )
        .await,
    );
    // The same files, GitHub unreachable.
    let offline = serve_state(
        dir.path(),
        GithubConfig::for_api("http://127.0.0.1:9", PROGRAM_ISSUES, PROGRAM_FILES),
    );
    let r = result(&call(&offline, "bug.token.check", json!({})).await);
    assert_eq!(r["issues"]["code"], "NETWORK", "{r}");
    assert!(
        r["issues"]["message"]
            .as_str()
            .unwrap()
            .contains("з'єднання з інтернетом")
    );
    assert_eq!(r["state"]["author"], "tester-olena");
}

#[tokio::test(flavor = "multi_thread")]
async fn validation_and_who_may_change_the_tokens() {
    let gh = fake_github().await;
    let dir = tempfile::tempdir().unwrap();
    let state = serve_state(dir.path(), gh.config());
    // Nothing is given.
    let e = call(
        &state,
        "bug.token.set",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD}),
    )
    .await;
    assert_eq!(e["error"]["code"], 1001, "{e}");
    assert!(e.to_string().contains("хоча б в одне поле"), "{e}");
    // Not a token: every field is reported at once, with Ukrainian labels.
    let e = call(
        &state,
        "bug.token.set",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "issuesToken": "ghp_abc def", "filesToken": "x".repeat(300)}),
    )
    .await;
    assert_eq!(e["error"]["code"], 1001, "{e}");
    let messages = e["error"]["data"]["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 2, "{e}");
    assert!(e.to_string().contains("Токен для повідомлень"), "{e}");
    // A colleague over the network sees the state but changes nothing.
    let colleague = Caller {
        peer: "192.168.1.20".into(),
        ..Caller::local()
    };
    for (method, params) in [
        (
            "bug.token.set",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "issuesToken": CLASSIC}),
        ),
        ("bug.token.check", json!({"issuesToken": CLASSIC})),
        (
            "bug.token.reset",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD}),
        ),
    ] {
        let e = call_as(&state, colleague.clone(), method, params).await;
        assert!(
            e["error"]["message"]
                .as_str()
                .unwrap_or_default()
                .contains("лише на комп'ютері, де запущено програму"),
            "{method}: {e}"
        );
    }
    let st = result(&call_as(&state, colleague, "bug.token.get", json!({})).await);
    assert_eq!(st["canChange"], false);
    assert!(!dir.path().join("secrets.json").exists());
    assert!(gh.seen.lock().unwrap().is_empty(), "nothing went to GitHub");
}

/// A database with Анна logged in: `(base, token)`.
async fn new_base(s: &AppState, name: &str) -> (String, String) {
    let r = result(
        &call(
            s,
            "infobase.create",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": name, "template": "empty", "firstUser": {"name": "Анна Коваль", "password": crate::app_client::PASSWORD}}),
        )
        .await,
    );
    (
        r["id"].as_str().unwrap().to_string(),
        r["token"].as_str().unwrap().to_string(),
    )
}

async fn as_user(s: &AppState, token: &str, method: &str, params: Value) -> Value {
    call_as(
        s,
        Caller {
            token: Some(token.to_string()),
            ..Caller::local()
        },
        method,
        params,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn app_mode_tokens_outlive_bases_and_never_enter_them() {
    let gh = fake_github().await;
    let dir = tempfile::tempdir().unwrap();
    let layout = Layout::new(dir.path());
    layout.create().unwrap();
    let state = crate::app_client::with_admin(
        open_state(
            build_app(None).expect("app"),
            layout.clone(),
            None,
            OriginPolicy::own_origin(17380),
            17380,
        )
        .expect("app mode"),
    )
    .with_auth(AuthMode::Required)
    .with_bug_reports(Arc::new(
        Reporter::new(layout.bug_reports_dir(), gh.config())
            .with_user_tokens(layout.secrets_file()),
    ));
    let (base, anna) = new_base(&state, "Основна").await;

    // Without a login: the state on this computer (the dialog of the login screen) …
    let st = result(&call(&state, "bug.token.get", json!({})).await);
    assert_eq!(st["issues"]["source"], "BUILT_IN");
    // … nothing over the network, and no change without the server administrator password (it takes
    // the place of a session, because the tokens belong to the installation).
    let anonymous_remote = call_as(
        &state,
        Caller {
            peer: "192.168.1.20".into(),
            ..Caller::local()
        },
        "bug.token.get",
        json!({}),
    )
    .await;
    assert_eq!(
        anonymous_remote["error"]["code"], 1007,
        "{anonymous_remote}"
    );
    let e = call(&state, "bug.token.set", json!({"issuesToken": CLASSIC})).await;
    assert_eq!(
        (
            e["error"]["code"].clone(),
            e["error"]["data"]["reason"].clone()
        ),
        (json!(1007), json!("SERVER_PASSWORD")),
        "{e}"
    );

    let r = result(
        &as_user(
            &state,
            &anna,
            "bug.token.set",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "issuesToken": CLASSIC, "filesToken": CLASSIC}),
        )
        .await,
    );
    assert_eq!(r["state"]["author"], "tester-olena");
    assert!(layout.secrets_file().is_file());

    // A backup, a copy, a new database, and a reset or deletion of a database leave the file alone.
    result(&as_user(&state, &anna, "infobase.backup.create", json!({"id": base})).await);
    result(
        &as_user(
            &state,
            &anna,
            "infobase.copy",
            json!({"id": base, "name": "Копія"}),
        )
        .await,
    );
    let (other, other_token) = new_base(&state, "Друга").await;
    result(
        &as_user(
            &state,
            &other_token,
            "infobase.delete",
            json!({"id": other, "confirm": "Друга", "force": true}),
        )
        .await,
    );
    let reset = as_user(
        &state,
        &anna,
        "infobase.reset",
        json!({"id": base, "confirm": "Основна", "mode": "empty"}),
    )
    .await;
    result(&reset);
    let st = result(&call(&state, "bug.token.get", json!({})).await);
    assert_eq!(st["author"], "tester-olena", "{st}");
    assert_eq!(st["files"]["source"], "USER");

    // No database, backup, trash or copy holds a token; only `secrets.json` does.
    for sub in ["bases", "backups", "trash"] {
        for (p, bytes) in files_under(&dir.path().join(sub)) {
            for t in ALL {
                assert!(!contains(&bytes, t), "{t} in {}", p.display());
            }
        }
    }
    for f in ["settings.json", "catalog.db", "catalog.db-wal"] {
        let bytes = std::fs::read(dir.path().join(f)).unwrap_or_default();
        for t in ALL {
            assert!(!contains(&bytes, t), "{t} in {f}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_never_reach_the_tokens() {
    let gh = fake_github().await;
    let dir = tempfile::tempdir().unwrap();
    let layout = Layout::new(dir.path());
    layout.create().unwrap();
    let state = crate::app_client::with_admin(
        open_state(
            build_app(None).expect("app"),
            layout.clone(),
            None,
            OriginPolicy::own_origin(17380),
            17380,
        )
        .expect("app mode"),
    )
    .with_auth(AuthMode::Required)
    .with_bug_reports(Arc::new(
        Reporter::new(layout.bug_reports_dir(), gh.config())
            .with_user_tokens(layout.secrets_file()),
    ));
    let (_, anna) = new_base(&state, "Агенти").await;
    let issued = result(
        &as_user(
            &state,
            &anna,
            "user.agentToken.create",
            json!({"label": "тест", "access": "WRITE"}),
        )
        .await,
    );
    let agent = issued["token"].as_str().unwrap().to_string();
    for (method, params) in [
        ("bug.token.get", json!({})),
        (
            "bug.token.set",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "issuesToken": CLASSIC}),
        ),
        ("bug.token.check", json!({"issuesToken": CLASSIC})),
        (
            "bug.token.reset",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD}),
        ),
    ] {
        let e = as_user(&state, &agent, method, params).await;
        assert_eq!(e["error"]["code"], 1007, "{method}: {e}");
        assert_eq!(e["error"]["data"]["reason"], "ADMIN", "{method}: {e}");
    }
    // Nothing was saved: the file holds only the signing keys of the server.
    let secrets = server::secrets::Secrets::load(&layout.secrets_file()).unwrap();
    assert_eq!(secrets.bug_report, Default::default());
    // The description of the API says so too.
    let doc = call(&state, "rpc.discover", json!({})).await;
    let methods = doc["result"]["methods"].as_array().unwrap();
    for name in [
        "bug.token.get",
        "bug.token.set",
        "bug.token.check",
        "bug.token.reset",
    ] {
        let m = methods
            .iter()
            .find(|m| m["name"] == name)
            .unwrap_or_else(|| panic!("{name} in rpc.discover"));
        // Only for a human user: `x-agent: NEVER`.
        assert_eq!(m["x-agent"], "NEVER", "{name}: {m}");
    }
}
