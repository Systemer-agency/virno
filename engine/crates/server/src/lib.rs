//! The `ledgerd` server: JSON-RPC over HTTP (`POST /rpc`, batches supported), `GET /health`, and
//! the channels of the edition (none in the open build), mounted by [`channels`]. There is no
//! socket and no server push: a client polls `changes.since` to learn what others changed, and
//! finds out that its session has ended from error 1007 on the next call. Print forms are returned
//! as PDF through the RPC (`print.document`, `print.report`, `print.catalogItem`) with the ordinary
//! token, in the browser too, so there is no separate print endpoint and no print ticket.
//!
//! The token of a request determines its database. For every open database the pool keeps one write
//! connection with a queue and a few read connections ([`pool`], [`services`]), so requests to
//! different databases run in parallel and a read never waits for a write. Handlers run
//! synchronously in `spawn_blocking` once the database is available.
//!
//! **Origins.** Requests carry a login session ([`auth`]; `--auth required` by default). With
//! `--auth optional` (loopback only) a request without a token runs as «Система», so a page of
//! another site opened in the user's browser must not be able to drive the server (e.g. wipe the
//! books with `system.reset`). Browsers send an `Origin` header with cross-site requests: only the
//! origins of [`OriginPolicy`] (by default pages served from this machine: `localhost`,
//! `127.0.0.1`, `[::1]` on any port) may call `/rpc` and the channels, and only they get CORS
//! headers. `POST /rpc` (and a channel) also requires `Content-Type: application/json`, so a
//! foreign page cannot send a "simple" cross-site request that skips the CORS preflight. Clients
//! that are not browsers (the desktop app, CLI tools) send no `Origin` and are accepted.
#![forbid(unsafe_code)]
#![deny(clippy::fn_params_excessive_bools, clippy::struct_excessive_bools)]
#![deny(clippy::float_arithmetic)]
#![cfg_attr(
    test,
    allow(
        clippy::as_conversions,
        clippy::wildcard_enum_match_arm,
        clippy::string_slice,
        clippy::let_underscore_must_use,
        reason = "the `#[cfg(test)]` modules: the rules guard the production code, which \
                  the build without `test` checks; clippy.toml exempts unwrap/expect/panic there"
    )
)]

pub mod access;
pub mod api;
pub mod api_docs;
pub mod app_mode;
pub mod artifacts;
pub mod auth;
pub mod auth_agents;
pub mod auth_delegated;
pub mod backups;
mod body;
pub mod bug_report;
pub mod catalog;
pub mod channels;
pub mod clock;
pub mod compress;
pub mod config;
pub mod consent;
pub mod ctx;
pub mod demo_image;
pub mod desktop;
pub mod directory;
pub mod dry_runs;
pub mod extension;
pub mod help;
pub mod https;
pub mod instance;
pub mod jobs;
pub mod local_token;
pub mod logging;
pub mod number_prefixes;
pub mod offsite;
pub mod paths;
pub mod pool;
pub mod portable;
pub mod profile;
pub mod reference_data;
pub mod registry;
mod rpc;
pub mod running;
pub mod samples;
pub mod secrets;
pub mod server_admin;
pub mod services;
pub mod slug;
pub mod steps;
pub mod templates;
pub mod trial_reclose;
pub mod update_check;
pub mod upgrade;
pub mod usecases;
pub mod web;

use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::extract::{ConnectInfo, DefaultBodyLimit, FromRequestParts, Path as UrlPath, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use engine::{App, AppBuilder, RpcOutput};
use rusqlite::Connection;
use serde_json::{Value, json};
use tokio::sync::Notify;
use tower_http::cors::{AllowOrigin, CorsLayer};

pub use auth::{AuthMode, Caller};
pub use body::{
    BIG_BODY_BYTES, BIG_BODY_JOBS, BIG_BODY_READ_FOR, MAX_BODY_VALUES, MAX_BODY_WITHOUT_SESSION,
};
pub use pool::{PoolLimits, Route};
pub use rpc::{MAX_BATCH_ITEMS, MAX_BATCH_WITHOUT_SESSION, OF_THE_MACHINE, route_of};
pub use services::Services;
pub use web::WebSource;

/// Build of this binary: `<git describe or nogit> <date>` (set by `build.rs`).
pub const BUILD: &str = concat!(env!("OBLIK_BUILD"), " ", env!("OBLIK_BUILD_DATE"));

/// The page where new versions of the program are published, of the build (`OBLIK_RELEASES_URL` of
/// the release script `build.sh`, compiled in): the open build names none, so `system.info.get`
/// reports `releasesUrl: null` and the client's «Про програму» shows no link. The one place of this
/// address; the check for new versions has a separate address (`crate::update_check`).
pub fn releases_url() -> Option<&'static str> {
    of_the_build(option_env!("OBLIK_RELEASES_URL"))
}

/// The support page of virno. The client sends the user there to describe a problem when the build
/// has no reports of its own (`system.info.get` `issuesUrl`, `bugReports: false`; the build and the
/// startup options decide where reports go, `bug_report::Delivery`). The address is our own: the
/// proxy of the site (`deploy/Caddyfile`) forwards it to the support service, so a change of the
/// service needs no new build.
pub const PUBLIC_ISSUES_URL: &str = "https://virno.com.ua/support";

/// The page of issues of this build: `OBLIK_ISSUES_URL` of the build, else [`PUBLIC_ISSUES_URL`].
pub fn issues_url() -> &'static str {
    // saturate: a build without its own issue page sends the user to the support page
    of_the_build(option_env!("OBLIK_ISSUES_URL")).unwrap_or(PUBLIC_ISSUES_URL)
}

/// The address the user emails a report saved to a file to (the «Повідомити про проблему» dialog
/// without a network). It comes from the build (`OBLIK_BUG_EMAIL`); the open build has none.
pub fn bug_report_email() -> Option<&'static str> {
    of_the_build(option_env!("OBLIK_BUG_EMAIL"))
}

/// A setting of the build compiled in with `option_env!`: an empty value is none.
fn of_the_build(value: Option<&'static str>) -> Option<&'static str> {
    value.map(str::trim).filter(|v| !v.is_empty())
}

/// Maximum size of an HTTP request body with a live session; without one,
/// [`MAX_BODY_WITHOUT_SESSION`] applies (`crate::body`).
pub const MAX_BODY_BYTES: usize = 32 * 1024 * 1024;

/// Server errors.
#[derive(Debug, thiserror::Error)]
pub enum ServerError {
    #[error("{0}")]
    Engine(#[from] engine::Error),
    #[error("помилка введення-виведення: {0}")]
    Io(#[from] std::io::Error),
    /// A command finished with part of its work not done.
    #[error("{0}")]
    Incomplete(String),
    /// The composition of the build is not one (a module twice, the core or an unknown module
    /// taken off: [`Composition`]); `ledgerd` stops at its start with it.
    #[error("Склад програми: {0}")]
    Composition(String),
}

/// Assembles the application of `edition` (the open build: `edition_community::EDITION`): the
/// engine platform and the edition's modules in its order (see [`modules`] for the dependency
/// order), plus the server level. The engine names no edition; the caller does ([`Composition`] for
/// a build with modules removed or added).
pub fn app_builder_of(edition: &Edition) -> AppBuilder {
    with_server_level(modules::builder_of(&modules::entries_of(edition)))
}

pub mod cli;
pub mod modules;

pub use modules::{Composition, Edition, EditionHelpPage};

/// The server level over the modules of a composition.
fn with_server_level(mut app: AppBuilder) -> AppBuilder {
    // `changes.since` reports the build of this binary: a client notices a restarted or updated
    // server without a socket
    app.server_build(BUILD);
    // The product, the server level and the recipes for the OpenRPC document.
    api::register(&mut app);
    late_modules_check(&mut app);
    app
}

/// The server level reads once, when it registers ([`api::register`]), what the modules contribute
/// to the API document and the help: recipes, method examples and help pages. A module added to the
/// builder afterwards (`app_builder_of(edition).module(x)`) would silently lose them: `api.guide`
/// answers 1004 for its recipe, `api.search` does not find it, and its examples and page titles are
/// missing. So the build fails and names such a module. A module of another edition goes into the
/// composition ([`Composition::with_module`]), whose builder registers the modules first.
fn late_modules_check(app: &mut AppBuilder) {
    let mut c = app.core();
    let view = c.view();
    let seen: std::collections::BTreeSet<&'static str> =
        view.manifests().iter().map(|m| m.code).collect();
    let pages_seen = view.module_help_pages().len();
    c.contribute::<engine::app::BuildChecks>(
        move |view: &engine::app::BuildView<'_>, errors: &mut Vec<String>| {
            for m in view.manifests().iter().filter(|m| !seen.contains(m.code)) {
                let brings: Vec<&str> = [
                    (!m.guides.is_empty()).then_some("рецепти"),
                    (!m.api_examples.is_empty()).then_some("приклади методів"),
                    view.module_help_pages()
                        .iter()
                        .skip(pages_seen)
                        .any(|p| p.module == m.code)
                        .then_some("сторінки довідки"),
                ]
                .into_iter()
                .flatten()
                .collect();
                if !brings.is_empty() {
                    errors.push(format!(
                        "модуль «{}» додано після серверного рівня: його {} не потрапили б в опис API й довідку — додайте модуль у склад програми, до серверного рівня",
                        m.code,
                        brings.join(", ")
                    ));
                }
            }
        },
    );
}

/// Builds the application of `edition` ([`app_builder_of`], [`Composition::build_app`]);
/// `db_path` is reported by `system.info.get`.
pub fn build_app_of(edition: &Edition, db_path: Option<&str>) -> Result<App, ServerError> {
    assemble(app_builder_of(edition), db_path)
}

/// Builds an application and runs the assembly checks. The dispatcher's «method → feature» table is
/// checked against the engine registry here: a row for a method the engine lacks is a build defect,
/// and the server does not start. The same holds for a number prefix shared by two document types
/// ([`number_prefixes`]).
fn assemble(mut b: AppBuilder, db_path: Option<&str>) -> Result<App, ServerError> {
    if let Some(p) = db_path {
        b = b.db_path(p);
    }
    let app = b.build()?;
    // The help serves the markers `{cmd:…}` of its pages as the labels of these commands.
    help::install(&app);
    let mut findings = rpc::features::findings(&app);
    // A number prefix names one kind of document.
    findings.extend(number_prefixes::findings(&app));
    if !findings.is_empty() {
        return Err(ServerError::Engine(engine::Error::internal(
            findings.join("; "),
        )));
    }
    Ok(app)
}

/// Opens (creating and initializing if needed) the database file.
pub fn open_db(app: &App, path: &Path) -> Result<Connection, ServerError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    Ok(app.open(path)?)
}

/// Which browser origins may call the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OriginPolicy {
    /// Origins allowed besides the local ones, exactly as browsers send them
    /// (`https://books.example.com`, no trailing slash).
    pub extra: Vec<String>,
    /// Any origin is allowed (`--allow-origin '*'`): only for a server behind its own access
    /// control.
    pub any: bool,
    /// Pages of this machine on any port are allowed (`serve`, development). The app mode
    /// allows only its own origin: another local web application must not be able to call
    /// `infobase.reset`.
    pub any_local: bool,
    /// A page at the same address as the request (`Origin` = `http://<Host>`) is allowed: the app
    /// mode with local network access.
    pub same_host: bool,
}

impl Default for OriginPolicy {
    fn default() -> Self {
        OriginPolicy {
            extra: Vec::new(),
            any: false,
            any_local: true,
            same_host: false,
        }
    }
}

impl OriginPolicy {
    /// Only the server's own origin, `http://127.0.0.1:<port>` and `http://localhost:<port>`.
    pub fn own_origin(port: u16) -> Self {
        OriginPolicy {
            extra: vec![
                format!("http://127.0.0.1:{port}"),
                format!("http://localhost:{port}"),
            ],
            any: false,
            any_local: false,
            same_host: false,
        }
    }

    /// Adds origins (`*` allows any).
    pub fn and_origins<I, S>(mut self, origins: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let more = OriginPolicy::with_origins(origins);
        self.any |= more.any;
        self.extra.extend(more.extra);
        self
    }

    /// Local origins plus `origins`; `*` among them allows any origin.
    pub fn with_origins<I, S>(origins: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut policy = OriginPolicy::default();
        for o in origins {
            let o: String = o.into();
            let o = o.trim().trim_end_matches('/').to_string();
            if o == "*" {
                policy.any = true;
            } else if !o.is_empty() {
                policy.extra.push(o);
            }
        }
        policy
    }

    /// Whether a page of `origin` may call the server.
    pub fn allows(&self, origin: &str) -> bool {
        self.any
            || (self.any_local && is_local_origin(origin))
            || self.extra.iter().any(|o| o == origin)
    }

    fn allows_header(&self, origin: &HeaderValue) -> bool {
        origin.to_str().is_ok_and(|o| self.allows(o))
    }

    /// The rejection response for a request whose `Origin` is not allowed; `None` lets the request
    /// through (including requests without an `Origin`).
    fn refusal(&self, headers: &HeaderMap) -> Option<Response> {
        self.refusal_message(headers).map(|message| {
            rpc_transport_error(
                StatusCode::FORBIDDEN,
                &rpc_kit::WireError::refused_request(message),
            )
        })
    }

    /// Why a request with a disallowed `Origin` is rejected (403); `None` lets it through.
    fn refusal_message(&self, headers: &HeaderMap) -> Option<&'static str> {
        let same_page = |origin: &HeaderValue| {
            self.same_host
                && headers
                    .get(header::HOST)
                    // saturate: a header that is not visible ASCII is no host: the origin check refuses the request
                    .and_then(|h| h.to_str().ok())
                    // saturate: a header that is not visible ASCII is no origin: the origin check refuses the request
                    .zip(origin.to_str().ok())
                    .is_some_and(|(h, o)| o.eq_ignore_ascii_case(&format!("http://{h}")))
        };
        match headers.get(header::ORIGIN) {
            Some(origin) if !self.allows_header(origin) && !same_page(origin) => {
                Some(if self.any_local {
                    "Запит із цього джерела заборонено: сервер приймає запити лише від сторінок цього комп'ютера (див. параметр --allow-origin)"
                } else {
                    "Запит із цього джерела заборонено: програма приймає запити лише від власних сторінок (адреса, яку відкрив ledgerd)"
                })
            }
            _ => None,
        }
    }
}

/// `http(s)://localhost`, `127.0.0.1` or `[::1]` with any port.
fn is_local_origin(origin: &str) -> bool {
    let Some(rest) = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
    else {
        return false;
    };
    let host = match rest.strip_prefix("[::1]") {
        Some(port) => return port.is_empty() || is_port(port),
        None => rest,
    };
    let (name, port) = match host.split_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (host, None),
    };
    matches!(name, "localhost" | "127.0.0.1") && port.is_none_or(|p| is_port(&format!(":{p}")))
}

fn is_port(s: &str) -> bool {
    s.strip_prefix(':')
        .is_some_and(|p| !p.is_empty() && p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit()))
}

/// A JSON-RPC error answered at the transport level (before the dispatcher), `id: null`: the
/// envelope of `rpc-kit` builds it.
fn rpc_transport_error(status: StatusCode, error: &rpc_kit::WireError) -> Response {
    let body = rpc_kit::failure(rpc_kit::Id::null(), error);
    (
        status,
        [(header::CONTENT_TYPE, "application/json")],
        body.to_string(),
    )
        .into_response()
}

/// A message longer than this is parsed on a blocking thread, not on the runtime.
const PARSE_INLINE_BYTES: usize = 64 * 1024;

/// The log of a message of more lines than this is written on a blocking thread.
const LOG_INLINE_LINES: usize = 64;

/// How many messages with a server method run on blocking threads at once. The rest wait for their
/// turn without a thread, at most [`PoolLimits::write_wait`], then get 1009 `BUSY`. Such a message
/// reaches its databases one at a time on its thread and waits there for a database's queue
/// (`BasePool::with_conn` without a lease). Without a bound, the waiters behind one long write
/// could take every blocking thread of the runtime (512 by default), while the write they wait for
/// (an engine message holding its lease) waits for a thread to run on. The value is far below 512
/// to leave threads for engine messages, at most `1 + readers` at once per open database.
pub const SERVER_JOBS: usize = 64;

/// The turns of the messages of the help (`help.*`, `usecases::Queue::Help`): few, so the search of
/// the help (its first call builds the index) takes at most this many threads and never the turns
/// the login waits in ([`LOGIN_JOBS`]).
pub const HELP_JOBS: usize = 4;

/// Turns for messages without a live session where login is required, except login screen messages
/// ([`LOGIN_JOBS`]). The messages that take these turns are `rpc::QueueWithoutSession::Rest`: the
/// API description and metadata without a login, server administrator actions by its password, a
/// problem report, and every message with a token that gave no session.
///
/// There are few turns, like [`HELP_JOBS`]: such a message has at most
/// [`MAX_BATCH_WITHOUT_SESSION`] calls, and one `rpc.discover` call takes ≈ 22 MB of work, so all
/// of them together take ≈ 350 MB (64 turns of [`SERVER_JOBS`] would take 5.6 GB, and more such
/// messages at once killed a 16 GB server). This bounds the work, not the process memory: what the
/// allocator keeps afterwards stays with the process (its arenas). The turn is taken before the
/// database queue, so a message without a session never holds a read connection or a
/// [`SERVER_JOBS`] turn while it waits. Honest clients need no more: before login, the client makes
/// one call at a time.
pub const ANONYMOUS_JOBS: usize = 4;

/// How long a message waits for an [`ANONYMOUS_JOBS`] turn before it gets 1009 `BUSY`. A turn lasts
/// a few hundred milliseconds at most (four API description calls), so within 5 s dozens of
/// messages ahead get served. A longer queue means a flood, and the client repeats a 1009 on its
/// own.
pub const ANONYMOUS_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// Turns for messages without a token that contain only login screen methods (`rpc::LOGIN_SCREEN`,
/// `rpc::QueueWithoutSession::Login`; a user logs in without a token). They are separate, so
/// neither [`ANONYMOUS_JOBS`] messages nor users in a session ([`SERVER_JOBS`]) can hold them, and
/// a user can log in while messages without a login flood the server.
///
/// A turn is short: the longest step is the password check, tens of milliseconds, and the pauses
/// after failed logins for the address and the user apply before it. But a login is a write: behind
/// a long write of its database, it waits for that database's queue on its thread and keeps its
/// turn. So there are as many turns as [`SERVER_JOBS`]: logins into a busy database still leave
/// turns for logins into other databases
/// (`sqlite_pool::logins_behind_a_long_write_leave_threads_for_other_bases`), and the wait is as
/// long as a write's, so a user logging in waits rather than fails. The work is small (the login
/// screen responses), so the number limits threads, not memory.
pub const LOGIN_JOBS: usize = 64;

/// How many session checks can run at once ahead of a message's queue (`rpc::live_session`, only
/// for a token this process has not just seen live). Each one reads the token's database on a read
/// connection, so a flood of made-up tokens takes at most this many read connections of a database
/// and this many threads; without a bound it would take hundreds of threads and slow reads for the
/// database's users. A check reads one row; it waits up to [`ANONYMOUS_WAIT`], then gets 1009
/// `BUSY`.
pub const SESSION_CHECK_JOBS: usize = 2;

/// Shared server state. Cloning shares everything. No lock here is held for a whole request; the
/// parts with their own locks are in [`Services`].
#[derive(Clone)]
pub struct AppState {
    app: Arc<App>,
    services: Arc<Services>,
    /// The access from the local network is on: any IP literal with the server's port is an
    /// accepted `Host`.
    lan: Arc<Option<LanHosts>>,
    origins: Arc<OriginPolicy>,
    /// Random id of this process, reported by `/health` (single-instance check).
    instance_id: Arc<str>,
    shutdown: Arc<Notify>,
    web: Arc<WebSource>,
    /// `Host` values accepted in the app mode (`127.0.0.1:<port>`, `localhost:<port>`). A foreign
    /// site's page that reaches the server through DNS rebinding sends its own host.
    allowed_hosts: Arc<Option<Vec<String>>>,
    /// The channels mounted at `/{name}` ([`channels`]). For each request, their signers are
    /// derived from the server's current keys (`Services::keys`). The keys are the same on every
    /// process with the same data directory or `OBLIK_SIGNING_KEYS`, after a restart and after a
    /// rotation, so a channel's confirmation states carry over between processes. A state signed
    /// with a key dropped by `--drop-old` opens on none of them.
    channels: channels::Mounted,
    /// Turns for channel requests ([`channels::jobs`]: `OBLIK_CHANNEL_JOBS`, else
    /// [`channels::CHANNEL_JOBS`]).
    channel_jobs: Arc<tokio::sync::Semaphore>,
    /// Turns for messages with a server method ([`SERVER_JOBS`]).
    server_jobs: Arc<tokio::sync::Semaphore>,
    /// Turns for help messages ([`HELP_JOBS`]).
    help_jobs: Arc<tokio::sync::Semaphore>,
    /// The turns of the messages without a live session but those of the login screen
    /// ([`ANONYMOUS_JOBS`]).
    anonymous_jobs: Arc<tokio::sync::Semaphore>,
    /// The turns of the messages without a live session of the login screen ([`LOGIN_JOBS`]).
    login_jobs: Arc<tokio::sync::Semaphore>,
    /// Turns for the session checks done ahead of the queue ([`SESSION_CHECK_JOBS`]).
    session_checks: Arc<tokio::sync::Semaphore>,
    /// The turns of the bodies past [`BIG_BODY_BYTES`] without a live session ([`BIG_BODY_JOBS`],
    /// `crate::body`) and the longest read of one ([`BIG_BODY_READ_FOR`]).
    big_bodies: Arc<tokio::sync::Semaphore>,
    big_body_read_for: std::time::Duration,
}

/// The `secrets.json` that holds a server's signing keys: in the data directory in the app mode, or
/// next to the database file for `ledgerd serve --db`. `None` for an in-memory database.
fn signing_keys_file(app: &App, services: &Services) -> Option<std::path::PathBuf> {
    if let Ok(dir) = services.bases() {
        return Some(dir.layout().secrets_file());
    }
    let db = services
        .with_base(app, auth::SINGLE_BASE, |conn| {
            Ok(conn.path().map(std::path::PathBuf::from))
        })
        // saturate: a single database without a path (in memory) has no key file beside it
        .ok()
        .flatten()
        .filter(|p| !p.as_os_str().is_empty())?;
    let dir = db
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        // saturate: a database path without a folder is in the current folder
        .unwrap_or(Path::new("."));
    Some(dir.join(secrets::SECRETS_FILE))
}

/// `Host` values accepted with the access from the local network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanHosts {
    pub port: u16,
    /// Extra names (`buh-pc`), lower case.
    pub hostnames: Vec<String>,
}

impl LanHosts {
    /// Whether `host` (`192.168.1.10:17380`, `[fe80::1]:17380`, `buh-pc:17380`) is accepted:
    /// IP literals are safe from DNS rebinding, names only from the explicit list.
    pub fn allows(&self, host: &str) -> bool {
        let host = host.trim().to_ascii_lowercase();
        let (name, port) = match host.rsplit_once(':') {
            // An IPv6 literal must be in brackets: `[fe80::1]:17380`.
            Some((n, p)) if !n.contains(':') || (n.starts_with('[') && n.ends_with(']')) => {
                (n.to_string(), p)
            }
            _ => return false,
        };
        if port != self.port.to_string() {
            return false;
        }
        let bare = name.trim_start_matches('[').trim_end_matches(']');
        bare.parse::<std::net::IpAddr>().is_ok() || self.hostnames.contains(&name)
    }
}

impl AppState {
    /// State with the default origin policy (local pages only).
    pub fn new(app: App, conn: Connection) -> Self {
        Self::with_origins(app, conn, OriginPolicy::default())
    }

    pub fn with_origins(app: App, conn: Connection, origins: OriginPolicy) -> Self {
        Self::with_services(app, Services::single(conn), origins)
    }

    /// Builds the state on top of the services: one database (`serve`) or the database registry
    /// (app mode). The signing keys come from `OBLIK_SIGNING_KEYS` (or its file), or from
    /// `secrets.json` in the data directory (next to the database file for `serve`), written on the
    /// first start. A key file is reread when it changes (`Services::keys`).
    pub fn with_services(app: App, services: Services, origins: OriginPolicy) -> Self {
        let keys_file = signing_keys_file(&app, &services);
        let keys = secrets::ServerKeys::from_env_or_file(keys_file.as_deref());
        // Keys shared by several processes without a shared binding secret: a delegated token
        // issued by one of them is `TOKEN_STALE` on the others.
        if let Some(warning) = auth_delegated::binding_warning(keys.source(), &services.binding()) {
            tracing::warn!("{warning}");
        }
        services.set_keys(keys);
        // The artifacts of the build are compressed once, when they are baked (`crate::artifacts`).
        app.set_artifact_encoder(artifacts::bake);
        let app = Arc::new(app);
        services.pool.attach_app(app.clone());
        let services = Arc::new(services);
        services.share();
        AppState {
            app,
            services,
            lan: Arc::new(None),
            origins: Arc::new(origins),
            instance_id: uuid::Uuid::now_v7().simple().to_string().into(),
            shutdown: Arc::new(Notify::new()),
            web: Arc::new(WebSource::Embedded),
            allowed_hosts: Arc::new(None),
            channels: channels::Mounted::none(),
            channel_jobs: Arc::new(tokio::sync::Semaphore::new(channels::jobs())),
            server_jobs: Arc::new(tokio::sync::Semaphore::new(SERVER_JOBS)),
            help_jobs: Arc::new(tokio::sync::Semaphore::new(HELP_JOBS)),
            anonymous_jobs: Arc::new(tokio::sync::Semaphore::new(ANONYMOUS_JOBS)),
            login_jobs: Arc::new(tokio::sync::Semaphore::new(LOGIN_JOBS)),
            session_checks: Arc::new(tokio::sync::Semaphore::new(SESSION_CHECK_JOBS)),
            big_bodies: Arc::new(tokio::sync::Semaphore::new(BIG_BODY_JOBS)),
            big_body_read_for: BIG_BODY_READ_FOR,
        }
    }

    /// Replaces [`ANONYMOUS_JOBS`] and [`LOGIN_JOBS`], the turns for messages without a live
    /// session (a full-queue test sets none, so every such message waits and is rejected).
    pub fn with_anonymous_turns(mut self, api: usize, login: usize) -> Self {
        self.anonymous_jobs = Arc::new(tokio::sync::Semaphore::new(api));
        self.login_jobs = Arc::new(tokio::sync::Semaphore::new(login));
        self
    }

    /// Replaces [`channels::jobs`], the turns for channel requests (a full-queue test sets none, so
    /// every request that reaches its turn waits and is rejected with 503).
    pub fn with_channel_turns(mut self, turns: usize) -> Self {
        self.channel_jobs = Arc::new(tokio::sync::Semaphore::new(turns));
        self
    }

    /// The turns of the big bodies without a live session instead of [`BIG_BODY_JOBS`], and the
    /// longest read of one instead of [`BIG_BODY_READ_FOR`] (a test of a full queue or a slow
    /// client).
    pub fn with_big_body_turns(mut self, turns: usize, read_for: std::time::Duration) -> Self {
        self.big_bodies = Arc::new(tokio::sync::Semaphore::new(turns));
        self.big_body_read_for = read_for;
        self
    }

    /// Uses `keys` instead of the server's keys: they seal delegated tokens and sign channel states
    /// (for a test that needs a state with a known term or its own keys). Keys from a file are
    /// reread from it, as at startup.
    pub fn with_signing_keys(self, keys: secrets::ServerKeys) -> Self {
        self.services.set_keys(keys);
        self
    }

    /// Uses `binding` instead of the process's secret that binds delegated agent tokens: a shared
    /// one for a test with several processes, or a new one for a restart test.
    pub fn with_delegation_secret(self, binding: auth_delegated::BindingSecret) -> Self {
        self.services.set_binding(binding);
        self
    }

    /// Mounts `channels` at `/{name}`: the server composition's channels
    /// ([`Composition::channels`], `ledgerd app` and `ledgerd serve`), or a test's own channel
    /// (signed with the server keys, [`Self::with_signing_keys`]). A new state has no channels
    /// ([`channels::Mounted::none`]). `server.agentSetup.get` reads their names. Returns `Err` if a
    /// name cannot be its own route.
    pub fn with_channels(
        mut self,
        list: Vec<Arc<dyn channel::Channel>>,
    ) -> Result<Self, channels::MountError> {
        self.channels = channels::Mounted::new(list)?;
        let names = self.channels.names();
        self.services.update_server(|s| s.channels = names);
        Ok(self)
    }

    /// [`Self::with_channels`] of the composition `composition` at the start of a server: a list
    /// that cannot be mounted stops the start with «Склад програми: …».
    pub fn with_channels_of(self, composition: &Composition) -> Result<Self, ServerError> {
        self.with_channels(composition.channels())
            .map_err(|e| ServerError::Composition(e.to_string()))
    }

    /// Serves the web client from a directory instead of the embedded one.
    pub fn with_web_source(mut self, web: WebSource) -> Self {
        self.web = Arc::new(web);
        self
    }

    /// Accepts only these `Host` headers (requests without one, from non-browser clients, pass).
    pub fn with_allowed_hosts(mut self, hosts: Vec<String>) -> Self {
        self.allowed_hosts = Arc::new(Some(hosts));
        self
    }

    /// Whether requests need a login session (`ledgerd app`: always; `serve --auth`).
    pub fn with_auth(self, mode: AuthMode) -> Self {
        self.services.auth.set_mode(mode);
        self
    }

    /// The idle limit of a session (`idleHours` of `settings.json`; tests set seconds).
    pub fn with_idle_limit(self, limit: std::time::Duration) -> Self {
        self.services.auth.set_idle_limit(limit);
        self
    }

    /// Sets how many databases stay open and for how long without requests.
    pub fn with_pool_limits(self, limits: PoolLimits) -> Self {
        self.services.pool.set_limits(limits);
        self
    }

    /// Enables local network access: IP literals and `hostnames` with `port` are accepted as `Host`
    /// values, and a page may call the server from its own address.
    pub fn with_lan(mut self, lan: LanHosts) -> Self {
        let mut origins = (*self.origins).clone();
        origins.same_host = true;
        self.origins = Arc::new(origins);
        self.services.update_server(|s| {
            s.lan_active = true;
            s.port = lan.port;
        });
        self.lan = Arc::new(Some(lan));
        self
    }

    /// Bug reports (`bug.report`) are saved in the outbox of `reporter` and delivered by it.
    pub fn with_bug_reports(self, reporter: Arc<bug_report::Reporter>) -> Self {
        self.services.set_bug_reports(reporter);
        self
    }

    /// Adds the methods of `composition`'s extensions (`crate::extension`). Every server of a
    /// composition has them, whether or not its extensions are started.
    pub fn with_extensions_of(self, composition: &Composition) -> Self {
        self.services
            .set_extension_methods(composition.extension_methods());
        self
    }

    /// The extensions started on this server ([`extension::ServerExtension::start`]): their hooks
    /// decide its calls from the first request on. Their work is started by
    /// [`AppState::run_extensions`].
    pub fn with_started_extensions(self, started: Vec<extension::Started>) -> Self {
        self.services.set_extensions(started);
        self
    }

    /// Starts the work of the started extensions ([`extension::ExtensionHooks::run`]).
    pub fn run_extensions(&self) {
        for started in self.services.extensions() {
            tracing::info!(extension = started.code, "розширення сервера запущено");
            started.hooks.clone().run(self);
        }
    }

    /// Applies [`AppState::with_bug_reports`] if the build has bug reports
    /// (`app_mode::start_bug_reports`). With `None` the server has no outbox, and `bug.*` answer
    /// that reporting is off.
    pub fn with_bug_reports_of(self, reporter: Option<Arc<bug_report::Reporter>>) -> Self {
        match reporter {
            Some(r) => self.with_bug_reports(r),
            None => self,
        }
    }

    /// Sets the check for new versions of a downloadable build (`update_check::configured`, a queue
    /// job). With `None` the build has no check, and `server.updateCheck.get` reports
    /// `UNAVAILABLE`.
    pub fn with_updates_of(self, updates: Option<Arc<update_check::Updates>>) -> Self {
        if let Some(u) = updates {
            self.services.set_updates(u);
        }
        self
    }

    /// Sets whether the user at this computer is asked for consent on the first start (`consent`).
    pub fn with_consent_asked(self, asked: bool) -> Self {
        self.services.update_server(|s| s.consent_asked = asked);
        self
    }

    /// The port the server listens on (for `server.network.get`).
    pub fn with_port(self, port: u16) -> Self {
        self.services.update_server(|s| s.port = port);
        self
    }

    /// The address the server listens on (for `server.agentSetup.get`: a server bound to one
    /// address of the machine answers only there).
    pub fn with_bind(self, ip: std::net::IpAddr) -> Self {
        self.services.update_server(|s| s.bind = Some(ip));
        self
    }

    /// Sets the local clients' access token (`crate::local_token`, `ledgerd app`). From then on,
    /// the loopback counts as «this computer» only for a request that carries the token.
    pub fn with_local_token(self, token: local_token::LocalToken) -> Self {
        self.services.update_server(|s| s.local_token = Some(token));
        self
    }

    /// Overrides the executable that `server.agentSetup.get` names, by default the current
    /// process's (for a test or script that drives the server from another binary).
    pub fn with_executable(self, path: impl Into<std::path::PathBuf>) -> Self {
        let path = path.into();
        self.services.update_server(|s| s.executable = Some(path));
        self
    }

    /// Overrides the data directory that `server.agentSetup.get` names (for a test or script, whose
    /// directory is a temporary one on the machine running it).
    pub fn with_agent_data_dir(self, path: impl Into<std::path::PathBuf>) -> Self {
        let path = path.into();
        self.services.update_server(|s| s.data_dir = Some(path));
        self
    }

    pub fn auth_mode(&self) -> AuthMode {
        self.services.auth.mode()
    }

    pub fn app(&self) -> &App {
        &self.app
    }

    /// The parts of the server shared by every request.
    pub fn services(&self) -> &Services {
        &self.services
    }

    /// The server as a service job holds it: the application and a weak handle to the services
    /// (`crate::jobs::Server`).
    pub fn job_server(&self) -> jobs::Server {
        jobs::Server::new(self.app.clone(), &self.services)
    }

    /// The server held for a piece of work of the service jobs (`crate::jobs::Live`).
    pub fn live(&self) -> jobs::Live {
        jobs::Live::new(self.app.clone(), self.services.clone())
    }

    pub fn instance_id(&self) -> &str {
        &self.instance_id
    }

    /// Runs `f` on the connection of database `id` taken from its pool (tools and tests that look
    /// into a database behind the RPC).
    pub fn with_base<T>(
        &self,
        id: &str,
        f: impl FnOnce(&mut Connection) -> Result<T, engine::Error>,
    ) -> Result<T, engine::Error> {
        self.services.with_base(&self.app, id, f)
    }

    /// Shuts down the process's databases on exit of `ledgerd app` / `serve`. Every open database
    /// is closed, after waiting for running requests, and none is opened again, even by a request
    /// that outlived the runtime shutdown (`BasePool::shutdown`). After this the single-instance
    /// lock can be released: the process has no connections left.
    pub fn shutdown_bases(&self) {
        self.services.pool.shutdown();
    }

    /// Resolves when `server.shutdown` was called.
    pub async fn shutdown_requested(&self) {
        self.shutdown.notified().await
    }

    /// Handles a JSON-RPC message of this computer without a token.
    pub async fn dispatch(&self, text: String) -> RpcOutput {
        self.dispatch_as(text, Caller::local()).await
    }

    /// Handles a JSON-RPC message from `caller` on the current thread, like
    /// [`AppState::dispatch_as`] but without waiting for the database. For tools and tests outside
    /// an async runtime (the server-level API examples, `golden_tests::server_examples`).
    pub fn dispatch_blocking(&self, text: &str, caller: &Caller) -> RpcOutput {
        // A started long write: its steps on the queue, the answer of its method at its end.
        self.live().dispatch_blocking(text, caller)
    }

    /// Handles a JSON-RPC message from `caller` on a blocking thread. No server lock is taken here.
    /// Other clients learn what the calls changed through the database's change feed
    /// (`changes.since`), which the engine dispatcher writes in the call's transaction. A message
    /// of engine calls first waits for its database (a read connection, or its turn in the write
    /// queue) **before** `spawn_blocking`: a waiting call takes no thread, and after
    /// [`PoolLimits::write_wait`] it is rejected with 1009 `BUSY` without running. A message with a
    /// server method waits for its turn among [`SERVER_JOBS`] the same way.
    pub async fn dispatch_as(&self, text: String, caller: Caller) -> RpcOutput {
        self.dispatch_logged(text, caller).await.0
    }

    /// [`AppState::dispatch_as`] with who made each request of the message and what it changed
    /// (`logging::CallMeta`, one per request; none for a message refused before it ran): what
    /// the log of requests shows (`logging::RequestLog::finish`).
    pub async fn dispatch_logged(
        &self,
        text: String,
        caller: Caller,
    ) -> (RpcOutput, Vec<logging::CallMeta>) {
        self.dispatch_with_log(text, caller, None).await
    }

    /// [`AppState::dispatch_logged`] that also gives `log` the message as the envelope parsed it
    /// (`logging::RequestLog::read`): the log of requests never reads the body itself.
    ///
    /// A message without a live session where the login is required is refused past
    /// [`MAX_BATCH_WITHOUT_SESSION`] before anything else. Otherwise it waits for a turn in a
    /// separate queue, [`ANONYMOUS_JOBS`] or [`LOGIN_JOBS`], before the queue of its database and
    /// instead of [`SERVER_JOBS`] and [`HELP_JOBS`]. `rpc::standing` decides this: the session of a
    /// token is read on a blocking thread only for a message longer than the bound, with an API
    /// description or metadata method, or bound for the write queue. A token seen live a moment ago
    /// spares that read, except for a message that is both longer than the bound and has such a
    /// method.
    pub async fn dispatch_with_log(
        &self,
        text: String,
        caller: Caller,
        log: Option<&mut logging::RequestLog>,
    ) -> (RpcOutput, Vec<logging::CallMeta>) {
        let (out, calls, _) = self
            .dispatch_read(
                body::Read::text(text),
                caller,
                log,
                artifacts::Splice::Inline,
            )
            .await;
        (out, calls)
    }

    /// Whether `caller`'s token gives a live session (`rpc::live_session`), checked on a blocking
    /// thread under a [`SESSION_CHECK_JOBS`] turn, so a flood of made-up tokens takes few threads
    /// and few read connections of a database. `Err` is a 1009 rejection: no turn within
    /// [`ANONYMOUS_WAIT`], or the database cannot answer right now.
    pub(crate) async fn check_session(&self, caller: &Caller) -> Result<bool, engine::Error> {
        let check = self.session_checks.clone().acquire_owned();
        let check = match tokio::time::timeout(ANONYMOUS_WAIT, check).await {
            Ok(Ok(check)) => check,
            Ok(Err(_)) | Err(_) => {
                tracing::info!("сервер зайнятий: сеанс не перевірено, запит відхилено");
                return Err(engine::Error::busy(engine::error::BusyKind::Busy));
            }
        };
        let (s, c) = (self.clone(), caller.clone());
        let live = tokio::task::spawn_blocking(move || {
            let _check = check;
            rpc::live_session(&s.app, &s.services, &c)
        })
        .await;
        // A check that failed tells no session.
        let live = match live {
            Ok(live) => live,
            Err(e) => {
                tracing::warn!("сеанс не перевірено: {e}");
                Ok(false)
            }
        };
        if let Err(e) = &live {
            tracing::info!(code = e.code(), "сеанс не перевірено: запит відхилено");
        }
        live
    }

    /// Returns `presented` with the level of its stored agent token (`rpc::with_stored_level`). The
    /// token row is read on a read connection of its database, on a blocking thread under a
    /// [`SESSION_CHECK_JOBS`] turn, like a session check ahead of the queue. If there is no turn
    /// within [`ANONYMOUS_WAIT`] or the thread fails, the level stays unread and the message is
    /// planned without it (a write that waits for its turn).
    async fn stored_level(&self, caller: &Caller, presented: rpc::Presented) -> rpc::Presented {
        let check = self.session_checks.clone().acquire_owned();
        let Ok(Ok(check)) = tokio::time::timeout(ANONYMOUS_WAIT, check).await else {
            tracing::info!("сервер зайнятий: рівень токена агента до плану не прочитано");
            return presented;
        };
        let (s, c, unread) = (self.clone(), caller.clone(), presented.clone());
        let read = tokio::task::spawn_blocking(move || {
            let _check = check;
            rpc::with_stored_level(&s.app, &s.services, &c, presented)
        })
        .await;
        match read {
            Ok(presented) => presented,
            Err(e) => {
                tracing::warn!("рівень токена агента до плану не прочитано: {e}");
                unread
            }
        }
    }

    /// [`AppState::dispatch_with_log`] for a body the server read itself (`crate::body`): what the
    /// read learned about the session is not checked again, and a big body without a session keeps
    /// its turn through parsing and the call.
    pub(crate) async fn dispatch_read(
        &self,
        read: body::Read,
        caller: Caller,
        mut log: Option<&mut logging::RequestLog>,
        splice: artifacts::Splice,
    ) -> (
        RpcOutput,
        Vec<logging::CallMeta>,
        Vec<artifacts::BakedAnswer>,
    ) {
        let body::Read {
            text,
            live: known,
            turn: body_turn,
        } = read;
        let state = self.clone();
        // The message size, for the size limit of a read-only token's dry run.
        let body_bytes = text.len();
        // A big body (bank statements) is parsed on a blocking thread; the turn of a big body
        // without a session goes with it, because parsing continues even if the client disconnects.
        let (parsed, body_turn) = if text.len() > PARSE_INLINE_BYTES {
            // A failed thread of the parse is an internal failure, not a body that is not JSON.
            tokio::task::spawn_blocking(move || (rpc::parse(&text), body_turn))
                .await
                .unwrap_or_else(|e| (Err(rpc_kit::WireError::internal(&e.to_string())), None))
        } else {
            (rpc::parse(&text), body_turn)
        };
        if let Some(log) = &mut log {
            log.read(parsed.as_ref());
        }
        // Check the token before planning, queueing or leasing: if step 0 rejects a delegated
        // token, that rejection answers the whole message immediately, with no database, connection
        // or turn.
        let presented = rpc::Presented::of(&self.services, &caller);
        if let Some(e) = presented.refusal()
            && let Ok(message) = parsed.as_ref()
        {
            tracing::info!(code = e.code(), "делегований токен відхилено до бази");
            let refused = rpc::refused_by_token(message, || {
                rpc::refused(&self.app, &self.services, parsed.as_ref(), e)
            });
            return (refused, Vec::new(), Vec::new());
        }
        let without_session =
            match rpc::standing(&self.app, &self.services, parsed.as_ref(), &caller) {
                rpc::Standing::Free => false,
                rpc::Standing::WithoutSession => true,
                // Reading the body checked it a moment ago.
                rpc::Standing::Unknown if known.is_some() => known.is_some_and(|live| !live),
                rpc::Standing::Unknown => match self.check_session(&caller).await {
                    Ok(live) => !live,
                    Err(e) => {
                        return (
                            rpc::refused(&self.app, &self.services, parsed.as_ref(), &e),
                            Vec::new(),
                            Vec::new(),
                        );
                    }
                },
            };
        // A message without a live session over its limit: one response, nothing runs, no queue.
        if without_session
            && let Ok(message) = parsed.as_ref()
            && let Some(refusal) = rpc::bound_without_session(message)
        {
            let items = message.items().len();
            // The request log writes its own line for it.
            if !logging::request_log_on() {
                tracing::info!(items, "пакет без входу завеликий: запит відхилено");
            }
            if let Some(log) = &mut log {
                log.refused_whole(items);
            }
            return (refusal, Vec::new(), Vec::new());
        }
        // A message without a session takes a separate turn, before the database queue, so while it
        // waits it holds neither a read connection nor a turn used by logged-in users.
        let anonymous_turn = if without_session {
            let (jobs, wait) = match rpc::queue_without_session(
                &self.app,
                &self.services,
                parsed.as_ref(),
                &caller,
            ) {
                rpc::QueueWithoutSession::Rest => (&self.anonymous_jobs, ANONYMOUS_WAIT),
                rpc::QueueWithoutSession::Login => {
                    (&self.login_jobs, self.services.pool.limits().write_wait)
                }
            };
            match tokio::time::timeout(wait, jobs.clone().acquire_owned()).await {
                Ok(Ok(turn)) => Some(turn),
                Ok(Err(_)) | Err(_) => {
                    tracing::info!("сервер зайнятий: запит без входу відхилено");
                    let busy = engine::Error::busy(engine::error::BusyKind::Busy);
                    return (
                        rpc::refused(&self.app, &self.services, parsed.as_ref(), &busy),
                        Vec::new(),
                        Vec::new(),
                    );
                }
            }
        } else {
            None
        };
        // For a message that writes, read the level of a stored agent token from its row; a message
        // without a live session takes no lease, so its level is of no use.
        let presented = if !without_session
            && rpc::needs_stored_level(&self.app, &self.services, parsed.as_ref(), &presented)
        {
            self.stored_level(&caller, presented).await
        } else {
            presented
        };
        // Limits on a read-only token's dry runs: past a limit the message is answered before
        // planning, without touching a database or the write queue; a message without a live
        // session gets 1007 anyway and is not limited. The ticket lives as long as the job: the key
        // counts as running until the message ends, and the time it holds the write queue is
        // counted from when it enters the queue.
        let mut dry_runs = if without_session {
            None
        } else {
            match rpc::limit_dry_runs(
                &self.app,
                &self.services,
                parsed.as_ref(),
                &presented,
                &caller,
                body_bytes,
            ) {
                Ok(ticket) => ticket,
                Err(e) => {
                    return (
                        rpc::refused_with(&self.app, &self.services, parsed.as_ref(), &e),
                        Vec::new(),
                        Vec::new(),
                    );
                }
            }
        };
        // The token's verdict goes into the plan: a call the agent is denied is planned as a read.
        let mut plan = rpc::plan(&self.app, &self.services, parsed.as_ref(), &presented);
        // Without a live session only login screen methods write; the other calls, which will be
        // rejected, are planned as reads, so none waits in the write queue.
        if without_session {
            plan.route = rpc::route_without_session(&self.app, &self.services, parsed.as_ref());
        }
        // A database still waiting for its startup migrations, or being upgraded: answer
        // immediately; the client repeats the call (`crate::upgrade`).
        if let Some(base) = &plan.base
            && let Err(e) = self.services.refuse_upgrading(base)
        {
            tracing::info!(base = %base, "базу оновлюють: запит відхилено");
            return (
                rpc::refused(&self.app, &self.services, parsed.as_ref(), &e),
                Vec::new(),
                Vec::new(),
            );
        }
        if plan.writes > rpc::MAX_BATCH_WRITES {
            let e = rpc::too_many_writes(plan.writes);
            return (
                rpc::refused(&self.app, &self.services, parsed.as_ref(), &e),
                Vec::new(),
                Vec::new(),
            );
        }
        // A message without a live session takes no lease on its token's database: its calls reach
        // the database one at a time (the token check, a read), and an API description call never
        // takes a read connection away from that database's users.
        let leased = plan.lease && !without_session;
        // The waits of the lease and its hold of the write connection, for the log of requests:
        // also of a lease refused past the limit (1009 `BUSY`).
        let clock = pool::LeaseClock::default();
        let lease = match (&plan.base, leased) {
            (Some(base), true) => match self
                .services
                .pool
                .lease_as(base, plan.route, plan.class, plan.turn(), clock.clone())
                .await
            {
                Ok(lease) => Some(lease),
                Err(e) => {
                    tracing::info!(base = %base, code = e.code(), "базу зайнято: запит відхилено");
                    if let Some(log) = &mut log {
                        log.lease(clock.times());
                    }
                    return (
                        rpc::refused(&self.app, &self.services, parsed.as_ref(), &e),
                        Vec::new(),
                        Vec::new(),
                    );
                }
            },
            _ => None,
        };
        // A message without a lease reaches its databases on its own thread, so it takes a turn
        // first; a message without a session already has one.
        let turn = if lease.is_none() && anonymous_turn.is_none() {
            let wait = self.services.pool.limits().write_wait;
            let jobs = match plan.queue {
                usecases::Queue::Help => &self.help_jobs,
                usecases::Queue::Server => &self.server_jobs,
            };
            let turn = jobs.clone().acquire_owned();
            match tokio::time::timeout(wait, turn).await {
                Ok(Ok(turn)) => Some(turn),
                _ => {
                    tracing::info!("сервер зайнятий: запит відхилено");
                    let busy = engine::Error::busy(engine::error::BusyKind::Busy);
                    return (
                        rpc::refused(&self.app, &self.services, parsed.as_ref(), &busy),
                        Vec::new(),
                        Vec::new(),
                    );
                }
            }
        } else {
            None
        };
        let route = plan.route;
        // Counted as running until answered, for a bug report: the wait for the database was timed
        // by the clock above; the work starts now.
        let _running =
            self.services
                .running
                .enter(plan.base.clone(), rpc::methods_of(parsed.as_ref()), route);
        // The answer if the thread of the call fails: −32603 to each request with its id.
        let fallback = rpc::Fallback::of(&self.app, &self.services, parsed.as_ref());
        // A fast read runs as a first phase: if it would have to compute a remembered verdict (an
        // input changed), it runs again as a computation, since a fast lease never computes a
        // verdict (`engine::verdict::escalation`; the `FAST_OR_COMPUTES` queries and the light
        // signals).
        let escalating = match (&plan.base, leased) {
            (Some(base), true)
                if plan.class == engine::usecase::ReadClass::Fast && route == Route::Read =>
            {
                Some((base.clone(), parsed.clone(), clock.clone()))
            }
            _ => None,
        };
        // A single-trial-run message that gives way runs again behind the writers it gave way to
        // (`engine::platform::trial`); nothing of the earlier run is kept.
        let trial_again = match (&plan.base, leased, plan.trial) {
            (Some(base), true, Some(class)) => Some(TrialAgain {
                base: base.clone(),
                parsed: parsed.clone(),
                clock: clock.clone(),
                class,
            }),
            _ => None,
        };
        let job = tokio::task::spawn_blocking(move || {
            // Held to the end of the job, also when the caller stops waiting for it.
            let _turn = turn;
            let _anonymous_turn = anonymous_turn;
            let _body_turn = body_turn;
            // The lease holds the place of the last attempt (`pool::Slot::admit`): its trial runs
            // as the last attempt.
            let last = lease.as_ref().is_some_and(pool::Lease::holds_place);
            let (first, gave_way) = {
                let _held = pool::enter(lease, route);
                if let Some(t) = &mut dry_runs {
                    t.hold();
                }
                let handle = || {
                    rpc::handle_parsed_with(
                        &state.app,
                        &state.services,
                        parsed,
                        &caller,
                        &presented,
                        splice,
                    )
                };
                // A trial gives way to a writer that waits: the message runs again (`TrialAgain`).
                let ((h, escalate), gave) = engine::platform::trial::giving_way(|| {
                    if escalating.is_some() {
                        engine::verdict::escalation::interactive(handle)
                    } else if last {
                        let limit = engine::platform::trial::last_limit();
                        (engine::platform::trial::last_attempt(limit, handle), false)
                    } else {
                        (handle(), false)
                    }
                });
                match escalating {
                    Some(second) if escalate => (Err(second), gave),
                    _ => (Ok(h), gave),
                }
            };
            // The second phase: return the interactive read connection and run the message again
            // under a computation lease (one of the database's `readers − 1`).
            let mut h = match first {
                Ok(h) => h,
                Err((base, parsed, clock)) => {
                    let lease =
                        tokio::runtime::Handle::current().block_on(state.services.pool.lease_as(
                            &base,
                            route,
                            engine::usecase::ReadClass::SlowOnLargeData,
                            pool::Turn::Write,
                            clock,
                        ));
                    match lease {
                        Ok(lease) => {
                            let _held = pool::enter(Some(lease), route);
                            // The queries `FAST_OR_COMPUTES` start at their computation.
                            engine::verdict::escalation::second(|| {
                                rpc::handle_parsed_with(
                                    &state.app,
                                    &state.services,
                                    parsed,
                                    &caller,
                                    &presented,
                                    splice,
                                )
                            })
                        }
                        Err(e) => rpc::Handled {
                            output: rpc::refused(&state.app, &state.services, parsed.as_ref(), &e),
                            ..Default::default()
                        },
                    }
                }
            };
            if gave_way && let Some(again) = trial_again {
                h = again.run(&state, route, h, |parsed| {
                    rpc::handle_parsed_with(
                        &state.app,
                        &state.services,
                        parsed,
                        &caller,
                        &presented,
                        splice,
                    )
                });
            }
            // The key's trial-run time in the write queue ends when its leases are released.
            drop(dry_runs);
            // The answers of documents after the lease, on a read connection:
            // the write connection serves the next writer meanwhile.
            h.complete_answers(&state.app, &state.services);
            // Run the steps of a started long write on the queue, after the lease is released.
            h.complete_jobs(&state.app, &state.job_server());
            // A use case's network work (delivering a bug report) runs after the call, without the
            // database.
            h.run_deferred();
            if h.shutdown {
                state.shutdown.notify_one();
            }
            h
        });
        let handled = job.await;
        // A message without a lease has no times: its clock was never started.
        if let Some(log) = &mut log {
            log.lease(clock.times());
        }
        if let (Some(base), true) = (&plan.base, leased) {
            self.services.pool.release_unopened(base);
        }
        let handled = handled.unwrap_or_else(|e| rpc::Handled {
            output: fallback.internal(&e.to_string()),
            ..Default::default()
        });
        (handled.output, handled.calls, handled.baked)
    }
}

/// A message of one trial run that gave way to a writer (`engine::platform::trial`). It runs again
/// (nothing of it was kept), each time behind the writers it gave way to, because the queue for a
/// database's write permit is FIFO.
struct TrialAgain {
    base: String,
    parsed: rpc::Parsed,
    clock: pool::LeaseClock,
    class: engine::usecase::TrialClass,
}

impl TrialAgain {
    /// Runs the message with `handle` again while it gives way, up to
    /// [`engine::platform::trial::GIVE_WAY_TIMES`] times (`h` is the response of the run that gave
    /// way). An interactive trial then runs once more as the last attempt, which gives way only
    /// past [`engine::platform::trial::last_limit`]. It takes the queue's last-attempt place
    /// (`pool::Slot::admit`), like any run whose lease holds it. A computation is repeated further,
    /// with a pause, until [`engine::platform::trial::computation_patience`] has passed since it
    /// first gave way: a few writes with pauses between them stop it a few times within a second or
    /// two, and that is not a database that stays busy. Returns the response of the last run: a
    /// trial that still gave way answers 1009 `GAVE_WAY` with `retryAfterMs`, and the client repeats
    /// it.
    fn run(
        self,
        state: &AppState,
        route: pool::Route,
        mut h: rpc::Handled,
        handle: impl Fn(rpc::Parsed) -> rpc::Handled,
    ) -> rpc::Handled {
        use engine::platform::trial::{
            GIVE_WAY_TIMES, REPEAT_PAUSE, computation_patience, giving_way, last_attempt,
            last_limit,
        };
        use engine::usecase::TrialClass;
        let gave_way_at = std::time::Instant::now();
        for attempt in 1.. {
            if attempt > GIVE_WAY_TIMES {
                match self.class {
                    TrialClass::Interactive if attempt == GIVE_WAY_TIMES + 1 => {}
                    TrialClass::Computation if gave_way_at.elapsed() < computation_patience() => {
                        std::thread::sleep(REPEAT_PAUSE);
                    }
                    TrialClass::Interactive | TrialClass::Computation => break,
                }
            }
            tracing::debug!(base = %self.base, attempt, "пробний прогін поступився записові: повтор");
            // Queue behind the writers it gave way to, with its class's rank, so it waits for
            // earlier trials of that rank; the last attempt waits for the last-attempt place.
            let lease = tokio::runtime::Handle::current().block_on(state.services.pool.lease_as(
                &self.base,
                route,
                engine::usecase::ReadClass::Fast,
                if attempt > GIVE_WAY_TIMES && self.class == TrialClass::Interactive {
                    pool::Turn::LastAttempt
                } else {
                    pool::Turn::Trial(engine::platform::writers::Rank::of(self.class))
                },
                self.clock.clone(),
            ));
            let lease = match lease {
                Ok(lease) => lease,
                Err(e) => {
                    return rpc::Handled {
                        output: rpc::refused(&state.app, &state.services, self.parsed.as_ref(), &e),
                        ..Default::default()
                    };
                }
            };
            let place = lease.holds_place();
            let _held = pool::enter(Some(lease), route);
            let parsed = self.parsed.clone();
            let (again, gave) = giving_way(|| {
                if place {
                    last_attempt(last_limit(), || handle(parsed))
                } else {
                    handle(parsed)
                }
            });
            h = again;
            if !gave {
                break;
            }
        }
        h
    }
}

/// The HTTP router.
pub fn router(state: AppState) -> Router {
    let origins = state.origins.clone();
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(move |origin, _| {
            origins.allows_header(origin)
        }))
        .allow_methods(cors_methods(&state.channels))
        .allow_headers(cors_headers(&state.channels))
        .max_age(std::time::Duration::from_secs(600));
    // The channels (each at `/<name>`): an HTTP method the mount does not name gets 405.
    state
        .channels
        .route(Router::new().route("/rpc", post(rpc_handler)))
        .route("/health", get(health_handler))
        .route("/help/index.json", get(help_index_handler))
        .route("/help/synonyms.yaml", get(help_synonyms_handler))
        .route("/help/{page}", get(help_page_handler))
        // The web client: everything that is not an API route (compressed by `web` itself).
        .fallback(static_handler)
        // The answers of `/rpc` and of the channels compressed for `Accept-Encoding`, but those
        // that carry a secret (`crate::compress`): only an answer its handler marked
        .layer(axum::middleware::from_fn_with_state(
            compress::LazyPolicy::of(&state.app, &state.services.jobs),
            compress::answers,
        ))
        // Bank statements arrive base64-encoded inside JSON; allow sizeable requests. `/rpc` and
        // the channels read their bodies themselves (`crate::body`): this bound is for any other
        // extractor of a body
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(cors)
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            host_guard,
        ))
        .layer(axum::middleware::from_fn(security_headers))
        .with_state(state)
}

/// The headers every response carries. No page of another site may show the program in a frame,
/// whether the client pages, the help or the API (`X-Frame-Options` for older browsers, CSP
/// `frame-ancestors` for the rest), and browsers must take the `Content-Type` as given. A PDF the
/// client shows in a frame is a `blob:` URL of its own page, not a server response.
const SECURITY_HEADERS: [(&str, &str); 3] = [
    ("x-frame-options", "DENY"),
    ("content-security-policy", "frame-ancestors 'none'"),
    ("x-content-type-options", "nosniff"),
];

async fn security_headers(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    for (name, value) in SECURITY_HEADERS {
        headers
            .entry(header::HeaderName::from_static(name))
            .or_insert(HeaderValue::from_static(value));
    }
    response
}

/// The methods a page of an allowed origin may use: `GET`, `POST` and those of the channels.
fn cors_methods(channels: &channels::Mounted) -> Vec<Method> {
    let mut methods = vec![Method::GET, Method::POST];
    for m in channels.methods() {
        if !methods.contains(&m) {
            methods.push(m);
        }
    }
    methods
}

/// The request headers a page from an allowed origin may send: `Content-Type`, `Authorization`, the
/// local clients' access token (`X-Oblik-Local-Token`, `crate::local_token`, for the web client
/// under `flutter run` during development) and the headers the mounted channels name
/// ([`channels::Mounted`]).
fn cors_headers(channels: &channels::Mounted) -> Vec<header::HeaderName> {
    let mut headers = vec![
        header::CONTENT_TYPE,
        header::AUTHORIZATION,
        header::HeaderName::from_static(local_token::HEADER),
    ];
    for h in channels.headers() {
        if !headers.contains(&h) {
            headers.push(h);
        }
    }
    headers
}

/// Rejects requests whose `Host` is not this server (app mode; DNS rebinding protection) and, where
/// the loopback is «this computer», requests forwarded by an untrusted proxy
/// ([`profile::refuses_untrusted_forwarding`]).
async fn host_guard(
    State(state): State<AppState>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    if let Some(allowed) = state.allowed_hosts.as_ref()
        && let Some(host) = request.headers().get(header::HOST)
        && !host.to_str().is_ok_and(|h| {
            allowed.iter().any(|a| a.eq_ignore_ascii_case(h))
                || state.lan.as_ref().as_ref().is_some_and(|l| l.allows(h))
        })
    {
        return (
            StatusCode::FORBIDDEN,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            "Запит до цього сервера з іншою адресою (Host) заборонено",
        )
            .into_response();
    }
    let server = state.services.server();
    let connection = request
        .extensions()
        .get::<ConnectInfo<std::net::SocketAddr>>()
        .map(|c| c.0.ip());
    if profile::refuses_untrusted_forwarding(
        server.profile,
        connection,
        request.headers().contains_key("x-forwarded-for"),
        &server.trusted_proxies,
    ) {
        tracing::warn!(
            profile = server.profile.code(),
            "запит через проксі (X-Forwarded-For), якому сервер не довіряє: відмовлено"
        );
        return (
            StatusCode::FORBIDDEN,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            "Запит прийшов через зворотний проксі (заголовок X-Forwarded-For), якого сервер не знає: \
             інакше кожен клієнт за проксі вважався б цим комп'ютером. Вкажіть адресу проксі \
             параметром --trusted-proxy (або змінною OBLIK_TRUSTED_PROXIES)",
        )
            .into_response();
    }
    next.run(request).await
}

/// Whether the request declares a JSON body (`application/json`, any parameters).
fn is_json(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        // saturate: a content type that is not visible ASCII is none (the request is refused as not JSON)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("application/json"))
}

/// `GET /health` → `{status, version, app:"oblik", instanceId, openBases, upgrade, service, build,
/// webUi, metaHash}`. `openBases` is how many databases are open in the pool now (there is no
/// «current base»). `upgrade` is the work done after startup (`crate::upgrade::Upgrades::health`:
/// `running` and the state of each database), which a stand waits for after an upgrade. `service`
/// covers the service job queue, the heavy work, the service writes, the copies and free space, and
/// the WAL (`crate::jobs::health`). `metaHash` is the one a caller without a session sees
/// (`engine::artifacts`); the `Warmup` job computes it at startup, and it is absent until then.
///
/// A server that names no database before the login (`OBLIK_LOGIN_BY_NAME`) keeps the ids of the
/// databases (they are made from the names) and the state of its machine out of this open page:
/// there `service` and `upgrade.bases` are absent.
async fn health_handler(State(state): State<AppState>) -> impl IntoResponse {
    let services = state.services.clone();
    let app = state.app.clone();
    // Counting the copies reads the disk, so it runs on a blocking thread; `metaHash` appears only
    // once warmed, because health never bakes the artifacts (absent until then).
    let meta_hash = app.meta_hash_ready(None);
    if meta_hash.is_none() {
        // Not warmed yet (a server that skipped its startup work, or a test): queue the job now and
        // do not wait for it; the queue merges it with one already there.
        artifacts::Warmup::submit(&state.services.jobs, &state.app);
    }
    let service = match tokio::task::spawn_blocking(move || jobs::health(&services)).await {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!("стан службових задач не прочитано: {e}");
            serde_json::Value::Null
        }
    };
    let mut health = json!({
        "service": service,
        "status": "ok",
        "version": state.app.version(),
        "app": "oblik",
        "instanceId": state.instance_id(),
        "openBases": state.services.pool.open_count(),
        "upgrade": state.services.upgrades.health(),
        "build": BUILD,
        "webUi": state.web.is_available(),
    });
    if state.services.server().login_names == profile::LoginNames::Typed
        && let Some(map) = health.as_object_mut()
    {
        map.remove("service");
        if let Some(Value::Object(upgrade)) = map.get_mut("upgrade") {
            upgrade.remove("bases");
        }
    }
    // Absent while the server warms up: the client takes it from its next poll.
    if let (Some(hash), Some(map)) = (meta_hash, health.as_object_mut()) {
        map.insert("metaHash".into(), Value::String(hash));
    }
    axum::Json(health)
}

/// A request's client address (`crate::profile`): the connection's address or, if the connection
/// comes from a `--trusted-proxy`, the address that proxy put into `X-Forwarded-For`. `None` when
/// unknown (tests, the CLI), which counts as «this computer».
pub struct Peer {
    pub ip: Option<std::net::IpAddr>,
    /// Whether the loopback is «this computer»: in the `desktop` and `single` profiles, and, where
    /// the server has the local clients' access token (`ledgerd app`, `crate::local_token`), only
    /// for a request that carries it. Otherwise the loopback is just an address with no privileges:
    /// always in `server`, and in `ledgerd app` for any process on the machine without the token.
    pub loopback_privileged: bool,
}

impl Peer {
    /// The address as text for the caller and the session journal: `local` for this computer (only
    /// where the loopback is privileged), otherwise the IP address.
    pub fn text(&self) -> String {
        match self.ip {
            Some(ip) if !self.loopback_privileged => ip.to_string(),
            None if !self.loopback_privileged => "unknown".into(),
            ip => auth::peer_text(ip),
        }
    }
}

impl FromRequestParts<AppState> for Peer {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let server = state.services.server();
        let connection = parts
            .extensions
            .get::<ConnectInfo<std::net::SocketAddr>>()
            .map(|c| c.0.ip());
        let forwarded = parts
            .headers
            .get_all("x-forwarded-for")
            .iter()
            // saturate: a header value that is not visible ASCII is skipped
            .filter_map(|v| v.to_str().ok());
        Ok(Peer {
            ip: profile::client_ip(connection, forwarded, &server.trusted_proxies),
            loopback_privileged: server.profile.loopback_is_privileged()
                && local_token::admits(server.local_token.as_ref(), &parts.headers),
        })
    }
}

/// The caller of an HTTP request: `Authorization: Bearer <token>`, the address, the browser.
fn caller_of(headers: &HeaderMap, peer: &Peer) -> Caller {
    let token = headers
        .get(header::AUTHORIZATION)
        // saturate: an authorization that is not visible ASCII is none (the request is anonymous)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| {
            v.strip_prefix("Bearer ")
                .or_else(|| v.strip_prefix("bearer "))
        })
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty());
    Caller {
        token,
        peer: peer.text(),
        agent: auth::agent_text(
            headers
                .get(header::USER_AGENT)
                // saturate: a user agent that is not visible ASCII is not logged
                .and_then(|v| v.to_str().ok())
                // saturate: a request without a user agent logs it empty
                .unwrap_or_default(),
        ),
    }
}

async fn rpc_handler(
    State(state): State<AppState>,
    peer: Peer,
    headers: HeaderMap,
    body: axum::body::Body,
) -> Response {
    if let Some(resp) = state.origins.refusal(&headers) {
        return resp;
    }
    if !is_json(&headers) {
        return rpc_transport_error(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            &rpc_kit::WireError::refused_request(
                "Запит має бути JSON: потрібен заголовок Content-Type: application/json",
            ),
        );
    }
    let caller = caller_of(&headers, &peer);
    // A server extension may reject the caller's token on `/rpc` before the body is read
    // (`extension::ExtensionHooks::admit_rpc`).
    for started in state.services.extensions() {
        if let Err(e) = started.hooks.admit_rpc(&caller) {
            tracing::info!(
                extension = started.code,
                "токен на /rpc відхилено розширенням сервера"
            );
            return rpc_transport_error(StatusCode::FORBIDDEN, &rpc_kit::ToWire::to_wire(&e));
        }
    }
    // The body: its size limit and queue depend on the caller's session, which is determined before
    // reading it.
    let read = match state.read_rpc_body(&headers, &caller, body).await {
        Ok(read) => read,
        Err(resp) => return *resp,
    };
    // A server logs each request (`logging::RequestLog`: no values of the parameters), from the
    // message the dispatcher parsed.
    let agent = headers.get(header::USER_AGENT).map(|v| v.to_str());
    let mut log = logging::RequestLog::start(caller.token.as_deref()).map(|l| match agent {
        Some(Ok(agent)) => l.user_agent(agent),
        // A `User-Agent` that is not text names no client.
        Some(Err(_)) | None => l,
    });
    // The server extensions add to the request log here, chosen by the request headers
    // (`extension`): fields on every line and the notes of its calls.
    for started in state.services.extensions() {
        log = log.map(|l| match started.hooks.request_log(&headers, l.base()) {
            Some(extension) => l.extended(extension),
            None => l,
        });
    }
    let started = std::time::Instant::now();
    let (out, calls, baked) = state
        .dispatch_read(read, caller, log.as_mut(), artifacts::Splice::Raw)
        .await;
    // What the dispatcher ran and which secrets it saw, for response compression
    // (`crate::compress`: a response with a secret is never compressed); empty for a message
    // rejected before it ran.
    let answered = compress::Answered::of_calls(&calls);
    // A single fresh conditional artifact response goes out as its stored compressed bytes plus a
    // short ending (`crate::artifacts`), bypassing response compression; otherwise the text, with
    // the artifacts' stored bytes in place of their placeholders.
    let kept = out
        .response
        .as_ref()
        .filter(|_| !answered.carries_secret())
        .and_then(|r| artifacts::single_body(r, &baked, compress::Accepts::of(&headers)));
    let answer = match (&kept, out.response.as_ref()) {
        (Some(_), _) | (None, None) => None,
        (None, Some(r)) => Some(artifacts::splice(r, &baked)),
    };
    if let Some(log) = log {
        let elapsed = started.elapsed();
        if log.lines() > LOG_INLINE_LINES {
            // The lines of a long batch are written on a blocking thread, not on the runtime.
            let response = out.response;
            tokio::task::spawn_blocking(move || log.finish(response.as_ref(), &calls, elapsed));
        } else {
            log.finish(out.response.as_ref(), &calls, elapsed);
        }
    }
    if let Some((body, coding)) = kept {
        let mut resp = (
            [
                (header::CONTENT_TYPE, "application/json"),
                (header::CONTENT_ENCODING, coding.token()),
            ],
            axum::Extension(answered),
            body,
        )
            .into_response();
        compress::vary(resp.headers_mut());
        return resp;
    }
    match answer {
        Some(text) => (
            [(header::CONTENT_TYPE, "application/json")],
            axum::Extension(answered),
            text,
        )
            .into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    }
}

/// Runs work a request's caller is waiting for on a blocking thread, such as compressing a long
/// response (`crate::compress`). This is the owner place of such threads (xtask rule `threads`: the
/// server entry point). Returns `None` if the thread failed (logged).
pub(crate) async fn on_blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    match tokio::task::spawn_blocking(work).await {
        Ok(v) => Some(v),
        Err(e) => {
            tracing::warn!(error = %e, "робота запиту на блокувальному потоці не завершилась");
            None
        }
    }
}

/// `GET /help/index.json`: the table of contents of «Можливості програми».
async fn help_index_handler() -> Response {
    let pages = tokio::task::spawn_blocking(help::index)
        .await
        // saturate: if the help index task fails, the response is an empty index
        .unwrap_or_default();
    (
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        serde_json::to_string(&pages).unwrap_or_else(|_| "[]".into()),
    )
        .into_response()
}

/// `GET /help/synonyms.yaml`: the search synonyms of the help; 404 while there is no file.
async fn help_synonyms_handler() -> Response {
    match tokio::task::spawn_blocking(help::synonyms)
        .await
        // saturate: if the help synonyms task fails, the response is 404
        .ok()
        .flatten()
    {
        Some(text) => (
            [
                (header::CONTENT_TYPE, "text/yaml; charset=utf-8"),
                (header::CACHE_CONTROL, "no-cache"),
            ],
            text,
        )
            .into_response(),
        None => (
            StatusCode::NOT_FOUND,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            "Синонімів пошуку довідки немає",
        )
            .into_response(),
    }
}

/// `GET /help/<id>.md`: one page as Markdown.
async fn help_page_handler(UrlPath(page): UrlPath<String>) -> Response {
    let Some(id) = page.strip_suffix(".md").map(str::to_string) else {
        return (StatusCode::NOT_FOUND, "Не знайдено").into_response();
    };
    match tokio::task::spawn_blocking(move || help::page(&id))
        .await
        // saturate: a failed task of a page of the help answers 404
        .ok()
        .flatten()
    {
        Some(text) => (
            [
                (header::CONTENT_TYPE, "text/markdown; charset=utf-8"),
                (header::CACHE_CONTROL, "no-cache"),
            ],
            text,
        )
            .into_response(),
        None => (
            StatusCode::NOT_FOUND,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            "Сторінку довідки не знайдено",
        )
            .into_response(),
    }
}

/// Files of the web client for `GET`/`HEAD`; 404 for anything else.
async fn static_handler(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return StatusCode::NOT_FOUND.into_response();
    }
    let web = state.web.clone();
    let path = uri.path().to_string();
    tokio::task::spawn_blocking(move || web::serve_static(&web, &method, &headers, &path))
        .await
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// Runs a single RPC call against a database (CLI commands).
pub fn call_once(
    app: &App,
    conn: &mut Connection,
    method: &str,
    params: Value,
) -> Result<Value, ServerError> {
    Ok(app.call(conn, method, params)?.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_origins_are_recognized() {
        for o in [
            "http://localhost",
            "http://localhost:5000",
            "https://localhost:8443",
            "http://127.0.0.1:8080",
            "http://[::1]:3000",
            "http://[::1]",
        ] {
            assert!(is_local_origin(o), "{o}");
        }
        for o in [
            "http://localhost.evil.example",
            "http://127.0.0.1.evil.example:80",
            "http://evil.example",
            "file://",
            "null",
            "http://localhost:",
            "http://localhost:123456",
            "ftp://localhost",
            "http://[::1]x",
        ] {
            assert!(!is_local_origin(o), "{o}");
        }
    }

    #[test]
    fn extra_and_any_origins() {
        let p = OriginPolicy::with_origins(["https://books.example.com/", " "]);
        assert!(p.allows("https://books.example.com"));
        assert!(p.allows("http://localhost:1"));
        assert!(!p.allows("https://other.example.com"));
        assert!(!p.any);
        let any = OriginPolicy::with_origins(["*"]);
        assert!(any.allows("https://other.example.com"));
    }

    /// The app mode accepts only its own origin.
    #[test]
    fn app_mode_allows_only_its_own_origin() {
        let p = OriginPolicy::own_origin(17380);
        assert!(p.allows("http://127.0.0.1:17380"));
        assert!(p.allows("http://localhost:17380"));
        assert!(!p.allows("http://127.0.0.1:5000"));
        assert!(!p.allows("http://localhost:17381"));
        let dev = OriginPolicy::own_origin(17380).and_origins(["http://localhost:5000"]);
        assert!(dev.allows("http://localhost:5000"));
        assert!(!dev.allows("http://localhost:5001"));
    }

    /// With local network access, the only accepted hosts are IP literals with our port and the
    /// listed names; a page may call only from its own address.
    #[test]
    fn host_origin_lan() {
        let lan = LanHosts {
            port: 17380,
            hostnames: vec!["buh-pc".into()],
        };
        for ok in [
            "192.168.1.10:17380",
            "[fe80::1]:17380",
            "10.0.0.5:17380",
            "BUH-PC:17380",
        ] {
            assert!(lan.allows(ok), "{ok}");
        }
        for bad in [
            "evil.example:17380",
            "192.168.1.10:8080",
            "192.168.1.10",
            "192.168.1.10.evil.example:17380",
            "fe80::1:17380",
        ] {
            assert!(!lan.allows(bad), "{bad}");
        }
        let mut p = OriginPolicy::own_origin(17380);
        let mut h = HeaderMap::new();
        h.insert(header::HOST, HeaderValue::from_static("192.168.1.10:17380"));
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("http://192.168.1.10:17380"),
        );
        assert!(
            p.refusal(&h).is_some(),
            "without the LAN the own LAN address is foreign"
        );
        p.same_host = true;
        assert!(p.refusal(&h).is_none());
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("http://evil.example"),
        );
        assert!(p.refusal(&h).is_some());
    }

    #[test]
    fn json_content_type_is_required() {
        let mut h = HeaderMap::new();
        assert!(!is_json(&h));
        h.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain"));
        assert!(!is_json(&h));
        h.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("Application/JSON; charset=utf-8"),
        );
        assert!(is_json(&h));
    }
}
