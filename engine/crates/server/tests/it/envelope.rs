//! The «message → response» table of the JSON-RPC envelope at every level of the program: the
//! engine dispatcher (`App::handle_message`) and the server (`rpc::handle_message_as` through
//! `AppState::dispatch_blocking`) in `ledgerd app` with a session, without one and with an ended
//! one, in `ledgerd serve --auth required`, and the same `serve` over HTTP (`POST /rpc` of the
//! router, with the response status: 204 for nothing, 200 for a response, or the row's own).
//! Transport rows also go over HTTP to `ledgerd app` with a session (`http-app`: body size limits
//! with and without a session).
//!
//! The rows are data in `tests/data/envelope.yaml`: the target behaviour according to JSON-RPC 2.0
//! and the project's decisions, not what the code currently returns. Besides the response, every
//! (row, level) pair checks that the level's databases are the same afterwards (the change journal
//! and the schema), because a rejected notification shows nothing on the wire; the exception is a
//! row that lets that level write. The pairs where the code still differs are listed in
//! `tests/data/envelope.allow` with their owner and the response they currently give (its pin). The
//! test fails if a listed pair already matches or responds differently from its pin, and if the
//! list is longer or shorter than [`ALLOWED`]: it only goes down, by a visible change of that
//! number.

use std::collections::BTreeMap;

use crate::build_app;
use serde::Deserialize;
use serde_json::{Value, json};
use server::app_mode::open_state;
use server::paths::Layout;
use server::{
    AppState, AuthMode, Caller, MAX_BATCH_ITEMS, MAX_BODY_BYTES, MAX_BODY_WITHOUT_SESSION,
    OriginPolicy,
};
use sha2::{Digest, Sha256};

const TABLE: &str = include_str!("../data/envelope.yaml");
const ALLOW: &str = include_str!("../data/envelope.allow");

/// The number of pairs listed in `envelope.allow`. Removing differences lowers it, and a new
/// difference cannot be added without raising it in this file. There are none: the server reads the
/// declared mode of `system.reset`.
const ALLOWED: usize = 0;
/// How many rows of the table no level here can send (`unreachable`).
const UNREACHABLE: usize = 1;

/// The `Host` port of the app-mode state (nothing listens on it).
const PORT: u16 = 17380;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Level {
    Engine,
    App,
    AppAnon,
    AppEnded,
    Serve,
    Http,
    /// `POST /rpc` through the router of `ledgerd app` with the session token of [`Level::App`].
    /// Only for rows that name it (it is not in [`LEVELS`]).
    HttpApp,
}

const LEVELS: [Level; 6] = [
    Level::Engine,
    Level::App,
    Level::AppAnon,
    Level::AppEnded,
    Level::Serve,
    Level::Http,
];

impl Level {
    fn code(self) -> &'static str {
        match self {
            Level::Engine => "engine",
            Level::App => "app",
            Level::AppAnon => "app-anon",
            Level::AppEnded => "app-ended",
            Level::Serve => "serve",
            Level::Http => "http",
            Level::HttpApp => "http-app",
        }
    }

    fn parse(s: &str) -> Option<Level> {
        LEVELS
            .into_iter()
            .chain([Level::HttpApp])
            .find(|l| l.code() == s)
    }

    /// The levels over HTTP: where the rows of the transport go.
    fn over_http(self) -> bool {
        matches!(self, Level::Http | Level::HttpApp)
    }
}

/// The codes of the changes that own a difference.
const OWNERS: &[&str] = &["U1", "U5"];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Table {
    /// The texts the rows refer to by anchors.
    #[serde(rename = "texts")]
    _texts: BTreeMap<String, String>,
    rows: Vec<Row>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    id: String,
    what: String,
    /// The raw body; otherwise [`Row::send`] serialized.
    #[serde(default)]
    text: Option<String>,
    /// The raw bytes of the body (a body that is not UTF-8); level `http` only.
    #[serde(default)]
    bytes: Option<Vec<u8>>,
    /// A body of spaces one byte over a body size limit; only for the HTTP levels.
    #[serde(default)]
    oversize: Option<Oversize>,
    /// The `Content-Type` of the request at level `http` (`application/json` by default).
    #[serde(default)]
    content_type: Option<String>,
    /// The HTTP status at level `http` (204 for `nothing`, 200 otherwise by default).
    #[serde(default)]
    status: Option<u16>,
    /// A batch of `count` copies of `item` instead of `send`.
    #[serde(default)]
    repeat: Option<Repeat>,
    #[serde(default)]
    send: Value,
    #[serde(default)]
    levels: Option<Vec<Level>>,
    /// The levels at which the call may change the database.
    #[serde(default)]
    writes: Vec<Level>,
    /// Why no level here can send the row.
    #[serde(default)]
    unreachable: Option<String>,
    /// The change that makes an unreachable row reachable.
    #[serde(default)]
    owner: Option<String>,
    expect: Expect,
}

/// The bound a body of [`Row::oversize`] is one byte past.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Oversize {
    /// `MAX_BODY_BYTES`, the limit for every body.
    Every,
    /// `MAX_BODY_WITHOUT_SESSION`, the bound of a body without a live session.
    WithoutSession,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Repeat {
    /// `max` is [`MAX_BATCH_ITEMS`], `max+1` is one past it, or a number.
    count: Value,
    item: Value,
}

impl Repeat {
    fn count(&self) -> usize {
        match &self.count {
            Value::String(s) if s == "max" => MAX_BATCH_ITEMS,
            Value::String(s) if s == "max+1" => MAX_BATCH_ITEMS + 1,
            other => other
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .unwrap_or_else(|| panic!("repeat.count: max, max+1 or a number, not {other}")),
        }
    }
}

impl Row {
    fn body(&self) -> String {
        if let Some(r) = &self.repeat {
            let item = r.item.to_string();
            let mut out = String::from("[");
            for i in 0..r.count() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&item);
            }
            out.push(']');
            return out;
        }
        self.text.clone().unwrap_or_else(|| self.send.to_string())
    }

    /// The body as bytes at level `http`.
    fn http_body(&self) -> Vec<u8> {
        if let Some(b) = &self.bytes {
            return b.clone();
        }
        match self.oversize {
            Some(Oversize::Every) => return vec![b' '; MAX_BODY_BYTES + 1],
            Some(Oversize::WithoutSession) => return vec![b' '; MAX_BODY_WITHOUT_SESSION + 1],
            None => {}
        }
        self.body().into_bytes()
    }

    /// Whether the row is only for the transport (the levels over HTTP).
    fn transport_only(&self) -> bool {
        self.bytes.is_some() || self.oversize.is_some() || self.content_type.is_some()
    }

    fn levels(&self) -> Vec<Level> {
        if self.unreachable.is_some() {
            return Vec::new();
        }
        if self.transport_only() {
            return self.levels.clone().unwrap_or_else(|| vec![Level::Http]);
        }
        self.levels.clone().unwrap_or_else(|| LEVELS.to_vec())
    }
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Expect {
    /// `nothing`.
    Word(String),
    Batch {
        batch: Vec<One>,
    },
    /// `{each: …}`: an array of responses, one per batch element, each matching `each`.
    Each {
        each: One,
    },
    One(One),
}

impl Expect {
    /// Whether every response the row expects is an error (or there is none). If so, every level
    /// must return the same bytes.
    fn only_errors(&self) -> bool {
        match self {
            Expect::Word(_) => true,
            Expect::Batch { batch } => batch.iter().all(|o| !o.result),
            Expect::Each { each } => !each.result,
            Expect::One(o) => !o.result,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct One {
    id: Value,
    /// The id compared as the text of the number (`id` is then `null`).
    #[serde(default)]
    id_text: Option<String>,
    #[serde(default)]
    result: bool,
    #[serde(default)]
    error: Option<i64>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    message: Option<String>,
}

/// What in `got` differs from `expect`; `None` if it matches. `sent` is the number of elements in
/// the batch (for [`Expect::Each`]).
fn mismatch(expect: &Expect, got: Option<&Value>, sent: usize) -> Option<String> {
    match (expect, got) {
        (Expect::Word(w), None) if w == "nothing" => None,
        (Expect::Word(w), Some(_)) if w == "nothing" => Some("чекали без відповіді".into()),
        (Expect::Word(w), _) => Some(format!("невідоме очікування «{w}»")),
        (_, None) => Some("відповіді немає".into()),
        (Expect::Each { each }, Some(v)) => {
            let Value::Array(items) = v else {
                return Some("чекали масив відповідей".into());
            };
            if items.len() != sent {
                return Some(format!(
                    "чекали {sent} відповідей, отримали {}",
                    items.len()
                ));
            }
            items
                .iter()
                .enumerate()
                .find_map(|(i, v)| mismatch_one(each, v).map(|m| format!("[{i}] {m}")))
        }
        (Expect::One(one), Some(v)) => match v {
            Value::Array(_) => Some("чекали один об'єкт, а не масив".into()),
            v => mismatch_one(one, v),
        },
        (Expect::Batch { batch }, Some(v)) => {
            let Value::Array(items) = v else {
                return Some("чекали масив відповідей".into());
            };
            if items.len() != batch.len() {
                return Some(format!(
                    "чекали {} відповідей, отримали {}",
                    batch.len(),
                    items.len()
                ));
            }
            batch
                .iter()
                .zip(items)
                .enumerate()
                .find_map(|(i, (one, v))| mismatch_one(one, v).map(|m| format!("[{i}] {m}")))
        }
    }
}

fn mismatch_one(one: &One, v: &Value) -> Option<String> {
    let Value::Object(obj) = v else {
        return Some("відповідь не об'єкт".into());
    };
    if obj.get("jsonrpc") != Some(&json!("2.0")) {
        return Some("jsonrpc не «2.0»".into());
    }
    match &one.id_text {
        Some(text) => {
            let got = obj.get("id").map(Value::to_string);
            if got.as_deref() != Some(text.as_str()) {
                return Some(format!("id {got:?}, чекали число {text}"));
            }
        }
        None if obj.get("id") != Some(&one.id) => {
            return Some(format!("id {:?}, чекали {}", obj.get("id"), one.id));
        }
        None => {}
    }
    if one.result {
        return match (obj.get("result"), obj.get("error")) {
            (Some(_), None) => None,
            _ => Some("чекали result без error".into()),
        };
    }
    let Some(code) = one.error else {
        return Some("рядок не каже ні result, ні error".into());
    };
    if obj.contains_key("result") {
        return Some("чекали помилку, а є result".into());
    }
    let Some(error) = obj.get("error") else {
        return Some("немає error".into());
    };
    if error["code"].as_i64() != Some(code) {
        return Some(format!("code {}, чекали {code}", error["code"]));
    }
    match error["message"].as_str() {
        Some(m) if !m.trim().is_empty() => {
            if let Some(want) = &one.message
                && m != want
            {
                return Some(format!("message «{m}», чекали «{want}»"));
            }
        }
        _ => return Some("message порожній чи не рядок".into()),
    }
    match (&one.kind, error.get("data")) {
        (None, None) => None,
        (None, Some(d)) => Some(format!("помилка протоколу без data, а є data {d}")),
        (Some(k), Some(d)) if d["kind"].as_str() == Some(k.as_str()) => None,
        (Some(k), d) => Some(format!("data.kind {:?}, чекали {k}", d.map(|d| &d["kind"]))),
    }
}

/// The pin of a response: its shape with the code, `data.kind` and a hash of the text of every
/// error (`R`: a result, `none`: no response), the `id` of every response after `@`, and `+write`
/// if the databases changed.
fn pin(got: Option<&Value>, wrote: bool) -> String {
    fn shape(v: &Value) -> String {
        match v {
            Value::Array(items) if items.len() > 8 => {
                format!("[{}×{}]", items.len(), shape(&items[0]))
            }
            Value::Array(items) => format!(
                "[{}]",
                items.iter().map(shape).collect::<Vec<_>>().join(",")
            ),
            Value::Object(o) if o.contains_key("result") => format!("R@{}", o["id"]),
            Value::Object(o) => {
                let e = &o["error"];
                let message = e["message"].as_str().unwrap_or_default();
                let hash = hex::encode(Sha256::digest(message.as_bytes()));
                format!(
                    "{}/{}/{}@{}",
                    e["code"],
                    e["data"]["kind"].as_str().unwrap_or("-"),
                    &hash[..8],
                    o["id"]
                )
            }
            other => format!("?{other}"),
        }
    }
    let base = got.map_or_else(|| "none".to_string(), shape);
    if wrote { format!("{base}+write") } else { base }
}

/// The levels a case is sent through, with the databases they use.
struct Levels {
    engine: engine::App,
    conn: rusqlite::Connection,
    app: AppState,
    base: String,
    token: String,
    ended: String,
    serve: AppState,
    runtime: tokio::runtime::Runtime,
    _dir: tempfile::TempDir,
}

/// What a call writes without changing the database for anyone else: the failed-login limits (a
/// table) and a session's last activity time (`sys_core_auth_sessions.last_seen_at`, refreshed at
/// most every 5 minutes by any call with a token). Only that column is ignored, so the end of a
/// session or any other change to its row is still seen.
const UNWATCHED: &[&str] = &["sys_core_auth_failures"];
const UNWATCHED_COLUMNS: &[(&str, &str)] = &[("sys_core_auth_sessions", "last_seen_at")];

/// A database's content, hashed: every row of every table (except [`UNWATCHED`]) and the schema. A
/// call that committed any write (with or without a change journal operation) or reset the database
/// changes it; a rolled-back write does not.
fn fingerprint(conn: &rusqlite::Connection) -> String {
    let digest = || -> rusqlite::Result<String> {
        let mut hash = Sha256::new();
        let version: i64 = conn.query_row("PRAGMA schema_version", [], |r| r.get(0))?;
        hash.update(version.to_le_bytes());
        let mut tables = conn.prepare(
            "SELECT name FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )?;
        let names: Vec<String> = tables
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for name in names.iter().filter(|n| !UNWATCHED.contains(&n.as_str())) {
            hash.update(name.as_bytes());
            let mut rows = conn.prepare(&format!("SELECT * FROM \"{name}\""))?;
            let columns = rows.column_count();
            let watched: Vec<usize> = (0..columns)
                .filter(|&c| {
                    let column = rows.column_name(c).unwrap_or_default();
                    !UNWATCHED_COLUMNS.contains(&(name.as_str(), column))
                })
                .collect();
            let mut q = rows.query([])?;
            while let Some(row) = q.next()? {
                for &c in &watched {
                    match row.get_ref(c)? {
                        rusqlite::types::ValueRef::Null => hash.update([0u8]),
                        rusqlite::types::ValueRef::Integer(i) => hash.update(i.to_le_bytes()),
                        rusqlite::types::ValueRef::Real(f) => hash.update(f.to_le_bytes()),
                        rusqlite::types::ValueRef::Text(t) | rusqlite::types::ValueRef::Blob(t) => {
                            hash.update(t);
                        }
                    }
                    hash.update([0xffu8]);
                }
            }
        }
        Ok(hex::encode(hash.finalize())[..16].to_string())
    };
    digest().unwrap_or_else(|e| format!("error {e}"))
}

fn call(state: &AppState, token: Option<&str>, method: &str, params: Value) -> Value {
    let caller = Caller {
        token: token.map(str::to_string),
        ..Caller::local()
    };
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let out = state
        .dispatch_blocking(&body.to_string(), &caller)
        .response
        .expect("a response");
    assert!(out.get("error").is_none(), "{method}: {out:#}");
    out["result"].clone()
}

impl Levels {
    fn new() -> Levels {
        let engine = build_app(Some(":memory:")).expect("app");
        let conn = engine.open_in_memory().expect("engine base");

        let dir = tempfile::Builder::new()
            .prefix("oblik-envelope-")
            .tempdir()
            .expect("data directory");
        let app = crate::app_client::with_admin(
            open_state(
                build_app(None).expect("app"),
                Layout::new(dir.path()),
                None,
                OriginPolicy::own_origin(PORT),
                PORT,
            )
            .expect("app mode state"),
        )
        .with_auth(AuthMode::Required);
        let created = call(
            &app,
            None,
            "infobase.create",
            json!({
                "serverPassword": crate::app_client::ADMIN_PASSWORD,
                "name": "Конверт",
                "template": "empty",
                "firstUser": {"name": "Анна Коваль", "password": crate::app_client::PASSWORD},
            }),
        );
        let base = created["id"].as_str().expect("base").to_string();
        let token = created["token"].as_str().expect("token").to_string();
        // A second session of the same user, logged out, gives the token of an ended session.
        let users = call(&app, None, "auth.user.list", json!({"baseId": base}));
        let user = users["users"][0]["id"].clone();
        let second = call(
            &app,
            None,
            "auth.login",
            json!({"baseId": base, "userId": user, "password": crate::app_client::PASSWORD}),
        );
        let ended = second["token"].as_str().expect("token").to_string();
        call(&app, Some(&ended), "auth.logout", json!({}));

        let serve_app = build_app(Some(":memory:")).expect("app");
        let serve_conn = serve_app.open_in_memory().expect("serve base");
        let serve = crate::app_client::with_admin(AppState::new(serve_app, serve_conn))
            .with_auth(AuthMode::Required);

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("runtime");
        Levels {
            engine,
            conn,
            app,
            base,
            token,
            ended,
            serve,
            runtime,
            _dir: dir,
        }
    }

    /// `POST /rpc` through the router of `serve` (level `http`, no token) or of `ledgerd app` with
    /// the session token (`http-app`). Returns the status and the response (the parsed body, `None`
    /// if empty; a body that is not JSON is a problem with the row).
    fn http(&self, level: Level, row: &Row) -> (u16, Option<Value>) {
        use axum::body::Body;
        use axum::http::Request;
        use http_body_util::BodyExt;
        use tower::ServiceExt;
        let request = Request::builder()
            .method("POST")
            .uri("/rpc")
            .header(
                "content-type",
                row.content_type.as_deref().unwrap_or("application/json"),
            )
            .body(Body::from(row.http_body()))
            .expect("request");
        let (state, request) = match level {
            Level::HttpApp => {
                let (mut parts, body) = request.into_parts();
                let bearer = format!("Bearer {}", self.token);
                parts.headers.insert(
                    "authorization",
                    bearer.parse().expect("a header of the token"),
                );
                (&self.app, Request::from_parts(parts, body))
            }
            _ => (&self.serve, request),
        };
        let router = server::router(state.clone());
        self.runtime.block_on(async move {
            let resp = router.oneshot(request).await.expect("response");
            let status = resp.status().as_u16();
            let bytes = resp.into_body().collect().await.expect("body").to_bytes();
            let v = (!bytes.is_empty()).then(|| {
                serde_json::from_slice(&bytes)
                    .unwrap_or_else(|_| json!({"not-json": String::from_utf8_lossy(&bytes)}))
            });
            (status, v)
        })
    }

    fn send(&mut self, level: Level, body: &str) -> Option<Value> {
        let with = |token: &str| Caller {
            token: Some(token.to_string()),
            ..Caller::local()
        };
        match level {
            Level::Engine => self.engine.handle_message(&mut self.conn, body).response,
            Level::App => {
                self.app
                    .dispatch_blocking(body, &with(&self.token))
                    .response
            }
            Level::AppAnon => self.app.dispatch_blocking(body, &Caller::local()).response,
            Level::AppEnded => {
                self.app
                    .dispatch_blocking(body, &with(&self.ended))
                    .response
            }
            Level::Serve => {
                self.serve
                    .dispatch_blocking(body, &Caller::local())
                    .response
            }
            // Through `Levels::http`, with the status.
            Level::Http | Level::HttpApp => None,
        }
    }

    /// Fingerprints of the databases a level reaches: the engine's, the session's database in app
    /// mode (a call without a database reaches none: `engine::artifacts`), or `serve`'s single
    /// database.
    fn state(&self, level: Level) -> String {
        match level {
            Level::Engine => fingerprint(&self.conn),
            Level::App | Level::AppAnon | Level::AppEnded | Level::HttpApp => self
                .app
                .with_base(&self.base, |c| Ok(fingerprint(c)))
                .unwrap_or_else(|e| format!("error {e}")),
            Level::Serve | Level::Http => self
                .serve
                .with_base(server::auth::SINGLE_BASE, |c| Ok(fingerprint(c)))
                .unwrap_or_else(|e| format!("error {e}")),
        }
    }
}

struct Allowed {
    owner: String,
    pin: String,
}

/// `(row, level) → (owner, pin)` of `envelope.allow`, with the problems of the list itself.
fn allowed(rows: &BTreeMap<&str, &Row>) -> (BTreeMap<(String, Level), Allowed>, Vec<String>) {
    let mut out = BTreeMap::new();
    let mut problems = Vec::new();
    for (n, line) in ALLOW.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let at = format!("envelope.allow:{}", n + 1);
        let mut parts = line.splitn(5, ' ');
        let (Some(row), Some(level), Some(owner), Some(pin), Some(why)) = (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        ) else {
            problems.push(format!(
                "{at}: «{line}» — `<рядок> <рівень> <власник> <відбиток> — <чому>`"
            ));
            continue;
        };
        let Some(level) = Level::parse(level) else {
            problems.push(format!("{at}: невідомий рівень «{level}»"));
            continue;
        };
        if !OWNERS.contains(&owner) || !why.starts_with("— ") || why.chars().count() < 6 {
            problems.push(format!(
                "{at}: власник U1 чи U5 і причина після «— »: «{line}»"
            ));
        }
        match rows.get(row) {
            None => problems.push(format!("{at}: немає рядка «{row}»")),
            Some(r) if !r.levels().contains(&level) => problems.push(format!(
                "{at}: рядок «{row}» не йде на рівні «{}»",
                level.code()
            )),
            Some(_) => {}
        }
        let entry = Allowed {
            owner: owner.to_string(),
            pin: pin.to_string(),
        };
        if out.insert((row.to_string(), level), entry).is_some() {
            problems.push(format!("{at}: повтор «{row} {}»", level.code()));
        }
    }
    (out, problems)
}

fn short(v: Option<&Value>) -> String {
    let text = v.map_or_else(|| "(немає відповіді)".to_string(), Value::to_string);
    if text.chars().count() > 400 {
        format!("{}…", text.chars().take(400).collect::<String>())
    } else {
        text
    }
}

/// Every row on every level gives either the target response with the databases untouched, or a
/// listed difference that still gives its pinned response.
#[test]
fn every_level_answers_the_envelope_as_the_table_says() {
    let table: Table = serde_yaml::from_str(TABLE).expect("envelope.yaml");
    let mut rows: BTreeMap<&str, &Row> = BTreeMap::new();
    let mut problems = Vec::new();
    let mut unreachable = 0;
    for row in &table.rows {
        if rows.insert(row.id.as_str(), row).is_some() {
            problems.push(format!("рядок «{}» двічі", row.id));
        }
        if let Expect::Word(w) = &row.expect
            && w != "nothing"
        {
            problems.push(format!("{}: невідоме очікування «{w}»", row.id));
        }
        if row.unreachable.is_some() {
            unreachable += 1;
            if !row.owner.as_deref().is_some_and(|o| OWNERS.contains(&o)) {
                problems.push(format!(
                    "{}: недосяжний рядок без власника U1 чи U5",
                    row.id
                ));
            }
        } else if row.owner.is_some() {
            problems.push(format!("{}: власник — лише в недосяжного рядка", row.id));
        }
    }
    let (allow, list_problems) = allowed(&rows);
    problems.extend(list_problems);
    if allow.len() != ALLOWED {
        problems.push(format!(
            "у envelope.allow {} пар, а ALLOWED = {ALLOWED}: перелік лише скорочується — знизьте число разом з рядками, а нова розбіжність — знахідка, не рядок",
            allow.len()
        ));
    }
    if unreachable != UNREACHABLE {
        problems.push(format!(
            "недосяжних рядків {unreachable}, а UNREACHABLE = {UNREACHABLE}"
        ));
    }

    let mut levels = Levels::new();
    let mut differs: BTreeMap<String, usize> = BTreeMap::new();
    let mut checked = 0;
    for row in &table.rows {
        let body = row.body();
        let sent = row.repeat.as_ref().map_or(0, Repeat::count);
        if row.transport_only() && row.levels().iter().any(|l| !l.over_http()) {
            problems.push(format!(
                "{}: рядок транспорту йде лише на рівнях http і http-app",
                row.id
            ));
        }
        let mut first_same: Option<(Level, Option<Value>)> = None;
        for level in row.levels() {
            let before = levels.state(level);
            let (status, got) = match level {
                Level::Http | Level::HttpApp => {
                    let (status, got) = levels.http(level, row);
                    (Some(status), got)
                }
                Level::Engine | Level::App | Level::AppAnon | Level::AppEnded | Level::Serve => {
                    (None, levels.send(level, &body))
                }
            };
            let wrote = levels.state(level) != before;
            checked += 1;
            let mut wrong = mismatch(&row.expect, got.as_ref(), sent);
            let want_status = row.status.unwrap_or(match &row.expect {
                Expect::Word(_) => 204,
                Expect::Batch { .. } | Expect::Each { .. } | Expect::One(_) => 200,
            });
            if wrong.is_none()
                && let Some(status) = status
                && status != want_status
            {
                wrong = Some(format!("HTTP {status}, чекали {want_status}"));
            }
            if wrong.is_none() && wrote && !row.writes.contains(&level) {
                wrong = Some("виклик змінив базу рівня (журнал змін чи схему)".into());
            }
            // Invariant 11, one envelope: an error-only row gives the same bytes on every level.
            if wrong.is_none() && row.expect.only_errors() {
                match &first_same {
                    None => first_same = Some((level, got.clone())),
                    Some((l, v)) if *v != got => {
                        wrong = Some(format!(
                            "не та сама відповідь, що на рівні «{}»: {}",
                            l.code(),
                            short(v.as_ref())
                        ));
                    }
                    Some(_) => {}
                }
            }
            let now = pin(got.as_ref(), wrote);
            match (wrong, allow.get(&(row.id.clone(), level))) {
                (Some(_), Some(a)) if a.pin == now => {
                    *differs.entry(a.owner.clone()).or_default() += 1;
                }
                (Some(w), Some(a)) => problems.push(format!(
                    "{} [{}]: відповідь пари змінилась — у переліку {}, тепер {now} ({w})\n    отримано: {}",
                    row.id,
                    level.code(),
                    a.pin,
                    short(got.as_ref())
                )),
                (None, Some(a)) => problems.push(format!(
                    "{} [{}]: уже як у таблиці — приберіть рядок з envelope.allow і знизьте ALLOWED ({})",
                    row.id,
                    level.code(),
                    a.owner
                )),
                (Some(w), None) => problems.push(format!(
                    "{} [{}] ({}): {w}\n    надіслано: {}\n    отримано: {} (відбиток {now})",
                    row.id,
                    level.code(),
                    row.what,
                    short(Some(&Value::String(body.chars().take(400).collect()))),
                    short(got.as_ref())
                )),
                (None, None) => {}
            }
        }
    }
    assert!(checked > 250, "{checked}");
    println!(
        "конверт: {} рядків ({unreachable} недосяжний), {checked} пар (рядок, рівень), відомих розбіжностей {differs:?}",
        table.rows.len()
    );
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
