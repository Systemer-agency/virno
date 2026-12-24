//! Response compression. `POST /rpc` and the channels (`POST /<name>`) respond with gzip, or with
//! brotli when the client asks for it (`Accept-Encoding`). [`crate::web`] compresses the files of
//! the web client with the same functions ([`encode`], [`Accepts`]).
//!
//! **What is compressed.** A response whose handler reported what it answered ([`Answered`] in the
//! response extensions: `crate::rpc_handler`, `crate::channels`), of type `application/json`, with
//! a body of known size of at least [`MIN_BYTES`] and without its own `Content-Encoding` or
//! `Content-Range`. Any other response is sent as is: a rejection before the dispatcher (413, 415,
//! 401…), a response of unknown size (a stream; these routes have none today), a response without a
//! body.
//!
//! **What is never compressed (BREACH).** A response that carries a secret. It is detected in three
//! ways, each enough on its own:
//!
//! 1. **by the value:** a secret in a result is an `engine::usecase::Secret`, and its serialization
//!    marks the response. The dispatcher watches each call (`engine::usecase::Witness`) and reports
//!    it ([`Answered::carries_secret`]); a channel reports it for its own response (the sealed
//!    state of a confirmation, `channel::Response`);
//! 2. **by the description of a method the dispatcher ran** ([`Policy`]): its result has a field
//!    marked `x-secret` (the schema of a `Secret`), which covers a stored response or a call
//!    through a channel that returns it without running the serialization here; or it takes a
//!    secret param (`SECRET_PARAMS` of its use case, `serverPassword`), which an error could show
//!    next to text from the caller;
//! 3. a method the rule has no description of.
//!
//! The methods are those the dispatcher ran ([`Answered::of_calls`]: `crate::logging::CallMeta` of
//! each request); the body is never read again to find them. A batch with one such call is not
//! compressed at all. Field names are not part of this rule. They are a second layer, locked by the
//! tests: a field named like a secret ([`names_secret`]) without the mark fails them
//! (`compression::` of `tests/it`), and so does a string in a response without the mark that the
//! server accepts as a credential.
//!
//! **Where.** A response of at most [`INLINE_BYTES`] is compressed on the runtime thread (≈ tens of
//! microseconds); a longer one on a blocking thread, as a long body is parsed: `rpc.discover` is
//! megabytes. At most [`compress_jobs`] such compressions run at once; beyond that a response goes
//! uncompressed, it never waits.
//!
//! **Nothing waits for the rule.** The rule of secrets ([`Policy`]) is read once per application,
//! in the background, by the warm-up job of the process queue (`crate::artifacts::Warmup`). The job
//! is queued when the server starts, and again by a request the layer sees while the rule is not
//! ready ([`LazyPolicy`]). Until the rule is ready, and if reading it failed, nothing is
//! compressed. Only a response with status 200 is compressed: a rejection by the transport or by a
//! queue is sent as is, immediately.
//!
//! **Headers.** A compressed response gets `Content-Encoding` and the `Content-Length` of the
//! compressed body. Every response with [`Answered`], compressed or not, gets
//! `Vary: Accept-Encoding` (a cache in between keys the response by that header). Nothing else
//! changes: no `Cache-Control` is added (a cache does not store a `POST` response without one) and
//! no `ETag`.
//!
//! **Requests are never decompressed.** A body with `Content-Encoding` is read as received
//! (`crate::body`), so its size limits count the transmitted bytes, and a «zip bomb» is just bytes
//! that are not JSON (test `http::a_compressed_request_is_not_decompressed`).

use std::collections::BTreeSet;
use std::fmt;
use std::io::Write as _;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

use axum::body::{Body, HttpBody as _};
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::middleware::Next;
use axum::response::Response;
use engine::App;

use crate::logging::CallMeta;

/// The shortest response that is compressed. Measured on a development machine: below ≈ 1.4 KB a
/// response fits in one TCP segment of a local network either way, so compression saves no round
/// trip and only costs the time of the encoder and the decoder; from 2 KB on it saves at least one
/// segment.
pub const MIN_BYTES: usize = 2 * 1024;

/// The longest response compressed on the runtime thread; a longer one goes to a blocking thread
/// (gzip 4 takes ≈ 0.5 ms for 64 KB of JSON here, ≈ 25 ms for `rpc.discover`).
pub const INLINE_BYTES: usize = 64 * 1024;

/// How many responses longer than [`INLINE_BYTES`] are compressed at once on blocking threads: half
/// the cores, from 1 to 8 (like the other server limits, `SERVER_JOBS` and `BIG_BODY_JOBS`, a build
/// constant taken from the machine). Beyond that a response goes uncompressed, it never waits: 48
/// simultaneous calls of `rpc.discover` take at most this many threads and this many buffers for
/// compressed responses (≈ 0.5 MB each), and the rest are sent as they are.
pub fn compress_jobs() -> usize {
    // the tests of one process ask for long responses at once, also on a machine with two cores
    if cfg!(feature = "test-clock") {
        return 8;
    }
    std::thread::available_parallelism()
        .map(|n| (n.get() / 2).clamp(1, 8))
        // saturate: a machine that cannot tell its cores compresses one answer at a time
        .unwrap_or(1)
}

static COMPRESS_TURNS: LazyLock<Arc<tokio::sync::Semaphore>> =
    LazyLock::new(|| Arc::new(tokio::sync::Semaphore::new(compress_jobs())));

/// Permits for large compressions, shared with the files of the client that are compressed or
/// unpacked once (`crate::web`): one limit for all such work in the process.
pub(crate) fn turns() -> &'static Arc<tokio::sync::Semaphore> {
    &COMPRESS_TURNS
}

/// The gzip level for on-the-fly compression: 4 of 1–9. Chosen by measurement
/// (`examples/compress_levels.rs`): `rpc.discover` (2.97 MB) compresses to 18.2 % in 25 ms on one
/// core here, and at level 6 to 17.5 % in 62 ms. So on the Raspberry Pi of the stand (a few times
/// slower) compression still takes less time than sending the uncompressed response over a 100
/// Mbit/s local network (≈ 240 ms).
pub const GZIP_LEVEL: u32 = 4;

/// The brotli quality for on-the-fly compression: 3 of 0–11. `rpc.discover` compresses to 16.9 % in
/// 40 ms here; quality 4 (the default of `tower-http`) gives 14.9 % in 141 ms, which on the Pi is
/// longer than the transfer time it saves.
pub const BROTLI_QUALITY: u32 = 3;

/// The brotli window for on-the-fly compression: 2²² bytes, the default of the encoder.
const BROTLI_WINDOW: u32 = 22;

/// The levels for content compressed once and kept (client files that the build did not compress,
/// [`crate::web`]). They are not the levels of the build step, because on a slow server the first
/// browser waits for the compression. For `main.dart.wasm` (6.9 MB) here: gzip 6 gives 36.8 % in
/// 116 ms, brotli 3 gives 35.7 % in 125 ms (brotli 5 gives 32.0 % in 724 ms, seconds on the Pi).
pub const CACHED_GZIP_LEVEL: u32 = 6;
pub const CACHED_BROTLI_QUALITY: u32 = 3;

/// A content coding of an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Coding {
    Br,
    Gzip,
}

impl Coding {
    /// The `Content-Encoding` token.
    pub const fn token(self) -> &'static str {
        match self {
            Coding::Br => "br",
            Coding::Gzip => "gzip",
        }
    }

    /// The extension of a compressed copy of a file (`main.dart.wasm.br`).
    pub const fn extension(self) -> &'static str {
        match self {
            Coding::Br => "br",
            Coding::Gzip => "gz",
        }
    }
}

impl fmt::Display for Coding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.token())
    }
}

/// What the `Accept-Encoding` of a request allows (RFC 9110 §12.5.3): the weights of brotli and
/// gzip in thousandths, where 0 means not acceptable. Without the header only identity is allowed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Accepts {
    br: u16,
    gzip: u16,
}

impl Accepts {
    /// Reads the codings of every `Accept-Encoding` in `headers`. A coding named twice keeps its
    /// last weight; `*` gives its weight to a coding that is not named; `x-gzip` means gzip.
    pub fn of(headers: &HeaderMap) -> Accepts {
        let mut br = None;
        let mut gzip = None;
        let mut any = None;
        for value in headers.get_all(header::ACCEPT_ENCODING) {
            let Ok(text) = value.to_str() else { continue };
            for item in text.split(',') {
                let mut parts = item.split(';');
                let Some(coding) = parts.next() else { continue };
                let coding = coding.trim().to_ascii_lowercase();
                let mut weight = 1000;
                for p in parts {
                    if let Some((k, v)) = p.split_once('=')
                        && k.trim().eq_ignore_ascii_case("q")
                    {
                        weight = qvalue(v.trim());
                    }
                }
                match coding.as_str() {
                    "br" => br = Some(weight),
                    "gzip" | "x-gzip" => gzip = Some(weight),
                    "*" => any = Some(weight),
                    _ => {}
                }
            }
        }
        // A coding that is not named has the weight of `*`, and without `*` it is not acceptable
        // (RFC 9110 §12.5.3).
        let unnamed = |named: Option<u16>| match (named, any) {
            (Some(w), _) | (None, Some(w)) => w,
            (None, None) => 0,
        };
        Accepts {
            br: unnamed(br),
            gzip: unnamed(gzip),
        }
    }

    /// Whether `coding` may be sent.
    pub fn allows(self, coding: Coding) -> bool {
        match coding {
            Coding::Br => self.br > 0,
            Coding::Gzip => self.gzip > 0,
        }
    }

    /// The codings that may be sent, most preferred first: by higher weight, with brotli first on a
    /// tie (smaller at the same cost).
    pub fn preferred(self) -> Vec<Coding> {
        let mut out: Vec<(u16, Coding)> = [(self.br, Coding::Br), (self.gzip, Coding::Gzip)]
            .into_iter()
            .filter(|(w, _)| *w > 0)
            .collect();
        // A stable sort: brotli stays first on a tie.
        out.sort_by_key(|a| std::cmp::Reverse(a.0));
        out.into_iter().map(|(_, c)| c).collect()
    }
}

/// Parses a `qvalue` (`0`, `0.5`, `1.000`) into thousandths. A malformed one is 0, not acceptable:
/// the safe reading of a header we do not understand.
fn qvalue(text: &str) -> u16 {
    let (int, frac) = match text.split_once('.') {
        Some(parts) => parts,
        None => (text, ""),
    };
    if frac.len() > 3 || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return 0;
    }
    let digits = format!("{frac:0<3}");
    match (int, digits.parse::<u16>()) {
        ("0", Ok(f)) => f,
        ("1", Ok(0)) => 1000,
        _ => 0,
    }
}

/// Compresses `data` with `coding` at `level` (gzip 1–9, brotli 0–11). `None` if the encoder failed
/// (it writes into memory, so it does not).
pub fn encode(coding: Coding, data: &[u8], level: u32) -> Option<Vec<u8>> {
    let capacity = data.len() / 4 + 64;
    match coding {
        Coding::Gzip => {
            let mut w = flate2::write::GzEncoder::new(
                Vec::with_capacity(capacity),
                flate2::Compression::new(level),
            );
            match w.write_all(data).and_then(|()| w.finish()) {
                Ok(out) => Some(out),
                Err(e) => {
                    tracing::warn!(error = %e, "gzip");
                    None
                }
            }
        }
        Coding::Br => {
            let mut w = brotli::CompressorWriter::new(
                Vec::with_capacity(capacity),
                64 * 1024,
                level,
                BROTLI_WINDOW,
            );
            match w.write_all(data) {
                // `into_inner` finishes the stream
                Ok(()) => Some(w.into_inner()),
                Err(e) => {
                    tracing::warn!(error = %e, "brotli");
                    None
                }
            }
        }
    }
}

/// The on-the-fly level of [`encode`] for `coding`.
pub const fn level(coding: Coding) -> u32 {
    match coding {
        Coding::Br => BROTLI_QUALITY,
        Coding::Gzip => GZIP_LEVEL,
    }
}

/// Adds `Vary: Accept-Encoding` unless the answer already varies by it.
pub fn vary(headers: &mut HeaderMap) {
    let varies = headers.get_all(header::VARY).iter().any(|v| {
        v.to_str().is_ok_and(|t| {
            t.split(',')
                .any(|n| n.trim().eq_ignore_ascii_case("accept-encoding") || n.trim() == "*")
        })
    });
    if !varies {
        headers.append(header::VARY, HeaderValue::from_static("accept-encoding"));
    }
}

/// What a response of `/rpc` or of a channel answered, stored in the response extensions: the
/// methods the dispatcher ran, in order (none if nothing ran: an envelope error, or a rejection of
/// the whole message, by a queue or of the token), and whether the response carries a secret by
/// value (an `engine::usecase::Secret` serialized into it, the state of a confirmation of a
/// channel). The [`answers`] layer compresses only a response that has it, and puts `Vary` on every
/// such response, compressed or not.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Answered {
    methods: Vec<String>,
    secret: bool,
}

impl Answered {
    /// Describes the response to a `/rpc` message by what the dispatcher reports about each request
    /// it handled (`crate::rpc::Handled::calls`): the methods it ran and the secrets it saw. A
    /// message rejected before it ran has no calls: nothing ran, so there is nothing to hide.
    pub fn of_calls(calls: &[CallMeta]) -> Answered {
        Answered {
            methods: calls.iter().filter_map(|c| c.method.clone()).collect(),
            secret: calls.iter().any(|c| c.secret),
        }
    }

    /// Describes a channel response: the methods its API calls ran and whether it carries a secret
    /// (one of the calls did, or the channel reported it for its own response).
    pub fn called(methods: Vec<String>, secret: bool) -> Answered {
        Answered { methods, secret }
    }

    /// The methods the answer answers.
    pub fn methods(&self) -> &[String] {
        &self.methods
    }

    /// A secret is in the answer by its value.
    pub fn carries_secret(&self) -> bool {
        self.secret
    }
}

/// The parts that make a field name the name of a secret (in any case), listed only here: a token,
/// a password, a secret, a private or an API key, a bearer, a credential, an access key (`token`,
/// `agentToken`, `newPassword`, `serverPassword`, `apiKey`). This is not a rule of compression but
/// the second layer, locked by the tests (`compression::` of `tests/it`): a field named like this
/// is an `engine::usecase::Secret` (`x-secret`), a declared secret param, or an exception of the
/// lock with its reason.
pub const SECRET_NAMES: &[&str] = &[
    "token",
    "password",
    "passwd",
    "secret",
    "apikey",
    "privatekey",
    "bearer",
    "credential",
    "accesskey",
];

/// Whether a field name is the name of a secret ([`SECRET_NAMES`]). The list is tested by
/// `compress::tests::secret_names`.
pub fn names_secret(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    SECRET_NAMES.iter().any(|s| n.contains(s))
}

/// Finds the fields of a result's JSON Schema (with the definitions it carries) that are named like
/// a secret ([`names_secret`]), may hold text and are not marked `x-secret`, and returns the paths
/// of their properties (`/properties/access/properties/token`). A flag or a number with such a name
/// (`hasPassword`, `passwordSet`) holds no secret and is not listed.
pub fn unmarked_secret_fields(schema: &serde_json::Value) -> Vec<String> {
    fn text(field: &serde_json::Value) -> bool {
        match &field["type"] {
            serde_json::Value::String(t) => t == "string",
            serde_json::Value::Array(ts) => ts.iter().any(|t| t == "string"),
            // A schema without a type (a reference, a union, any value) may hold text.
            serde_json::Value::Null
            | serde_json::Value::Bool(_)
            | serde_json::Value::Number(_)
            | serde_json::Value::Object(_) => true,
        }
    }
    fn walk(v: &serde_json::Value, path: &str, out: &mut Vec<String>) {
        match v {
            serde_json::Value::Object(map) => {
                for (k, x) in map {
                    let here = format!("{path}/{k}");
                    if path.ends_with("/properties")
                        && names_secret(k)
                        && text(x)
                        && !engine::usecase::schema_has_secret(x)
                    {
                        out.push(here.clone());
                    }
                    walk(x, &here, out);
                }
            }
            serde_json::Value::Array(items) => {
                for (i, x) in items.iter().enumerate() {
                    walk(x, &format!("{path}/{i}"), out);
                }
            }
            serde_json::Value::Null
            | serde_json::Value::Bool(_)
            | serde_json::Value::Number(_)
            | serde_json::Value::String(_) => {}
        }
    }
    let mut out = Vec::new();
    walk(schema, "", &mut out);
    out
}

/// The paths of the fields in a LIVR schema of params (following `nested_object`:
/// `firstUser.password`) that are named like a secret ([`names_secret`]), except flags (`boolean`).
pub fn secret_named_params(input: &serde_json::Value) -> Vec<String> {
    fn walk(v: &serde_json::Value, prefix: &str, out: &mut Vec<String>) {
        let serde_json::Value::Object(fields) = v else {
            return;
        };
        for (name, rules) in fields {
            let path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}.{name}")
            };
            // The rules of a field: one rule or a list of them.
            let list = match rules {
                serde_json::Value::Array(list) => list.as_slice(),
                other @ (serde_json::Value::Null
                | serde_json::Value::Bool(_)
                | serde_json::Value::Number(_)
                | serde_json::Value::String(_)
                | serde_json::Value::Object(_)) => std::slice::from_ref(other),
            };
            // A flag with such a name (`mustChangePassword`) holds no secret.
            let flag = list.iter().any(|r| r == "boolean");
            if names_secret(name) && !flag {
                out.push(path.clone());
            }
            for rule in list {
                for key in ["nested_object", "list_of_objects"] {
                    if let Some(inner) = rule.get(key) {
                        walk(inner, &path, out);
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(input, "", &mut out);
    out
}

/// One method as the rule reads it: the name, the LIVR schema of the params, the JSON Schema of the
/// result and the params it declares secret (`SECRET_PARAMS`; `serverPassword` of a server method
/// whose access takes it).
pub struct Described<'a> {
    pub name: &'a str,
    pub input: &'a serde_json::Value,
    pub result: Option<&'a serde_json::Value>,
    pub secret_params: Vec<&'a str>,
}

impl Described<'_> {
    /// Whether the description says the response may carry a secret: a result field marked
    /// `x-secret`, or a secret param.
    pub fn declares_secret(&self) -> bool {
        !self.secret_params.is_empty()
            || self.result.is_some_and(engine::usecase::schema_has_secret)
    }
}

/// Every method of the server and of `app`, as [`Described`].
pub fn described(app: &App) -> Vec<Described<'_>> {
    let engine = engine::usecase::methods(app).map(|m| {
        let i = m.info();
        Described {
            name: &i.name,
            input: &i.input,
            result: i.result.as_ref(),
            secret_params: i.ext.secret_params.iter().map(String::as_str).collect(),
        }
    });
    let server = crate::usecases::methods().map(|m| {
        let i = m.info();
        Described {
            name: &i.name,
            input: &i.input,
            result: i.result.as_ref(),
            secret_params: i.ext.secret_params().collect(),
        }
    });
    engine.chain(server).collect()
}

/// The rule of one application, read once in the background ([`LazyPolicy::start`]). `None` in
/// `state` means reading it failed, and nothing of this application is compressed.
#[derive(Default)]
struct Slot {
    state: OnceLock<Option<Policy>>,
}

/// The rule slot of `app`. It belongs to this very application (the `Arc` it lives in), not to a
/// set of names, because the tests build applications of different modules in one process. The
/// entry of an application that is gone is dropped on the next lookup. The lock is held only to
/// find the slot.
fn slot_of(app: &Arc<App>) -> Arc<Slot> {
    type Known = Vec<(std::sync::Weak<App>, Arc<Slot>)>;
    static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(|| Mutex::new(Vec::new()));
    let mut known = match KNOWN.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    known.retain(|(w, _)| w.strong_count() > 0);
    if let Some((_, slot)) = known
        .iter()
        .find(|(w, _)| std::ptr::eq(w.as_ptr(), Arc::as_ptr(app)))
    {
        return slot.clone();
    }
    let slot = Arc::new(Slot::default());
    known.push((Arc::downgrade(app), slot.clone()));
    slot
}

/// The state of the [`answers`] layer: the application's [`Policy`], read once in the background.
/// The first request the layer sees starts the reading (by then the server has started and serves),
/// not the building of the router (a test builds a router per request). Nothing waits for it: until
/// it is ready, a response goes uncompressed (the safe side: without the rule nothing is
/// compressed). If reading fails, nothing is compressed, with one line in the log.
#[derive(Clone)]
pub struct LazyPolicy {
    app: Arc<App>,
    slot: Arc<Slot>,
    /// The process queue the reading goes to (`None` if the caller reads it, as the tests do).
    jobs: Option<crate::jobs::JobQueue>,
}

impl fmt::Debug for LazyPolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LazyPolicy")
            .field("ready", &self.slot.state.get().is_some())
            .finish_non_exhaustive()
    }
}

impl LazyPolicy {
    /// The rule of `app`, to be read by the warm-up job of `jobs`. This only takes its slot;
    /// nothing is read here.
    pub fn of(app: &Arc<App>, jobs: &crate::jobs::JobQueue) -> LazyPolicy {
        LazyPolicy {
            slot: slot_of(app),
            app: app.clone(),
            jobs: Some(jobs.clone()),
        }
    }

    /// The rule of `app` that only [`LazyPolicy::read_now`] reads (the tests).
    pub fn detached(app: &Arc<App>) -> LazyPolicy {
        LazyPolicy {
            slot: slot_of(app),
            app: app.clone(),
            jobs: None,
        }
    }

    /// The rule once it is ready (`None` if it is not ready yet or reading it failed).
    pub fn current(&self) -> Option<&Policy> {
        self.slot.state.get().and_then(Option::as_ref)
    }

    /// Queues the reading while the rule is not ready, as the warm-up job of the process queue
    /// (`crate::artifacts::Warmup`). If a job of the same kind is already waiting, the queue merges
    /// this one into it, and a request after a merged one queues it again, so nothing is lost and
    /// no separate thread is needed.
    pub fn start(&self) {
        if self.slot.state.get().is_some() {
            return;
        }
        if let Some(jobs) = &self.jobs {
            crate::artifacts::Warmup::submit(jobs, &self.app);
        }
    }

    /// Reads the rule here, once (the job of the warm-up; the tests).
    pub fn read_now(&self) {
        if self.slot.state.get().is_some() {
            return;
        }
        let read =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Policy::read(&self.app)));
        let state = match read {
            Ok(p) => Some(p),
            Err(_) => {
                tracing::error!("правило стиснення не прочитано (збій) — відповіді не стискаються");
                None
            }
        };
        self.slot.state.get_or_init(|| state);
    }
}

/// Which answers may be compressed.
#[derive(Debug, Clone)]
pub struct Policy {
    secret: Arc<BTreeSet<String>>,
    /// Every method whose description the rule has read; a method not in this set is not
    /// compressed.
    known: Arc<BTreeSet<String>>,
}

impl Policy {
    /// Reads the rule of `app` here: a method carries a secret when its description declares one
    /// ([`Described::declares_secret`]: a result field marked `x-secret`, or a secret param, since
    /// an error could show its value next to text from the caller).
    pub fn of(app: &App) -> Policy {
        Policy::read(app)
    }

    /// Reads the descriptions of the server and engine methods as their registries keep them. No
    /// document is built: the published `serverPassword` is the access of the method.
    fn read(app: &App) -> Policy {
        let descriptions = described(app);
        let known = descriptions.iter().map(|m| m.name.to_string()).collect();
        let secret = descriptions
            .iter()
            .filter(|m| m.declares_secret())
            .map(|m| m.name.to_string())
            .collect();
        Policy {
            secret: Arc::new(secret),
            known: Arc::new(known),
        }
    }

    /// Whether the description of `method` declares a secret.
    pub fn is_secret(&self, method: &str) -> bool {
        self.secret.contains(method)
    }

    /// The methods with a secret, sorted (the report, the tests).
    pub fn secret_methods(&self) -> impl Iterator<Item = &str> {
        self.secret.iter().map(String::as_str)
    }

    /// Whether the response described by `answered` may be compressed: it holds no secret by value,
    /// and each method it answers has a description the rule read, none of which declares a secret.
    pub fn may_compress(&self, answered: &Answered) -> bool {
        !answered.carries_secret()
            && answered
                .methods()
                .iter()
                .all(|n| self.known.contains(n) && !self.is_secret(n))
    }
}

/// The layer of `/rpc` and of the channels: compresses a response with [`Answered`] according to
/// the `Accept-Encoding` of its request (the module comment says which and how).
pub async fn answers(State(policy): State<LazyPolicy>, request: Request, next: Next) -> Response {
    let accepts = Accepts::of(request.headers());
    let mut response = next.run(request).await;
    let Some(answered) = response.extensions().get::<Answered>().cloned() else {
        return response;
    };
    vary(response.headers_mut());
    let Some(coding) = accepts.preferred().into_iter().next() else {
        return response;
    };
    let size = response.body().size_hint().exact();
    let json = crate::is_json(response.headers());
    let own = response.headers().contains_key(header::CONTENT_ENCODING)
        || response.headers().contains_key(header::CONTENT_RANGE);
    let long = size.is_some_and(|n| usize::try_from(n).is_ok_and(|n| n >= MIN_BYTES));
    // A rejection by the transport or by a queue (413, 408, 503…) is sent as is, immediately.
    let ok = response.status() == axum::http::StatusCode::OK;
    // Take the rule as it is now (ready or not), then start reading it: never wait for it.
    let rule = policy.current().cloned();
    policy.start();
    if !ok || !json || own || !long {
        return response;
    }
    if !rule.is_some_and(|p| p.may_compress(&answered)) {
        return response;
    }
    // A long answer is compressed on a blocking thread, at most [`compress_jobs`] at once; past
    // them it goes uncompressed rather than wait.
    let job = if size.is_some_and(|n| usize::try_from(n).is_ok_and(|n| n > INLINE_BYTES)) {
        match COMPRESS_TURNS.clone().try_acquire_owned() {
            Ok(turn) => Some(turn),
            Err(_) => {
                tracing::debug!("усі місця стиснення зайняті: відповідь іде нестисненою");
                return response;
            }
        }
    } else {
        None
    };
    let (mut parts, body) = response.into_parts();
    // The body is in memory (its size is exact): nothing is waited for here.
    let bytes = match axum::body::to_bytes(body, usize::MAX).await {
        Ok(b) => b,
        Err(e) => {
            tracing::warn!(error = %e, "відповідь не прочитано для стиснення");
            return Response::from_parts(parts, Body::empty());
        }
    };
    let encoded = if let Some(turn) = job {
        let input = bytes.clone();
        let work = move || {
            // The turn is held to the end of the compression, also when the client went away.
            let _turn = turn;
            encode(coding, &input, level(coding))
        };
        // The caller is waiting for this work of the request: it runs on a blocking thread of the
        // server entry point (`crate::on_blocking`), under one of the permits for big compressions.
        crate::on_blocking(work).await.flatten()
    } else {
        encode(coding, &bytes, level(coding))
    };
    let Some(encoded) = encoded else {
        return Response::from_parts(parts, Body::from(bytes));
    };
    parts.headers.insert(
        header::CONTENT_ENCODING,
        HeaderValue::from_static(coding.token()),
    );
    parts
        .headers
        .insert(header::CONTENT_LENGTH, HeaderValue::from(encoded.len()));
    Response::from_parts(parts, Body::from(encoded))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn accept(value: &str) -> Accepts {
        let mut h = HeaderMap::new();
        h.insert(
            header::ACCEPT_ENCODING,
            HeaderValue::from_str(value).unwrap(),
        );
        Accepts::of(&h)
    }

    #[test]
    fn accept_encoding_is_read_by_its_weights() {
        assert_eq!(Accepts::of(&HeaderMap::new()).preferred(), []);
        // Chrome over HTTPS; Chrome over plain HTTP; dart:io
        assert_eq!(
            accept("gzip, deflate, br, zstd").preferred(),
            [Coding::Br, Coding::Gzip]
        );
        assert_eq!(accept("gzip, deflate").preferred(), [Coding::Gzip]);
        assert_eq!(accept("gzip").preferred(), [Coding::Gzip]);
        assert_eq!(
            accept("br;q=0.5, gzip;q=1").preferred(),
            [Coding::Gzip, Coding::Br]
        );
        assert_eq!(accept("br;q=0, gzip").preferred(), [Coding::Gzip]);
        assert_eq!(accept("*").preferred(), [Coding::Br, Coding::Gzip]);
        assert_eq!(accept("*;q=0").preferred(), []);
        assert_eq!(accept("*, br;q=0").preferred(), [Coding::Gzip]);
        assert_eq!(accept("identity").preferred(), []);
        assert_eq!(accept("X-GZIP").preferred(), [Coding::Gzip]);
        assert_eq!(accept("GZip;Q=0.001").preferred(), [Coding::Gzip]);
        // A weight we do not understand is «not acceptable».
        assert_eq!(accept("gzip;q=2").preferred(), []);
        assert_eq!(accept("gzip;q=0.5x").preferred(), []);
        assert_eq!(accept("gzip;q=0.0001").preferred(), []);
    }

    #[test]
    fn encoded_answers_decode_to_the_same_bytes() {
        use std::io::Read as _;
        let data = json!({"result": {"rows": (0..2000).map(|i| json!({"n": i, "name": format!("Рядок {i}")})).collect::<Vec<_>>()}}).to_string();
        for level in [1, GZIP_LEVEL, 9] {
            let gz = encode(Coding::Gzip, data.as_bytes(), level).unwrap();
            let mut back = String::new();
            flate2::read::GzDecoder::new(&gz[..])
                .read_to_string(&mut back)
                .unwrap();
            assert_eq!(back, data);
            assert!(gz.len() < data.len() / 4, "{} of {}", gz.len(), data.len());
        }
        for q in [0, BROTLI_QUALITY, 11] {
            let br = encode(Coding::Br, data.as_bytes(), q).unwrap();
            let mut back = String::new();
            brotli::Decompressor::new(&br[..], 4096)
                .read_to_string(&mut back)
                .unwrap();
            assert_eq!(back, data);
        }
        assert_eq!(
            encode(Coding::Br, b"", BROTLI_QUALITY).map(|b| b.is_empty()),
            Some(false)
        );
    }

    /// The response answers what the dispatcher ran: the methods of the calls it found, a secret if
    /// any call saw one; a message rejected before it ran answers nothing.
    #[test]
    fn the_answer_is_what_the_dispatcher_ran() {
        let call = |method: Option<&str>, secret: bool| CallMeta {
            method: method.map(str::to_string),
            secret,
            ..CallMeta::default()
        };
        let a = Answered::of_calls(&[
            call(Some("meta.sections"), false),
            // An element rejected by the envelope, an unknown method: nothing ran.
            call(None, false),
            call(Some("auth.login"), true),
        ]);
        assert_eq!(a.methods(), ["meta.sections", "auth.login"]);
        assert!(a.carries_secret());
        let refused = Answered::of_calls(&[]);
        assert!(refused.methods().is_empty());
        assert!(!refused.carries_secret());
        let p = Policy {
            secret: Arc::new(BTreeSet::from(["auth.login".to_string()])),
            known: Arc::new(BTreeSet::from([
                "auth.login".to_string(),
                "meta.sections".to_string(),
            ])),
        };
        assert!(p.may_compress(&refused));
        assert!(p.may_compress(&Answered::called(vec!["meta.sections".into()], false)));
        // A secret by value, for any methods; a method that declares one; an unknown method.
        assert!(!p.may_compress(&Answered::called(vec!["meta.sections".into()], true)));
        assert!(!p.may_compress(&Answered::called(vec![], true)));
        assert!(!p.may_compress(&Answered::called(vec!["auth.login".into()], false)));
        assert!(!p.may_compress(&Answered::called(vec!["no.such".into()], false)));
    }

    #[test]
    fn secret_names() {
        for n in [
            "token",
            "agentToken",
            "issuesToken",
            "password",
            "newPassword",
            "serverPassword",
            "secret",
            "clientSecret",
            "apiKey",
            "privateKey",
            "PASSWD",
            "bearer",
            "credentials",
            "accessKey",
        ] {
            assert!(names_secret(n), "{n}");
        }
        for n in [
            "name",
            "key",
            "sortKey",
            "id",
            "type",
            "properties",
            "required",
            "max_length",
            "nested_object",
            "accessHash",
            "sessionId",
        ] {
            assert!(!names_secret(n), "{n}");
        }
        // An unmarked text field named like a secret is found at any depth, also through the
        // definitions; a marked one, a flag and a value that mentions a token are not.
        let schema = json!({"type": "object", "properties": {
            "user": {"type": "object", "properties": {"token": {"type": "string"}}},
            "issued": {"type": "string", "x-secret": true},
            "bearer": {"type": ["string", "null"]},
            "hasPassword": {"type": "boolean"},
            "description": {"type": "string", "description": "token"},
        }, "required": ["token"], "components": {"schemas": {"Login": {"properties": {"sessionToken": {}}}}}});
        assert_eq!(
            unmarked_secret_fields(&schema),
            [
                "/properties/user/properties/token",
                "/properties/bearer",
                "/components/schemas/Login/properties/sessionToken"
            ]
        );
        let schema = json!({"type": "object", "properties": {"token": {"type": "string", "x-secret": true}}});
        assert!(unmarked_secret_fields(&schema).is_empty());
        assert_eq!(
            secret_named_params(&json!({
                "baseId": ["required", "string"],
                "password": "string",
                "mustChangePassword": "boolean",
                "firstUser": {"nested_object": {"name": "string", "password": ["required", "string"]}},
                "rows": ["required", {"list_of_objects": {"apiKey": "string"}}],
            })),
            ["password", "firstUser.password", "rows.apiKey"]
        );
    }

    /// A router with the layer over one route that answers `bytes` of JSON for `method`.
    fn layered(policy: LazyPolicy) -> axum::Router {
        use axum::routing::post;
        let handler = |axum::extract::Path((method, bytes)): axum::extract::Path<(
            String,
            usize,
        )>| async move {
            let text =
                json!({"jsonrpc": "2.0", "id": 1, "result": {"pad": "Облік ".repeat(bytes / 11)}})
                    .to_string();
            (
                [(header::CONTENT_TYPE, "application/json")],
                axum::Extension(Answered::called(vec![method], false)),
                text,
            )
        };
        axum::Router::new()
            .route("/{method}/{bytes}", post(handler))
            .layer(axum::middleware::from_fn_with_state(policy, answers))
    }

    /// `(Content-Encoding, the time the answer took)`.
    async fn ask(
        router: &axum::Router,
        method: &str,
        bytes: usize,
    ) -> (Option<String>, std::time::Duration) {
        use tower::ServiceExt as _;
        let request = Request::builder()
            .method("POST")
            .uri(format!("/{method}/{bytes}"))
            .header(header::ACCEPT_ENCODING, "gzip")
            .body(Body::empty())
            .unwrap();
        let started = std::time::Instant::now();
        let resp = router.clone().oneshot(request).await.unwrap();
        let took = started.elapsed();
        assert!(resp.headers().get(header::VARY).is_some());
        let coding = resp
            .headers()
            .get(header::CONTENT_ENCODING)
            .map(|v| v.to_str().unwrap().to_string());
        (coding, took)
    }

    /// The rule is read in the background and never waited for. Before it is ready, a response goes
    /// uncompressed and immediately; afterwards it is compressed. A response of a method with a
    /// secret is compressed in neither state, and a rule whose reading failed compresses nothing.
    /// When all turns of the blocking compressions are taken, a long response goes uncompressed
    /// instead of waiting; a short one is compressed in place.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_rule_is_never_waited_for_and_the_turns_are_never_waited_for() {
        let app = Arc::new(crate::build_app_of(&crate::Edition::BARE, Some(":memory:")).unwrap());
        // The process queue reads the rule (the warm-up job).
        let jobs = crate::jobs::JobQueue::new(crate::jobs::HeavyPermits::new(
            1,
            Arc::new(|| Some(u64::MAX)),
        ));
        let policy = LazyPolicy::of(&app, &jobs);
        let router = layered(policy.clone());
        let long = 200 * 1024;
        // Not ready: the first response starts the reading and is sent as is, without waiting.
        assert!(policy.current().is_none());
        let (coding, took) = ask(&router, "rpc.discover", long).await;
        assert_eq!(coding, None);
        assert!(took < std::time::Duration::from_secs(2), "{took:?}");
        let (coding, _) = ask(&router, "auth.login", long).await;
        assert_eq!(coding, None);
        // Ready (the job of the reading has finished).
        let started = std::time::Instant::now();
        while policy.current().is_none() {
            assert!(
                started.elapsed() < std::time::Duration::from_secs(120),
                "the rule was not read"
            );
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert_eq!(
            ask(&router, "rpc.discover", long).await.0.as_deref(),
            Some("gzip")
        );
        assert_eq!(ask(&router, "auth.login", long).await.0, None);
        // A method the rule has no description of: not compressed.
        assert_eq!(ask(&router, "no.such", long).await.0, None);
        // All turns taken: a long response goes uncompressed immediately, a short one is
        // compressed.
        let held = COMPRESS_TURNS
            .clone()
            .acquire_many_owned(u32::try_from(compress_jobs()).unwrap())
            .await
            .unwrap();
        let (coding, took) = ask(&router, "rpc.discover", long).await;
        assert_eq!(coding, None);
        assert!(took < std::time::Duration::from_secs(2), "{took:?}");
        assert_eq!(
            ask(&router, "rpc.discover", 8 * 1024).await.0.as_deref(),
            Some("gzip")
        );
        drop(held);
        assert_eq!(
            ask(&router, "rpc.discover", long).await.0.as_deref(),
            Some("gzip")
        );
        // A rule whose reading failed: nothing is compressed.
        let failed = LazyPolicy {
            app: app.clone(),
            slot: Arc::new(Slot {
                state: OnceLock::from(None),
            }),
            jobs: None,
        };
        let router = layered(failed);
        assert_eq!(ask(&router, "rpc.discover", long).await.0, None);
        assert!((1..=8).contains(&compress_jobs()));
    }

    /// Measures the time of the «compress or not» decision for 1 000 responses: it is made from the
    /// dispatcher's calls and the rule, and no body is read.
    #[test]
    #[ignore = "a measurement: cargo test -p server --lib -- compress::tests::decision_time --ignored --nocapture"]
    fn decision_time() {
        let app = Arc::new(crate::build_app_of(&crate::Edition::BARE, Some(":memory:")).unwrap());
        let policy = LazyPolicy::detached(&app);
        policy.read_now();
        let p = policy.current().unwrap().clone();
        let call = |method: &str| CallMeta {
            method: Some(method.to_string()),
            ..CallMeta::default()
        };
        let messages = [
            ("system.info.get", vec![call("system.info.get")]),
            (
                "meta.sections + auth.status.get",
                vec![call("meta.sections"), call("auth.status.get")],
            ),
            // The request body (23 KB) is not read, so its length does not matter.
            ("doc.save of 300 rows", vec![call("doc.save")]),
            ("300 × doc.get", vec![call("doc.get"); 300]),
        ];
        for (name, calls) in &messages {
            let started = std::time::Instant::now();
            let mut yes = 0;
            for _ in 0..1000 {
                if p.may_compress(&Answered::of_calls(calls)) {
                    yes += 1;
                }
            }
            eprintln!("{name}: {:?} for 1000 ({yes})", started.elapsed());
        }
    }

    /// Each application gets its own slot (the tests build applications of different modules in one
    /// process), regardless of their names.
    #[test]
    fn the_slot_of_the_rule_is_the_application_itself() {
        let a = Arc::new(crate::build_app_of(&crate::Edition::BARE, Some(":memory:")).unwrap());
        let b = Arc::new(crate::build_app_of(&crate::Edition::BARE, Some(":memory:")).unwrap());
        assert!(Arc::ptr_eq(&slot_of(&a), &slot_of(&a)));
        assert!(!Arc::ptr_eq(&slot_of(&a), &slot_of(&b)));
    }
}
