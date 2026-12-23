//! The `ledgerd` log: `tracing` to the console and, in the app mode, to
//! `logs/ledgerd-YYYY-MM-DD.log` in the data directory (a new file every day; files older than
//! [`KEEP_DAYS`] days are removed at startup). RPC errors are logged with only the method and code,
//! never with the request body, which may contain employees' names and tax numbers.
//!
//! The last [`TAIL_LINES`] lines are also kept in memory ([`tail`]) for bug reports: a report
//! carries the end of this process's log in every mode, with or without a log file.
//!
//! `--log-format json` ([`init_json`]) writes one JSON object per line to stdout (the log of a
//! container or a collector) and, with `OBLIK_LOG_FILES=on` and a data directory, the same lines to
//! `logs/ledgerd-YYYY-MM-DD.jsonl` (kept [`KEEP_DAYS`] days, like the text files). A server
//! (`ledgerd serve --data-dir`, or any `serve` with the JSON format) also logs every RPC request
//! ([`RequestLog`]): the database, the method, `requestId`, the error code and kind, the duration,
//! who called (user and session ids, a person or an agent), from which client, the object code (a
//! document or catalog type, a report code), what the call changed, and why a login was rejected
//! (`refusal`, a code from a closed list: [`note_refusal`]). It never logs parameter values, names
//! or the token. The fields are a contract for the stand's analytics.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rpc_kit::{Item, Message, WireError};
use serde_json::{Map, Value, json};

use chrono::NaiveDate;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// Days a log file is kept.
pub const KEEP_DAYS: i64 = 14;

fn filter() -> EnvFilter {
    EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"))
}

/// Lines of the log kept in memory for [`tail`].
pub const TAIL_LINES: usize = 500;

static TAIL: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

/// The last `n` lines of this process's log, oldest first.
pub fn tail(n: usize) -> Vec<String> {
    let t = TAIL.lock().unwrap_or_else(|p| p.into_inner());
    t.iter().skip(t.len().saturating_sub(n)).cloned().collect()
}

/// Appends lines to the in-memory tail (an event of `tracing` is one or more lines).
pub fn push_tail(text: &str) {
    let mut t = TAIL.lock().unwrap_or_else(|p| p.into_inner());
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        if t.len() == TAIL_LINES {
            t.pop_front();
        }
        t.push_back(line.to_string());
    }
}

/// The writer of one event into the in-memory tail: buffered, pushed when dropped.
#[derive(Default)]
pub struct TailWriter(Vec<u8>);

impl Write for TailWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Drop for TailWriter {
    fn drop(&mut self) {
        if !self.0.is_empty() {
            push_tail(&String::from_utf8_lossy(&self.0));
        }
    }
}

fn tail_layer<S>() -> impl tracing_subscriber::Layer<S>
where
    S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>,
{
    tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .with_writer(TailWriter::default)
}

/// Console logging only (`serve` and the service commands).
pub fn init_console() {
    let console_layer = tracing_subscriber::fmt::layer().with_writer(std::io::stderr);
    #[expect(
        clippy::let_underscore_must_use,
        reason = "a subscriber already set (a second start of logging in one process: tests, `app` after a service command) keeps logging"
    )]
    let _ = tracing_subscriber::registry()
        .with(filter())
        .with(console_layer)
        .with(tail_layer())
        .try_init();
}

/// Console plus a daily file in `dir`.
pub fn init_with_file(dir: &Path) {
    if let Err(e) = remove_old(dir, crate::clock::local_now().date_naive()) {
        eprintln!("Старі журнали не видалено: {e}");
    }
    let file_layer = tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .with_writer(Mutex::new(DailyFile::new(dir.to_path_buf())));
    let console_layer = tracing_subscriber::fmt::layer().with_writer(std::io::stderr);
    #[expect(
        clippy::let_underscore_must_use,
        reason = "a subscriber already set (a second start of logging in one process: tests, `app` after a service command) keeps logging"
    )]
    let _ = tracing_subscriber::registry()
        .with(filter())
        .with(console_layer)
        .with(file_layer)
        .with(tail_layer())
        .try_init();
}

/// JSON lines on stdout (and the in-memory tail): `--log-format json`; with `files` (the `logs/`
/// of a data directory, `OBLIK_LOG_FILES=on`) also into its daily `ledgerd-YYYY-MM-DD.jsonl`.
pub fn init_json(files: Option<&Path>) {
    let mut layer = JsonLayer::new(std::io::stdout);
    if let Some(dir) = files {
        if let Err(e) = remove_old(dir, crate::clock::local_now().date_naive()) {
            eprintln!("Старі журнали не видалено: {e}");
        }
        layer = layer.with_file(dir.to_path_buf());
    }
    #[expect(
        clippy::let_underscore_must_use,
        reason = "a subscriber already set (a second start of logging in one process: tests, `app` after a service command) keeps logging"
    )]
    let _ = tracing_subscriber::registry()
        .with(filter())
        .with(layer)
        .with(tail_layer())
        .try_init();
}

/// A layer that writes each event as one JSON object: `ts` (UTC, RFC 3339 with milliseconds),
/// `level`, `target`, `msg` and the event's fields. With a file, the same line also goes to a
/// directory's daily `.jsonl` file (byte for byte, so a reader of both sources sees it twice and
/// can drop the copy).
pub struct JsonLayer<W> {
    make_writer: W,
    file: Option<Mutex<DailyFile>>,
}

impl<W> JsonLayer<W> {
    pub fn new(make_writer: W) -> Self {
        JsonLayer {
            make_writer,
            file: None,
        }
    }

    /// Also writes every line into `ledgerd-YYYY-MM-DD.jsonl` of `dir`.
    pub fn with_file(mut self, dir: PathBuf) -> Self {
        self.file = Some(Mutex::new(DailyFile::jsonl(dir)));
        self
    }
}

impl<S, W> tracing_subscriber::Layer<S> for JsonLayer<W>
where
    S: tracing::Subscriber,
    W: for<'a> tracing_subscriber::fmt::MakeWriter<'a> + 'static,
{
    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        _ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let line = json_line(event, crate::clock::now());
        let mut w = self.make_writer.make_writer();
        // A line of the log that cannot be written has nowhere to be reported (as in the layers of
        // `tracing_subscriber::fmt`).
        #[expect(
            clippy::let_underscore_must_use,
            reason = "a failed write of the log has nowhere to be reported"
        )]
        let _ = writeln!(w, "{line}").and_then(|()| w.flush());
        if let Some(file) = &self.file {
            let mut f = file.lock().unwrap_or_else(|p| p.into_inner());
            #[expect(
                clippy::let_underscore_must_use,
                reason = "a failed write of the log has nowhere to be reported"
            )]
            let _ = writeln!(f, "{line}").and_then(|()| f.flush());
        }
    }
}

/// The JSON object of an event.
fn json_line(event: &tracing::Event<'_>, now: chrono::DateTime<chrono::Utc>) -> Value {
    let meta = event.metadata();
    let mut fields = Map::new();
    event.record(&mut JsonVisitor(&mut fields));
    let mut obj = Map::new();
    obj.insert(
        "ts".into(),
        json!(now.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
    );
    obj.insert("level".into(), json!(meta.level().as_str()));
    obj.insert("target".into(), json!(meta.target()));
    if let Some(msg) = fields.remove("message") {
        obj.insert("msg".into(), msg);
    }
    // The server extensions' fields appear in the line as its own fields.
    if let Some(Value::String(text)) = fields.remove(EXT_FIELD)
        && let Ok(Value::Object(ext)) = serde_json::from_str::<Value>(&text)
    {
        for (k, v) in ext {
            fields.entry(k).or_insert(v);
        }
    }
    for (k, v) in fields {
        // A field with the same name as one of the keys above keeps its value under another name.
        let key = if obj.contains_key(&k) {
            format!("field.{k}")
        } else {
            k
        };
        // A field the log writes as JSON text is an object of the line, not a string.
        let v = match v {
            Value::String(text) if JSON_FIELDS.contains(&key.as_str()) => {
                match serde_json::from_str(&text) {
                    Ok(value) => value,
                    Err(_) => Value::String(text),
                }
            }
            other @ (Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::String(_)
            | Value::Array(_)
            | Value::Object(_)) => other,
        };
        obj.insert(key, v);
    }
    Value::Object(obj)
}

/// Event fields recorded as JSON text (`tracing` has no objects) and written as JSON values in a
/// JSON log line: `changes` of [`RequestLog`] and `detail` of a line written by a server extension
/// (`crate::extension`).
const JSON_FIELDS: &[&str] = &["changes", "detail"];

/// The field of a [`RequestLog`] line that carries the server extensions' fields
/// (`crate::extension::RequestLogExtension::fields`): a JSON object as text, whose keys the JSON
/// log puts into the line itself.
const EXT_FIELD: &str = "ext";

struct JsonVisitor<'a>(&'a mut Map<String, Value>);

impl tracing::field::Visit for JsonVisitor<'_> {
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        self.0.insert(field.name().into(), json!(value));
    }
    fn record_i64(&mut self, field: &tracing::field::Field, value: i64) {
        self.0.insert(field.name().into(), json!(value));
    }
    fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
        self.0.insert(field.name().into(), json!(value));
    }
    fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
        self.0.insert(field.name().into(), json!(value));
    }
    fn record_f64(&mut self, field: &tracing::field::Field, value: f64) {
        self.0.insert(field.name().into(), json!(value));
    }
    fn record_error(
        &mut self,
        field: &tracing::field::Field,
        value: &(dyn std::error::Error + 'static),
    ) {
        self.0.insert(field.name().into(), json!(value.to_string()));
    }
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        self.0
            .insert(field.name().into(), json!(format!("{value:?}")));
    }
}

/// Whether every RPC request is logged (on a server: `ledgerd serve --data-dir` or
/// `--log-format json`). The desktop does not log them, because its client polls every few seconds.
static REQUESTS: AtomicBool = AtomicBool::new(false);

/// Switches the log of RPC requests on or off (start-up).
pub fn set_request_log(on: bool) {
    REQUESTS.store(on, Ordering::Relaxed);
}

/// Whether RPC requests are logged.
pub fn request_log_on() -> bool {
    REQUESTS.load(Ordering::Relaxed)
}

/// The head of one message element: what the log may show of it, read from the element parsed by
/// the `rpc-kit` envelope (the dispatcher's own, `crate::rpc::parse`); the log never reads the
/// body. Of the parameters it reads only `requestId`, `baseId` and the [`object_of`] codes: the
/// rest may hold employees' names and tax numbers.
#[derive(Debug, Default, Clone, PartialEq)]
struct Head {
    method: Option<String>,
    /// The `id` the element's response carries; `None` for a notification and for `null`.
    id: Option<Value>,
    request_id: Option<String>,
    /// The database of a call without a token (`auth.login {baseId}`).
    base_id: Option<String>,
    object: Option<String>,
    /// `dryRun: true` (the boolean, as the dispatcher reads it): nothing the call writes is kept,
    /// and the log says so, because a read-only token's dry run of `doc.save` is not a write.
    dry_run: bool,
}

impl Head {
    fn of(item: &Item) -> Head {
        match item {
            Item::Request(r) => {
                let params = r.params();
                Head {
                    method: Some(r.method().to_string()),
                    id: r
                        .id()
                        .map(|id| id.as_value().clone())
                        .filter(|v| !v.is_null()),
                    request_id: params
                        .get("requestId")
                        .filter(|v| !v.is_null())
                        .map(|r| match r {
                            Value::String(s) => s.clone(),
                            other @ (Value::Null
                            | Value::Bool(_)
                            | Value::Number(_)
                            | Value::Array(_)
                            | Value::Object(_)) => other.to_string(),
                        }),
                    base_id: params.get("baseId").and_then(base_of),
                    object: object_of(params),
                    dry_run: crate::rpc::is_dry_run(params),
                }
            }
            // What the envelope refused: its method, if it had one, and the `id` of its answer.
            Item::Invalid(invalid) => Head {
                method: invalid.method().map(str::to_string),
                id: invalid
                    .answer(|_| Ok(()))
                    .map(|answer| answer["id"].clone())
                    .filter(|v| !v.is_null()),
                ..Head::default()
            },
        }
    }
}

/// A call's object code: the first parameter that names a metadata object and holds a code
/// ([`is_code`]). These are a document or catalog type (`type`, `doc.type`), a report, print form
/// or setting code (`code`, `report`), a regulated form (`form`) or a template (`template`).
fn object_of(params: &Value) -> Option<String> {
    [
        params.get("type"),
        params.get("doc").and_then(|d| d.get("type")),
        params.get("code"),
        params.get("report"),
        params.get("form"),
        params.get("template"),
    ]
    .into_iter()
    .flatten()
    .find_map(code_of)
}

/// Whether `text` is a metadata code and nothing else: lower-case Latin letters, digits, `_` and
/// `.`, starting with a letter, at most 80 characters (`trade.sales_invoice`, `trial_balance`).
/// Text a user typed (a name, a number, a comment) is not a code and never reaches the log.
pub fn is_code(text: &str) -> bool {
    let mut chars = text.chars();
    text.len() <= 80
        && chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.')
}

/// A database id (`k-1-tov-pryklad-treid-4275`): lower-case Latin letters, digits and `-`, at most
/// 80 characters.
fn base_of(v: &Value) -> Option<String> {
    v.as_str()
        .filter(|t| {
            !t.is_empty()
                && t.len() <= 80
                && t.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        })
        .map(str::to_string)
}

fn code_of(v: &Value) -> Option<String> {
    v.as_str().filter(|t| is_code(t)).map(str::to_string)
}

/// The kind of an error (`error.data.kind`: `VALIDATION`, `PERIOD_LOCKED`, …): upper-case Latin
/// letters, digits and `_`, at most 48 characters.
fn kind_of(v: &Value) -> Option<String> {
    v.as_str()
        .filter(|t| {
            !t.is_empty()
                && t.len() <= 48
                && t.chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        })
        .map(str::to_string)
}

/// A request's client, from its `User-Agent`: `web` (a browser), `desktop` (the desktop program's
/// Dart HTTP client) or `script` (anything else: a stand setup, a test). A channel request carries
/// the channel's name instead (`RequestLog::via`): the log knows no channel names; the channel
/// mount (`crate::channels`) supplies it.
pub fn client_of(user_agent: &str) -> Option<&'static str> {
    let ua = user_agent.trim();
    if ua.is_empty() {
        None
    } else if ua.starts_with("Mozilla/") {
        Some("web")
    } else if ua.starts_with("Dart/") {
        Some("desktop")
    } else {
        Some("script")
    }
}

/// Who made a call and what it changed, as the dispatcher knows it (`crate::rpc`): one per request
/// in a message, in request order.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CallMeta {
    /// The user of the token's session.
    pub user_id: Option<String>,
    /// The id of the session (never the token).
    pub session_id: Option<String>,
    /// `PERSON` (a login session) or `AGENT` (an agent token).
    pub actor: Option<&'static str>,
    /// The delegation label of a delegated agent token (the client chooses it; the server never
    /// compares it). `None` for any other call, including one with a stored agent token, so
    /// analytics can tell an agent the user delegated to from any other.
    pub delegation: Option<String>,
    /// The call is marked `background` (the client made it without the user).
    pub background: bool,
    /// What the call changed: `<entity>.<action>` → how many (`DOCUMENT.POSTED`: 1).
    pub changes: BTreeMap<String, u64>,
    /// The method the dispatcher found and ran (`None` if the request was answered before that: an
    /// invalid request or an unknown method). The log does not write this field; it takes the
    /// method from the request head.
    pub method: Option<String>,
    /// A secret serialized into the answer of the call (`engine::usecase::Secret`, the witness of
    /// the dispatcher): the answer is never compressed (`crate::compress`).
    pub secret: bool,
    /// Why the use case rejected the call (for `auth.login`: `WRONG_PASSWORD`, `EMPTY_PASSWORD`,
    /// …), as it noted it ([`note_refusal`]). A `&'static str` from a closed list, so it cannot be
    /// a name, password or any other request value.
    pub refusal: Option<&'static str>,
    /// How long the method may hold the database writer (`engine::usecase::UseCase::HOLD`):
    /// `writeHoldMs` is checked against this budget ([`RequestLog::finish`]).
    pub hold: Option<engine::usecase::Hold>,
    /// The method is a trial (`engine::usecase::Trial`): its hold of the writer is `trialHoldMs`.
    pub trial: bool,
    /// What a server extension's use case noted for its request's log line ([`note`]). The request
    /// log extensions (`crate::extension::RequestLogExtension`) write it together with what only
    /// the request knows.
    pub notes: Vec<Value>,
    /// The code of the object the use case named for the log ([`note_object`]) when the params
    /// do not name it.
    pub object: Option<String>,
}

thread_local! {
    /// The rejection reason the call on this thread noted ([`note_refusal`]), until the dispatcher
    /// takes it ([`take_refusal`]).
    static REFUSAL: Cell<Option<&'static str>> = const { Cell::new(None) };
    /// What the call on this thread noted for its request's log line ([`note`]), until the
    /// dispatcher takes it ([`take_notes`]).
    static NOTES: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
    /// The object the call on this thread named ([`note_object`]), until the dispatcher takes it
    /// ([`take_object`]).
    static OBJECT: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Notes why the call on this thread is rejected: a code from its use case's closed list
/// (`LoginRefusal::code` for `auth.login`), never a request value. The dispatcher puts it on the
/// call's log line (`refusal`), just as it records the witness of a secret
/// (`crate::rpc::handle_logged`); the call's response does not change.
pub fn note_refusal(code: &'static str) {
    REFUSAL.with(|r| r.set(Some(code)));
}

/// The refusal noted on this thread since the last take ([`note_refusal`]), cleared.
pub fn take_refusal() -> Option<&'static str> {
    REFUSAL.with(Cell::take)
}

/// Gives the request log what an extension's use case on this thread checked for it. The use case
/// knows what it received; only the request knows who sent it (its headers), so the request log
/// extensions write it (`crate::extension::RequestLogExtension`). The dispatcher puts it on the
/// call's [`CallMeta`], as it does the rejection reason.
pub fn note(value: Value) {
    NOTES.with(|n| n.borrow_mut().push(value));
}

/// What was noted on this thread since the last take ([`note`]), cleared.
pub fn take_notes() -> Vec<Value> {
    NOTES.with(|n| std::mem::take(&mut *n.borrow_mut()))
}

/// Names the object of the call on this thread for its log line (`object`) when its params do not:
/// a code its use case checked (the code of a database that an extension opens by its own code),
/// never a value as the request gave it.
pub fn note_object(code: &str) {
    OBJECT.with(|o| *o.borrow_mut() = Some(code.to_string()));
}

/// The object noted on this thread since the last take ([`note_object`]), cleared.
pub fn take_object() -> Option<String> {
    OBJECT.with(|o| o.borrow_mut().take())
}

impl CallMeta {
    /// Counts the changes of the call (`engine::Change`: entity and action, never the id).
    pub fn count_change(&mut self, entity: &str, action: &str) {
        *self
            .changes
            .entry(format!("{entity}.{action}"))
            .or_default() += 1;
    }
}

/// The log of one `POST /rpc`: started before the call ([`RequestLog::start`]), given the message
/// the envelope parsed ([`RequestLog::read`]) and written after the call with the response
/// ([`RequestLog::finish`]). It takes no body: the `rpc-kit` envelope reads what the request is
/// once, within the batch limit, and the body is never read again for the log.
#[derive(Debug, Default)]
pub struct RequestLog {
    heads: Vec<Head>,
    /// How many elements a message refused as a whole had ([`RequestLog::refused_whole`]): its
    /// one line shows it as `batch`.
    refused: Option<usize>,
    base: Option<String>,
    /// The endpoint other than `/rpc` the request came through (a channel:
    /// `crate::channels`), shown as `via`.
    via: Option<Cow<'static, str>>,
    /// [`client_of`] the request, or the name of its channel.
    client: Option<Cow<'static, str>>,
    /// How long the database lease waited and held the write connection ([`RequestLog::lease`]);
    /// one lease covers the whole message.
    lease: crate::pool::LeaseTimes,
    /// What server extensions add to this request's log ([`RequestLog::extended`]): fields on every
    /// line and the notes of its calls.
    extensions: Vec<std::sync::Arc<dyn crate::extension::RequestLogExtension>>,
}

impl RequestLog {
    /// Starts the log of a request with its token's database, before the message is read; `None` if
    /// requests are not logged. The database comes from the single token grammar
    /// (`crate::auth::bearer`). A token that matches none of the server's grammars (a delegated one
    /// with one dot or `~` too many, a stored one with `.x` after it) shows no database, so no part
    /// of a secret ever ends up in `baseId`.
    pub fn start(token: Option<&str>) -> Option<RequestLog> {
        if !request_log_on() {
            return None;
        }
        let base = token
            .and_then(crate::auth::bearer)
            .map(|b| b.base().as_str().to_string());
        Some(RequestLog {
            // A log that is never given its message still writes a line, without a method.
            heads: vec![Head::default()],
            base,
            ..RequestLog::default()
        })
    }

    /// The database of the request's token.
    pub fn base(&self) -> Option<&str> {
        self.base.as_deref()
    }

    /// Adds what a server extension contributes to this request's log
    /// (`crate::extension::ExtensionHooks::request_log`): its fields on every line (`ext`, which
    /// the JSON log puts into the line itself) and the calls' notes ([`note`]), which are passed to
    /// it.
    pub fn extended(
        mut self,
        extension: std::sync::Arc<dyn crate::extension::RequestLogExtension>,
    ) -> RequestLog {
        self.extensions.push(extension);
        self
    }

    /// The extensions' fields as one JSON object (text), or `None` if there are none.
    fn ext_fields(&self) -> Option<String> {
        let fields: Map<String, Value> = self
            .extensions
            .iter()
            .flat_map(|e| e.fields())
            .map(|(k, v)| (k.to_string(), Value::String(v)))
            .collect();
        (!fields.is_empty()).then(|| Value::Object(fields).to_string())
    }

    /// How many lines [`RequestLog::finish`] writes.
    pub fn lines(&self) -> usize {
        self.heads.len()
    }

    /// [`RequestLog::start`] with the message read.
    pub fn of(msg: Result<&Message, &WireError>, token: Option<&str>) -> Option<RequestLog> {
        let mut log = RequestLog::start(token)?;
        log.read(msg);
        Some(log)
    }

    /// Takes the heads from the message as the envelope parsed it, one per element. A message that
    /// could not be read (not JSON, an empty batch, a batch over its limit) gives one line without
    /// a method.
    pub fn read(&mut self, msg: Result<&Message, &WireError>) {
        self.heads = match msg {
            Ok(m) => m.items().iter().map(Head::of).collect(),
            Err(_) => vec![Head::default()],
        };
    }

    /// The message of `items` elements was rejected as a whole before any of it ran (over the limit
    /// for a message without a live session, `crate::rpc::bound_without_session`): one line for the
    /// rejection, with the count as `batch` and none of the message content.
    pub fn refused_whole(&mut self, items: usize) {
        self.heads = vec![Head::default()];
        self.refused = Some(items);
    }

    /// Records the message's database lease (`crate::pool::Lease`): how long it waited for the
    /// connection and held the write one, written on every line of the message, like `ms`.
    pub fn lease(&mut self, times: crate::pool::LeaseTimes) {
        self.lease = times;
    }

    /// The message's lease times ([`RequestLog::lease`]), used by the write queue tests to read how
    /// long a write waited and a trial held the writer.
    pub fn lease_times(&self) -> crate::pool::LeaseTimes {
        self.lease
    }

    /// Marks the request as coming through `path` rather than `/rpc`: a channel, for its own
    /// request and for each API call it made. Its client is the channel name (`/<name>` →
    /// `<name>`).
    pub fn via(mut self, path: impl Into<Cow<'static, str>>) -> RequestLog {
        let path = path.into();
        let name = path.trim_start_matches('/').to_string();
        self.client = (!name.is_empty()).then_some(Cow::Owned(name));
        self.via = Some(path);
        self
    }

    /// The `User-Agent` of the request: its [`client_of`].
    pub fn user_agent(mut self, user_agent: &str) -> RequestLog {
        if self.via.is_none() {
            self.client = client_of(user_agent).map(Cow::Borrowed);
        }
        self
    }

    /// Writes one line per call of the request: `baseId`, `method`, `requestId`, `code` and
    /// `errorKind` (of an error), `refusal` (why the use case rejected it, [`note_refusal`]), `ms`
    /// (for the whole request), `batch` (the size, for a batch), `via` (an endpoint other than
    /// `/rpc`), `client` and `object`. From `calls` (what the dispatcher knows, one per request)
    /// come `userId`, `sessionId`, `actor`, `delegation` (a delegated agent token's label),
    /// `background`, `dryRun` (a dry run: nothing kept) and `changes`. From the database lease
    /// ([`RequestLog::lease`]) come `readWaitMs`, `writeWaitMs`, `writeQueue` and `writeHoldMs`
    /// (`trialHoldMs` for a trial run, which gives way). A single call that held the writer also
    /// gets its hold class (`writeHoldClass`, [`CallMeta::hold`]) and `writeHoldOver` if it held
    /// longer than the class budget. The server extensions' fields ([`RequestLog::extended`]) are
    /// added too.
    pub fn finish(&self, response: Option<&Value>, calls: &[CallMeta], elapsed: Duration) {
        let ext = self.ext_fields();
        for c in self.calls(response, calls, elapsed) {
            // Check the writer hold against the method class budget; over it, log a warning and
            // count it for `/health` (`engine::platform::steps::holds`).
            let held = c.checked_hold();
            let over = held.is_some_and(|(hold, took)| {
                // saturate: a call without a method (a batch frame) is noted unnamed
                engine::platform::steps::holds::note(c.method.as_deref().unwrap_or(""), hold, took)
            });
            let changes = (!c.changes.is_empty()).then(|| {
                let counts: Map<String, Value> = c
                    .changes
                    .iter()
                    .map(|(k, n)| (k.clone(), json!(n)))
                    .collect();
                Value::Object(counts).to_string()
            });
            tracing::info!(
                target: "oblik::rpc",
                baseId = c.base_id.as_deref(),
                method = c.method.as_deref(),
                requestId = c.request_id.as_deref(),
                code = c.code,
                errorKind = c.error_kind.as_deref(),
                refusal = c.refusal,
                ms = c.ms,
                batch = c.batch,
                via = self.via.as_deref(),
                client = c.client.as_deref(),
                object = c.object.as_deref(),
                userId = c.user_id.as_deref(),
                sessionId = c.session_id.as_deref(),
                actor = c.actor,
                delegation = c.delegation.as_deref(),
                background = c.background.then_some(true),
                dryRun = c.dry_run.then_some(true),
                changes = changes.as_deref(),
                readWaitMs = c.lease.read_wait.map(millis),
                writeWaitMs = c.lease.write_wait.map(millis),
                writeQueue = c.lease.write_queue,
                writeHoldMs = c.lease.write_hold.filter(|_| !c.trial).map(millis),
                trialHoldMs = c.lease.write_hold.filter(|_| c.trial).map(millis),
                writeHoldClass = held.map(|(hold, _)| hold.code()),
                writeHoldOver = over.then_some(true),
                ext = ext.as_deref(),
                "запит RPC"
            );
        }
        for extension in &self.extensions {
            for c in calls {
                extension.write(
                    &c.notes,
                    crate::extension::CallIds {
                        base: self.base.as_deref(),
                        session: c.session_id.as_deref(),
                        user: c.user_id.as_deref(),
                    },
                );
            }
        }
    }

    /// The request's calls with what the log shows for each. `calls` are matched to the requests by
    /// order when there is one per request; otherwise (a batch the log could not read item by item)
    /// none are used.
    pub fn calls(
        &self,
        response: Option<&Value>,
        calls: &[CallMeta],
        elapsed: Duration,
    ) -> Vec<LoggedCall> {
        let responses: Vec<&Value> = match response {
            Some(Value::Array(items)) => items.iter().collect(),
            Some(v) => vec![v],
            None => Vec::new(),
        };
        // Responses by `id` (the JSON value as text; the first response per `id`): one pass instead
        // of a search per request, so a batch of N takes N steps, not N².
        let mut by_id: HashMap<String, &Value> = HashMap::with_capacity(responses.len());
        for r in &responses {
            if let Some(id) = r.get("id") {
                by_id.entry(id.to_string()).or_insert(r);
            }
        }
        // saturate: a duration beyond u64 milliseconds is the largest count of milliseconds
        let ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
        let lines = self.heads.len();
        // A message refused as a whole is one line with the count of its elements.
        let batch = match self.refused {
            Some(items) => items,
            None => lines,
        };
        let metas: Vec<Option<&CallMeta>> = if calls.len() == lines {
            calls.iter().map(Some).collect()
        } else {
            vec![None; lines]
        };
        self.heads
            .iter()
            .zip(metas)
            .map(|(h, meta)| {
                // A protocol error for a single request (unreadable JSON) is answered with
                // `id: null`, so a single request takes the only response.
                let single = || responses.first().copied().filter(|_| lines == 1);
                let answer = match &h.id {
                    Some(id) => by_id.get(&id.to_string()).copied().or_else(single),
                    None => single(),
                };
                let method = h.method.clone();
                // For a document named only by its id (`doc.post {id}`), take the type from the
                // response.
                let answered_type = || {
                    let result = answer.map(|r| &r["result"])?;
                    method
                        .as_deref()
                        .filter(|m| m.starts_with("doc."))
                        .and_then(|_| {
                            code_of(&result["type"]).or_else(|| code_of(&result["doc"]["type"]))
                        })
                };
                LoggedCall {
                    // The token's database, else the one a login names.
                    base_id: self.base.clone().or_else(|| h.base_id.clone()),
                    request_id: h.request_id.clone(),
                    // Otherwise what the use case named ([`note_object`]: the database an extension
                    // enters), otherwise the type in a document response.
                    object: h
                        .object
                        .clone()
                        .or_else(|| meta.and_then(|m| m.object.clone()))
                        .or_else(answered_type),
                    code: answer.and_then(|r| r["error"]["code"].as_i64()),
                    error_kind: answer.and_then(|r| kind_of(&r["error"]["data"]["kind"])),
                    refusal: meta.and_then(|m| m.refusal),
                    ms,
                    // saturate: a batch size that does not fit u64 is not logged
                    batch: u64::try_from(batch).ok().filter(|_| batch > 1),
                    client: self.client.clone(),
                    user_id: meta.and_then(|m| m.user_id.clone()),
                    session_id: meta.and_then(|m| m.session_id.clone()),
                    actor: meta.and_then(|m| m.actor),
                    delegation: meta.and_then(|m| m.delegation.clone()),
                    background: meta.is_some_and(|m| m.background),
                    dry_run: h.dry_run,
                    changes: match meta {
                        Some(m) => m.changes.clone(),
                        None => BTreeMap::new(),
                    },
                    lease: self.lease,
                    hold: meta.and_then(|m| m.hold),
                    trial: h.dry_run || meta.is_some_and(|m| m.trial),
                    method,
                }
            })
            .collect()
    }
}

/// A duration (a wait or hold in the request log) in whole milliseconds, saturating.
fn millis(d: Duration) -> u64 {
    d.as_secs()
        .saturating_mul(1000)
        .saturating_add(u64::from(d.subsec_millis()))
}

/// What the log shows of one call.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoggedCall {
    pub base_id: Option<String>,
    pub method: Option<String>,
    pub request_id: Option<String>,
    pub code: Option<i64>,
    pub error_kind: Option<String>,
    /// Why the use case refused ([`CallMeta::refusal`]).
    pub refusal: Option<&'static str>,
    pub ms: u64,
    pub batch: Option<u64>,
    pub client: Option<Cow<'static, str>>,
    pub object: Option<String>,
    pub user_id: Option<String>,
    pub session_id: Option<String>,
    pub actor: Option<&'static str>,
    pub delegation: Option<String>,
    pub background: bool,
    /// The call is a dry run (`dryRun: true`): nothing of it is kept.
    pub dry_run: bool,
    pub changes: BTreeMap<String, u64>,
    /// How long the message's database lease waited and held the write connection.
    pub lease: crate::pool::LeaseTimes,
    /// [`CallMeta::hold`].
    pub hold: Option<engine::usecase::Hold>,
    /// A trial run (a trial, [`CallMeta::trial`], or a dry run). It gives way to every waiting
    /// writer (`engine::platform::trial`), so the time it holds the writer is logged as
    /// `trialHoldMs`, separate from `writeHoldMs`, and is not checked against a class budget.
    pub trial: bool,
}

impl LoggedCall {
    /// The hold class that a single call which held the writer is checked against
    /// (`writeHoldClass`). A batch is not checked: its hold is that of the whole message.
    fn checked_hold(&self) -> Option<(engine::usecase::Hold, Duration)> {
        match (self.hold, self.lease.write_hold, self.batch) {
            (Some(h), Some(took), None) if !self.trial => Some((h, took)),
            _ => None,
        }
    }
}

/// `ledgerd-YYYY-MM-DD.log`.
pub fn file_name(day: NaiveDate) -> String {
    format!("ledgerd-{}.log", day.format("%Y-%m-%d"))
}

/// `ledgerd-YYYY-MM-DD.jsonl`: the JSON log ([`init_json`] with files).
pub fn json_file_name(day: NaiveDate) -> String {
    format!("ledgerd-{}.jsonl", day.format("%Y-%m-%d"))
}

/// A writer that appends to the file of the current day.
pub struct DailyFile {
    dir: PathBuf,
    name: fn(NaiveDate) -> String,
    current: Option<(NaiveDate, File)>,
}

impl DailyFile {
    /// The text log: [`file_name`].
    pub fn new(dir: PathBuf) -> Self {
        DailyFile {
            dir,
            name: file_name,
            current: None,
        }
    }

    /// The JSON log: [`json_file_name`].
    pub fn jsonl(dir: PathBuf) -> Self {
        DailyFile {
            dir,
            name: json_file_name,
            current: None,
        }
    }

    fn file(&mut self) -> std::io::Result<&mut File> {
        let today = crate::clock::local_now().date_naive();
        let current = match self.current.take() {
            Some((day, f)) if day == today => (day, f),
            // A new day (the file of the old one is closed) or the first line.
            Some(_) | None => {
                std::fs::create_dir_all(&self.dir)?;
                // Prune here too, so a process that runs for weeks (a stand server) keeps
                // [`KEEP_DAYS`] days, not just one that restarts every day.
                if let Err(e) = remove_old(&self.dir, today) {
                    eprintln!("Старі журнали не видалено: {e}");
                }
                let f = OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(self.dir.join((self.name)(today)))?;
                (today, f)
            }
        };
        Ok(&mut self.current.insert(current).1)
    }
}

impl Write for DailyFile {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.file()?.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match &mut self.current {
            Some((_, f)) => f.flush(),
            None => Ok(()),
        }
    }
}

/// Removes `ledgerd-*.log` and `ledgerd-*.jsonl` files older than [`KEEP_DAYS`] days.
pub fn remove_old(dir: &Path, today: NaiveDate) -> std::io::Result<Vec<String>> {
    let mut removed = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(removed);
    };
    // saturate: a directory entry that cannot be read is skipped by the cleanup of old logs
    for e in entries.filter_map(|e| e.ok()) {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(day) = name
            .strip_prefix("ledgerd-")
            .and_then(|s| s.strip_suffix(".log").or_else(|| s.strip_suffix(".jsonl")))
            // saturate: a file name whose date does not parse is not one of our logs and is left
            // alone
            .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
        else {
            continue;
        };
        if (today - day).num_days() > KEEP_DAYS {
            std::fs::remove_file(e.path())?;
            removed.push(name);
        }
    }
    removed.sort();
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up login token for the database `baza-0a1b` that fits the token grammar (a
    /// 43-character secret, `crate::auth::bearer`): the log shows its database, never the rest.
    const MADE_UP_TOKEN: &str = "baza-0a1b.made-up-secret-of-the-test-0000000000000000";

    #[test]
    fn old_logs_are_removed_after_fourteen_days() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "ledgerd-2026-10-01.log",
            "ledgerd-2026-10-01.jsonl",
            "ledgerd-2026-10-16.log",
            "ledgerd-2026-10-30.log",
            "other.log",
        ] {
            std::fs::write(dir.path().join(name), "x").unwrap();
        }
        let today = NaiveDate::from_ymd_opt(2026, 10, 30).unwrap();
        let removed = remove_old(dir.path(), today).unwrap();
        assert_eq!(
            removed,
            vec![
                "ledgerd-2026-10-01.jsonl".to_string(),
                "ledgerd-2026-10-01.log".to_string()
            ]
        );
        assert!(dir.path().join("ledgerd-2026-10-16.log").exists());
        assert!(dir.path().join("other.log").exists());
    }

    /// A process that runs for weeks keeps fourteen days too: the file of a new day removes the
    /// old ones, not only the start.
    #[test]
    fn a_new_day_of_the_log_removes_the_old_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("ledgerd-2020-01-01.jsonl"), "x").unwrap();
        std::fs::write(dir.path().join("other.jsonl"), "x").unwrap();
        let mut file = DailyFile::jsonl(dir.path().to_path_buf());
        writeln!(file, "{{}}").unwrap();
        assert!(!dir.path().join("ledgerd-2020-01-01.jsonl").exists());
        assert!(dir.path().join("other.jsonl").exists());
        let today = json_file_name(crate::clock::local_now().date_naive());
        assert!(dir.path().join(today).exists());
    }

    #[test]
    fn the_tail_keeps_the_last_lines() {
        for i in 0..TAIL_LINES + 3 {
            let mut w = TailWriter::default();
            writeln!(w, "рядок {i}").unwrap();
        }
        let last = tail(2);
        assert_eq!(last.len(), 2);
        assert!(
            last[1].ends_with(&format!("рядок {}", TAIL_LINES + 2)),
            "{last:?}"
        );
        assert!(tail(TAIL_LINES * 2).len() <= TAIL_LINES);
    }

    /// A writer into a shared buffer for the JSON layer.
    #[derive(Clone, Default)]
    struct Buffer(std::sync::Arc<Mutex<Vec<u8>>>);

    impl Write for Buffer {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Buffer {
        type Writer = Buffer;
        fn make_writer(&'a self) -> Buffer {
            self.clone()
        }
    }

    #[test]
    fn the_json_log_is_one_object_a_line() {
        let buf = Buffer::default();
        let subscriber = tracing_subscriber::registry().with(JsonLayer::new(buf.clone()));
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(base = "a-0001", n = 3_u64, ok = true, "базу відкрито");
            tracing::warn!(target: "oblik::rpc", method = "doc.post", code = Some(1009_i64), absent = None::<&str>, "запит RPC");
        });
        let text = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
        let lines: Vec<Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 2, "{text}");
        assert_eq!(lines[0]["msg"], "базу відкрито");
        assert_eq!(lines[0]["level"], "INFO");
        assert_eq!(lines[0]["base"], "a-0001");
        assert_eq!(lines[0]["n"], 3);
        assert_eq!(lines[0]["ok"], true);
        assert!(lines[0]["ts"].as_str().unwrap().ends_with('Z'));
        assert_eq!(lines[1]["target"], "oblik::rpc");
        assert_eq!(lines[1]["level"], "WARN");
        assert_eq!(lines[1]["code"], 1009);
        assert!(lines[1].get("absent").is_none(), "{}", lines[1]);
    }

    /// A request log line shows the database, method, `requestId`, error code and kind, duration,
    /// object code, client, who called and what changed, but never parameter values or the token's
    /// secret.
    #[test]
    fn a_request_is_logged_without_its_parameters() {
        set_request_log(true);
        let body = json!([
            {"jsonrpc": "2.0", "id": 1, "method": "doc.save",
             "params": {"requestId": "r-1", "doc": {"type": "trade.sales_invoice",
                        "comment": "Іваненко Петро, РНОКПП 1234567890"}}},
            {"jsonrpc": "2.0", "id": 2, "method": "catalog.list", "params": {"type": "employee"}},
            // A value that is not a code (a name typed into a field called `code`) is not shown.
            {"jsonrpc": "2.0", "id": 3, "method": "catalog.find", "params": {"code": "Іваненко П."}},
        ])
        .to_string();
        let log = RequestLog::of(crate::rpc::parse(&body).as_ref(), Some(MADE_UP_TOKEN))
            .unwrap()
            .user_agent("Mozilla/5.0 (Macintosh) Chrome/130.0");
        let response = json!([
            {"jsonrpc": "2.0", "id": 1, "error": {"code": 1001, "message": "Іваненко…",
             "data": {"kind": "VALIDATION", "messages": [{"field": "doc.number"}]}}},
            {"jsonrpc": "2.0", "id": 2, "result": []},
            {"jsonrpc": "2.0", "id": 3, "result": []},
        ]);
        let mut saved = CallMeta {
            user_id: Some("01a2-user".into()),
            session_id: Some("01a2-session".into()),
            actor: Some("PERSON"),
            ..CallMeta::default()
        };
        saved.count_change("DOCUMENT", "SAVED");
        saved.count_change("DOCUMENT", "POSTED");
        saved.count_change("DOCUMENT", "POSTED");
        let polled = CallMeta {
            background: true,
            ..CallMeta::default()
        };
        let metas = [saved, polled, CallMeta::default()];
        let calls = log.calls(Some(&response), &metas, Duration::from_millis(42));
        assert_eq!(
            calls[0],
            LoggedCall {
                base_id: Some("baza-0a1b".into()),
                method: Some("doc.save".into()),
                request_id: Some("r-1".into()),
                code: Some(1001),
                error_kind: Some("VALIDATION".into()),
                refusal: None,
                ms: 42,
                batch: Some(3),
                client: Some("web".into()),
                object: Some("trade.sales_invoice".into()),
                user_id: Some("01a2-user".into()),
                session_id: Some("01a2-session".into()),
                actor: Some("PERSON"),
                delegation: None,
                background: false,
                dry_run: false,
                changes: [
                    ("DOCUMENT.POSTED".to_string(), 2),
                    ("DOCUMENT.SAVED".to_string(), 1)
                ]
                .into_iter()
                .collect(),
                lease: crate::pool::LeaseTimes::default(),
                hold: None,
                trial: false,
            }
        );
        assert_eq!(calls[1].object.as_deref(), Some("employee"));
        assert!(calls[1].background);
        assert_eq!(calls[1].user_id, None);
        assert_eq!(calls[2].object, None, "a name is not a code");
        let shown = format!("{calls:?}");
        assert!(
            !shown.contains("Іваненко") && !shown.contains("made-up-secret"),
            "{shown}"
        );
        // Metadata of another count than the requests (a batch the log could not read item by item)
        // is shown for none.
        let calls = log.calls(Some(&response), &metas[..1], Duration::ZERO);
        assert!(calls.iter().all(|c| c.user_id.is_none()));
        // A body that is not JSON: one line without a method; a protocol error of it is shown.
        let broken = RequestLog::of(crate::rpc::parse("{не json").as_ref(), None).unwrap();
        let err = json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700}});
        let calls = broken.calls(Some(&err), &[], Duration::ZERO);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, None);
        assert_eq!(calls[0].code, Some(-32700));
        // A numeric requestId is shown as its text; a document named by its id has the type of its
        // answer.
        let one = RequestLog::of(
            crate::rpc::parse(r#"{"jsonrpc":"2.0","id":7,"method":"doc.post","params":{"requestId":42,"id":"01a2-doc"}}"#).as_ref(),
            None,
        )
        .unwrap()
        .user_agent("Python-urllib/3.13");
        let answer = json!({"jsonrpc": "2.0", "id": 7, "result": {"id": "01a2-doc", "type": "cash.bank_payment"}});
        let calls = one.calls(Some(&answer), &[], Duration::ZERO);
        assert_eq!(calls[0].request_id.as_deref(), Some("42"));
        assert_eq!(calls[0].batch, None);
        assert_eq!(calls[0].object.as_deref(), Some("cash.bank_payment"));
        assert_eq!(calls[0].client.as_deref(), Some("script"));
        // A login names its database in the params.
        let login = RequestLog::of(
            crate::rpc::parse(r#"{"jsonrpc":"2.0","id":1,"method":"auth.login","params":{"baseId":"k-1-treid-4275","password":"секрет"}}"#).as_ref(),
            None,
        )
        .unwrap();
        let calls = login.calls(None, &[], Duration::ZERO);
        assert_eq!(calls[0].base_id.as_deref(), Some("k-1-treid-4275"));
        assert!(!format!("{calls:?}").contains("секрет"));
        // A channel request gets its channel's name whatever its `User-Agent` (no particular
        // channel here: any mount).
        let mcp = RequestLog::of(crate::rpc::parse(&body).as_ref(), None)
            .unwrap()
            .via("/mcp")
            .user_agent("Mozilla/5.0");
        assert_eq!(
            mcp.calls(None, &[], Duration::ZERO)[0].client.as_deref(),
            Some("mcp")
        );
        let other = RequestLog::of(crate::rpc::parse(&body).as_ref(), None)
            .unwrap()
            .via("/telegram");
        assert_eq!(
            other.calls(None, &[], Duration::ZERO)[0].client.as_deref(),
            Some("telegram")
        );
    }

    #[test]
    fn the_client_and_the_codes() {
        assert_eq!(
            client_of("Mozilla/5.0 (X11; Linux x86_64) Chrome/130"),
            Some("web")
        );
        assert_eq!(client_of("Dart/3.9 (dart:io)"), Some("desktop"));
        assert_eq!(client_of("curl/8.5.0"), Some("script"));
        assert_eq!(client_of(""), None);
        for code in ["trade.sales_invoice", "trial_balance", "employee", "a1"] {
            assert!(is_code(code), "{code}");
        }
        for text in [
            "",
            "Іваненко",
            "Trade",
            "1abc",
            "a b",
            "a-b",
            &"a".repeat(81),
        ] {
            assert!(!is_code(text), "{text}");
        }
    }

    /// A line of a request in the JSON log: the fields of its contract, `changes` an object, absent
    /// fields left out.
    #[test]
    fn the_json_line_of_a_request() {
        set_request_log(true);
        let buf = Buffer::default();
        let subscriber = tracing_subscriber::registry().with(JsonLayer::new(buf.clone()));
        let log = RequestLog::of(
            crate::rpc::parse(r#"{"jsonrpc":"2.0","id":1,"method":"doc.save","params":{"doc":{"type":"trade.sales_invoice"}}}"#).as_ref(),
            Some(MADE_UP_TOKEN),
        )
        .unwrap()
        .user_agent("Mozilla/5.0");
        let mut meta = CallMeta {
            user_id: Some("u-1".into()),
            session_id: Some("s-1".into()),
            actor: Some("PERSON"),
            ..CallMeta::default()
        };
        meta.count_change("DOCUMENT", "POSTED");
        let answer = json!({"jsonrpc": "2.0", "id": 1, "result": {}});
        tracing::subscriber::with_default(subscriber, || {
            log.finish(Some(&answer), &[meta], Duration::from_millis(5));
        });
        let text = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
        let line: Value = serde_json::from_str(text.trim()).unwrap();
        assert_eq!(line["target"], "oblik::rpc");
        assert_eq!(line["msg"], "запит RPC");
        assert_eq!(line["baseId"], "baza-0a1b");
        assert_eq!(line["method"], "doc.save");
        assert_eq!(line["object"], "trade.sales_invoice");
        assert_eq!(line["client"], "web");
        assert_eq!(line["userId"], "u-1");
        assert_eq!(line["sessionId"], "s-1");
        assert_eq!(line["actor"], "PERSON");
        assert_eq!(line["ms"], 5);
        assert_eq!(line["changes"], json!({"DOCUMENT.POSTED": 1}));
        for absent in [
            "code",
            "errorKind",
            // no refusal noted
            "refusal",
            "background",
            "batch",
            "via",
            "requestId",
            // A message without a database lease.
            "readWaitMs",
            "writeWaitMs",
            "writeQueue",
            "writeHoldMs",
        ] {
            assert!(line.get(absent).is_none(), "{absent}: {line}");
        }
    }

    /// A rejection reason noted on a thread is taken once (the next call on the thread starts
    /// without it), and the line writes the code from the call's meta.
    #[test]
    fn a_noted_refusal_is_taken_once_and_written() {
        assert_eq!(take_refusal(), None);
        note_refusal("WRONG_PASSWORD");
        assert_eq!(take_refusal(), Some("WRONG_PASSWORD"));
        assert_eq!(take_refusal(), None);
        set_request_log(true);
        let buf = Buffer::default();
        let subscriber = tracing_subscriber::registry().with(JsonLayer::new(buf.clone()));
        let log = RequestLog::of(
            crate::rpc::parse(
                r#"{"jsonrpc":"2.0","id":1,"method":"auth.login","params":{"baseId":"baza-0a1b"}}"#,
            )
            .as_ref(),
            None,
        )
        .unwrap();
        let meta = CallMeta {
            refusal: Some("EMPTY_PASSWORD"),
            ..CallMeta::default()
        };
        let answer = json!({"jsonrpc": "2.0", "id": 1, "error": {"code": 1001, "message": "x", "data": {"kind": "VALIDATION"}}});
        tracing::subscriber::with_default(subscriber, || {
            log.finish(Some(&answer), &[meta], Duration::from_millis(5));
        });
        let text = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
        let line: Value = serde_json::from_str(text.trim()).unwrap();
        assert_eq!(line["method"], "auth.login");
        assert_eq!(line["errorKind"], "VALIDATION");
        assert_eq!(line["refusal"], "EMPTY_PASSWORD");
    }

    /// What an extension of the server ([`RequestLog::extended`]) writes.
    #[derive(Debug, Default)]
    struct Probe {
        written: std::sync::Mutex<Vec<(Vec<Value>, Option<String>)>>,
    }

    impl crate::extension::RequestLogExtension for Probe {
        fn fields(&self) -> Vec<(&'static str, String)> {
            vec![
                ("visitorOfProbe", "v1".into()),
                ("method", "not-the-method".into()),
            ]
        }
        fn write(&self, notes: &[Value], call: crate::extension::CallIds<'_>) {
            self.written
                .lock()
                .unwrap()
                .push((notes.to_vec(), call.session.map(str::to_string)));
        }
    }

    /// The general request log hook: an extension's fields appear in the line itself (where names
    /// clash, the line's value wins), and what its use case noted on the thread is taken once and
    /// passed to the extension with the call ids.
    #[test]
    fn an_extension_adds_its_fields_and_writes_its_notes() {
        assert!(take_notes().is_empty());
        note(json!({"a": 1}));
        note(json!([2]));
        let notes = take_notes();
        assert_eq!(notes, vec![json!({"a": 1}), json!([2])]);
        assert!(take_notes().is_empty());
        set_request_log(true);
        let buf = Buffer::default();
        let subscriber = tracing_subscriber::registry().with(JsonLayer::new(buf.clone()));
        let probe = std::sync::Arc::new(Probe::default());
        let log = RequestLog::of(
            crate::rpc::parse(r#"{"jsonrpc":"2.0","id":1,"method":"x.y","params":{}}"#).as_ref(),
            None,
        )
        .unwrap()
        .extended(probe.clone());
        let meta = CallMeta {
            notes,
            session_id: Some("s1".into()),
            ..CallMeta::default()
        };
        let answer = json!({"jsonrpc": "2.0", "id": 1, "result": {}});
        tracing::subscriber::with_default(subscriber, || {
            log.finish(Some(&answer), &[meta], Duration::from_millis(5));
        });
        let text = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
        let line: Value = serde_json::from_str(text.trim()).unwrap();
        assert_eq!(line["visitorOfProbe"], "v1", "{line}");
        assert_eq!(line["method"], "x.y", "{line}");
        assert!(line.get("ext").is_none(), "{line}");
        let written = probe.written.lock().unwrap();
        assert_eq!(
            *written,
            vec![(vec![json!({"a": 1}), json!([2])], Some("s1".to_string()))]
        );
    }

    /// The line shows how long the message waited for its database connection and held the write
    /// connection, the same on every line of a batch, like `ms`. A message that only read has no
    /// write fields; one that only wrote has no read field.
    #[test]
    fn the_line_shows_the_waits_of_the_lease() {
        set_request_log(true);
        let line_of = |body: &str, times: crate::pool::LeaseTimes| -> Vec<Value> {
            let buf = Buffer::default();
            let subscriber = tracing_subscriber::registry().with(JsonLayer::new(buf.clone()));
            let mut log =
                RequestLog::of(crate::rpc::parse(body).as_ref(), Some(MADE_UP_TOKEN)).unwrap();
            log.lease(times);
            tracing::subscriber::with_default(subscriber, || {
                log.finish(None, &[], Duration::from_millis(15_000));
            });
            let text = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
            text.lines()
                .map(|l| serde_json::from_str(l).unwrap())
                .collect()
        };
        let wrote = line_of(
            r#"[{"jsonrpc":"2.0","id":1,"method":"closing.impact.start","params":{}},
                {"jsonrpc":"2.0","id":2,"method":"doc.get","params":{}}]"#,
            crate::pool::LeaseTimes {
                read_wait: None,
                write_wait: Some(Duration::from_micros(12_345_678)),
                write_queue: Some(2),
                write_hold: Some(Duration::from_millis(2_600)),
            },
        );
        assert_eq!(wrote.len(), 2);
        for line in &wrote {
            assert_eq!(line["ms"], 15_000, "{line}");
            assert_eq!(line["writeWaitMs"], 12_345, "{line}");
            assert_eq!(line["writeQueue"], 2, "{line}");
            assert_eq!(line["writeHoldMs"], 2_600, "{line}");
            assert!(line.get("readWaitMs").is_none(), "{line}");
        }
        let read = line_of(
            r#"{"jsonrpc":"2.0","id":1,"method":"doc.get","params":{}}"#,
            crate::pool::LeaseTimes {
                read_wait: Some(Duration::ZERO),
                ..crate::pool::LeaseTimes::default()
            },
        );
        assert_eq!(read[0]["readWaitMs"], 0, "{}", read[0]);
        for absent in ["writeWaitMs", "writeQueue", "writeHoldMs"] {
            assert!(read[0].get(absent).is_none(), "{absent}: {}", read[0]);
        }
    }

    /// The JSON log with files: the same line on stdout and in `ledgerd-YYYY-MM-DD.jsonl`.
    #[test]
    fn the_json_log_also_goes_to_a_daily_file() {
        let dir = tempfile::tempdir().unwrap();
        let buf = Buffer::default();
        let subscriber = tracing_subscriber::registry()
            .with(JsonLayer::new(buf.clone()).with_file(dir.path().to_path_buf()));
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(target: "oblik::rpc", method = "doc.list", "запит RPC");
        });
        let stdout = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
        let file = std::fs::read_to_string(
            dir.path()
                .join(json_file_name(crate::clock::local_now().date_naive())),
        )
        .unwrap();
        assert_eq!(file, stdout, "the same bytes in both");
        assert!(file.contains(r#""method":"doc.list""#), "{file}");
    }

    /// A log reader that parses the body itself (an untagged enum of the heads below, for which
    /// serde buffers the whole body), kept as the oracle of
    /// [`honest_requests_are_logged_as_before`].
    mod before_fix2 {
        use super::super::{CallMeta, LoggedCall, base_of, code_of, kind_of};
        use serde_json::Value;
        use std::collections::BTreeMap;
        use std::time::Duration;

        #[derive(Debug, Default, Clone, serde::Deserialize)]
        struct Head {
            #[serde(default)]
            method: Option<String>,
            #[serde(default)]
            id: Option<Value>,
            #[serde(default)]
            params: Option<HeadParams>,
        }

        #[derive(Debug, Default, Clone, serde::Deserialize)]
        struct HeadParams {
            #[serde(default, rename = "requestId")]
            request_id: Option<Value>,
            #[serde(default, rename = "baseId")]
            base_id: Option<Value>,
            #[serde(default, rename = "type")]
            type_: Option<Value>,
            #[serde(default)]
            code: Option<Value>,
            #[serde(default)]
            report: Option<Value>,
            #[serde(default)]
            form: Option<Value>,
            #[serde(default)]
            template: Option<Value>,
            #[serde(default)]
            doc: Option<HeadDoc>,
        }

        #[derive(Debug, Default, Clone, serde::Deserialize)]
        struct HeadDoc {
            #[serde(default, rename = "type")]
            type_: Option<Value>,
        }

        impl HeadParams {
            fn object(&self) -> Option<String> {
                let doc_type = self.doc.as_ref().and_then(|d| d.type_.as_ref());
                [
                    self.type_.as_ref(),
                    doc_type,
                    self.code.as_ref(),
                    self.report.as_ref(),
                    self.form.as_ref(),
                    self.template.as_ref(),
                ]
                .into_iter()
                .flatten()
                .find_map(code_of)
            }
        }

        pub fn calls(
            body: &str,
            token: Option<&str>,
            client: Option<&'static str>,
            response: Option<&Value>,
            calls: &[CallMeta],
            elapsed: Duration,
        ) -> Vec<LoggedCall> {
            #[derive(serde::Deserialize)]
            #[serde(untagged)]
            enum Message {
                One(Box<Head>),
                Batch(Vec<Head>),
            }
            let heads = match serde_json::from_str::<Message>(body) {
                Ok(Message::One(h)) => vec![*h],
                Ok(Message::Batch(b)) => b,
                Err(_) => vec![Head::default()],
            };
            let base = token
                .and_then(crate::auth::split_token)
                .map(|(base, _)| base.to_string());
            let responses: Vec<&Value> = match response {
                Some(Value::Array(items)) => items.iter().collect(),
                Some(v) => vec![v],
                None => Vec::new(),
            };
            let ms = u64::try_from(elapsed.as_millis()).unwrap();
            let batch = heads.len();
            let metas: Vec<Option<&CallMeta>> = if calls.len() == batch {
                calls.iter().map(Some).collect()
            } else {
                vec![None; batch]
            };
            heads
                .iter()
                .zip(metas)
                .map(|(h, meta)| {
                    let single = || responses.first().copied().filter(|_| batch == 1);
                    let answer = match &h.id {
                        Some(id) => responses
                            .iter()
                            .find(|r| r.get("id") == Some(id))
                            .copied()
                            .or_else(single),
                        None => single(),
                    };
                    let method = h.method.clone();
                    let answered_type = || {
                        let result = answer.map(|r| &r["result"])?;
                        method
                            .as_deref()
                            .filter(|m| m.starts_with("doc."))
                            .and_then(|_| {
                                code_of(&result["type"]).or_else(|| code_of(&result["doc"]["type"]))
                            })
                    };
                    LoggedCall {
                        base_id: base.clone().or_else(|| {
                            h.params
                                .as_ref()
                                .and_then(|p| p.base_id.as_ref())
                                .and_then(base_of)
                        }),
                        request_id: h.params.as_ref().and_then(|p| p.request_id.as_ref()).map(
                            |r| match r {
                                Value::String(s) => s.clone(),
                                other @ (Value::Null
                                | Value::Bool(_)
                                | Value::Number(_)
                                | Value::Array(_)
                                | Value::Object(_)) => other.to_string(),
                            },
                        ),
                        object: h
                            .params
                            .as_ref()
                            .and_then(HeadParams::object)
                            .or_else(answered_type),
                        code: answer.and_then(|r| r["error"]["code"].as_i64()),
                        error_kind: answer.and_then(|r| kind_of(&r["error"]["data"]["kind"])),
                        refusal: meta.and_then(|m| m.refusal),
                        ms,
                        batch: u64::try_from(batch).ok().filter(|_| batch > 1),
                        client: client.map(std::borrow::Cow::Borrowed),
                        user_id: meta.and_then(|m| m.user_id.clone()),
                        session_id: meta.and_then(|m| m.session_id.clone()),
                        actor: meta.and_then(|m| m.actor),
                        delegation: meta.and_then(|m| m.delegation.clone()),
                        background: meta.is_some_and(|m| m.background),
                        // The oracle does not know about dry runs, so its requests have none.
                        dry_run: false,
                        changes: match meta {
                            Some(m) => m.changes.clone(),
                            None => BTreeMap::new(),
                        },
                        // And the times of the lease: its messages have none.
                        lease: crate::pool::LeaseTimes::default(),
                        hold: None,
                        trial: false,
                        method,
                    }
                })
                .collect()
        }
    }

    /// The log reads the message the envelope parsed, not the body, yet for these honest requests
    /// it gives the same line as the reader of the body, field by field: a call, a batch with its
    /// responses in another order, a notification; an `id` as a number, a string and `null`;
    /// `requestId` as a string, a number and `null`; the codes `type`, `doc.type`, `code`,
    /// `report`, `form`, `template` and a login's `baseId`; with and without a token, with the
    /// dispatcher's callers and changes, and errors 1001 and 1007. What the envelope rejects
    /// (`params` not an object, an invalid element, a body that is not JSON) is deliberately logged
    /// differently and is not in the corpus.
    #[test]
    fn honest_requests_are_logged_as_before() {
        set_request_log(true);
        let r = |id: Value, method: &str, params: Value| json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        let messages: Vec<(Value, Value)> = vec![
            (
                r(
                    json!(1),
                    "doc.save",
                    json!({"requestId": "r-1", "doc": {"type": "trade.sales_invoice", "comment": "Іваненко"}}),
                ),
                json!({"jsonrpc": "2.0", "id": 1, "result": {"id": "d-1", "type": "trade.sales_invoice"}}),
            ),
            (
                r(
                    json!("a"),
                    "doc.post",
                    json!({"requestId": 42, "id": "d-1"}),
                ),
                json!({"jsonrpc": "2.0", "id": "a", "result": {"id": "d-1", "type": "cash.bank_payment"}}),
            ),
            (
                r(
                    json!(7),
                    "catalog.list",
                    json!({"type": "employee", "background": true}),
                ),
                json!({"jsonrpc": "2.0", "id": 7, "error": {"code": 1007, "message": "x", "data": {"kind": "SESSION_ENDED", "reason": "IDLE"}}}),
            ),
            (
                r(
                    json!(2),
                    "auth.login",
                    json!({"baseId": "k-1-treid-4275", "password": "секрет"}),
                ),
                json!({"jsonrpc": "2.0", "id": 2, "result": {"token": "t"}}),
            ),
            (
                json!({"jsonrpc": "2.0", "id": 3, "method": "system.info.get"}),
                json!({"jsonrpc": "2.0", "id": 3, "result": {}}),
            ),
            (
                r(
                    json!(null),
                    "report.run",
                    json!({"code": "trial_balance", "requestId": null}),
                ),
                json!({"jsonrpc": "2.0", "id": null, "result": {}}),
            ),
            (
                r(
                    json!(4),
                    "print.report",
                    json!({"report": "trial_balance", "form": "j1201", "template": "x"}),
                ),
                json!({"jsonrpc": "2.0", "id": 4, "error": {"code": 1001, "message": "x", "data": {"kind": "VALIDATION", "messages": []}}}),
            ),
        ];
        let meta = |i: usize| {
            let mut m = CallMeta {
                user_id: Some(format!("u-{i}")),
                session_id: Some(format!("s-{i}")),
                actor: Some(if i.is_multiple_of(2) {
                    "PERSON"
                } else {
                    "AGENT"
                }),
                background: i.is_multiple_of(3),
                ..CallMeta::default()
            };
            m.count_change("DOCUMENT", "SAVED");
            m
        };
        let mut checked = 0;
        for token in [None, Some(MADE_UP_TOKEN)] {
            // each one alone
            for (i, (message, answer)) in messages.iter().enumerate() {
                let body = message.to_string();
                for calls in [vec![], vec![meta(i)]] {
                    let new = RequestLog::of(crate::rpc::parse(&body).as_ref(), token)
                        .unwrap()
                        .user_agent("Dart/3.9 (dart:io)")
                        .calls(Some(answer), &calls, Duration::from_millis(9));
                    let old = before_fix2::calls(
                        &body,
                        token,
                        Some("desktop"),
                        Some(answer),
                        &calls,
                        Duration::from_millis(9),
                    );
                    assert_eq!(new, old, "{body}");
                    checked += 1;
                }
            }
            // A batch of all of them, with a notification, and its answers in another order.
            let mut batch: Vec<Value> = messages.iter().map(|(m, _)| m.clone()).collect();
            batch.push(
                json!({"jsonrpc": "2.0", "method": "presence.set", "params": {"requestId": "p"}}),
            );
            let mut answers: Vec<Value> = messages.iter().map(|(_, a)| a.clone()).collect();
            answers.reverse();
            let body = Value::Array(batch).to_string();
            let response = Value::Array(answers);
            let calls: Vec<CallMeta> = (0..=messages.len()).map(meta).collect();
            for calls in [calls.clone(), calls[..2].to_vec()] {
                let new = RequestLog::of(crate::rpc::parse(&body).as_ref(), token)
                    .unwrap()
                    .user_agent("Mozilla/5.0")
                    .calls(Some(&response), &calls, Duration::from_millis(31));
                let old = before_fix2::calls(
                    &body,
                    token,
                    Some("web"),
                    Some(&response),
                    &calls,
                    Duration::from_millis(31),
                );
                assert_eq!(new, old, "{body}");
                checked += 1;
            }
            // A notification alone: no answer.
            let body = json!({"jsonrpc": "2.0", "method": "presence.set"}).to_string();
            let new = RequestLog::of(crate::rpc::parse(&body).as_ref(), token)
                .unwrap()
                .calls(None, &[meta(1)], Duration::ZERO);
            let old = before_fix2::calls(&body, token, None, None, &[meta(1)], Duration::ZERO);
            assert_eq!(new, old, "{body}");
            checked += 1;
        }
        assert_eq!(checked, 34);
    }

    /// A message rejected as a whole is one line for the rejection with its element count, and none
    /// of its content: no methods, no `requestId`, no object codes.
    #[test]
    fn a_message_refused_as_a_whole_is_one_line() {
        set_request_log(true);
        let body = Value::Array(
            (1..=5)
                .map(|i| json!({"jsonrpc": "2.0", "id": i, "method": "catalog.list", "params": {"type": "employee", "requestId": "r"}}))
                .collect(),
        )
        .to_string();
        let mut log = RequestLog::of(crate::rpc::parse(&body).as_ref(), Some(MADE_UP_TOKEN))
            .unwrap()
            .user_agent("curl/8");
        log.refused_whole(5);
        let refusal = json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32600, "message": "x", "data": {"kind": "BATCH_TOO_LARGE_WITHOUT_SESSION", "maxItems": 4}}});
        let calls = log.calls(Some(&refusal), &[], Duration::from_millis(1));
        assert_eq!(
            calls,
            vec![LoggedCall {
                base_id: Some("baza-0a1b".into()),
                code: Some(-32600),
                error_kind: Some("BATCH_TOO_LARGE_WITHOUT_SESSION".into()),
                ms: 1,
                batch: Some(5),
                client: Some("script".into()),
                ..LoggedCall::default()
            }]
        );
        // A batch over the limit for any batch: the envelope did not read it, so one line.
        let past = format!(
            "[{}]",
            vec!["{}"; crate::rpc::MAX_BATCH_ITEMS + 1].join(",")
        );
        let log = RequestLog::of(crate::rpc::parse(&past).as_ref(), None).unwrap();
        let refusal = json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32600, "message": "x", "data": {"kind": "BATCH_TOO_LARGE", "maxItems": 200000}}});
        let calls = log.calls(Some(&refusal), &[], Duration::ZERO);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].error_kind.as_deref(), Some("BATCH_TOO_LARGE"));
        assert_eq!(calls[0].method, None);
    }

    /// A batch's lines are matched to its responses in one pass: 20 000 requests with responses in
    /// reverse order take a moment, even in a test build, not the minutes a search per request
    /// would take (N² comparisons of JSON values).
    #[test]
    fn a_long_batch_is_matched_to_its_answers_in_one_pass() {
        set_request_log(true);
        let n: u64 = 20_000;
        let body = Value::Array(
            (1..=n)
                .map(|i| json!({"jsonrpc": "2.0", "id": i, "method": "doc.get", "params": {"id": "d"}}))
                .collect(),
        )
        .to_string();
        let response = Value::Array(
            (1..=n)
                .rev()
                .map(|i| json!({"jsonrpc": "2.0", "id": i, "error": {"code": 1007, "data": {"kind": "NOT_LOGGED_IN"}}}))
                .collect(),
        );
        let log = RequestLog::of(crate::rpc::parse(&body).as_ref(), None).unwrap();
        let started = std::time::Instant::now();
        let calls = log.calls(Some(&response), &[], Duration::ZERO);
        let took = started.elapsed();
        assert_eq!(calls.len(), 20_000);
        assert!(calls.iter().all(|c| c.code == Some(1007)));
        assert!(took < Duration::from_secs(5), "{took:?}");
        // A log never given its message still writes one line.
        assert_eq!(RequestLog::start(None).unwrap().lines(), 1);
    }

    #[test]
    fn daily_file_appends() {
        let dir = tempfile::tempdir().unwrap();
        let mut f = DailyFile::new(dir.path().join("logs"));
        writeln!(f, "перший").unwrap();
        writeln!(f, "другий").unwrap();
        f.flush().unwrap();
        let name = file_name(crate::clock::local_now().date_naive());
        let text = std::fs::read_to_string(dir.path().join("logs").join(name)).unwrap();
        assert_eq!(text, "перший\nдругий\n");
    }
}
