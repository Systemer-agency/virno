//! Mounts the channels (`channel::Channel`): the transports that are clients of the API inside this
//! process. The open build has none; an edition adds its own to its composition
//! ([`crate::Composition::with_channel`]: an agent channel of another edition), and a server of
//! that composition mounts them ([`Mounted::new`]).
//!
//! A channel gets a checked request and nothing else. Before [`Channel::handle`] runs, the adapter
//! here rejects the following, in this order and in the JSON-RPC form of a channel (an error
//! without `id`: the request was not read):
//!
//! 1. a `Host` of another server: the router's guard (`crate::host_guard`), as for `/rpc`;
//! 2. an HTTP method the mount does not name: 405 (the router);
//! 3. an `Origin` the server does not allow: 403 (`crate::OriginPolicy`, as for `/rpc`);
//! 4. a body not declared as JSON: 415;
//! 5. a request without credentials of a kind the mount names (`Mount::credentials`: a stored agent
//!    token, [`Credential::AgentToken`]; a delegated one, [`Credential::DelegatedAgentToken`]; a
//!    user's login token is never one): 401 with `WWW-Authenticate`; a delegated token that step 0
//!    refuses (the seal, the fields, the term): 401 with that rejection, decided without a database
//!    ([`crate::rpc::Presented`]);
//! 6. more than [`jobs`] channel requests at once ([`CHANNEL_JOBS`] unless `OBLIK_CHANNEL_JOBS`
//!    says otherwise): 503 with 1009 `BUSY` after [`crate::PoolLimits::write_wait`], so the
//!    channels never take every blocking thread;
//! 7. a body past [`MAX_CHANNEL_BODY_BYTES`]: 413 (from `Content-Length` without reading it, or
//!    else after reading up to the bound); a body past 64 KB is read past its head only once the
//!    token was checked: a token that names no agent gets 401 and the rest stays unread.
//!
//! The channel then runs on a blocking thread with a [`channel::Request`]: the headers without
//! `Authorization` and `Cookie`, the body, the channel's signer and this request's gate
//! ([`ServerGate`]). The gate reads the token in the database when the channel asks for its session
//! (`crate::rpc::resolve_caller`, the check of `/rpc`) and runs every call of the session through
//! [`AppState::dispatch_as`] with the same caller: the token is checked again on every call, the
//! rights are the ones `/rpc` gives it, and the database is the one of the token. The request and
//! every call it makes go to the log of requests with `via=/{name}`. The server, not the channel,
//! takes the address of the connection and `User-Agent`.
//!
//! The keys of a channel ([`channel::Signer`]) are derived from the signing keys of the server for
//! that channel alone (`crate::secrets::ServerKeys`): the channel never holds a key of the server.
//! They are derived for each request from the keys the server has at that moment
//! (`crate::services::Services::keys`), never kept from the start. So after a rotation the states
//! of the confirmations are sealed with the new key, and after an emergency one (`--drop-old`) a
//! state sealed with an old key no longer opens, from the next request on, in every process that
//! reread the keys. A mount holds no signer at all, so no route can keep an old one.

use std::borrow::Cow;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::extract::State;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::MethodFilter;
use channel::{Access, Channel, Credential, Denied, Mount, Principal, Signer};
use serde_json::{Value, json};

use engine::users::GrantSource;

use crate::auth::Caller;
use crate::secrets::ServerKeys;
use crate::{AppState, Peer};

/// How many channel requests run on blocking threads at once without `OBLIK_CHANNEL_JOBS`
/// ([`jobs`]). The rest wait for their turn without a thread, at most
/// [`crate::PoolLimits::write_wait`], then get 503 with 1009 `BUSY`. A channel request holds its
/// thread while its calls wait for their database, so without a bound the channels could take every
/// blocking thread of the runtime (as [`crate::SERVER_JOBS`]).
pub const CHANNEL_JOBS: usize = 64;

/// The largest value `OBLIK_CHANNEL_JOBS` may set: half of the 512 blocking threads the runtime has
/// by default, leaving the rest for [`crate::SERVER_JOBS`] and the messages of the engine.
pub const MAX_CHANNEL_JOBS: usize = 256;

/// The turns of the channels of this process: `OBLIK_CHANNEL_JOBS`, 1 to [`MAX_CHANNEL_JOBS`], else
/// [`CHANNEL_JOBS`] (`crate::config::channel_jobs`). A bad value stops `ledgerd app` and `serve`
/// before this (`crate::config::check_environment`); a command that does not check the environment
/// gets an error of the log and the default.
pub fn jobs() -> usize {
    crate::config::channel_jobs(&crate::config::process_env).unwrap_or_else(|e| {
        tracing::error!("{e}; запитів каналів одночасно — {CHANNEL_JOBS}");
        CHANNEL_JOBS
    })
}

/// The maximum size of the body of a channel request, whatever its token (`data.kind` of the
/// rejection is `BODY_TOO_LARGE`, HTTP 413). A model writes the messages of a channel: the longest
/// answer a model gives in one turn is 64–128 thousand tokens, ≈ 0.27–0.53 MB of JSON at the
/// measured 0.24 tokens a byte, and the largest honest calls measured (a document of hundreds of
/// lines written through `call`) are tens to hundreds of kilobytes. 2 MB is four times the longest
/// answer of a model. A file in base64 (an import of a statement) goes through `/rpc`, where the
/// bound is 32 MB.
pub const MAX_CHANNEL_BODY_BYTES: usize = 2 * 1024 * 1024;

/// The server routes and the top-level folders of the web client (`engine/app/build/web`) that a
/// channel must not cover. A client file has a dot in its name; a channel name never does.
pub const RESERVED: &[&str] = &["rpc", "health", "help", "assets", "canvaskit", "icons"];

/// Why a list of channels cannot be mounted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MountError {
    /// The name is not `[a-z][a-z0-9-]*` of at most 32 characters.
    Name(String),
    /// The name is a route of the server or a folder of the web client.
    Reserved(&'static str),
    /// Two channels of one name.
    Twice(&'static str),
    /// A method or a header the router cannot serve.
    Http(&'static str, String),
}

impl fmt::Display for MountError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MountError::Name(problem) => f.write_str(problem),
            MountError::Reserved(name) => write!(
                f,
                "назва каналу «{name}» зайнята: це адреса сервера або тека веб-клієнта"
            ),
            MountError::Twice(name) => write!(f, "канал «{name}» змонтовано двічі"),
            MountError::Http(name, problem) => write!(f, "канал «{name}»: {problem}"),
        }
    }
}

impl std::error::Error for MountError {}

/// One mounted channel: its mount, read once. It holds no signer: each request derives one from the
/// keys the server has at that moment ([`signer_of`]).
struct Mounting {
    channel: Arc<dyn Channel>,
    mount: Mount,
    filter: MethodFilter,
    headers: Vec<HeaderName>,
    /// `/{name}`: the route and the `via` in the log of requests.
    path: String,
}

/// The checked list of a server's channels.
#[derive(Clone)]
pub struct Mounted {
    list: Arc<[Arc<Mounting>]>,
}

impl fmt::Debug for Mounted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list()
            .entries(self.list.iter().map(|m| m.mount.name))
            .finish()
    }
}

/// The signer of the channel `name` over `keys`, the server keys at the moment of the request
/// (`crate::services::Services::keys`): one HMAC-SHA-256 per key, the active one first.
pub fn signer_of(keys: &ServerKeys, name: &str) -> Signer {
    // The keys are in the order of the server: the active one first.
    let pairs: Vec<(&str, &[u8; 32])> = keys
        .kids()
        .into_iter()
        .filter_map(|kid| keys.get(kid).map(|k| (k.kid(), k.bytes())))
        .collect();
    Signer::derive(pairs, name)
}

impl Mounted {
    /// Mounts `channels`. `Err` means a name that cannot be its own route, or a method or header
    /// the router cannot serve.
    pub fn new(channels: Vec<Arc<dyn Channel>>) -> Result<Mounted, MountError> {
        let mut list: Vec<Arc<Mounting>> = Vec::with_capacity(channels.len());
        for channel in channels {
            let mount = channel.mount();
            let name = mount.name;
            if let Some(problem) = mount.name_problem() {
                return Err(MountError::Name(problem));
            }
            if let Some(reserved) = RESERVED.iter().find(|r| **r == name) {
                return Err(MountError::Reserved(reserved));
            }
            if list.iter().any(|m| m.mount.name == name) {
                return Err(MountError::Twice(name));
            }
            let mut filter: Option<MethodFilter> = None;
            for method in mount.methods {
                let one = MethodFilter::try_from(method.clone())
                    .map_err(|e| MountError::Http(name, e.to_string()))?;
                filter = Some(match filter {
                    Some(f) => f.or(one),
                    None => one,
                });
            }
            let Some(filter) = filter else {
                return Err(MountError::Http(name, "немає жодного методу HTTP".into()));
            };
            let headers = mount
                .headers
                .iter()
                .map(|h| {
                    HeaderName::try_from(*h)
                        .map_err(|e| MountError::Http(name, format!("заголовок «{h}»: {e}")))
                })
                .collect::<Result<Vec<_>, _>>()?;
            list.push(Arc::new(Mounting {
                path: format!("/{name}"),
                channel,
                mount,
                filter,
                headers,
            }));
        }
        Ok(Mounted { list: list.into() })
    }

    /// No channels: a server before the channels of its composition are mounted
    /// (`AppState::with_channels`), and every server of the open build.
    pub fn none() -> Mounted {
        Mounted {
            list: Vec::new().into(),
        }
    }

    /// The names, in the order of the routes.
    pub fn names(&self) -> Vec<&'static str> {
        self.list.iter().map(|m| m.mount.name).collect()
    }

    /// The request headers of every channel (CORS), each once, in the order of the channels.
    pub(crate) fn headers(&self) -> Vec<HeaderName> {
        let mut out: Vec<HeaderName> = Vec::new();
        for h in self.list.iter().flat_map(|m| m.headers.iter()) {
            if !out.contains(h) {
                out.push(h.clone());
            }
        }
        out
    }

    /// The HTTP methods of every channel (CORS), each once.
    pub(crate) fn methods(&self) -> Vec<Method> {
        let mut out: Vec<Method> = Vec::new();
        for m in self.list.iter().flat_map(|m| m.mount.methods.iter()) {
            if !out.contains(m) {
                out.push(m.clone());
            }
        }
        out
    }

    /// Adds the channel routes `/{name}` to `router`.
    pub(crate) fn route(&self, mut router: axum::Router<AppState>) -> axum::Router<AppState> {
        for m in self.list.iter() {
            let mounted = m.clone();
            let handler = move |state: State<AppState>,
                                peer: Peer,
                                headers: HeaderMap,
                                body: axum::body::Body| {
                serve(mounted.clone(), state, peer, headers, body)
            };
            router = router.route(&m.path, axum::routing::on(m.filter, handler));
        }
        router
    }
}

/// A JSON-RPC error of a channel with an HTTP status, without `id`: the request was not read.
fn refusal(status: StatusCode, error: Value) -> channel::Response {
    channel::Response::json(status, &json!({"jsonrpc": "2.0", "error": error}))
}

/// The error for a request without the credentials of the mount, with the API code for «not logged
/// in».
pub fn no_agent_token(name: &str) -> Value {
    json!({
        "code": 1007,
        "message": format!("Адреса /{name} приймає лише виклики з токеном агента: заголовок Authorization: Bearer <токен>. Токен видає людина: Адміністрування → Користувачі → Токени агента"),
        "data": {"kind": "NOT_LOGGED_IN"}
    })
}

/// 401 with `WWW-Authenticate`: the request did not come with the credentials of the mount.
fn unauthorized(error: Value) -> channel::Response {
    refusal(StatusCode::UNAUTHORIZED, error).with_header(
        header::WWW_AUTHENTICATE,
        HeaderValue::from_static("Bearer realm=\"oblik\""),
    )
}

/// One channel request, logged like an `/rpc` request (`crate::logging::RequestLog`: the database
/// of the token, the method, the code, the duration; never the params or the token), with
/// `via=/{name}`. The log itself reads no body before the token is known: the head of the line
/// comes from the job of the channel ([`answer`]).
async fn serve(
    mounted: Arc<Mounting>,
    State(state): State<AppState>,
    peer: Peer,
    headers: HeaderMap,
    body: axum::body::Body,
) -> Response {
    let caller = crate::caller_of(&headers, &peer);
    let log = crate::logging::RequestLog::start(caller.token.as_deref())
        .map(|l| l.via(mounted.path.clone()));
    let started = std::time::Instant::now();
    let called = Called::default();
    let (answer, log) = answer(&mounted, state, caller, headers, body, log, called.clone()).await;
    if let Some(log) = log {
        // One message, no batches: its answer is the answer of the request.
        let logged = match answer.code() {
            Some(code) => json!({"error": {"code": code}}),
            None => json!({}),
        };
        log.finish(Some(&logged), &[], started.elapsed());
    }
    // The channel says it put a secret in (the sealed state of a confirmation).
    let own_secret = answer.carries_secret();
    let (status, headers, body) = answer.into_parts();
    // The methods the request ran and the secrets they returned, for the compression of its answer
    // (`crate::compress`: an answer with a secret is not compressed).
    let (methods, secret) = called.take();
    let answered = crate::compress::Answered::called(methods, secret || own_secret);
    (status, headers, axum::Extension(answered), body).into_response()
}

/// What the API calls of one channel request ran, as the dispatcher reported it
/// ([`ServerGate::call`]): the methods, in their order, and whether a secret was serialized into an
/// answer of one of them. A call the dispatcher rejected before running adds nothing; a call the
/// adapter makes for itself (`auth.status.get`) adds its method and no secret.
#[derive(Debug, Clone, Default)]
struct Called(Arc<std::sync::Mutex<(Vec<String>, bool)>>);

impl Called {
    fn record(&self, calls: &[crate::logging::CallMeta]) {
        let add = |ran: &mut (Vec<String>, bool)| {
            ran.0.extend(calls.iter().filter_map(|c| c.method.clone()));
            ran.1 |= calls.iter().any(|c| c.secret);
        };
        match self.0.lock() {
            Ok(mut g) => add(&mut g),
            Err(poisoned) => add(&mut poisoned.into_inner()),
        }
    }

    fn take(&self) -> (Vec<String>, bool) {
        match self.0.lock() {
            Ok(mut g) => std::mem::take(&mut *g),
            Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
        }
    }
}

/// Checks whether the request comes with a credential of a kind the mount names (an agent channel:
/// a stored or a delegated agent token), judged by the token as the dispatcher reads it before any
/// database ([`crate::rpc::Presented`]). `Some` is the 401 to answer: the credential is of no such
/// kind (a user's login token, a delegated token on a channel that does not name it, junk), or step
/// 0 refused a delegated token (the seal, the fields, the term, the secret of the binding). That
/// rejection is decided without the database, so it opens no database and takes no connection and
/// no turn of the channels, whatever the length of the body. The channel checks the rest of the
/// token ([`ServerGate::open`]).
fn credentials_refused(
    mounted: &Mounting,
    presented: &crate::rpc::Presented,
) -> Option<channel::Response> {
    use crate::rpc::Presented;
    let kind_named = mounted.mount.credentials.iter().any(|c| match c {
        Credential::AgentToken => matches!(presented, Presented::Stored { .. }),
        Credential::DelegatedAgentToken => matches!(presented, Presented::Delegated { .. }),
    });
    if !kind_named {
        return Some(unauthorized(no_agent_token(mounted.mount.name)));
    }
    presented.refusal().map(|e| {
        refused_by(Denied {
            status: StatusCode::UNAUTHORIZED,
            error: json!({"code": e.code(), "message": e.to_string(), "data": e.data()}),
        })
    })
}

/// The refusal of a body past [`MAX_CHANNEL_BODY_BYTES`], `id: null`: the request was not read.
fn too_big(name: &str) -> channel::Response {
    channel::Response::json(
        StatusCode::PAYLOAD_TOO_LARGE,
        &json!({"jsonrpc": "2.0", "error": {
            "code": -32600,
            "message": format!(
                "Запит завеликий: тіло запиту /{name} — щонайбільше {} МБ",
                MAX_CHANNEL_BODY_BYTES / (1024 * 1024)
            ),
            "data": {"kind": "BODY_TOO_LARGE", "maxBytes": MAX_CHANNEL_BODY_BYTES},
        }, "id": null}),
    )
}

/// A body that broke off or is not UTF-8: the answer of the channel, `id: null`.
fn unreadable(status: StatusCode, code: i64, message: &str) -> channel::Response {
    channel::Response::json(
        status,
        &json!({"jsonrpc": "2.0", "error": {"code": code, "message": message}, "id": null}),
    )
}

/// Runs the checks that precede the channel, then the channel on a blocking thread, with the log of
/// the request (the head of its line is read there, [`head_of`]). The body is read here: its head
/// (64 KB) before the request waits for its turn, the rest only after the token has named an agent.
async fn answer(
    mounted: &Arc<Mounting>,
    state: AppState,
    caller: Caller,
    headers: HeaderMap,
    mut body: axum::body::Body,
    log: Option<crate::logging::RequestLog>,
    called: Called,
) -> (channel::Response, Option<crate::logging::RequestLog>) {
    if let Some(message) = state.origins.refusal_message(&headers) {
        let refused = refusal(
            StatusCode::FORBIDDEN,
            json!({"code": -32600, "message": message}),
        );
        return (refused, log);
    }
    if !crate::is_json(&headers) {
        let refused = refusal(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            json!({"code": -32600,
                   "message": "Запит має бути JSON: потрібен заголовок Content-Type: application/json"}),
        );
        return (refused, log);
    }
    if let Some(refused) = credentials_refused(
        mounted,
        &crate::rpc::Presented::of(&state.services, &caller),
    ) {
        return (refused, log);
    }
    // The head of the body, before any turn: a long one is decided by its token below.
    let declared = crate::body::declared(&headers, &body);
    if declared.is_some_and(|n| n > MAX_CHANNEL_BODY_BYTES) {
        return (too_big(mounted.mount.name), log);
    }
    let mut buf = Vec::new();
    let long = if declared.is_some_and(|n| n > crate::PARSE_INLINE_BYTES) {
        true
    } else {
        match crate::body::fill(&mut body, &mut buf, crate::PARSE_INLINE_BYTES).await {
            Ok(crate::body::Filled::End) => false,
            Ok(crate::body::Filled::Past) => true,
            Err(_) => return (broken(), log),
        }
    };
    let wait = state.services.pool.limits().write_wait;
    let turn = state.channel_jobs.clone().acquire_owned();
    let turn = match tokio::time::timeout(wait, turn).await {
        Ok(Ok(turn)) => turn,
        Ok(Err(_)) | Err(_) => {
            tracing::info!(via = %mounted.path, "сервер зайнятий: запит каналу відхилено");
            let busy = engine::Error::busy(engine::error::BusyKind::Busy);
            let refused = refusal(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({"code": busy.code(), "message": busy.to_string(), "data": busy.data()}),
            );
            return (refused, log);
        }
    };
    let runtime = tokio::runtime::Handle::current();
    let job_of = mounted.clone();
    let opened = Arc::new(AtomicBool::new(false));
    let mut gate = ServerGate {
        state,
        caller,
        runtime,
        name: job_of.mount.name,
        via: job_of.path.clone(),
        next_id: 0,
        opened: opened.clone(),
        checked: None,
        called,
    };
    // A long body: check the token before reading the rest. A token that names no agent is rejected
    // with the rest unread (401 with `id: null`, since the request was not read).
    if long {
        let checked = tokio::task::spawn_blocking(move || {
            let checked = channel::host::Gate::open(&mut gate);
            (gate, checked)
        })
        .await;
        match checked {
            // One check per request: the channel gets this principal, so one use of the token is
            // recorded.
            Ok((g, Ok(principal))) => {
                gate = g;
                gate.checked = Some(principal);
            }
            Ok((_, Err(denied))) => return (refused_by(denied), log),
            Err(e) => {
                let failed = format!("Внутрішня помилка: {e}");
                return (
                    unreadable(StatusCode::INTERNAL_SERVER_ERROR, -32603, &failed),
                    None,
                );
            }
        }
        if let Some(n) = declared {
            buf.reserve(n.saturating_sub(buf.len()));
        }
        match crate::body::fill(&mut body, &mut buf, MAX_CHANNEL_BODY_BYTES).await {
            Ok(crate::body::Filled::End) => {}
            Ok(crate::body::Filled::Past) => return (too_big(mounted.mount.name), log),
            Err(_) => return (broken(), log),
        }
    }
    let Ok(body) = String::from_utf8(buf) else {
        return (
            unreadable(StatusCode::BAD_REQUEST, -32700, "Помилка розбору JSON"),
            log,
        );
    };
    let job = tokio::task::spawn_blocking(move || {
        // Held to the end of the job, also when the client stops waiting for it.
        let _turn = turn;
        let mut log = log;
        // The head of a short body for the log, read only once the channel let the token in.
        let short =
            (log.is_some() && body.len() <= crate::PARSE_INLINE_BYTES).then(|| body.clone());
        // The keys of this moment: a set reread after a rotation signs and opens the states.
        let signer = signer_of(&gate.state.services.keys(), job_of.mount.name);
        let request = channel::host::request(headers, body, signer, Box::new(gate));
        let answer = job_of.channel.handle(request);
        if let Some(log) = log.as_mut() {
            head_of(log, short.as_deref(), opened.load(Ordering::SeqCst));
        }
        (answer, log)
    });
    match job.await {
        Ok(done) => done,
        Err(e) => (
            refusal(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({"code": -32603, "message": format!("Внутрішня помилка: {e}")}),
            ),
            None,
        ),
    }
}

/// Fills the head of the log line of a channel request: its method and `id`. They are parsed from
/// the envelope (one element at most, since a channel takes one message), and only from a short
/// body (`short`) of a token the channel let in (`opened`). Otherwise the line has no method: a
/// body is never read just for the log.
fn head_of(log: &mut crate::logging::RequestLog, short: Option<&str>, opened: bool) {
    match short.filter(|_| opened) {
        Some(body) => log.read(rpc_kit::Message::parse_limited(body, 1).as_ref()),
        None => log.read(Err(&rpc_kit::WireError::invalid_request())),
    }
}

/// The connection broke while the body was read: nobody waits for the answer.
fn broken() -> channel::Response {
    unreadable(
        StatusCode::BAD_REQUEST,
        -32600,
        "Тіло запиту не прочитано: з'єднання обірвалося",
    )
}

/// The response for a token that the server rejected before the channel read the body: the error of
/// the check (1007 with its reason) in the channel's form, with `id: null` because the request was
/// not read (JSON-RPC 2.0 §5).
fn refused_by(denied: Denied) -> channel::Response {
    let unauthorized = denied.status == StatusCode::UNAUTHORIZED;
    let refused = channel::Response::json(
        denied.status,
        &json!({"jsonrpc": "2.0", "error": denied.error, "id": null}),
    );
    if unauthorized {
        refused.with_header(
            header::WWW_AUTHENTICATE,
            HeaderValue::from_static("Bearer realm=\"oblik\""),
        )
    } else {
        refused
    }
}

/// The way of one request of a channel to the API: the dispatcher of `/rpc` as its caller.
struct ServerGate {
    state: AppState,
    caller: Caller,
    runtime: tokio::runtime::Handle,
    name: &'static str,
    via: String,
    next_id: u64,
    /// The token let the request in ([`ServerGate::open`] succeeded): the log may read its head.
    opened: Arc<AtomicBool>,
    /// The caller that the server already checked before the channel read a long body. The
    /// channel's own [`ServerGate::open`] returns it without a second check.
    checked: Option<Principal>,
    /// What the calls ran, for the compression of the answer.
    called: Called,
}

fn access_of(access: engine::users::TokenAccess) -> Access {
    match access {
        engine::users::TokenAccess::Read => Access::Read,
        engine::users::TokenAccess::Write => Access::Write,
    }
}

impl channel::host::Gate for ServerGate {
    fn open(&mut self) -> Result<Principal, Denied> {
        if let Some(principal) = &self.checked {
            return Ok(principal.clone());
        }
        // The token: whose it is and what it may do (the same check as for `/rpc`).
        let who =
            crate::rpc::resolve_caller(&self.state.app, &self.state.services, &self.caller, true);
        let denied = |error: Value| Denied {
            status: StatusCode::UNAUTHORIZED,
            error,
        };
        let info = match who {
            Ok(Some(info)) => info,
            Ok(None) => return Err(denied(no_agent_token(self.name))),
            Err(e) => {
                return Err(denied(json!({
                    "code": e.code(), "message": e.to_string(), "data": e.data()
                })));
            }
        };
        let Some(grant) = info.grant else {
            return Err(denied(no_agent_token(self.name)));
        };
        self.opened.store(true, Ordering::SeqCst);
        // What a confirmation state is bound to: the text of a stored token, or the delegation of a
        // delegated one (its login session, level and label), so that the user's consent survives a
        // token renewal.
        let access = access_of(grant.access);
        Ok(match &grant.source {
            GrantSource::Stored { .. } => {
                channel::host::principal(&info.base, access, self.caller.token.as_deref())
            }
            GrantSource::Delegated {
                session_id, label, ..
            } => channel::host::delegated_principal(&info.base, access, session_id, label),
        })
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.next_id += 1;
        let body =
            json!({"jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params})
                .to_string();
        // Each call of the API is in the log of requests as a call of `/rpc` is, `via=/{name}`.
        let mut log = crate::logging::RequestLog::start(self.caller.token.as_deref())
            .map(|l| l.via(Cow::Owned(self.via.clone())));
        let started = std::time::Instant::now();
        // On the blocking thread of the request: the dispatcher runs the call on another one, as
        // for `/rpc`.
        let (out, calls) = self.runtime.block_on(self.state.dispatch_with_log(
            body,
            self.caller.clone(),
            log.as_mut(),
        ));
        // What the dispatcher ran, for compressing the response to this request.
        self.called.record(&calls);
        if let Some(log) = log {
            log.finish(out.response.as_ref(), &calls, started.elapsed());
        }
        out.response
            .filter(Value::is_object)
            .ok_or_else(|| "сервер не дав відповіді".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A composition has no channel until an edition adds one (the open build adds none).
    #[test]
    fn a_composition_has_no_channel_of_its_own() {
        assert!(crate::Composition::bare().channels().is_empty());
        assert!(Mounted::none().names().is_empty());
    }

    #[test]
    fn the_refusal_without_a_token_names_the_route() {
        let e = no_agent_token("mcp");
        assert_eq!(e["code"], 1007);
        assert_eq!(e["data"]["kind"], "NOT_LOGGED_IN");
        assert!(
            e["message"]
                .as_str()
                .unwrap()
                .starts_with("Адреса /mcp приймає лише виклики з токеном агента")
        );
    }
}
