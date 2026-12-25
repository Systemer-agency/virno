//! The server's JSON-RPC dispatcher: it answers server-level methods (`infobase.*`,
//! `server.shutdown`, `infobase.template.list`) and passes everything else to `engine::App` on the
//! database named by the request token (the server has no «current base»).
//!
//! In the app mode:
//! * `system.reset` is not available (-32601): a database is wiped only by `infobase.reset`,
//!   confirmed by its name, with a backup;
//! * `system.info.get` also reports the database (`baseId`, `baseName`, `dataDirRelativePath` (only
//!   to this computer), `schemaVersion`, and `absentModules`, the over-ledger modules the database
//!   has seen that the build lacks), never an absolute path with the user name;
//! * without a token, the `Access::Anonymous` methods, the artifacts (`meta.*`, `api.*`,
//!   `rpc.discover`, `system.info.get`; `engine::artifacts`), answer with their view of the build
//!   without any database or connection; other methods get 1007 (the database comes only from the
//!   token).
//!
//! In every mode, a build artifact (`engine::artifacts::Level::Build`) open to everyone or to any
//! logged-in user ([`conn_free`]) is answered from the artifact cache without a database
//! connection, whatever the session. The token's session is still read (for the log, the
//! `system.info.get` response, and rejecting an invalid token), but the artifact is not. A fresh
//! response leaves the dispatcher as a placeholder that the `/rpc` route replaces with the stored
//! bytes (`crate::artifacts`).
//!
//! In every mode `system.info.get` reports on the program: `appVersion`, `build`, `formatEpoch`
//! (the format of the stored data), `releasesUrl` (where new versions are published; `null` in the
//! open build), `bugReports`, `bugReportsVia` and `issuesUrl` (whether this server takes problem
//! reports and where they go, and the public issue tracker when it does not), `bugReportEmail`
//! (where a user emails a report saved to a file) and `mode`, the server profile (`"app"`,
//! `"single"`, `"server"`, `crate::profile`).
//!
//! The message is parsed once, by the `rpc-kit` envelope (the same one as the engine's). What the
//! envelope rejects, including an element that is not a request object (a nested array, a number,
//! an object without a string `method`), is answered before the session and reaches no database;
//! engine methods are called directly through `App::call_as`. A batch is answered item by item in
//! order, as the engine does; RPC errors are logged with only the method and code.
//!
//! **The path of one call** ([`handle_one`]) is a sequence of steps: the envelope and the method
//! (the server registry, then the engine's, [`lookup`]); the dispatcher params; the caller and the
//! session; access, which ends in the `rpc-kit` proof (`crate::access`); the handler with the
//! proof's params, in a call context only the dispatcher builds (`crate::ctx::Ctx`); what the
//! server adds to the response and does after the call; and the deferred work
//! ([`Handled::run_deferred`]). Whatever a method does differently is a row of the «method →
//! feature» table ([`features`]), checked against the registries: the dispatcher names no method
//! outside it (invariant 19).

// Each dispatcher function stays at one level of abstraction.
#![deny(clippy::too_many_lines, clippy::cognitive_complexity)]

pub(crate) mod features;

use engine::usecase::{ReadClass, TrialClass};
use engine::{Actor, App, Change, Error, RpcOutput};
use rpc_kit::{Id, Item, Message, Request, ToWire, WireError};
use serde_json::{Map, Value, json};

use crate::artifacts::Splice;
use crate::auth::{
    AuthMode, Bearer, Caller, Checked, SINGLE_BASE, SessionInfo, SessionWrite, bearer,
    not_logged_in,
};
use crate::auth_delegated::Verified;
use crate::logging::CallMeta;
use crate::pool::Route;
use crate::services::Services;
use crate::usecases::{self, Ctx};
use engine::users::{AgentGrant, GrantSource, TokenAccess};
use features::{After, Completion};

/// A message's token as the dispatcher reads it before any database: its kind, by the single token
/// grammar ([`bearer`]), and, for a delegated token, the verdict of step 0 (seal, fields, term;
/// `crate::auth_delegated::verify`, with no database and no queue). It is read once per message
/// ([`Presented::of`]) and carried by each request's dispatcher ([`Dispatch`]): every path to the
/// message's session checks the session from it, and a delegated token reaches its session check
/// only as a [`Verified`].
#[derive(Debug, Clone)]
pub enum Presented {
    /// No token (or a blank one).
    Absent,
    /// A token that matches none of this server's token formats: 1007 `NOT_LOGGED_IN` without
    /// opening a database, and the log shows no database for it.
    Invalid,
    /// A user's login session.
    Login { base: String },
    /// A stored agent token (`pri_core_agent_tokens`) and its level if the plan of a writing
    /// message has read it ([`with_stored_level`]); `None` if it has not been read.
    Stored {
        base: String,
        level: Option<TokenAccess>,
    },
    /// A delegated agent token and the verdict of step 0: its refusal is the refusal of the whole
    /// message, the public methods too.
    Delegated {
        base: String,
        verdict: Box<Result<Verified, Error>>,
    },
}

impl Presented {
    /// Reads the token of `caller` at the current time, with the keys and the binding secret of
    /// `sv`.
    pub fn of(sv: &Services, caller: &Caller) -> Presented {
        let Some(token) = caller.token.as_deref().filter(|t| !t.trim().is_empty()) else {
            return Presented::Absent;
        };
        let Some(b) = bearer(token) else {
            return Presented::Invalid;
        };
        let base = b.base().as_str().to_string();
        match b {
            Bearer::Login { .. } => Presented::Login { base },
            Bearer::Stored { .. } => Presented::Stored { base, level: None },
            Bearer::Delegated { .. } => Presented::Delegated {
                base,
                verdict: Box::new(crate::auth_delegated::verify(
                    token,
                    &sv.keys(),
                    &sv.binding(),
                    sv.now(),
                )),
            },
        }
    }

    /// The database the token names, as parsed from its format.
    pub fn base(&self) -> Option<&str> {
        match self {
            Presented::Absent | Presented::Invalid => None,
            Presented::Login { base }
            | Presented::Stored { base, .. }
            | Presented::Delegated { base, .. } => Some(base),
        }
    }

    /// The step 0 rejection of a delegated token, which is the response to every request in its
    /// message.
    pub fn refusal(&self) -> Option<&Error> {
        match self {
            Presented::Delegated { verdict, .. } => verdict.as_ref().as_ref().err(),
            Presented::Absent
            | Presented::Invalid
            | Presented::Login { .. }
            | Presented::Stored { .. } => None,
        }
    }

    /// A delegated token: a check of it that fails is answered, never a call without a session
    /// (an agent with an invalid token does not act anonymously).
    fn is_delegated(&self) -> bool {
        matches!(self, Presented::Delegated { .. })
    }

    /// What the plan knows about an agent token: `None` if there is none; `Some(None)` for a stored
    /// token whose row has not been read; `Some(Some(level))` for a delegated token, or for a
    /// stored one whose level was read from its row before the plan ([`with_stored_level`]).
    fn agent(&self) -> Option<Option<TokenAccess>> {
        match self {
            Presented::Stored { level, .. } => Some(*level),
            Presented::Delegated { verdict, .. } => match verdict.as_ref() {
                Ok(v) => Some(Some(v.access())),
                // saturate: a token refused by step 0 has its message refused before any plan
                Err(_) => None,
            },
            Presented::Absent | Presented::Invalid | Presented::Login { .. } => None,
        }
    }
}

/// Decides, before touching any database, whether the dispatcher rejects an agent token's call
/// regardless of what the database says. It rejects a method found in neither the engine's registry
/// nor the server's (the engine rejects every such agent call: `App::call_as`),
/// `AgentPolicy::Never`, `x-effect` `ADMIN` / `EXTERNAL`, an unknown param and, for a known level
/// (`Some`: a delegated token, or a stored one whose row the plan has read, [`with_stored_level`]),
/// the level `READ` on a method that writes. The exception is a dry run (`dryRun: true`,
/// [`is_dry_run`]) of a method on the closed list (`x-dryRun: READ`): the plan treats it as a
/// write, and it waits in the write queue like any dry run. This function uses the same checks the
/// dispatcher answers with (`engine::platform::api::access::authorize`, `check_params`), so a
/// rejected call goes to a read connection and never waits in the write queue.
pub fn refuses_agent(
    app: &App,
    methods: usecases::Methods<'_>,
    method: &str,
    params: &Value,
    level: Option<TokenAccess>,
    app_mode: bool,
) -> bool {
    use engine::platform::api::access::{MethodAccess, authorize, check_params};
    let grant = AgentGrant {
        // saturate: a level not read before opening the database (a stored token of a message that
        // only reads, or a database that could not tell, `with_stored_level`) rejects nothing by
        // level; the token's row decides inside
        access: level.unwrap_or(TokenAccess::Write),
        source: GrantSource::Stored {
            token_id: String::new(),
        },
    };
    let empty = Value::Object(Map::new());
    let params = if params.is_null() { &empty } else { params };
    if let Some(m) = methods.find(app, method, app_mode) {
        let access = MethodAccess {
            name: m.name(),
            effect: m.ext().effect,
            agent: m.ext().agent,
            read_dry_run: false,
        };
        // A method of the server is never a dry run (`dryRun` is a plan of the engine).
        return authorize(&grant, access, false).is_err()
            || check_params(m.info(), params).is_err();
    }
    let Some((effect, agent)) = engine::platform::api::access::engine_method(app, method) else {
        return true;
    };
    let access = MethodAccess {
        name: method,
        effect,
        agent,
        read_dry_run: app
            .rpc_method(method)
            .is_some_and(|m| m.ext().read_token_dry_run()),
    };
    authorize(&grant, access, is_dry_run(params)).is_err()
        || app
            .rpc_method(method)
            .is_some_and(|m| check_params(m.info(), params).is_err())
}

/// Whether the params of one request make it a dry run: `dryRun: true`, read as the dispatcher of
/// the engine reads it (`engine::platform::api::rpc::DispatchParams::take`: only the boolean `true`
/// makes a dry run; a value of another type is 1001 there, and the call runs nothing).
pub fn is_dry_run(params: &Value) -> bool {
    params.get("dryRun") == Some(&Value::Bool(true))
}

/// The owner of a message's trial runs (`crate::dry_runs`): the database and the key their limits
/// count against, which limits apply to the key, and who to name in the log of a rejection. Never
/// the token itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DryRunOwner {
    pub(crate) base: String,
    /// The login session a delegated token names (`delegated/<id>`), the id of a stored agent
    /// token (`stored/<id>`).
    pub(crate) key: String,
    /// A read-only agent token: its dry run must be a separate message of limited size.
    pub(crate) reading: bool,
    /// The user of a delegated token.
    pub(crate) user: Option<String>,
    /// The delegation label of a delegated token.
    pub(crate) label: Option<String>,
}

/// The [`DryRunOwner`] of the trial runs of `presented`: a delegated token is keyed by the login
/// session it names, a stored agent token by its id. A stored token counts as read-only unless its
/// level, read before the plan, is known to be `WRITE`; a level that cannot be read now counts as
/// read-only too, the strict side. `None` for a user or no token: nothing to limit.
pub(crate) fn dry_run_owner(presented: &Presented, caller: &Caller) -> Option<DryRunOwner> {
    match presented {
        Presented::Delegated { base, verdict } => {
            // A message whose token step 0 rejected is answered before the plan, so there is
            // nothing to count.
            let Ok(v) = verdict.as_ref() else {
                return None;
            };
            Some(DryRunOwner {
                base: base.clone(),
                key: format!("delegated/{}", v.session()),
                reading: v.access() == TokenAccess::Read,
                user: Some(v.user().to_string()),
                label: Some(v.label().to_string()),
            })
        }
        Presented::Stored { base, level } => {
            let (id, _) = engine::users::parse_agent_token(caller.token.as_deref()?)?;
            Some(DryRunOwner {
                base: base.clone(),
                key: format!("stored/{}", id.to_ascii_lowercase()),
                reading: *level != Some(TokenAccess::Write),
                user: None,
                label: None,
            })
        }
        Presented::Absent | Presented::Invalid | Presented::Login { .. } => None,
    }
}

/// The size in bytes of one request's params as JSON.
fn params_bytes(request: &Request) -> usize {
    match serde_json::to_vec(request.params()) {
        Ok(bytes) => bytes.len(),
        // A value of the parsed message always serializes; counted as too big if not.
        Err(_) => usize::MAX,
    }
}

/// The limits on trial runs (`crate::dry_runs`; every trial run of every key), checked before the
/// plan and before any database or queue, for those requests of `msg` that are trial runs
/// ([`trial_of`]: a trial or a dry run) of the message's owner ([`dry_run_owner`]):
///
/// 0. a dry run of a read-only agent token must be the only call of its message, with not even
///    reads beside it (a batch runs in one lease of its strongest route), otherwise 1001 on
///    `dryRun`;
/// 1. its params are at most `OBLIK_AGENT_DRY_RUN_KB` (`body_bytes` is the size of the whole
///    message: if that is within the limit, there is nothing to measure), otherwise 1001 on
///    `dryRun`;
/// 2. one message of trial runs per key at a time, 3. the count per minute, 4. the time the key
///    held the write queue in the minute, otherwise 1009 `BUSY` with `retryAfterMs`. A user is not
///    limited: a trial run gives way to every waiting writer (`engine::platform::trial`), and the
///    closing screens request several at once.
///
/// An error is the response to the whole message, and nothing has run. `Ok(Some(ticket))` lets the
/// message through: the key counts as running until the ticket is dropped, and the caller calls
/// [`crate::dry_runs::Ticket::hold`] when the message enters the write queue and holds it. A
/// rejection is logged with its database, key, user and label (never the token). Called on every
/// path by which a message reaches a database's dispatcher: `/rpc` and the channels
/// (`AppState::dispatch_read`), and the tools ([`handle_message_as`]).
pub fn limit_dry_runs(
    app: &App,
    sv: &Services,
    msg: Result<&Message, &WireError>,
    presented: &Presented,
    caller: &Caller,
    body_bytes: usize,
) -> Result<Option<crate::dry_runs::Ticket>, WireError> {
    let Ok(message) = msg else {
        return Ok(None);
    };
    let Some(owner) = dry_run_owner(presented, caller) else {
        return Ok(None);
    };
    let tried: Vec<&Request> = message
        .items()
        .iter()
        .filter_map(|item| match item {
            Item::Request(r) if trial_of(app, r).is_some() => Some(r),
            Item::Request(_) | Item::Invalid(_) => None,
        })
        .collect();
    if tried.is_empty() {
        return Ok(None);
    }
    // A read-only token's dry run must be a message by itself (by design): a message is let through
    // once and runs in one lease on the route of its strongest call, so a second dry run beside it
    // would exceed the budget checked at entry, and reads beside it would run in the write queue's
    // lease.
    let reading: Vec<&&Request> = tried
        .iter()
        .filter(|r| owner.reading && is_dry_run(r.params()))
        .collect();
    let items = message.items().len();
    if !reading.is_empty() && items > 1 {
        log_dry_run_refusal(&owner, "batch", tried.len());
        return Err(dry_run_not_alone(items));
    }
    let max = sv.dry_runs.max_bytes();
    if body_bytes > max
        && let Some(bytes) = reading.iter().map(|r| params_bytes(r)).find(|n| *n > max)
    {
        log_dry_run_refusal(&owner, "size", tried.len());
        return Err(dry_run_too_big(max, bytes));
    }
    sv.dry_runs
        .take(&owner.base, &owner.key, tried.len(), sv.now())
        .map_err(|refusal| {
            log_dry_run_refusal(&owner, refusal.reason(), tried.len());
            dry_run_busy(refusal, owner.reading)
        })
}

/// Logs a rejection for exceeding a dry run limit: whose it was (the database; the key, which is a
/// login session or a stored token id; a delegation's user and label), why and how many; never the
/// token or the body.
fn log_dry_run_refusal(owner: &DryRunOwner, reason: &str, dry_runs: usize) {
    tracing::info!(
        baseId = owner.base.as_str(),
        key = owner.key.as_str(),
        userId = owner.user.as_deref(),
        delegation = owner.label.as_deref(),
        reason,
        dry_runs,
        "пробні прогони понад межу: запит відхилено"
    );
}

/// 1001 on `dryRun`: a read-only token's dry run arrived in a batch of `items` calls; it must be
/// sent as a separate request with no other calls.
fn dry_run_not_alone(items: usize) -> WireError {
    let e = engine::FieldError::new(
        "dryRun",
        format!(
            "Пробний запуск з токеном агента лише для читання надсилають окремим запитом, без інших викликів поруч, а в цьому пакеті їх {items}. Надішліть пробний запуск окремо, а читання — іншим запитом"
        ),
    )
    .with_code("TOO_MANY_ITEMS")
    .with_rule("max_items", json!(1));
    WireError::validation(&[e])
}

/// 1001 on `dryRun`: the params of a dry run of a token of reading are past the size.
fn dry_run_too_big(max: usize, bytes: usize) -> WireError {
    let kb = |n: usize| n.div_ceil(1024);
    let e = engine::FieldError::new(
        "dryRun",
        format!(
            "Пробний запуск з токеном агента лише для читання — для документа до {} КБ, а цей виклик — {} КБ. Великий документ перевіряє людина або агент з токеном «Читання і запис»",
            kb(max),
            kb(bytes)
        ),
    )
    .with_code("TOO_LONG")
    .with_rule("max_bytes", json!(max));
    WireError::validation(&[e])
}

/// 1009 `BUSY` with `retryAfterMs` for a rejection by a trial run limit. `reading` is set for a
/// read-only agent token, and the message texts then mention it.
fn dry_run_busy(refusal: crate::dry_runs::Refusal, reading: bool) -> WireError {
    use crate::dry_runs::Refusal;
    let seconds = refusal.retry_after_ms().div_ceil(1000);
    let who = if reading {
        " з токеном агента лише для читання"
    } else {
        ""
    };
    let text = match refusal {
        Refusal::Count { bound, .. } if reading => format!(
            "Забагато пробних запусків запису чи проведення документа{who}: не більше {bound} за хвилину, щоб не гальмувати роботу людей у базі. Повторіть через {seconds} с"
        ),
        Refusal::Count { bound, .. } => format!(
            "Забагато пробних запусків і попередніх розрахунків: не більше {bound} за хвилину, щоб не гальмувати роботу людей у базі. Повторіть через {seconds} с"
        ),
        Refusal::Running => format!(
            "Попередній пробний запуск{who} ще виконується: одночасно — лише один. Повторіть, коли він закінчиться"
        ),
        Refusal::Budget { budget_ms, .. } => format!(
            "Пробні запуски{who} за останню хвилину вже тримали чергу запису бази {} с — це межа, щоб не гальмувати роботу людей у базі. Повторіть через {seconds} с",
            budget_ms.div_ceil(1000)
        ),
        Refusal::Full if reading => format!(
            "Сервер зараз виконує забагато пробних запусків з токенами агентів у цій базі. Повторіть через {seconds} с"
        ),
        Refusal::Full => format!(
            "Сервер зараз виконує забагато пробних запусків у цій базі. Повторіть через {seconds} с"
        ),
    };
    WireError::busy(
        engine::error::BusyKind::Busy.code(),
        text,
        refusal.retry_after_ms(),
    )
}

/// The response to a message rejected with `error` before it ran (a dry run limit,
/// [`limit_dry_runs`]): every request gets `error`, and what the envelope rejects is answered as
/// usual.
pub fn refused_with(
    app: &App,
    sv: &Services,
    msg: Result<&Message, &WireError>,
    error: &WireError,
) -> RpcOutput {
    RpcOutput {
        response: answer_all(app, sv, msg, error),
        changes: Vec::new(),
    }
}

/// Whether planning `msg` needs the level of its stored agent token. It does if the token's row has
/// not been read and some request would write unless the level rejects it: a writing method that
/// the token is not rejected for regardless of its level. A message that only reads, or whose
/// writes are rejected anyway, reads no row before it is planned.
pub fn needs_stored_level(
    app: &App,
    sv: &Services,
    msg: Result<&Message, &WireError>,
    presented: &Presented,
) -> bool {
    if !matches!(presented, Presented::Stored { level: None, .. }) {
        return false;
    }
    let Ok(message) = msg else {
        return false;
    };
    let app_mode = sv.is_app_mode();
    message.items().iter().any(|item| match item {
        Item::Request(r) => {
            route_of(app, usecases::Methods::of(sv), r.method(), app_mode).0 != Route::Read
                && !refuses_agent(
                    app,
                    usecases::Methods::of(sv),
                    r.method(),
                    r.params(),
                    None,
                    app_mode,
                )
        }
        Item::Invalid(_) => false,
    })
}

/// Returns `presented` with the level of its stored agent token for the plan. The level comes from
/// the memory of live tokens if a call with this token checked its row a moment ago, and otherwise
/// from one read of the row on a read connection of its database ([`crate::auth_agents::level`]). A
/// token that gives no session is planned as `READ`: every call of it is rejected with 1007 on a
/// read connection, and none waits in the write queue. This covers no such row, a wrong secret, a
/// revoked token, a disabled user **and a missing database**, all answered and handled like an
/// unknown token, so the plan reveals nothing about databases. If the database cannot tell right
/// now (busy or being upgraded), the level stays unread: the plan takes the strict side, a write,
/// and the call is answered in its turn.
pub fn with_stored_level(
    app: &App,
    sv: &Services,
    caller: &Caller,
    presented: Presented,
) -> Presented {
    let (Presented::Stored { base, level: None }, Some(token)) =
        (&presented, caller.token.as_deref())
    else {
        return presented;
    };
    if let Some(level) = sv.auth.live_verdict(token).and_then(|v| v.agent) {
        return Presented::Stored {
            base: base.clone(),
            level: Some(level),
        };
    }
    let level = match sv.with_base_read(app, base, |conn| {
        crate::auth_agents::level(app, conn, token)
    }) {
        Ok(Some(level)) => level,
        // Nobody (no row or no database): a token that gives no session writes nothing.
        Ok(None) | Err(Error::NotFound { .. }) => TokenAccess::Read,
        Err(e) => {
            tracing::debug!(
                code = e.code(),
                "рівень токена агента до плану не прочитано"
            );
            return presented;
        }
    };
    Presented::Stored {
        base: base.clone(),
        level: Some(level),
    }
}

/// Methods that do not count as user activity (the [`features::Feature::NotActivity`] rows of the
/// table): change polling and the presence heartbeat. They renew neither the session's activity nor
/// its `last_seen_at`, so a tab that only polls still ends after `idleHours`.
pub use features::NOT_ACTIVITY;

/// Whether a call of `method` is an activity of the user (renews `last_seen_at`).
pub fn is_activity(method: &str) -> bool {
    !NOT_ACTIVITY.contains(&method)
}

/// The dispatcher param that marks a call the client made without the user: `background: true`,
/// such as a re-read on a timer or after someone else's change. Whatever its method, such a call is
/// not user activity: it renews neither `last_seen_at` nor the session's idle time. As with
/// `requestId`, the dispatcher removes it from `params` before the method (server or engine) sees
/// them, so a repeat of a stored call matches whether or not it was marked.
pub const BACKGROUND: &str = "background";

/// Removes [`BACKGROUND`] from one request's params (`None` if the request has none). `true` means
/// a call made without the user; absent, `null` or `false` means an ordinary call. Any other value
/// is 1001 on the field.
pub fn take_background(params: Option<&mut Map<String, Value>>) -> Result<bool, Error> {
    let Some(params) = params else {
        return Ok(false);
    };
    match params.remove(BACKGROUND) {
        None | Some(Value::Null) | Some(Value::Bool(false)) => Ok(false),
        Some(Value::Bool(true)) => Ok(true),
        Some(_) => Err(Error::field(
            BACKGROUND,
            "Фоновий виклик (background) — true або false",
        )),
    }
}

/// Whether one request is an activity of the user: neither a method of [`NOT_ACTIVITY`] nor
/// marked [`BACKGROUND`].
pub fn is_activity_call(method: &str, background: bool) -> bool {
    !background && is_activity(method)
}

/// What one message produced besides the response.
#[derive(Default)]
pub struct Handled {
    pub output: RpcOutput,
    /// `server.shutdown` was called.
    pub shutdown: bool,
    /// Work to run after the call, holding no database mutex, with the id of its request; its
    /// result replaces the response to that request ([`Handled::run_deferred`]).
    pub deferred: Vec<(Option<Id>, usecases::Deferred)>,
    /// The answers of documents left for after the commit: completed on a read
    /// connection once the message gave its lease back ([`Handled::complete_answers`]).
    pub answers: Vec<LaterAnswer>,
    /// The long writes the message started: driven to their end on the queue of the
    /// server once the message gave its lease back ([`Handled::complete_jobs`]).
    pub jobs: Vec<LaterAnswer>,
    /// Who made each request in the message and what it changed, in request order (for the request
    /// log, `crate::logging::RequestLog`); empty for a message that is not JSON or is an empty
    /// batch.
    pub calls: Vec<CallMeta>,
    /// The caller's session as the request log shows it for an element answered before the session
    /// is checked (an invalid request, an unknown method). Read once per message, renewing nothing
    /// ([`note_caller`]).
    pub(crate) logged_caller: Option<Option<SessionInfo>>,
    /// Fresh artifact answers left as placeholders in `output` (`crate::artifacts`); they are
    /// inlined for every caller except the `/rpc` route ([`handle_parsed_with`]).
    pub(crate) baked: Vec<crate::artifacts::BakedAnswer>,
}

impl std::fmt::Debug for Handled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Handled")
            .field("output", &self.output)
            .field("shutdown", &self.shutdown)
            .field("deferred", &self.deferred.len())
            .field("answers", &self.answers.len())
            .field("calls", &self.calls)
            .field("baked", &self.baked.len())
            .finish()
    }
}

impl Handled {
    /// Runs the deferred work (holding no database mutex) and puts each result into the response to
    /// its request; a notification (no id) gets no response either way.
    pub fn run_deferred(&mut self) {
        for (id, job) in std::mem::take(&mut self.deferred) {
            // A secret serialized by this work marks the response, as one serialized by the call
            // would: the message is then never compressed, whichever request it answers.
            let witness = engine::usecase::Witness::start();
            let result = job();
            if witness.saw_secret() {
                for call in &mut self.calls {
                    call.secret = true;
                }
            }
            let Some(id) = id else { continue };
            self.replace_answer(id, result);
        }
    }

    /// Completes the work deferred until after the message's lease ([`LaterAnswer`]), once the
    /// lease is given back, so the write connection can serve the next writer meanwhile. An answer
    /// left for after the commit is completed on a read connection of its database
    /// (`App::complete_answer`). If the database cannot be read right now (busy past the limit or
    /// being closed), the client gets the document as committed or the command's receipt, because
    /// the call did succeed. A read's export of personal data is recorded in a short write before
    /// the file is handed out (`App::record_export`); if recording fails, the call returns that
    /// error.
    pub fn complete_answers(&mut self, app: &App, sv: &Services) {
        for later in std::mem::take(&mut self.answers) {
            let LaterAnswer {
                id,
                base,
                actor,
                work,
            } = later;
            // The whole point: the write connection serves the next writer meanwhile.
            debug_assert!(
                !crate::pool::holds_write(&base),
                "the answer of a call is completed under the write lease"
            );
            match work {
                Later::Answer(pending) => {
                    let answer = match sv.with_base_read(app, &base, |conn| {
                        app.complete_answer(conn, &actor, &pending)
                    }) {
                        Ok(answer) => Ok(answer),
                        Err(e) => {
                            tracing::warn!(
                                base = %base,
                                code = e.code(),
                                "відповідь запису без стану форми: {e}"
                            );
                            pending.bare()
                        }
                    };
                    if let Some(id) = id {
                        self.replace_answer(id, answer);
                    }
                }
                // kept apart by [`Handled::keep`]
                Later::Job(_) | Later::Started(_) => {}
                Later::Export(receipt) => {
                    let recorded = sv.with_base_write(app, &base, |conn| {
                        app.record_export(conn, &actor, &receipt)
                    });
                    if let (Err(e), Some(id)) = (recorded, id) {
                        self.replace_answer(id, Err(e));
                    }
                }
            }
        }
    }

    /// Keeps what a request left for after the lease: the started long writes apart, for
    /// [`Handled::complete_jobs`].
    fn keep(&mut self, later: Vec<LaterAnswer>) {
        for l in later {
            if matches!(l.work, Later::Job(_) | Later::Started(_)) {
                self.jobs.push(l);
            } else {
                self.answers.push(l);
            }
        }
    }

    /// Waits for the long writes the message started ([`crate::steps::wait`]) and puts each result
    /// in as the response to its request. It runs after the message's lease, so their steps take
    /// the writer one at a time. A computation in parts that the message started is queued, and its
    /// request is answered with the task in its current state ([`crate::steps::started`]).
    pub fn complete_jobs(&mut self, app: &App, server: &crate::jobs::Server) {
        for later in std::mem::take(&mut self.jobs) {
            let LaterAnswer { id, base, work, .. } = later;
            debug_assert!(
                !crate::pool::holds_write(&base),
                "the steps of a task are waited for under the write lease"
            );
            let result = match work {
                // A notification (no id) is driven to its end too, unanswered.
                Later::Job(job) => crate::steps::wait(server, app, &base, job),
                Later::Started(job) => crate::steps::started(server, app, &base, job),
                Later::Answer(_) | Later::Export(_) => continue,
            };
            if let Some(id) = id {
                self.replace_answer(id, result);
            }
        }
    }

    /// Puts `result` as the answer to the request `id` of the message.
    fn replace_answer(&mut self, id: Id, result: Result<Value, Error>) {
        let key = id.as_value().clone();
        let Some(replacement) = rpc_kit::answer(Some(id), result.map_err(|e| e.to_wire())) else {
            return;
        };
        match self.output.response.as_mut() {
            Some(Value::Array(items)) => {
                if let Some(item) = items.iter_mut().find(|r| r["id"] == key) {
                    *item = replacement;
                }
            }
            Some(item @ Value::Object(_)) if item["id"] == key => *item = replacement,
            _ => {}
        }
    }
}

/// Work of a request deferred until after its message's lease. It is either the answer for a
/// document or a command, left for after the commit, or the record of a personal data export
/// (`Receipt::File`), both completed by [`Handled::complete_answers`]; or it is a long write the
/// request started, which [`Handled::complete_jobs`] waits for.
pub struct LaterAnswer {
    id: Option<Id>,
    base: String,
    actor: Actor,
    work: Later,
}

/// What [`LaterAnswer`] does.
enum Later {
    /// Completes the answer on a read connection.
    Answer(engine::usecase::PendingAnswer),
    /// Records the export on the writer; the answer is refused when the record fails.
    Export(engine::rpc::ExportReceipt),
    /// Waits for the end of a long write the request started (`crate::steps`): its steps run
    /// on the queue of the server, the answer is its result ([`Handled::complete_jobs`]).
    Job(engine::kernel::Id),
    /// Queues the parts of a computation the request started (`<name>.start`) and answers with the
    /// task in its current state; the caller follows it with `job.get`
    /// ([`Handled::complete_jobs`]).
    Started(engine::kernel::Id),
}

/// Handles a raw message from `caller`, whose token decides the database and the user. Runs on the
/// current thread without a queue lease (for tools and tests), so a database is reached through the
/// queue on this thread.
pub fn handle_message_as(app: &App, sv: &Services, text: &str, caller: &Caller) -> Handled {
    let parsed = parse(text);
    let presented = Presented::of(sv, caller);
    if let Some(output) = refusal_before(app, sv, parsed.as_ref(), caller, &presented) {
        return Handled {
            output,
            ..Handled::default()
        };
    }
    let presented = if needs_stored_level(app, sv, parsed.as_ref(), &presented) {
        with_stored_level(app, sv, caller, presented)
    } else {
        presented
    };
    // Apply the dry run limits of an agent token, as `/rpc` does.
    let mut ticket = match limit_dry_runs(app, sv, parsed.as_ref(), &presented, caller, text.len())
    {
        Ok(ticket) => ticket,
        Err(e) => {
            return Handled {
                output: refused_with(app, sv, parsed.as_ref(), &e),
                ..Handled::default()
            };
        }
    };
    let plan = plan(app, sv, parsed.as_ref(), &presented);
    let _held = crate::pool::enter_tool(plan.route);
    if let Some(t) = &mut ticket {
        t.hold();
    }
    handle_parsed_as(app, sv, parsed, caller, &presented)
}

/// The response to a message whose delegated token step 0 rejected: every request gets the
/// rejection (`answer`; nothing runs, no database is opened). A message over
/// [`MAX_BATCH_WITHOUT_SESSION`], however, gets the single −32600 of a message without a session,
/// the same limit as for any other token that names no session.
pub fn refused_by_token(message: &Message, answer: impl FnOnce() -> RpcOutput) -> RpcOutput {
    bound_without_session(message).unwrap_or_else(answer)
}

/// A message as the envelope read it: an error for a body that is not JSON (−32700) or an empty
/// batch (−32600).
pub type Parsed = Result<Message, WireError>;

/// The maximum number of requests in one message («Транспорт»): a longer batch gets a single −32600
/// `BATCH_TOO_LARGE`, and none of it runs. The largest legitimate batch is the client's `doc.get`
/// of every document a bank statement import created (`engine/app/lib/features/bank/bank_api.dart`,
/// `loadDocuments`), limited only by the statement fitting into [`crate::MAX_BODY_BYTES`]: ≈ 24 MB
/// of a file in base64, at no less than ≈ 150 bytes a line, is ≈ 160 000 documents. The limit
/// leaves a margin above that and stops a body of millions of cheap elements (6 MB of them produced
/// a 321 MB response and a peak of ≈ 4 GB); elements beyond it are not even parsed into values.
pub const MAX_BATCH_ITEMS: usize = 200_000;

/// The maximum number of writing requests in one message. A batch is not a transaction, and each
/// element takes the writer on its own; a batch with more writes is rejected as a whole before any
/// request runs (1006 `BATCH_TOO_MANY_WRITES`).
pub const MAX_BATCH_WRITES: usize = 100;

/// The refusal of a message with more than [`MAX_BATCH_WRITES`] writing requests.
pub fn too_many_writes(writes: usize) -> Error {
    Error::refused(
        format!(
            "У пакеті {writes} запитів, що змінюють дані, а дозволено не більше {MAX_BATCH_WRITES}: розділіть пакет на кілька"
        ),
        json!({"kind": "BATCH_TOO_MANY_WRITES", "max": MAX_BATCH_WRITES, "writes": writes}),
    )
}

/// The message of a body, read once by the envelope of `rpc-kit`, at most [`MAX_BATCH_ITEMS`]
/// requests.
pub fn parse(text: &str) -> Parsed {
    Message::parse_limited(text, MAX_BATCH_ITEMS)
}

/// The maximum number of elements in a message without a live session where login is required
/// («Транспорт»): a longer one gets a single −32600 `BATCH_TOO_LARGE_WITHOUT_SESSION`
/// ([`bound_without_session`]), and none of it runs. Without a login, no legitimate caller sends a
/// batch: the client sends batches only within a session (the dashboard, the API description, a
/// statement import), tools and channels send one request at a time, and the login screen calls one
/// method at a time. Four is enough for that screen (`auth.status.get`, `auth.user.list`,
/// `infobase.list`, `system.info.get`) should it ever send them as one batch, and it limits the
/// cost of a message without a login: one call of the API description is ≈ 2.9 MB of response and ≈
/// 22 MB of memory, so a batch of thousands of them took gigabytes.
pub const MAX_BATCH_WITHOUT_SESSION: usize = 4;

/// The `data.kind` of a rejection by [`MAX_BATCH_WITHOUT_SESSION`].
const BATCH_WITHOUT_SESSION: &str = "BATCH_TOO_LARGE_WITHOUT_SESSION";

/// Whether the limit and queues for messages without a live session apply to a message, as far as
/// can be known before the database is read ([`standing`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// Neither applies, because login is optional (`serve --auth optional`: a call without a token
    /// is «Система», and a token that names no session could simply be omitted); or because the
    /// message has a token, is within the limit and has no method that runs without a session or
    /// writes (each request then checks the session itself on a read connection and is rejected
    /// with 1007 without one, so nothing runs); or because its token gave a live session on this
    /// database in this process a moment ago (`AuthService::seen_live`).
    Free,
    /// No live session where the login is required.
    WithoutSession,
    /// A token whose session only the database can tell ([`live_session`]): the message is longer
    /// than the limit, calls a method that runs without a session ([`is_public`]), or would enter
    /// its database's write queue (a token without a session there is rejected without waiting in
    /// it).
    Unknown,
}

/// The [`Standing`] of a message from `caller`, found without reading a database. A live session is
/// either a user's session that has not ended and is not ending with this request, or a valid agent
/// token (an agent is authenticated and sends batches legitimately). No token, a blank one, one
/// without a database or naming a missing database, a wrong secret, an ended or ending session and
/// a revoked or expired agent token give no live session.
pub fn standing(
    app: &App,
    sv: &Services,
    msg: Result<&Message, &WireError>,
    caller: &Caller,
) -> Standing {
    let token = match token_of(sv, caller) {
        Ok(token) => token,
        Err(standing) => return standing,
    };
    let Ok(message) = msg else {
        // An unreadable message runs nothing: it is answered as it is.
        return Standing::Free;
    };
    let public = message.items().iter().any(|item| match item {
        Item::Request(r) => is_public(app, usecases::Methods::of(sv), r.method()),
        Item::Invalid(_) => false,
    });
    let long = message.items().len() > MAX_BATCH_WITHOUT_SESSION;
    // A message that would enter the write queue of its token's database: a token that gives no
    // session there (one from another database with this database's id put in front, a made-up one
    // or an ended one) must not wait in that queue just to be rejected, so its session is
    // determined first unless it was seen live on this database a moment ago.
    let app_mode = sv.is_app_mode();
    let writes = message.items().iter().any(|item| match item {
        Item::Request(r) => {
            route_of(app, usecases::Methods::of(sv), r.method(), app_mode).0 == Route::Write
        }
        Item::Invalid(_) => false,
    });
    // A message within the limit, with nothing that runs without a session and nothing that writes,
    // has nothing to check first. A token seen live just now also skips the check, but never for a
    // message over the limit with a method that runs without a session: such a message could run
    // long without a session if the token had been invalidated elsewhere in the meantime. The only
    // legitimate batch of that kind is «Модель даних» of the API description, once per page.
    if (!long && !public && !writes) || (!(long && public) && sv.auth.seen_live(token)) {
        Standing::Free
    } else {
        Standing::Unknown
    }
}

/// The `caller` token that may name a live session where login is required. Otherwise `Err` with
/// the [`Standing`]: `Free` where login is optional, `WithoutSession` for a missing or blank token
/// or one that names no database. Messages ([`standing`]) and bodies ([`sender`]) share this rule.
fn token_of<'c>(sv: &Services, caller: &'c Caller) -> Result<&'c str, Standing> {
    if sv.auth.mode() != AuthMode::Required {
        return Err(Standing::Free);
    }
    let Some(token) = caller.token.as_deref().filter(|t| !t.trim().is_empty()) else {
        return Err(Standing::WithoutSession);
    };
    // A token that matches none of this server's formats names no database.
    if bearer(token).is_none() {
        return Err(Standing::WithoutSession);
    }
    Ok(token)
}

/// The [`Standing`] of a body's sender, from its headers alone (`crate::body`), like [`standing`]
/// but without the message: a token this process saw live a moment ago is `Free`, any other token
/// `Unknown` (its database decides, [`live_session`]).
pub fn sender(sv: &Services, caller: &Caller) -> Standing {
    match token_of(sv, caller) {
        Ok(token) if sv.auth.seen_live(token) => Standing::Free,
        Ok(_) => Standing::Unknown,
        Err(standing) => standing,
    }
}

/// Whether the `caller` token gives a live session ([`standing`]), checked on a read connection of
/// its database. Like [`peek_caller`], it writes nothing: not the use of an agent token, not
/// `last_seen_at`, not the end of an idle session. Returns `Err` if the database cannot tell right
/// now (1009: busy or being upgraded); the message is then rejected with that error, as its queue
/// would reject it.
pub fn live_session(app: &App, sv: &Services, caller: &Caller) -> Result<bool, Error> {
    let Some(token) = caller.token.as_deref().filter(|t| !t.trim().is_empty()) else {
        return Ok(false);
    };
    let presented = Presented::of(sv, caller);
    // A delegated token that step 0 rejects names no session, and its database is never opened for
    // it, including on the large-body path, which asks before the message is parsed.
    if presented.refusal().is_some() {
        return Ok(false);
    }
    let Some(base) = presented.base() else {
        return Ok(false);
    };
    let checked = sv.with_base_read(app, base, |conn| {
        check_token(app, sv, conn, &presented, token, caller, false)
    });
    match checked {
        Ok(c) if !matches!(c.write, Some(SessionWrite::End(_))) => {
            sv.auth.note_live(token, &c);
            Ok(true)
        }
        Ok(_) => {
            sv.auth.forget_live(token);
            Ok(false)
        }
        Err(e @ Error::Busy { .. }) => Err(e),
        // No database with that id, or no such session or agent token: nobody.
        Err(e) => {
            tracing::debug!(code = e.code(), "токен не дає сеансу");
            sv.auth.forget_live(token);
            Ok(false)
        }
    }
}

/// The rejection of a message without a live session that is longer than
/// [`MAX_BATCH_WITHOUT_SESSION`]: a single −32600 with `id: null` and the limit in `data`
/// (`{kind: "BATCH_TOO_LARGE_WITHOUT_SESSION", maxItems}`), like the limit on every batch. The
/// bytes are the same for any token (none, invalid, or an ended session), so it reveals nothing
/// about a token. `None` if within the limit.
pub fn bound_without_session(message: &Message) -> Option<RpcOutput> {
    if message.items().len() <= MAX_BATCH_WITHOUT_SESSION {
        return None;
    }
    // −32600 with the server's own `data`: the kit adds `data` to this error only for its own
    // limit, and the policy about the caller belongs to the server
    let error = json!({
        "code": WireError::invalid_request().code(),
        "message": format!(
            "Пакет без входу завеликий: щонайбільше {MAX_BATCH_WITHOUT_SESSION} запити в одному повідомленні. Увійдіть у базу, щоб надіслати довший пакет"
        ),
        "data": {"kind": BATCH_WITHOUT_SESSION, "maxItems": MAX_BATCH_WITHOUT_SESSION},
    });
    Some(RpcOutput {
        response: Some(json!({"jsonrpc": "2.0", "error": error, "id": null})),
        changes: Vec::new(),
    })
}

/// The rejection of a message from `caller` before it runs, decided on the current thread: it is
/// over the limit without a live session, or gets 1009 because the token's database cannot tell the
/// session right now. For tools and tests ([`handle_message_as`]); the server makes the same
/// decision in `AppState::dispatch_logged`, reading the database on a blocking thread.
fn refusal_before(
    app: &App,
    sv: &Services,
    msg: Result<&Message, &WireError>,
    caller: &Caller,
    presented: &Presented,
) -> Option<RpcOutput> {
    // An unreadable message is answered as it is.
    let Ok(message) = msg else {
        return None;
    };
    // A delegated token rejected by step 0: the whole message is rejected without opening a
    // database.
    if let Some(e) = presented.refusal() {
        return Some(refused_by_token(message, || refused(app, sv, msg, e)));
    }
    let without = match standing(app, sv, msg, caller) {
        Standing::Free => false,
        Standing::WithoutSession => true,
        Standing::Unknown => match live_session(app, sv, caller) {
            Ok(live) => !live,
            Err(e) => return Some(refused(app, sv, msg, &e)),
        },
    };
    if without {
        bound_without_session(message)
    } else {
        None
    }
}

/// The login screen's methods, which a user calls without a session to log in: the databases, a
/// database's users, the login itself and the password at first login
/// (`engine/app/lib/features/auth/`). A message made only of them waits in the login queue
/// ([`QueueWithoutSession::Login`]). These are the [`features::Feature::LoginScreen`] rows of the
/// table, carried by each method's description (`usecases::ServerExt::login_screen`).
#[cfg(test)]
use features::LOGIN_SCREEN;

/// The queue of a message without a live session (`crate::AppState::dispatch_logged`). It is the
/// login queue when the message has no token and every request calls a login screen method
/// ([`LOGIN_SCREEN`]): that work is short, and users must be able to log in while the server is
/// flooded (the client forgets the token of an ended session, so users log in without one).
/// Everything else goes to the rest queue: the API description and metadata (`meta.*`, `api.*`,
/// `rpc.discover`, `system.info.get`; one `rpc.discover` call takes ≈ 22 MB of memory), server
/// administrator actions authenticated by password, a problem report (its delivery holds the turn)
/// and every message with a token that gave no session. Each request of such a message reads the
/// token's database again, so these messages share the few turns of this queue, not the many of the
/// login queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueWithoutSession {
    Login,
    Rest,
}

/// The [`QueueWithoutSession`] of a message.
pub fn queue_without_session(
    app: &App,
    sv: &Services,
    msg: Result<&Message, &WireError>,
    caller: &Caller,
) -> QueueWithoutSession {
    let app_mode = sv.is_app_mode();
    if caller
        .token
        .as_deref()
        .is_some_and(|t| !t.trim().is_empty())
    {
        return QueueWithoutSession::Rest;
    }
    let Ok(message) = msg else {
        return QueueWithoutSession::Rest;
    };
    let login = message.items().iter().all(|item| match item {
        Item::Request(r) => usecases::Methods::of(sv)
            .find(app, r.method(), app_mode)
            .is_some_and(|m| m.ext().login_screen),
        Item::Invalid(_) => false,
    });
    if login {
        QueueWithoutSession::Login
    } else {
        QueueWithoutSession::Rest
    }
}

/// A request's method as the lookup found it ([`lookup`]).
#[derive(Debug, Clone, Copy)]
enum Found {
    /// A method in the server registry, in this mode.
    Server(&'static usecases::Method),
    /// An engine method available in this mode.
    Engine,
}

/// Looks a method up, in the server registry first and then in the engine's. `Err` is the rejection
/// of a method this server does not have: −32601 `METHOD_NOT_FOUND`. An engine method that exists
/// only on the single database of `ledgerd serve --db` (its declared mode, the
/// [`features::Feature::ServeOnly`] row) is not available in app mode either: −32601
/// `METHOD_NOT_FOUND` with the row's reason. Every place that answers a method uses this one
/// lookup: a request, an element whose `params` are not an object and a message rejected as a
/// whole.
fn lookup(app: &App, sv: &Services, method: &str) -> Result<Found, WireError> {
    let app_mode = sv.is_app_mode();
    if let Some(m) = usecases::Methods::of(sv).find(app, method, app_mode) {
        return Ok(Found::Server(m));
    }
    if app.rpc_method(method).is_none() {
        return Err(WireError::method_not_found(method));
    }
    match features::serve_only(method) {
        Some(reason) if app_mode => Err(WireError::method_unavailable(reason)),
        Some(_) | None => Ok(Found::Engine),
    }
}

/// [`lookup`] for the answer of the envelope: only whether the method is here.
fn is_here(app: &App, sv: &Services, method: &str) -> Result<(), WireError> {
    lookup(app, sv, method).map(|_| ())
}

/// Gives every element of a message the same answer: `error` to each request with an `id` (a
/// notification gets nothing), with what the envelope rejects answered as usual. An unreadable
/// message gets its own error with `id: null`.
fn answer_all(
    app: &App,
    sv: &Services,
    msg: Result<&Message, &WireError>,
    error: &WireError,
) -> Option<Value> {
    match msg {
        Ok(m) => m.respond_ref(|item| match item {
            Item::Request(r) => r.id().map(|id| rpc_kit::failure(id.clone(), error)),
            Item::Invalid(i) => i.answer(|method| is_here(app, sv, method)),
        }),
        Err(envelope) => Some(rpc_kit::failure(Id::null(), envelope)),
    }
}

/// The answers to a message whose call thread failed (`AppState::dispatch_logged`), prepared before
/// the thread starts and shaped like those of [`refused`]: −32603 `INTERNAL` with each request's
/// `id`.
#[derive(Debug, Clone)]
pub struct Fallback {
    items: Vec<FallbackItem>,
    batch: bool,
    unreadable: Option<WireError>,
}

#[derive(Debug, Clone)]
enum FallbackItem {
    Request(Option<Id>),
    Fixed(Option<Value>),
}

impl Fallback {
    /// Prepares the answers to `msg`, as far as they do not depend on how its calls end.
    pub fn of(app: &App, sv: &Services, msg: Result<&Message, &WireError>) -> Fallback {
        match msg {
            Ok(m) => Fallback {
                items: m
                    .items()
                    .iter()
                    .map(|item| match item {
                        Item::Request(r) => FallbackItem::Request(r.id().cloned()),
                        Item::Invalid(i) => {
                            FallbackItem::Fixed(i.answer(|method| is_here(app, sv, method)))
                        }
                    })
                    .collect(),
                batch: m.is_batch(),
                unreadable: None,
            },
            Err(e) => Fallback {
                items: Vec::new(),
                batch: false,
                unreadable: Some(e.clone()),
            },
        }
    }

    /// The response to the message when its thread failed with `detail`.
    pub fn internal(&self, detail: &str) -> RpcOutput {
        let error = WireError::internal(detail);
        let response = match &self.unreadable {
            Some(e) => Some(rpc_kit::failure(Id::null(), e)),
            None => {
                let mut answers = self.items.iter().filter_map(|item| match item {
                    FallbackItem::Request(id) => id.clone().map(|id| rpc_kit::failure(id, &error)),
                    FallbackItem::Fixed(answer) => answer.clone(),
                });
                if self.batch {
                    let all: Vec<Value> = answers.collect();
                    (!all.is_empty()).then_some(Value::Array(all))
                } else {
                    answers.next()
                }
            }
        };
        RpcOutput {
            response,
            changes: Vec::new(),
        }
    }
}

/// [`handle_message_as`] for an already parsed message from `caller`, whose token the dispatcher
/// has read as `presented` ([`Presented::of`]), under the lease the caller has entered
/// (`crate::pool::enter`).
pub fn handle_parsed_as(
    app: &App,
    sv: &Services,
    parsed: Parsed,
    caller: &Caller,
    presented: &Presented,
) -> Handled {
    handle_parsed_with(app, sv, parsed, caller, presented, Splice::Inline)
}

/// [`handle_parsed_as`] that either leaves fresh artifact answers as placeholders ([`Splice::Raw`],
/// [`Handled::baked`]) for the `/rpc` route or inlines them.
pub fn handle_parsed_with(
    app: &App,
    sv: &Services,
    parsed: Parsed,
    caller: &Caller,
    presented: &Presented,
    splice: Splice,
) -> Handled {
    let mut h = Handled::default();
    let mut changes = Vec::new();
    let response = match parsed {
        Ok(message) => message
            .respond(|item| handle_logged(app, sv, item, caller, presented, &mut changes, &mut h)),
        Err(e) => Some(rpc_kit::failure(Id::null(), &e)),
    };
    h.output = RpcOutput { response, changes };
    match splice {
        Splice::Inline => {
            crate::artifacts::inline(&mut h.output.response, std::mem::take(&mut h.baked));
        }
        Splice::Raw => crate::artifacts::prepare(&h.baked),
    }
    h
}

/// Whether an engine method runs on a read connection (`PRAGMA query_only`). The kind of its
/// handler decides (`EngineExt::runs_on_reader`): a read that writes nothing, not even inside its
/// dry run. A read that returns a file of personal data also runs there; it is recorded by a short
/// write after the lease (`Receipt::File`). `x-effect: NONE` on a writing handler is not enough:
/// such a method goes to the write connection like any other.
pub fn reads_only(method: Option<&engine::app::RpcMethod>) -> bool {
    method.is_some_and(|m| m.ext().runs_on_reader())
}

/// The route of one method: `(route, a method of the server)`.
pub fn route_of(
    app: &App,
    methods: usecases::Methods<'_>,
    method: &str,
    app_mode: bool,
) -> (Route, bool) {
    if let Some(m) = methods.find(app, method, app_mode) {
        let route = if m.ext().read_only {
            Route::Read
        } else {
            Route::Write
        };
        return (route, true);
    }
    if reads_only(app.rpc_method(method)) {
        (Route::Read, false)
    } else {
        // Every other method counts as writing, including one the engine does not know (which
        // answers -32601).
        (Route::Write, false)
    }
}

/// How a message reaches its database, decided before it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// The token's database (without a token, the single database of `ledgerd serve --db`).
    pub base: Option<String>,
    /// Read when every call only reads; write when any call writes.
    pub route: Route,
    /// The message waits for its database before `spawn_blocking` and holds it, since every call is
    /// an engine call on the token's database. A message with a server method instead reaches
    /// databases one at a time on its thread (a use case may touch several, and holding one while
    /// waiting for another would impose an ordering on the queues of two databases).
    pub lease: bool,
    /// The number of writing requests in the message ([`MAX_BATCH_WRITES`]).
    pub writes: usize,
    /// Which turn queue a message without a lease, running on its own thread, waits in
    /// ([`queue_of`]).
    pub queue: usecases::Queue,
    /// [`ReadClass::SlowOnLargeData`] when the method class of any call in the message marks it as
    /// a computation ([`engine::usecase::Query::Speed`]): the read lease then takes one of the
    /// database's `readers − 1` computation permits.
    pub class: ReadClass,
    /// The message is one trial run ([`trial_of`]) and its class: the dispatcher repeats it
    /// behind the writers it gave way to (`engine::platform::trial`).
    pub trial: Option<TrialClass>,
}

impl Plan {
    /// The message's turn for a write lease in its database's queue (`crate::pool`): a message with
    /// a single trial run waits at the rank of its class, so only a lower-ranked trial in progress
    /// gives way to it.
    pub fn turn(&self) -> crate::pool::Turn {
        match self.trial {
            Some(class) => crate::pool::Turn::Trial(engine::platform::writers::Rank::of(class)),
            None => crate::pool::Turn::Write,
        }
    }
}

/// The trial run class of one request (`engine::platform::trial`): a [`engine::usecase::Trial`]
/// takes its declared class (`x-holdsWriter`), and a dry run of an engine method (`dryRun: true`)
/// is interactive. `None` if the request is not a trial run.
pub fn trial_of(app: &App, request: &Request) -> Option<TrialClass> {
    let method = app.rpc_method(request.method())?;
    match method.ext().trial {
        Some(class) => Some(class),
        None => is_dry_run(request.params()).then_some(TrialClass::Interactive),
    }
}

/// A message's queue ([`Plan::queue`]): the help queue ([`usecases::Queue::Help`]) when **any** of
/// its calls is a help method, otherwise the server queue. So a batch of a search and a server call
/// waits with help, and a search that builds the index never holds a login turn.
pub fn queue_of(
    app: &App,
    registry: usecases::Methods<'_>,
    methods: &[&str],
    app_mode: bool,
) -> usecases::Queue {
    let help = methods.iter().any(|method| {
        registry
            .find(app, method, app_mode)
            .is_some_and(|m| m.ext().queue == usecases::Queue::Help)
    });
    if help {
        usecases::Queue::Help
    } else {
        usecases::Queue::Server
    }
}

/// The methods of the requests in `msg` that the envelope accepted, in order (for the list of
/// running requests, `crate::running`).
pub fn methods_of(msg: Result<&Message, &WireError>) -> Vec<String> {
    // A message that is not JSON has no requests: iterating an error yields nothing.
    msg.into_iter()
        .flat_map(Message::items)
        .filter_map(|item| match item {
            Item::Request(r) => Some(r.method().to_string()),
            Item::Invalid(_) => None,
        })
        .collect()
}

/// The [`Plan`] of a message with the token `presented`. Only the requests the envelope accepted
/// count as calls; what it rejects is answered without a database. A call that an agent token is
/// not allowed to make ([`refuses_agent`]) counts as a read: a message whose every writing call is
/// rejected for its agent takes a read connection and never waits in the write queue, and the
/// rejections come there in the usual order (the user, then the token).
pub fn plan(
    app: &App,
    sv: &Services,
    msg: Result<&Message, &WireError>,
    presented: &Presented,
) -> Plan {
    let app_mode = sv.is_app_mode();
    let items: &[Item] = match msg {
        Ok(m) => m.items(),
        Err(_) => &[],
    };
    let mut route = Route::Read;
    let mut class = ReadClass::Fast;
    let mut engine_only = true;
    let mut calls = 0;
    let mut writes = 0;
    let agent = presented.agent();
    // Only the requests the envelope let through are calls.
    let requests: Vec<&Request> = items
        .iter()
        .filter_map(|item| match item {
            Item::Request(request) => Some(request),
            Item::Invalid(_) => None,
        })
        .collect();
    let methods: Vec<&str> = requests.iter().map(|r| r.method()).collect();
    for request in &requests {
        calls += 1;
        let method = request.method();
        let (r, server) = route_of(app, usecases::Methods::of(sv), method, app_mode);
        // A server call reaches its databases itself; a build artifact reaches none.
        engine_only &= !server && !conn_free(app, method);
        let refused = agent.is_some_and(|level| {
            refuses_agent(
                app,
                usecases::Methods::of(sv),
                method,
                request.params(),
                level,
                app_mode,
            )
        });
        let r = if refused { Route::Read } else { r };
        writes += usize::from(r == Route::Write);
        route = route.and(r);
        if app.rpc_method(method).is_some_and(|m| {
            m.ext().class_of_call(app, request.params()) == ReadClass::SlowOnLargeData
        }) {
            class = ReadClass::SlowOnLargeData;
        }
    }
    // A single call that is a trial run keeps nothing, so it can be run again.
    let trial = match requests.as_slice() {
        [request] if writes == 1 => trial_of(app, request),
        _ => None,
    };
    let base = match presented {
        Presented::Absent => (!app_mode).then(|| SINGLE_BASE.to_string()),
        Presented::Invalid
        | Presented::Login { .. }
        | Presented::Stored { .. }
        | Presented::Delegated { .. } => presented.base().map(str::to_string),
    };
    Plan {
        // A batch is not a transaction: a writing batch runs its elements one after another, each
        // with its own lease for its route, so it never holds the writer across all of them. A
        // read-only batch holds one read connection for all of them, as a single call does (not one
        // connection per request).
        lease: engine_only && base.is_some() && calls > 0 && (calls == 1 || writes == 0),
        writes,
        base,
        route,
        queue: queue_of(app, usecases::Methods::of(sv), &methods, app_mode),
        class,
        trial,
    }
}

/// The route of a message without a live session: no token, or a token its database reports as
/// giving none (one from another database with this database's id put in front, a made-up one or an
/// ended one; [`standing`]). A call that needs a session is rejected with 1007 by its check before
/// it runs, so it counts as a read and never waits in the write queue just to be rejected. Only a
/// method that runs without a session ([`is_public`]: the login screen, the API description) keeps
/// its own route.
pub fn route_without_session(app: &App, sv: &Services, msg: Result<&Message, &WireError>) -> Route {
    let Ok(message) = msg else {
        return Route::Read;
    };
    let app_mode = sv.is_app_mode();
    message
        .items()
        .iter()
        .filter_map(|item| match item {
            Item::Request(r) if is_public(app, usecases::Methods::of(sv), r.method()) => {
                Some(route_of(app, usecases::Methods::of(sv), r.method(), app_mode).0)
            }
            Item::Request(_) | Item::Invalid(_) => None,
        })
        .fold(Route::Read, Route::and)
}

/// The response to a message rejected before it ran (its database stayed busy for the whole queue
/// wait): every request gets the error and nothing is done; what the envelope rejects is answered
/// as usual.
pub fn refused(
    app: &App,
    sv: &Services,
    msg: Result<&Message, &WireError>,
    e: &Error,
) -> RpcOutput {
    RpcOutput {
        response: answer_all(app, sv, msg, &e.to_wire()),
        changes: Vec::new(),
    }
}

/// A method of the engine that is answered without a database and without a connection: an artifact
/// of the build (`engine::artifacts::Level::Build`) open to any caller (`Access::Anonymous`) or to
/// any logged-in user (`Access::Public`).
pub fn conn_free(app: &App, method: &str) -> bool {
    app.artifact_level(method) == Some(engine::artifacts::Level::Build)
        && app.rpc_method(method).is_some_and(|m| {
            let access = &m.ext().access;
            access.is_anonymous() || *access == engine::usecase::Access::Public
        })
}

/// Whether a method of the engine needs no login: its `ACCESS` is `Anonymous` (the metadata of the
/// modules and the description of the API: `meta.*`, `api.*`, `rpc.discover`, `system.info.get`).
/// Without a token these methods run on an in-memory database in the app mode, because they need no
/// database of their own.
fn is_metadata(app: &App, method: &str) -> bool {
    app.rpc_method(method)
        .is_some_and(|m| m.ext().access.is_anonymous())
}

/// Whether a method is available without a login session, as its access says: a server method that
/// needs no session ([`usecases::ServerAccess::needs_session`]) or an engine method with
/// `Access::Anonymous` (there is no list of names).
pub fn is_public(app: &App, methods: usecases::Methods<'_>, method: &str) -> bool {
    match methods.get(method) {
        Some(m) => !m.ext().access.needs_session(),
        None => is_metadata(app, method),
    }
}

/// The session of the caller's token: `Ok(None)` without a token, error 1007 for a token that is
/// not, or is no longer, valid. The database is the token's prefix; `activity` means the call
/// renews `last_seen_at` ([`is_activity`]). The check only reads (on a read connection unless the
/// request holds the write one). `last_seen_at` is a service write «if free», and ending an idle
/// session is a write through the queue that the response does not wait for.
pub fn resolve_caller(
    app: &App,
    sv: &Services,
    caller: &Caller,
    activity: bool,
) -> Result<Option<SessionInfo>, Error> {
    let presented = Presented::of(sv, caller);
    resolve_caller_then(app, sv, caller, &presented, activity, |_, _| ())
        .map(|r| r.map(|(info, _)| info))
}

/// [`resolve_caller`] for the token `presented` that, after a valid token, also runs `f` on the
/// same connection of the session's database in the same acquisition (a session that is ending does
/// not run it: `None`). So checking a server method's permission in that database
/// (`access::session_access`) costs no separate acquisition.
pub fn resolve_caller_then<T>(
    app: &App,
    sv: &Services,
    caller: &Caller,
    presented: &Presented,
    activity: bool,
    f: impl FnOnce(&rusqlite::Connection, &SessionInfo) -> T,
) -> Result<Option<(SessionInfo, Option<T>)>, Error> {
    let Some(token) = caller.token.as_deref().filter(|t| !t.trim().is_empty()) else {
        return Ok(None);
    };
    if let Some(e) = presented.refusal() {
        return Err(e.clone());
    }
    let Some(base) = presented.base() else {
        return Err(not_logged_in());
    };
    let checked = sv.with_base_read(app, base, |conn| {
        let checked = check_token(app, sv, conn, presented, token, caller, activity)?;
        let out = match checked.write {
            Some(SessionWrite::End(_)) => None,
            None | Some(SessionWrite::Seen) => Some(f(conn, &checked.info)),
        };
        Ok((checked, out))
    });
    match checked {
        Ok((checked, out)) => settle(sv, base, token, Ok(checked)).map(|info| Some((info, out))),
        Err(e) => settle(sv, base, token, Err(e)).map(|info| Some((info, None))),
    }
}

/// The current session of the caller's token, **for the log only**: it checks the token on a read
/// connection and does nothing more. Unlike [`resolve_caller`], which [`settle`]s the check, it
/// writes nothing: not `last_seen_at`, not an agent token's use (`last_used_at`), not the end of an
/// idle session (an element the envelope rejected leaves no trace of the token). `None` for no
/// token, an invalid one or a session that is ending.
fn peek_caller(
    app: &App,
    sv: &Services,
    caller: &Caller,
    presented: &Presented,
) -> Option<SessionInfo> {
    let token = caller.token.as_deref().filter(|t| !t.trim().is_empty())?;
    // Rejected by step 0: nobody, and no database is opened for the log.
    if presented.refusal().is_some() {
        return None;
    }
    let base = presented.base()?;
    let checked = sv.with_base_read(app, base, |conn| {
        check_token(app, sv, conn, presented, token, caller, false)
    });
    if let Ok(c) = checked
        && !matches!(c.write, Some(SessionWrite::End(_)))
    {
        return Some(c.info);
    }
    None
}

/// Checks `token`, read as `presented` ([`Presented::of`]), on `conn`, a connection of its
/// database, without writing. The check depends on the token kind through a `match` without `_`, so
/// a new token kind does not compile until it is checked here. A delegated token reaches step 1
/// (`crate::auth_delegated::resolve`) only as the [`Verified`] of step 0, so nothing gets past the
/// seal.
pub(crate) fn check_token(
    app: &App,
    sv: &Services,
    conn: &rusqlite::Connection,
    presented: &Presented,
    token: &str,
    caller: &Caller,
    activity: bool,
) -> Result<Checked, Error> {
    // Each check takes a ticket from the memory of live tokens before its first read
    // (`AuthService::check_hash`, `AuthService::check_agent`), so its result is remembered only if
    // no token has been ended since (`AuthService::note_live`).
    match presented {
        Presented::Absent | Presented::Invalid => Err(not_logged_in()),
        Presented::Login { base } => sv.auth.check(conn, base, token, activity),
        Presented::Stored { base, .. } => sv.auth.check_agent(conn, |conn| {
            crate::auth_agents::resolve(app, conn, base, token, caller)
        }),
        Presented::Delegated { verdict, .. } => {
            let verified = verdict.as_ref().as_ref().map_err(Clone::clone)?;
            sv.auth.check_agent(conn, |conn| {
                crate::auth_delegated::resolve(
                    app,
                    conn,
                    verified,
                    &sv.binding(),
                    &caller.peer,
                    &caller.agent,
                    sv.auth.idle_limit(),
                    sv.now(),
                )
            })
        }
    }
}

/// Performs the writes a token check leaves pending: an agent token's use and `last_seen_at` «if
/// free», and the end of a session through the queue (the result is then 1007). If the database is
/// gone, the error says why this process ended the session, if it did.
pub(crate) fn settle(
    sv: &Services,
    base: &str,
    token: &str,
    checked: Result<Checked, Error>,
) -> Result<SessionInfo, Error> {
    let checked = match checked {
        Ok(c) => c,
        // No such database: a session this process ended says why; a stored agent token is answered
        // like an unknown token of an existing database, so the code, the text and the data reveal
        // nothing about databases.
        Err(Error::NotFound { .. }) => {
            sv.auth.forget_live(token);
            return Err(match bearer(token) {
                Some(Bearer::Stored { .. }) => engine::users::invalid_agent_token(),
                Some(Bearer::Login { .. } | Bearer::Delegated { .. }) | None => sv
                    .auth
                    .ended_token_error(token)
                    .unwrap_or_else(not_logged_in),
            });
        }
        Err(e) => {
            sv.auth.forget_live(token);
            return Err(e);
        }
    };
    if !matches!(checked.write, Some(SessionWrite::End(_))) {
        sv.auth.note_live(token, &checked);
    }
    let info = checked.info;
    // An agent token is handled by its source: a stored one records its use as a service write,
    // merged and bounded in memory (rather than attempting a write on every channel call); a
    // delegated one writes nothing.
    match info.grant.as_ref().map(|g| &g.source) {
        Some(GrantSource::Stored { token_id }) => {
            sv.service_write(
                base,
                crate::jobs::ServiceWrite::AgentTokenUsed {
                    token: token_id.clone(),
                },
            );
            return Ok(info);
        }
        Some(GrantSource::Delegated { .. }) => return Ok(info),
        None => {}
    }
    match checked.write {
        None => Ok(info),
        Some(SessionWrite::Seen) => {
            sv.service_write(
                base,
                crate::jobs::ServiceWrite::SessionSeen(Box::new(info.clone())),
            );
            Ok(info)
        }
        Some(SessionWrite::End(reason)) => {
            sv.auth.forget_live(token);
            let id = info.id.clone();
            // For idleness only if nobody renewed `last_seen_at` meanwhile (another process).
            let seen = (reason == "IDLE").then(|| info.last_seen_at.clone());
            // Through the writer of the sessions: the memory of the live tokens is cleared after
            // the commit of the end.
            let live = sv.auth.live_tokens().clone();
            sv.pool.write_soon(
                base,
                Box::new(move |conn| {
                    live.write(conn, |tx| tx.end_row(&id, reason, seen.as_deref()))
                        .map(|_| ())
                }),
            );
            Err(sv.auth.ending(&info, reason))
        }
    }
}

/// Checks the session of the caller's token and runs `f` with the session on the **same
/// connection** of its database (a read connection for a read-only message, otherwise the write
/// connection under the queue), so no restore, reset, end of session or user deactivation can
/// happen between the two. `Ok(None)` if there is no token. The check writes nothing on that
/// connection; `last_seen_at` is written «if free» after `f`. A session that is ending gives 1007:
/// its end is written through the queue and `f` does not run.
#[expect(
    clippy::expect_used,
    reason = "`with_base` runs its closure once, and `f` is called in it at most once"
)]
pub fn in_session<T>(
    app: &App,
    sv: &Services,
    caller: &Caller,
    presented: &Presented,
    activity: bool,
    f: impl FnOnce(&mut rusqlite::Connection, &SessionInfo) -> T,
) -> Result<Option<(SessionInfo, T)>, Error> {
    let Some(token) = caller.token.as_deref().filter(|t| !t.trim().is_empty()) else {
        return Ok(None);
    };
    if let Some(e) = presented.refusal() {
        return Err(e.clone());
    }
    let Some(base) = presented.base() else {
        return Err(not_logged_in());
    };
    let mut f = Some(f);
    let r = sv.with_base(app, base, |conn| {
        let checked = check_token(app, sv, conn, presented, token, caller, activity)?;
        if matches!(checked.write, Some(SessionWrite::End(_))) {
            return Ok((checked, None));
        }
        let out = (f.take().expect("runs once"))(conn, &checked.info);
        // What a read on this connection remembered (`engine::verdict`), written as a service write
        // «if free» after the lease is given back.
        let remembered = engine::verdict::take_remembered(conn);
        Ok((checked, Some((out, remembered))))
    });
    match r {
        Ok((checked, out)) => {
            let out = out.map(|(out, remembered)| {
                for v in remembered {
                    sv.service_write(base, crate::jobs::ServiceWrite::Verdict(Box::new(v)));
                }
                out
            });
            let info = settle(sv, base, token, Ok(checked))?;
            Ok(out.map(|out| (info, out)))
        }
        Err(e) => Err(settle(sv, base, token, Err(e))
            .err()
            .unwrap_or_else(not_logged_in)),
    }
}

/// [`handle_one`] with its [`CallMeta`] pushed to `h.calls`: who made the call, whether it was
/// marked `background`, what it changed (the changes it appended to `changes`).
fn handle_logged(
    app: &App,
    sv: &Services,
    item: Item,
    caller: &Caller,
    presented: &Presented,
    changes: &mut Vec<Change>,
    h: &mut Handled,
) -> Option<Value> {
    let mut meta = CallMeta::default();
    let before = changes.len();
    let d = Dispatch {
        app,
        sv,
        caller,
        presented,
        _sealed: (),
    };
    // The values of the secret params of the request: its answer never shows them.
    let hidden = match &item {
        Item::Request(r) => secret_values(app, sv, r),
        Item::Invalid(_) => Hidden::default(),
    };
    // A secret serialized into the call's response (`engine::usecase::Secret`) marks it, and
    // response compression reads the mark (`crate::compress`).
    let witness = engine::usecase::Witness::start();
    // Why the use case rejected the call (`auth.login`), noted on this thread and read like the
    // witness: discard anything left by an earlier call.
    let _ = crate::logging::take_refusal();
    // What an extension's use case noted for its request's log, recorded the same way.
    let _ = crate::logging::take_notes();
    let _ = crate::logging::take_object();
    let mut response = handle_one(&d, item, changes, h, &mut meta);
    meta.secret = witness.saw_secret();
    meta.refusal = crate::logging::take_refusal();
    meta.notes = crate::logging::take_notes();
    meta.object = crate::logging::take_object();
    if let Some(r) = response.as_mut() {
        hide_secrets(r, &hidden);
    }
    for c in changes.iter().skip(before) {
        meta.count_change(&c.entity, &c.action);
    }
    h.calls.push(meta);
    response
}

/// What the response to one request must not show: the paths of the params its method declares
/// secret (the use case's `SECRET_PARAMS`, plus `serverPassword` for an access that takes it) and
/// the texts their values could be quoted as, whatever the values are.
#[derive(Debug, Default)]
struct Hidden {
    /// `firstUser.password`.
    paths: Vec<String>,
    /// Each text a value of those params could appear as in an error: a string as received and
    /// trimmed, any other value as JSON, and every string inside an object or a list; longest
    /// first.
    texts: Vec<String>,
}

impl Hidden {
    fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }
}

/// The [`Hidden`] of `request`.
fn secret_values(app: &App, sv: &Services, request: &Request) -> Hidden {
    let paths: Vec<String> = match lookup(app, sv, request.method()) {
        Ok(Found::Server(m)) => m.ext().secret_params().map(str::to_string).collect(),
        Ok(Found::Engine) => app
            .rpc_method(request.method())
            .map(|m| m.ext().secret_params.clone())
            // saturate: the search found the method of the engine, so it is there
            .unwrap_or_default(),
        // saturate: a method this server does not have runs nothing, so it has no params to hide
        Err(_) => return Hidden::default(),
    };
    fn texts_of(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::String(s) => {
                out.push(s.clone());
                out.push(s.trim().to_string());
            }
            Value::Array(items) => {
                out.push(v.to_string());
                items.iter().for_each(|x| texts_of(x, out));
            }
            Value::Object(map) => {
                out.push(v.to_string());
                map.values().for_each(|x| texts_of(x, out));
            }
            Value::Number(_) | Value::Bool(_) => out.push(v.to_string()),
            Value::Null => {}
        }
    }
    let mut texts = Vec::new();
    for path in &paths {
        if let Some(v) = path
            .split('.')
            .try_fold(request.params(), |v, key| v.get(key))
        {
            texts_of(v, &mut texts);
        }
    }
    texts.retain(|t| !t.is_empty());
    texts.sort_by_key(|t| std::cmp::Reverse(t.len()));
    texts.dedup();
    Hidden { paths, texts }
}

/// Removes the values of the request's secret params from the error of `response`, by param path. A
/// message for the field of such a param (`data.messages[].field`) keeps no quote but the field
/// name: every «…» after the first becomes `«***»`, whatever the value was (a number, an object, a
/// string with spaces), and the same message is replaced in the error text too. Then any value text
/// ([`Hidden::texts`]) found anywhere in the error, quoted or as a whole string, becomes `***`. The
/// result is not touched: a use case never returns what it was given as a secret.
fn hide_secrets(response: &mut Value, hidden: &Hidden) {
    /// `message` with every «…» after the first (which is the field name) replaced by `«***»`.
    fn unquoted(message: &str) -> String {
        let mut out = String::with_capacity(message.len());
        let mut quotes = 0;
        let mut inside = false;
        for c in message.chars() {
            match c {
                '«' => {
                    quotes += 1;
                    inside = true;
                    out.push(c);
                    if quotes > 1 {
                        out.push_str("***");
                    }
                }
                '»' => {
                    inside = false;
                    out.push(c);
                }
                _ if inside && quotes > 1 => {}
                _ => out.push(c),
            }
        }
        out
    }
    /// A field of a message (`rows[2].password`) as a path of the params (`rows.password`).
    fn path_of(field: &str) -> String {
        let mut out = String::with_capacity(field.len());
        let mut index = false;
        for c in field.chars() {
            match c {
                '[' => index = true,
                ']' => index = false,
                _ if index => {}
                _ => out.push(c),
            }
        }
        out
    }
    fn hide(v: &mut Value, texts: &[String]) {
        match v {
            Value::String(s) => {
                for t in texts {
                    if s == t || s.trim() == t {
                        "***".clone_into(s);
                    } else {
                        let quoted = format!("«{t}»");
                        if s.contains(&quoted) {
                            *s = s.replace(&quoted, "«***»");
                        }
                    }
                }
            }
            Value::Array(items) => items.iter_mut().for_each(|x| hide(x, texts)),
            Value::Object(map) => map.values_mut().for_each(|x| hide(x, texts)),
            Value::Null | Value::Bool(_) | Value::Number(_) => {}
        }
    }
    if hidden.is_empty() {
        return;
    }
    let Some(error) = response.get_mut("error") else {
        return;
    };
    // The field messages of the secret params, matched by path.
    let mut replaced: Vec<(String, String)> = Vec::new();
    if let Some(Value::Array(messages)) = error.pointer_mut("/data/messages") {
        for m in messages {
            let secret = m["field"]
                .as_str()
                .is_some_and(|f| hidden.paths.contains(&path_of(f)));
            if let (true, Some(Value::String(text))) = (secret, m.get_mut("message")) {
                let clean = unquoted(text);
                replaced.push((std::mem::replace(text, clean.clone()), clean));
            }
        }
    }
    if let Some(Value::String(text)) = error.get_mut("message") {
        for (before, after) in &replaced {
            if text.contains(before.as_str()) {
                *text = text.replace(before.as_str(), after);
            }
        }
    }
    hide(error, &hidden.texts);
}

/// Records whose session a call used: the user, the session, whether a person or an agent, and the
/// delegation label (a stored token has none).
fn note_session(meta: &mut CallMeta, s: &SessionInfo) {
    meta.user_id = Some(s.user_id.to_string());
    meta.session_id = Some(s.id.clone());
    meta.actor = Some(if s.grant.is_some() { "AGENT" } else { "PERSON" });
    meta.delegation = match s.grant.as_ref().map(|g| &g.source) {
        Some(GrantSource::Delegated { label, .. }) => Some(label.clone()),
        Some(GrantSource::Stored { .. }) | None => None,
    };
}

/// The dispatcher of one request: the application, the services, the caller and its token as the
/// message read it ([`Presented`]: the kind and, for a delegated token, the [`Verified`] of step 0,
/// the verdict the dispatcher carries from before the plan to every path to the session). Only this
/// module creates one (its field `_sealed` is private), and a server call context is built only
/// from one ([`Ctx::for_dispatch`]), so the session and the server administrator password in a
/// context come from the dispatcher alone.
pub(crate) struct Dispatch<'a> {
    pub(crate) app: &'a App,
    pub(crate) sv: &'a Services,
    pub(crate) caller: &'a Caller,
    pub(crate) presented: &'a Presented,
    _sealed: (),
}

/// Handles one request: the path of a server call, in this order:
///
/// 1. the envelope and the method, looked up in the server registry and then the engine's
///    ([`envelope_and_method`]); a response given here reads the session only for the log;
/// 2. the dispatcher's params (`background`: a call the client made without the user renews nothing
///    in the session);
/// 3. the caller and the session, 4. the access (the `rpc-kit` proof) and 5. the handler, by the
///    method's registry ([`server_path`], [`engine_path`]);
/// 6. what the server adds to the response and does after the call (the [`features`] table); a use
///    case's deferred work runs after the message ([`Handled::run_deferred`]).
fn handle_one(
    d: &Dispatch<'_>,
    item: Item,
    changes: &mut Vec<Change>,
    h: &mut Handled,
    meta: &mut CallMeta,
) -> Option<Value> {
    let (mut request, found) = match envelope_and_method(d, item) {
        Ok(call) => call,
        Err(answer) => {
            note_caller(d, h, meta);
            return answer;
        }
    };
    // The method this dispatcher runs: the compression of the answer reads it (`crate::compress`).
    meta.method = Some(request.method().to_string());
    // An extension of the server: what it does not let run is refused before anything runs.
    if let Some(answer) = extension_policy(d, &request) {
        return answer;
    }
    let activity = match take_background(request.params_mut()) {
        Ok(background) => {
            meta.background = background;
            is_activity_call(request.method(), background)
        }
        Err(e) => return refuse(&request, &e),
    };
    match found {
        Found::Server(m) => server_path(d, request, m, activity, h, meta),
        // A trial run in a batch element queues for the write connection at the rank of its class
        // (`crate::pool::with_write_rank`), so only a lower-ranked one in progress gives way to it.
        Found::Engine => {
            let rank = match trial_of(d.app, &request) {
                Some(class) => engine::platform::writers::Rank::of(class),
                None => engine::platform::writers::Rank::Write,
            };
            crate::pool::with_write_rank(rank, || {
                engine_path(d, request, activity, changes, h, meta)
            })
        }
    }
}

/// Asks the server's running extensions (`crate::extension`) about a call. If one does not let it
/// run, returns the response: its error, or −32601 for something this server does not offer. `None`
/// lets the call proceed (there are no extensions, or all allow it).
fn extension_policy(d: &Dispatch<'_>, request: &Request) -> Option<Option<Value>> {
    for started in d.sv.extensions() {
        match started
            .hooks
            .decide(d.app, request.method(), request.params(), d.caller)
        {
            crate::extension::Decision::Allow => continue,
            crate::extension::Decision::Refuse(e) => {
                tracing::info!(
                    method = request.method(),
                    extension = started.code,
                    "метод відхилено розширенням сервера"
                );
                return Some(refuse(request, &e));
            }
            crate::extension::Decision::Unavailable(reason) => {
                return Some(request.id().map(|id| {
                    rpc_kit::failure(id.clone(), &WireError::method_unavailable(reason))
                }));
            }
        }
    }
    None
}

/// Whether the fields agents never get are hidden from the responses to `who`: for an agent token,
/// and for everyone on a server where an extension says so
/// (`crate::extension::ExtensionHooks::hides_from_everybody`: other people's addresses and
/// browsers).
fn hides_from(sv: &Services, who: Option<&SessionInfo>) -> bool {
    who.is_some_and(|s| s.grant.is_some())
        || sv
            .extensions()
            .iter()
            .any(|e| e.hooks.hides_from_everybody())
}

/// Step 1: an envelope request and its method. `Err` is the response to what the envelope or the
/// lookup rejected (and it is logged); a notification gets none.
fn envelope_and_method(d: &Dispatch<'_>, item: Item) -> Result<(Request, Found), Option<Value>> {
    let request = match item {
        Item::Request(r) => r,
        Item::Invalid(invalid) => {
            let response = invalid.answer(|method| is_here(d.app, d.sv, method));
            if let Some(method) = invalid.method() {
                log_error(
                    method,
                    response.as_ref().map(|r| &r["id"]),
                    response.as_ref(),
                );
            }
            return Err(response);
        }
    };
    match lookup(d.app, d.sv, request.method()) {
        Ok(found) => Ok((request, found)),
        Err(refusal) => {
            let response = request
                .id()
                .map(|id| rpc_kit::failure(id.clone(), &refusal));
            log_error(
                request.method(),
                response.as_ref().map(|r| &r["id"]),
                response.as_ref(),
            );
            Err(response)
        }
    }
}

/// Steps 3–5 for a server method. A server use case locks the databases it works with itself
/// (`Ctx::with_base` checks the caller's session again under the mutex of the caller's own
/// database). The method's permission in the session's database is checked together with the token,
/// in the same acquisition (`access::session_access`), and the result is reported in the order of
/// the access checks ([`server_call`]).
fn server_path(
    d: &Dispatch<'_>,
    request: Request,
    m: &'static usecases::Method,
    activity: bool,
    h: &mut Handled,
    meta: &mut CallMeta,
) -> Option<Value> {
    let (app, sv) = (d.app, d.sv);
    let method = m.name();
    // A call without params has none (JSON-RPC 2.0 §4.2), as `server_call` reads it.
    let params = request.params();
    let resolved = resolve_caller_then(app, sv, d.caller, d.presented, activity, |conn, info| {
        crate::access::session_access(app, m, params, conn, info)
    });
    let (who, checked) = match resolved {
        Ok(Some((who, checked))) => (Some(who), checked.flatten()),
        Ok(None) => (None, None),
        // An agent with an invalid delegated token does not act anonymously.
        Err(e)
            if is_public(app, usecases::Methods::of(sv), method) && !d.presented.is_delegated() =>
        {
            tracing::info!(
                method,
                code = e.code(),
                "токен не дійсний для публічного методу"
            );
            (None, None)
        }
        Err(e) => return refuse(&request, &e),
    };
    if let Some(s) = &who {
        note_session(meta, s);
    }
    if who.is_none()
        && sv.auth.mode() == AuthMode::Required
        && !is_public(app, usecases::Methods::of(sv), method)
    {
        return refuse(&request, &not_logged_in());
    }
    server_call(d, request, m, who.as_ref(), checked, activity, h)
}

/// Steps 3–6 for an engine method: the session check and the call in one acquisition of the
/// database mutex (the engine checks access itself, `App::call_as`), then what the server adds to
/// the response ([`complete`]).
#[expect(
    clippy::expect_used,
    reason = "the call is taken once: by the session closure when it runs `f`, or by the branch that follows it when `f` did not run (`in_session` is `Ok(None)` or an error only then: `settle` fails only for an ending session, whose `f` does not run)"
)]
fn engine_path(
    d: &Dispatch<'_>,
    request: Request,
    activity: bool,
    changes: &mut Vec<Change>,
    h: &mut Handled,
    meta: &mut CallMeta,
) -> Option<Value> {
    let (app, sv, caller) = (d.app, d.sv, d.caller);
    if conn_free(app, request.method()) {
        return artifact_path(d, request, activity, h, meta);
    }
    let method = request.method().to_string();
    meta.hold = app.rpc_method(&method).map(|m| m.ext().hold());
    meta.trial = app
        .rpc_method(&method)
        .is_some_and(|m| m.ext().trial.is_some());
    // Discard what an earlier call left on this thread.
    let _ = engine::platform::steps::take_call_hold();
    let id_for_log = request.id().map(|id| id.as_value().clone());
    // Check the session and make the call in one acquisition of the database mutex.
    let mut slot = Some(request);
    let outcome = in_session(app, sv, caller, d.presented, activity, |conn, s| {
        let request = slot.take().expect("the call runs once");
        session_call(app, sv, conn, request, &s.base, &s.actor(), &caller.peer)
    });
    // A call that posted a document of a heavy type is judged by that class (`Hold::Heavy`): the
    // log of the requests checks `writeHoldMs` against it.
    if let Some(widened) = engine::platform::steps::take_call_hold() {
        meta.hold = meta.hold.map(|h| h.wider(widened));
    }
    let (who, mut response) = match outcome {
        Ok(Some((s, (mut out, later)))) => {
            changes.append(&mut out.changes);
            h.keep(later);
            note_session(meta, &s);
            (Some(s), out.response)
        }
        Ok(None) => {
            let request = slot.take().expect("not run without a token");
            if sv.auth.mode() == AuthMode::Required
                && !is_public(app, usecases::Methods::of(sv), &method)
            {
                return refuse(&request, &not_logged_in());
            }
            (None, anonymous_call(app, sv, caller, request, changes, h))
        }
        // An agent with an invalid delegated token does not act anonymously.
        Err(e)
            if is_public(app, usecases::Methods::of(sv), &method)
                && !d.presented.is_delegated() =>
        {
            tracing::info!(
                method,
                code = e.code(),
                "токен не дійсний для публічного методу"
            );
            let request = slot.take().expect("not run with an invalid token");
            (None, anonymous_call(app, sv, caller, request, changes, h))
        }
        Err(e) => {
            let request = slot.take().expect("not run with an invalid token");
            return refuse(&request, &e);
        }
    };
    if let Some(completion) = features::completion(&method) {
        complete(d, completion, who.as_ref(), &mut response);
    }
    log_error(&method, id_for_log.as_ref(), response.as_ref());
    response
}

/// Step 6: what the server adds to the response of an engine method (see the [`Completion`] table).
/// `rpc.discover` needs nothing here: the OpenRPC document already lists the server-level methods,
/// each with the modes it exists in (`x-serverModes`, `crate::api`).
fn complete(
    d: &Dispatch<'_>,
    completion: Completion,
    who: Option<&SessionInfo>,
    response: &mut Option<Value>,
) {
    let (sv, app_mode) = (d.sv, d.sv.is_app_mode());
    match completion {
        Completion::SystemInfo => {
            let Some(Value::Object(resp)) = response.as_mut() else {
                return;
            };
            let Some(Value::Object(outer)) = resp.get_mut("result") else {
                return;
            };
            // The conditional form of the artifact (`{etag, value}`): the server's additions go
            // into the value; «not modified» is left as it is.
            let result = if outer.contains_key("etag") {
                match outer.get_mut("value") {
                    Some(Value::Object(value)) => value,
                    Some(
                        Value::Null
                        | Value::Bool(_)
                        | Value::Number(_)
                        | Value::String(_)
                        | Value::Array(_),
                    )
                    | None => return,
                }
            } else {
                outer
            };
            augment_program(result, sv.bug_reports().as_deref());
            // A single database (`serve --db`) is the profile `single` regardless of what the
            // process was told.
            let profile = if app_mode {
                sv.server().profile
            } else {
                crate::profile::ServerProfile::Single
            };
            result.insert("mode".into(), json!(profile.info_mode()));
            if app_mode {
                let here = d.caller.is_local() && sv.server().profile.loopback_is_privileged();
                augment_info(d.app, sv, who, here, result);
            }
            // An agent (stored or delegated) never learns about the operator's machine, because its
            // responses go to a model provider.
            if hides_from(sv, who) {
                for field in OF_THE_MACHINE {
                    result.remove(*field);
                }
            }
        }
        // Strips what an agent never gets; a person gets the response unchanged.
        Completion::HiddenFromAgents(fields) => {
            if hides_from(sv, who)
                && let Some(result) = response.as_mut().and_then(|r| r.get_mut("result"))
            {
                features::hide(result, fields);
            }
        }
        // An agent token is `<baseId>.agt_…`, and the engine does not know the database.
        Completion::AgentTokenBase => {
            let base = who
                .map(|s| s.base.clone())
                .or_else(|| (!app_mode).then(|| SINGLE_BASE.to_string()));
            if let Some(resp) = response.as_mut()
                && let Some(base) = &base
            {
                crate::auth_agents::with_base(resp, base);
            }
        }
    }
}

/// The error response to `request`, or `None` for a notification (no response is sent).
fn refuse(request: &Request, e: &Error) -> Option<Value> {
    request
        .id()
        .map(|id| rpc_kit::failure(id.clone(), &e.to_wire()))
}

/// An engine call through [`App::call_as`], returning its response and changes.
fn engine_call(
    app: &App,
    conn: &mut rusqlite::Connection,
    request: Request,
    actor: &Actor,
) -> RpcOutput {
    let (id, method, params) = request.into_parts();
    let (outcome, changes) = match app.call_as(conn, actor, &method, params) {
        Ok((value, changes)) => (Ok(value), changes),
        Err(e) => (Err(e.to_wire()), Vec::new()),
    };
    // A notification gets no response, but its changes are still reported (for the log).
    RpcOutput {
        response: rpc_kit::answer(id, outcome),
        changes,
    }
}

/// [`engine_call`] on database `base`. An answer that the call left for after its commit (a
/// document, a command receipt) is completed after the lease if the message holds the database's
/// write connection ([`LaterAnswer`]; meanwhile the request gets a stand-in that the dispatcher
/// replaces), and otherwise immediately on the same connection. A read's export of personal data is
/// recorded after the lease, on the writer, before the file is handed out (`Receipt::File`), so the
/// read itself never takes the writer for it.
fn engine_call_later(
    app: &App,
    conn: &mut rusqlite::Connection,
    request: Request,
    base: &str,
    actor: &Actor,
) -> (RpcOutput, Vec<LaterAnswer>) {
    let holds_write = crate::pool::holds_write(base);
    let (id, method, params) = request.into_parts();
    let mut later = Vec::new();
    let (outcome, changes) = match app.call_as_later(conn, actor, &method, params) {
        Ok(called) => {
            if let Some(export) = called.export {
                later.push(LaterAnswer {
                    id: id.clone(),
                    base: base.to_string(),
                    actor: actor.clone(),
                    work: Later::Export(export),
                });
            }
            // A long write has started: its steps run after the message, on the server queue, one
            // transaction each. This applies to an element of a writing batch too, which holds no
            // message lease (its own lease ends with the element): if the task ran to completion
            // here, on the element's connection, it would hold the database's writer from its first
            // step to its last. Every message dispatcher completes it (`AppState::dispatch_as`,
            // `AppState::dispatch_blocking`).
            if let Some(job) = engine::platform::steps::pending(&called.answer) {
                // A computation in parts answers with its task immediately: the caller follows it,
                // so no request stays open while a whole period is checked.
                let work = if app.computes(&method) {
                    Later::Started(job)
                } else {
                    Later::Job(job)
                };
                later.push(LaterAnswer {
                    id: id.clone(),
                    base: base.to_string(),
                    actor: actor.clone(),
                    work,
                });
                let outcome = Ok(called.answer);
                let changes = called.changes;
                let output = RpcOutput {
                    response: rpc_kit::answer(id, outcome),
                    changes,
                };
                return (output, later);
            }
            match engine::usecase::PendingAnswer::of(&called.answer) {
                Ok(Some(pending)) if holds_write => {
                    later.push(LaterAnswer {
                        id: id.clone(),
                        base: base.to_string(),
                        actor: actor.clone(),
                        work: Later::Answer(pending),
                    });
                    (Ok(called.answer), called.changes)
                }
                Ok(Some(pending)) => match app.complete_answer(conn, actor, &pending) {
                    Ok(answer) => (Ok(answer), called.changes),
                    Err(e) => (Err(e.to_wire()), called.changes),
                },
                Ok(None) => (Ok(called.answer), called.changes),
                Err(e) => (Err(e.to_wire()), called.changes),
            }
        }
        Err(e) => (Err(e.to_wire()), Vec::new()),
    };
    let output = RpcOutput {
        response: rpc_kit::answer(id, outcome),
        changes,
    };
    (output, later)
}

/// Calls the engine as `actor` on `conn` of database `base` (its mutex held). A user disabled by
/// this call loses their sessions in the same acquisition (the [`After::EndSessionsOfUser`] row of
/// the table). `peer` is the address the call came from.
fn session_call(
    app: &App,
    sv: &Services,
    conn: &mut rusqlite::Connection,
    request: Request,
    base: &str,
    actor: &Actor,
    peer: &str,
) -> (RpcOutput, Vec<LaterAnswer>) {
    let after = features::after(request.method());
    if after == Some(After::EndSessionsOnPasswordChange) {
        return (
            password_call(app, sv, conn, request, base, actor, peer),
            Vec::new(),
        );
    }
    let disables = after == Some(After::EndSessionsOfUser);
    // A write that may invalidate a token clears the memory of live tokens after its commit on its
    // own: its writer signals this and the connection's lease picks it up (`crate::auth::life`). A
    // method that disables a user is answered in full, because its result names the user.
    let (out, later) = if disables {
        (engine_call(app, conn, request, actor), Vec::new())
    } else {
        engine_call_later(app, conn, request, base, actor)
    };
    let disabled = disables.then(|| result_user(&out)).flatten();
    if let Some(user) = disabled
        && let Err(e) = crate::usecases::session::end_user_sessions_on(
            app,
            &sv.auth,
            conn,
            base,
            &user,
            None,
            "USER_DISABLED",
            actor,
        )
    {
        tracing::warn!(
            base,
            "сеанси вимкненого користувача не завершено коректно: {e}"
        );
    }
    (out, later)
}

/// The user `{id}` in a successful call's response.
fn result_user(out: &RpcOutput) -> Option<engine::kernel::Id> {
    out.response
        .as_ref()
        .and_then(|r| r.get("result"))
        .and_then(user_of)
}

/// The user `id` of a value (a result, the params): none when it is not one.
fn user_of(v: &Value) -> Option<engine::kernel::Id> {
    v["id"]
        .as_str()
        // saturate(input): the value comes from this call's params (the method checks them, 1001)
        // or from the server's own response, and text that is not an id names no user to record
        .and_then(|id| engine::kernel::Id::parse(id).ok())
}

/// [`session_call`] for a method that sets a password ([`After::EndSessionsOnPasswordChange`]):
/// runs the call and ends the user's sessions in one transaction
/// (`usecases::session::changing_password`). If ending them fails, that error is the response and
/// nothing is committed. The user is taken from the call's result, not from its response, so a
/// notification (no `id`, no response) ends the sessions too. A current password is checked first,
/// as an attempt that counts (`usecases::session::check_current_password`).
fn password_call(
    app: &App,
    sv: &Services,
    conn: &mut rusqlite::Connection,
    request: Request,
    base: &str,
    actor: &Actor,
    peer: &str,
) -> RpcOutput {
    let (id, method, params) = request.into_parts();
    if let Err(e) = crate::usecases::session::check_current_password(
        app, &sv.auth, conn, base, actor, peer, &params,
    ) {
        return RpcOutput {
            response: rpc_kit::answer(id, Err(e.to_wire())),
            changes: Vec::new(),
        };
    }
    let answer_id = id.clone();
    // The user from the params, in case the result does not name them: a success ends sessions.
    let named = user_of(&params);
    let r = crate::usecases::session::changing_password(app, &sv.auth, conn, base, actor, |conn| {
        match app.call_as(conn, actor, &method, params) {
            Ok((value, changes)) => {
                let user = user_of(&value).or(named);
                let response = rpc_kit::answer(answer_id, Ok(value));
                (RpcOutput { response, changes }, user)
            }
            Err(e) => {
                let response = rpc_kit::answer(answer_id, Err(e.to_wire()));
                let changes = Vec::new();
                (RpcOutput { response, changes }, None)
            }
        }
    });
    r.unwrap_or_else(|e| RpcOutput {
        response: rpc_kit::answer(id, Err(e.to_wire())),
        changes: Vec::new(),
    })
}

/// Server methods that rewrite or remove a database file, and with it its sessions and agent
/// tokens, bypassing the token writers (`infobase.restore` ends the copy's sessions in its file on
/// a separate connection). After one of them succeeds, the process memory treats no token as live:
/// these are the [`After::ForgetLiveTokens`] rows of the table, carried by each method's
/// description (`usecases::ServerExt::after`). Other session ends go through the session writer,
/// and every write of a token, session, user or role signals it in its writer and clears the memory
/// after its commit (`crate::auth::life`). A test classifies every writing server method against
/// this list (`every_writing_method_of_the_server_is_classified_for_the_live_tokens`).
#[cfg(test)]
use features::REWRITE_A_BASE;

/// A call of the engine without a session: on the one database of `ledgerd serve` as «Система»
/// (login optional), or (app mode) a metadata call answered from the artifacts of the build,
/// without a database; any other call of the app mode is 1007 — the database comes only from the
/// token. Only a request the envelope let through gets here.
fn anonymous_call(
    app: &App,
    sv: &Services,
    caller: &Caller,
    request: Request,
    changes: &mut Vec<Change>,
    h: &mut Handled,
) -> Option<Value> {
    let id = request.id().cloned();
    let fail = |e: &Error| id.clone().map(|id| rpc_kit::failure(id, &e.to_wire()));
    if !sv.is_app_mode() {
        return match sv.with_base(app, SINGLE_BASE, |conn| {
            Ok(session_call(
                app,
                sv,
                conn,
                request,
                SINGLE_BASE,
                Actor::system(),
                &caller.peer,
            ))
        }) {
            Ok((mut out, later)) => {
                changes.append(&mut out.changes);
                h.keep(later);
                out.response
            }
            Err(e) => fail(&e),
        };
    }
    // This serves the build view of an artifact open to everybody, which needs no database and no
    // connection.
    if is_metadata(app, request.method()) && app.artifact_level(request.method()).is_some() {
        return artifact_answer(app, request, h);
    }
    fail(&not_logged_in())
}

/// The response from the artifact of `request` without a database, that is, its build view
/// (`App::serve_artifact`). A fresh value goes into a placeholder of `h` ([`crate::artifacts`]);
/// for a method whose response the server completes ([`features::completion`]), the value itself is
/// returned.
fn artifact_answer(app: &App, request: Request, h: &mut Handled) -> Option<Value> {
    let (id, method, params) = request.into_parts();
    let served = match app.serve_artifact(&method, params) {
        Some(Ok(served)) => served,
        Some(Err(e)) => return rpc_kit::answer(id, Err(e.to_wire())),
        None => return rpc_kit::answer(id, Err(Error::MethodNotFound(method).to_wire())),
    };
    let value = if features::completion(&method).is_some() {
        served.into_value()
    } else {
        crate::artifacts::placeholder(&mut h.baked, served)
    };
    rpc_kit::answer(id, value.map_err(|e| e.to_wire()))
}

/// Steps 3–6 for a build artifact ([`conn_free`]): the token's session is read as for any call (for
/// the log, response completion and rejecting an invalid token or a call that needs a login), and
/// the artifact is served from the artifact cache without a database connection.
fn artifact_path(
    d: &Dispatch<'_>,
    request: Request,
    activity: bool,
    h: &mut Handled,
    meta: &mut CallMeta,
) -> Option<Value> {
    let (app, sv) = (d.app, d.sv);
    let method = request.method().to_string();
    let id_for_log = request.id().map(|id| id.as_value().clone());
    let anonymous = app
        .rpc_method(&method)
        .is_some_and(|m| m.ext().access.is_anonymous());
    let who = match resolve_caller_then(app, sv, d.caller, d.presented, activity, |_, _| ()) {
        Ok(found) => found.map(|(s, _)| s),
        // An agent with an invalid delegated token does not act anonymously.
        Err(e) if anonymous && !d.presented.is_delegated() => {
            tracing::info!(
                method,
                code = e.code(),
                "токен не дійсний для публічного методу"
            );
            None
        }
        Err(e) => return refuse(&request, &e),
    };
    if let Some(s) = &who {
        note_session(meta, s);
    }
    // Without a session, a call that needs a login is rejected as on the engine path (the single
    // database of `serve` answers as «Система» when login is optional).
    let needs_login = (sv.auth.mode() == AuthMode::Required || sv.is_app_mode()) && !anonymous;
    if who.is_none() && needs_login {
        return refuse(&request, &not_logged_in());
    }
    let mut response = artifact_answer(app, request, h);
    if let Some(completion) = features::completion(&method) {
        complete(d, completion, who.as_ref(), &mut response);
    }
    log_error(&method, id_for_log.as_ref(), response.as_ref());
    response
}

/// Records the caller's session in the request log for an element the dispatcher answered before
/// checking the session: the user, session and kind. Read once per message by [`peek_caller`]; an
/// invalid or ended token names nobody.
fn note_caller(d: &Dispatch<'_>, h: &mut Handled, meta: &mut CallMeta) {
    if d.caller
        .token
        .as_deref()
        .is_none_or(|t| t.trim().is_empty())
    {
        return;
    }
    if h.logged_caller.is_none() {
        h.logged_caller = Some(peek_caller(d.app, d.sv, d.caller, d.presented));
    }
    if let Some(Some(s)) = &h.logged_caller {
        note_session(meta, s);
    }
}

/// Steps 4–6 for a server method: access (the `crate::access` key, then the proof), the handler
/// with the proof's params in the context the proof admits ([`Ctx::admit_proof`]), the work after a
/// successful call (the table: [`After::ForgetLiveTokens`]) and the use case's deferred work for
/// [`Handled::run_deferred`].
fn server_call(
    d: &Dispatch<'_>,
    request: Request,
    m: &usecases::Method,
    who: Option<&SessionInfo>,
    checked: Option<crate::access::SessionVerdict>,
    activity: bool,
    h: &mut Handled,
) -> Option<Value> {
    let sv = d.sv;
    // The envelope is checked (`params` are `null` or an object).
    let (id, _, mut params) = request.into_parts();
    let mut ctx = Ctx::for_dispatch(d, who.cloned(), activity);
    // The server administrator's password goes no further than the check: neither the use case nor
    // a log sees it (`crate::server_admin`).
    let given = usecases::take_server_password(&mut params);
    // The method's access, then the agent token: the user's permission is rejected first, the token
    // level after it. An agent, however, is rejected before a server administrator password is
    // checked (no attempt at that password comes from an agent). The call's key carries the params
    // it checked; the handler takes them from the proof.
    let key = if m.ext().access.by_password(given.as_deref()) {
        crate::auth_agents::authorize(who, m)
            .and_then(|()| crate::access::check(&ctx, m, params, given.as_deref(), checked))
    } else {
        crate::access::check(&ctx, m, params, given.as_deref(), checked)
            .and_then(|k| crate::auth_agents::authorize(who, m).map(|()| k))
    };
    let granted = match key {
        Ok(key) => usecases::Granted::from_key(key),
        Err(e) => {
            tracing::info!(method = m.name(), code = e.code(), "помилка RPC");
            return rpc_kit::answer(id, Err(e.to_wire()));
        }
    };
    // What the access granted the call (the server administrator's password) enters the context
    // only from the proof.
    ctx.admit_proof(&granted);
    // The proof's single call: the handler gets the params the access checked.
    let result = granted.run(|_inside, call| call.invoke(&mut ctx));
    if result.is_ok() && m.ext().after == Some(After::ForgetLiveTokens) {
        sv.auth.token_life_changed();
    }
    match result {
        Ok(value) => {
            h.shutdown |= shutdown_of(m, ctx.shutdown_requested);
            if let Some(job) = ctx.deferred {
                h.deferred.push((id.clone(), job));
            }
            rpc_kit::answer(id, Ok(for_whom(sv, m, who, value)))
        }
        Err(e) => {
            tracing::info!(method = m.name(), code = e.code(), "помилка RPC");
            rpc_kit::answer(id, Err(e.to_wire()))
        }
    }
}

/// The response `value` of `m` as the caller `who` gets it: an agent token (stored or delegated)
/// gets it without the fields of the `HiddenFromAgents` row of the table; a person gets it
/// unchanged.
fn for_whom(
    sv: &Services,
    m: &usecases::Method,
    who: Option<&SessionInfo>,
    mut value: Value,
) -> Value {
    if hides_from(sv, who) {
        features::hide(&mut value, m.ext().hidden_from_agents);
    }
    value
}

/// Whether the server stops after a call of `m` whose use case `asked` it to. Only a method on the
/// `DesktopOnly` row of the table can stop it; the flag from any other one is a build defect,
/// logged and not obeyed.
fn shutdown_of(m: &usecases::Method, asked: bool) -> bool {
    if asked && !m.ext().desktop_only {
        tracing::error!(
            method = m.name(),
            "юз-кейс без рядка DesktopOnly попросив зупинити сервер: прохання не виконано"
        );
        return false;
    }
    asked
}

/// Adds the session's database to `system.info.get` in app mode (none without a login). Its file
/// location (relative to the data directory) goes only to this computer (`here`, the same rule by
/// which `infobase.list` reports files).
fn augment_info(
    app: &App,
    sv: &Services,
    who: Option<&SessionInfo>,
    here: bool,
    result: &mut Map<String, Value>,
) {
    // The over-ledger modules that the session's database has seen and this build lacks: their data
    // is read-only (`engine::platform::modules_seen`); an empty list without a session
    // saturate: a database that cannot be read now names no absent module; opening it reports why.
    let absent = who
        .and_then(|s| {
            sv.with_base_read(app, &s.base, |conn| app.absent_modules(conn))
                // saturate: a database that cannot be read now names no absent module
                .ok()
        })
        // saturate: without a session there is no database and so no absent module
        .unwrap_or_default();
    result.insert("absentModules".into(), json!(absent));
    // The database of the session, one row of the catalog
    // saturate: without the catalog of databases (one database) or its row, no database is named.
    let entry = who.and_then(|s| sv.bases().ok().and_then(|f| f.entry(&s.base).ok()));
    let entry = entry.as_ref();
    let schema = entry.and_then(|e| e.schema_version.clone());
    result.insert("baseId".into(), json!(entry.map(|e| &e.id)));
    result.insert("baseName".into(), json!(entry.map(|e| &e.name)));
    let file = entry.filter(|_| here).map(|e| &e.file);
    result.insert("dataDirRelativePath".into(), json!(file));
    // The engine reports the path it was built with; in the app mode there is none to show.
    result.insert("dbPath".into(), json!(file));
    result.insert("schemaVersion".into(), json!(schema));
}

/// The `system.info.get` fields about the operator's machine: where the files are, which build
/// runs, where its releases are published. An agent token never gets them (an agent's responses go
/// to a model provider); a person gets them unchanged.
pub const OF_THE_MACHINE: &[&str] = &["build", "releasesUrl", "dbPath", "dataDirRelativePath"];

/// Adds to `system.info.get` in every mode: the program version and build, the format epoch of its
/// data, the build's page for new versions (shown in the client's «Про програму»; `null` in the
/// open build, which names none, `crate::releases_url`), whether this server takes problem reports
/// (`bugReports`: it has the outbox, `bug_report::github`) and the public issues page the client
/// opens instead when it does not (`issuesUrl`, `crate::issues_url`).
fn augment_program(
    result: &mut Map<String, Value>,
    bug_reports: Option<&crate::bug_report::Reporter>,
) {
    result.insert("appVersion".into(), json!(env!("CARGO_PKG_VERSION")));
    result.insert("build".into(), json!(crate::BUILD));
    result.insert("formatEpoch".into(), json!(store::FORMAT_EPOCH));
    result.insert("releasesUrl".into(), json!(crate::releases_url()));
    result.insert("bugReports".into(), json!(bug_reports.is_some()));
    // Where reports go: `RELAY` is the site's backend (the dialog asks before it sends database
    // data), `GITHUB` is a team server, `null` is nowhere.
    result.insert(
        "bugReportsVia".into(),
        json!(bug_reports.map(|r| r.delivery().code())),
    );
    result.insert("bugReportEmail".into(), json!(crate::bug_report_email()));
    result.insert("issuesUrl".into(), json!(crate::issues_url()));
}

fn log_error(method: &str, id: Option<&Value>, response: Option<&Value>) {
    if let Some(code) = response.and_then(|r| r["error"]["code"].as_i64()) {
        let id = id.map_or_else(|| "null".to_string(), Value::to_string);
        tracing::info!(method, code, id, "помилка RPC");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::usecase::Effect;

    /// A call's route and class are properties of its method's type. The «Потребує уваги» signals,
    /// light and heavy, read what is ready first (`FastOrComputes`: the first phase is interactive,
    /// and the server computes a unit in a second phase only when it must); a print (a read with
    /// `Receipt::File`) runs on a reader; a command goes to the writer.
    #[test]
    fn the_signals_are_interactive_first() {
        let app = crate::build_app_of(&edition_community::EDITION, Some(":memory:")).expect("app");
        let signals = app.rpc_method("review.signal.list").expect("the method");
        let org = engine::kernel::Id::new();
        let class = |params: Value| signals.ext().class_of_call(&app, &params);
        assert_eq!(
            class(json!({"org": org, "section": "sales", "cost": "LIGHT"})),
            ReadClass::Fast
        );
        assert_eq!(
            class(json!({"org": org, "section": "sales"})),
            ReadClass::Fast
        );
        for (method, route) in [
            ("review.signal.list", Route::Read),
            ("print.document", Route::Read),
            ("doc.get", Route::Read),
            ("doc.save", Route::Write),
        ] {
            assert_eq!(
                route_of(&app, usecases::Methods::PROGRAM, method, false).0,
                route,
                "{method}"
            );
        }
    }

    /// A print is a read with a receipt (`Receipt::File`) and runs on a reader. If the export
    /// contains personal data, it is recorded by a short write after the lease, before the response
    /// is given; a print without personal data never reaches the writer.
    #[test]
    fn an_export_of_personal_data_is_recorded_after_the_read() {
        let app = crate::build_app_of(&edition_community::EDITION, Some(":memory:")).expect("app");
        let conn = app.open_in_memory().expect("db");
        let state = crate::AppState::new(app, conn);
        let (app, sv) = (state.app(), state.services());
        let caller = Caller::local();
        let call = |method: &str, params: Value| -> (Value, usize) {
            let text = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
            let mut h = handle_message_as(app, sv, &text.to_string(), &caller);
            let later = h.answers.len();
            h.complete_answers(app, sv);
            let response = h.output.response.expect("a response");
            assert!(response.get("error").is_none(), "{method}: {response:#}");
            (response["result"].clone(), later)
        };
        let org = call(
            "catalog.save",
            json!({"type": "organization", "item": {"name": "ТОВ «Вивантаження»", "data": {
                "edrpou": "14360570", "vatPayer": false, "taxSystem": "GENERAL"}}}),
        )
        .0["id"]
            .clone();
        let exports = || {
            call(
                "audit.operation.list",
                json!({"kinds": ["PERSONAL_EXPORT"]}),
            )
            .0["items"]
                .as_array()
                .map_or(0, Vec::len)
        };
        assert_eq!(
            route_of(app, usecases::Methods::PROGRAM, "print.reportXlsx", false).0,
            Route::Read
        );
        let params = json!({"org": org, "from": "2026-10-01", "to": "2026-10-31"});
        // The payroll sheet contains personal data: one record, deferred until after the read.
        let (file, later) = call(
            "print.reportXlsx",
            json!({"code": "payroll.sheet", "params": params}),
        );
        assert!(file["base64"].is_string(), "{file}");
        assert_eq!(
            later, 1,
            "the record of the export waits for the end of the read"
        );
        assert_eq!(exports(), 1);
        // The trial balance contains none: no record, nothing left for the writer.
        let (_, later) = call(
            "print.reportXlsx",
            json!({"code": "trial_balance", "params": params}),
        );
        assert_eq!(later, 0);
        assert_eq!(exports(), 1);
    }

    /// The answer for a document saved under the message's write lease is deferred until after the
    /// lease: the dispatcher responds with the engine's stand-in and keeps the pending answer in
    /// [`Handled::answers`]; once the lease is given back, [`Handled::complete_answers`] puts the
    /// whole document for the form into the response. Without this step the answer would be built
    /// under the lease: `answers` would be empty and the representation inside the write.
    #[test]
    fn a_document_answer_is_completed_after_the_write_lease() {
        let app = crate::build_app_of(&edition_community::EDITION, Some(":memory:")).expect("app");
        let conn = app.open_in_memory().expect("db");
        let state = crate::AppState::new(app, conn);
        let (app, sv) = (state.app(), state.services());
        let caller = Caller::local();
        let call = |method: &str, params: Value| -> Value {
            let text = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
            let mut h = handle_message_as(app, sv, &text.to_string(), &caller);
            h.complete_answers(app, sv);
            let response = h.output.response.expect("a response");
            assert!(response.get("error").is_none(), "{method}: {response:#}");
            response["result"].clone()
        };
        let org = call(
            "catalog.save",
            json!({"type": "organization", "item": {"name": "ТОВ «Відповідь»", "data": {
                "edrpou": "14360570", "vatPayer": false, "taxSystem": "GENERAL"}}}),
        )["id"]
            .clone();
        let landlord = call(
            "catalog.save",
            json!({"type": "counterparty", "item": {"name": "ТОВ «Орендодавець»",
                   "data": {"kind": "LEGAL", "edrpou": "43000009"}}}),
        )["id"]
            .clone();
        let doc = json!({"type": "manual_operation", "org": org, "date": "2026-03-20", "header": {},
            "comment": "Відповідь після зняття оренди",
            "tables": {"entries": [{"dr": "92", "cr": "685", "crSub1": landlord, "amount": "10.00"}]}});
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        let lease = rt
            .block_on(
                sv.pool
                    .lease(crate::auth::SINGLE_BASE, crate::pool::Route::Write),
            )
            .expect("the write lease");
        let text = json!({"jsonrpc": "2.0", "id": 7, "method": "doc.save",
            "params": {"doc": doc, "post": true}})
        .to_string();
        let mut h = {
            let _held = crate::pool::enter(Some(lease), crate::pool::Route::Write);
            let presented = Presented::of(sv, &caller);
            handle_parsed_as(app, sv, parse(&text), &caller, &presented)
        };
        let stand_in = h.output.response.clone().expect("a response");
        assert_eq!(
            h.answers.len(),
            1,
            "the answer waits for the end of the lease: {stand_in:#}"
        );
        assert!(
            // `doc.save` is a command: its receipt waits for `respond` on a reader
            stand_in["result"].get("$receipt").is_some(),
            "{stand_in:#}"
        );
        h.complete_answers(app, sv);
        assert!(h.answers.is_empty());
        let response = h.output.response.expect("a response");
        assert_eq!(response["id"], 7, "{response:#}");
        let saved = &response["result"];
        assert!(saved.get("$receipt").is_none(), "{response:#}");
        assert_eq!(saved["status"], "POSTED", "{response:#}");
        assert!(
            saved["typeLabel"].as_str().is_some_and(|t| !t.is_empty()),
            "{response:#}"
        );
        assert!(saved.get("availableActions").is_some(), "{response:#}");
    }

    /// The error of a call with a secret param never shows the value, matched by param path: the
    /// field's message quotes only the field name, whatever the value; the value's text elsewhere
    /// in the error, quoted or whole, is `***`; the result and a response without secrets are not
    /// touched.
    #[test]
    fn the_error_of_a_call_never_shows_its_secret_params() {
        let hidden = |value: Value| {
            let request = rpc_kit::Message::from_value(
                json!({"jsonrpc": "2.0", "id": 1, "method": "auth.login", "params": {"password": value}}),
            )
            .unwrap();
            let rpc_kit::Item::Request(r) = &request.items()[0] else {
                panic!("a request");
            };
            let app = crate::build_app_of(&crate::Edition::BARE, Some(":memory:")).expect("app");
            let conn = app.open_in_memory().expect("db");
            let state = crate::AppState::new(app, conn);
            secret_values(state.app(), state.services(), r)
        };
        // A string, a string with leading and trailing spaces, a number, an object: a message
        // quotes each as its own text, and the field's message quotes none of them.
        for (value, quoted) in [
            (json!("вигаданий-пароль"), "вигаданий-пароль".to_string()),
            (
                json!("  вигаданий-пароль  "),
                "вигаданий-пароль".to_string(),
            ),
            (json!(123_456_789), "123456789".to_string()),
            (
                json!({"a": "вигаданий-пароль"}),
                json!({"a": "вигаданий-пароль"}).to_string(),
            ),
        ] {
            let h = hidden(value.clone());
            assert_eq!(h.paths, ["password"]);
            let own = format!("Поле «Пароль»: недопустиме значення «{quoted}» (допустимі: «a»)");
            let mut error = json!({"jsonrpc": "2.0", "id": 1, "error": {"code": 1001,
                "message": own,
                "data": {"messages": [{"field": "password", "message": own},
                                      {"field": "x", "message": format!("«{quoted}» — ні")},
                                      {"field": "y", "value": quoted}]}}});
            hide_secrets(&mut error, &h);
            let text = error.to_string();
            assert!(!text.contains("вигаданий-пароль"), "{value}: {text}");
            assert!(!text.contains("123456789"), "{value}: {text}");
            assert_eq!(
                error["error"]["data"]["messages"][0]["message"],
                "Поле «Пароль»: недопустиме значення «***» (допустимі: «***»)",
                "{value}"
            );
            assert_eq!(
                error["error"]["message"],
                error["error"]["data"]["messages"][0]["message"]
            );
            assert_eq!(
                error["error"]["data"]["messages"][1]["message"],
                "«***» — ні"
            );
            assert_eq!(error["error"]["data"]["messages"][2]["value"], "***");
            // A result keeps what it has.
            let mut result =
                json!({"jsonrpc": "2.0", "id": 1, "result": {"name": "вигаданий-пароль"}});
            let before = result.clone();
            hide_secrets(&mut result, &h);
            assert_eq!(result, before);
        }
        // A field in a list of objects is the path without its indexes.
        let h = Hidden {
            paths: vec!["rows.password".into()],
            texts: Vec::new(),
        };
        let mut error = json!({"error": {"message": "x", "data": {"messages": [
            {"field": "rows[2].password", "message": "Рядок 3: «Пароль» — «щось»"}]}}});
        hide_secrets(&mut error, &h);
        assert_eq!(
            error["error"]["data"]["messages"][0]["message"],
            "Рядок 3: «Пароль» — «***»"
        );
        // With nothing to hide, nothing changes.
        let mut plain = json!({"error": {"message": "«x»"}});
        hide_secrets(&mut plain, &Hidden::default());
        assert_eq!(plain["error"]["message"], "«x»");
    }

    /// When a call's thread fails, each request with an `id` gets −32603 `INTERNAL` with its own
    /// `id`, a notification gets nothing, and what the envelope rejects gets its own answer; a
    /// message the thread could not even read gets one error with `id: null`.
    #[test]
    fn a_failed_thread_answers_each_request_with_its_id() {
        let app = crate::build_app_of(&crate::Edition::BARE, Some(":memory:")).expect("app");
        let conn = app.open_in_memory().expect("db");
        let state = crate::AppState::new(app, conn);
        let (app, sv) = (state.app(), state.services());
        let internal = |id: Value| json!({"jsonrpc": "2.0", "error": {"code": -32603, "message": "Внутрішня помилка: потік упав", "data": {"kind": "INTERNAL"}}, "id": id});
        let one = parse(r#"{"jsonrpc":"2.0","method":"system.info.get","id":"a"}"#);
        assert_eq!(
            Fallback::of(app, sv, one.as_ref())
                .internal("потік упав")
                .response,
            Some(internal(json!("a")))
        );
        let batch = parse(
            r#"[{"jsonrpc":"2.0","method":"system.info.get","id":1},
                {"jsonrpc":"2.0","method":"system.info.get"},
                7,
                {"jsonrpc":"2.0","method":"nope.x","params":[1],"id":2},
                {"jsonrpc":"2.0","method":"system.info.get","params":[1],"id":3}]"#,
        );
        let out = Fallback::of(app, sv, batch.as_ref()).internal("потік упав");
        assert_eq!(
            out.response,
            Some(json!([
                internal(json!(1)),
                {"jsonrpc": "2.0", "error": {"code": -32600, "message": "Некоректний запит JSON-RPC"}, "id": null},
                {"jsonrpc": "2.0", "error": {"code": -32601, "message": "Метод «nope.x» не знайдено", "data": {"kind": "METHOD_NOT_FOUND"}}, "id": 2},
                {"jsonrpc": "2.0", "error": {"code": -32602, "message": "Некоректні параметри: параметри мають бути об'єктом з іменованими полями", "data": {"kind": "INVALID_PARAMS"}}, "id": 3},
            ]))
        );
        assert!(out.changes.is_empty());
        let notifications = parse(r#"[{"jsonrpc":"2.0","method":"system.info.get"}]"#);
        assert_eq!(
            Fallback::of(app, sv, notifications.as_ref())
                .internal("x")
                .response,
            None
        );
        // The parsing thread failed, so nothing is known about the message.
        let unread: Parsed = Err(WireError::internal("потік упав"));
        assert_eq!(
            Fallback::of(app, sv, unread.as_ref())
                .internal("x")
                .response,
            Some(internal(json!(null)))
        );
        // The same lookup as for a call: a message rejected as a whole answers the envelope's
        // rejections the same way.
        let refused = refused(
            app,
            sv,
            batch.as_ref(),
            &Error::busy(engine::error::BusyKind::Busy),
        );
        let items = refused.response.expect("answers");
        assert_eq!(items[0]["error"]["code"], 1009);
        assert_eq!(items[2]["error"]["code"], -32601);
        assert_eq!(items[3]["error"]["code"], -32602);
    }

    /// `ledgerd serve --db` with one database and Анна logged in (with a password): the state and
    /// her token.
    fn served_with_anna() -> (crate::AppState, String) {
        let app = crate::build_app_of(&crate::Edition::BARE, Some(":memory:")).expect("app");
        let conn = app.open_in_memory().expect("db");
        let state = crate::AppState::new(app, conn);
        let token = logged_in(&state, "Анна Коваль", None);
        (state, token)
    }

    /// Logs in a new user of the single database (`roles`: `None` for «Адміністратор») and returns
    /// her token.
    fn logged_in(state: &crate::AppState, name: &str, roles: Option<Vec<String>>) -> String {
        let roles = roles.unwrap_or_else(|| vec!["administrator".into()]);
        let params = json!({"name": name, "password": "пароль-анни-1", "roles": roles});
        let made = state.dispatch_blocking(
            &json!({"jsonrpc": "2.0", "id": 1, "method": "user.create", "params": params})
                .to_string(),
            &Caller::local(),
        );
        let id = made.response.expect("answer")["result"]["id"]
            .as_str()
            .expect("a user")
            .to_string();
        let login = state.dispatch_blocking(
            &json!({"jsonrpc": "2.0", "id": 1, "method": "auth.login",
                    "params": {"baseId": SINGLE_BASE, "userId": id, "password": "пароль-анни-1"}})
            .to_string(),
            &Caller::local(),
        );
        login.response.expect("answer")["result"]["token"]
            .as_str()
            .unwrap_or_else(|| panic!("a login"))
            .to_string()
    }

    fn call_as(state: &crate::AppState, token: &str, method: &str, params: Value) -> Value {
        state
            .dispatch_blocking(
                &json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string(),
                &Caller {
                    token: Some(token.to_string()),
                    ..Caller::local()
                },
            )
            .response
            .expect("an answer")
    }

    fn delegated(state: &crate::AppState, token: &str, access: &str) -> String {
        call_as(
            state,
            token,
            "session.agentToken.create",
            json!({"access": access, "label": "helper"}),
        )["result"]["token"]
            .as_str()
            .unwrap_or_else(|| panic!("a delegated token"))
            .to_string()
    }

    /// What [`plan_probe`] returns: the tokens with their levels, the user's session, the method
    /// names.
    type PlanProbe = (
        Vec<(Presented, Option<TokenAccess>)>,
        Presented,
        Vec<String>,
    );

    /// The tokens of Анна as the plan sees them, with their levels: a delegated `READ`, a delegated
    /// `WRITE`, a stored `READ` whose level was read from its row, and the same one unread. Also
    /// her own session and the names of every method in both registries plus a made-up one.
    fn plan_probe(state: &crate::AppState, anna: &str) -> PlanProbe {
        let (app, sv) = (state.app(), state.services());
        let read = delegated(state, anna, "READ");
        let write = delegated(state, anna, "WRITE");
        let stored = call_as(
            state,
            anna,
            "user.agentToken.create",
            json!({"label": "тест", "access": "READ"}),
        )["result"]["token"]
            .as_str()
            .unwrap_or_else(|| panic!("a stored token"))
            .to_string();
        let caller_of = |t: &str| Caller {
            token: Some(t.to_string()),
            ..Caller::local()
        };
        let presented = |t: &str| Presented::of(sv, &caller_of(t));
        // The stored token as a writing message's plan sees it, with its level read from its row;
        // and unread, as a read-only message leaves it.
        let stored_read = with_stored_level(app, sv, &caller_of(&stored), presented(&stored));
        let tokens = vec![
            (presented(&read), Some(TokenAccess::Read)),
            (presented(&write), Some(TokenAccess::Write)),
            (stored_read, Some(TokenAccess::Read)),
            (presented(&stored), None),
        ];
        let mut names: Vec<String> = app.rpc_methods().map(|m| m.name().to_string()).collect();
        names.extend(usecases::methods().map(|m| m.name().to_string()));
        names.push("made.up".into());
        (tokens, presented(anna), names)
    }

    /// With `dryRun: true`, a `READ` token is let through only for a dry run of a method on the
    /// closed list (`x-dryRun: READ`), which then keeps its own route, the write queue, like any
    /// dry run; every other route is the same as without `dryRun`. A `dryRun` other than the
    /// boolean `true` is no dry run.
    #[test]
    fn a_dry_run_of_reading_is_a_write_of_the_plan_only_for_the_closed_list() {
        use engine::platform::api::access::engine_method;
        use engine::usecase::{AgentPolicy, Effect};
        let (state, anna) = served_with_anna();
        let (app, sv) = (state.app(), state.services());
        let (tokens, person, names) = plan_probe(&state, &anna);
        let mut open_to_reading = Vec::new();
        for name in &names {
            let (own, _) = route_of(app, usecases::Methods::PROGRAM, name, sv.is_app_mode());
            let message = parse(
                &json!({"jsonrpc": "2.0", "id": 1, "method": name, "params": {"dryRun": true}})
                    .to_string(),
            );
            let route = |p: &Presented| plan(app, sv, message.as_ref(), p).route;
            assert_eq!(route(&person), own, "{name}: a person, dryRun");
            let found = usecases::Methods::PROGRAM
                .find(app, name, sv.is_app_mode())
                .map(|m| (m.ext().effect, m.ext().agent, false))
                .or_else(|| {
                    engine_method(app, name).map(|(effect, agent)| {
                        let marked = app
                            .rpc_method(name)
                            .is_some_and(|m| m.ext().read_token_dry_run());
                        (effect, agent, marked)
                    })
                });
            for (p, level) in &tokens {
                let refused = match found {
                    None => true,
                    Some((effect, agent, marked)) => {
                        agent == AgentPolicy::Never
                            || matches!(effect, Effect::Access | Effect::Admin | Effect::External)
                            || (*level == Some(TokenAccess::Read)
                                && effect != Effect::None
                                && !(marked && matches!(effect, Effect::Data | Effect::Ledger)))
                    }
                };
                let expected = if refused { Route::Read } else { own };
                assert_eq!(route(p), expected, "{name} {level:?} dryRun");
                if *level == Some(TokenAccess::Read)
                    && !refused
                    && found.is_some_and(|(effect, ..)| effect != Effect::None)
                {
                    assert_eq!(
                        route(p),
                        Route::Write,
                        "{name}: a dry run waits for the queue"
                    );
                    open_to_reading.push(name.clone());
                }
            }
        }
        open_to_reading.sort();
        open_to_reading.dedup();
        assert_eq!(open_to_reading, ["doc.post", "doc.save"]);
        // A `dryRun` other than the boolean `true` is no dry run: a `READ` token is rejected as
        // without it.
        for value in [json!(false), json!("true"), json!(1)] {
            let message = parse(
                &json!({"jsonrpc": "2.0", "id": 1, "method": "doc.save",
                        "params": {"dryRun": value}})
                .to_string(),
            );
            assert_eq!(
                plan(app, sv, message.as_ref(), &tokens[0].0).route,
                Route::Read,
                "{value}"
            );
        }
    }

    /// For every method of both registries and a made-up one, under a delegated `READ`, a delegated
    /// `WRITE` and a stored token, the plan's route is a read exactly when the method reads or the
    /// token is rejected for it: a method in no registry, `AgentPolicy::Never`, `ADMIN` /
    /// `EXTERNAL`, `READ` on a write (for the delegated token, and for the stored one once its row
    /// has given the level: the equivalence is then exact) or an unknown param. A person's route is
    /// the method's own.
    #[test]
    fn a_refusal_of_the_token_never_waits_for_the_write_queue() {
        use engine::platform::api::access::engine_method;
        use engine::usecase::{AgentPolicy, Effect};
        let (state, anna) = served_with_anna();
        let (app, sv) = (state.app(), state.services());
        let (tokens, person, names) = plan_probe(&state, &anna);
        assert!(matches!(tokens[0].0, Presented::Delegated { .. }));
        assert!(tokens[0].0.refusal().is_none());
        assert!(matches!(
            tokens[2].0,
            Presented::Stored {
                level: Some(TokenAccess::Read),
                ..
            }
        ));
        assert!(matches!(tokens[3].0, Presented::Stored { level: None, .. }));
        let mut refused_writes = 0;
        for name in &names {
            let (own, _) = route_of(app, usecases::Methods::PROGRAM, name, sv.is_app_mode());
            let message = parse(
                &json!({"jsonrpc": "2.0", "id": 1, "method": name, "params": {}}).to_string(),
            );
            let route = |p: &Presented| plan(app, sv, message.as_ref(), p).route;
            assert_eq!(route(&person), own, "{name}: a person");
            // What the dispatcher answers an agent, read from the description of the method.
            let found = usecases::Methods::PROGRAM
                .find(app, name, sv.is_app_mode())
                .map(|m| (m.ext().effect, m.ext().agent))
                .or_else(|| engine_method(app, name));
            for (p, level) in &tokens {
                let refused = match found {
                    None => true,
                    Some((effect, agent)) => {
                        agent == AgentPolicy::Never
                            || matches!(effect, Effect::Access | Effect::Admin | Effect::External)
                            || (*level == Some(TokenAccess::Read) && effect != Effect::None)
                    }
                };
                let expected = if refused { Route::Read } else { own };
                assert_eq!(route(p), expected, "{name} {level:?}");
                if refused && own != Route::Read {
                    refused_writes += 1;
                }
            }
        }
        assert!(refused_writes > 100, "{refused_writes}");
        // An unknown param: every agent token is rejected, whatever its level.
        let bogus = parse(
            &json!({"jsonrpc": "2.0", "id": 1, "method": "catalog.save", "params": {"bogus": 1}})
                .to_string(),
        );
        for (p, _) in &tokens {
            assert_eq!(plan(app, sv, bogus.as_ref(), p).route, Route::Read);
        }
        assert_eq!(plan(app, sv, bogus.as_ref(), &person).route, Route::Write);
        // A batch is a write when one write of it is not refused.
        let batch = parse(
            &json!([
                {"jsonrpc": "2.0", "id": 1, "method": "catalog.save", "params": {"type": "x"}},
                {"jsonrpc": "2.0", "id": 2, "method": "user.create", "params": {}}
            ])
            .to_string(),
        );
        assert_eq!(
            plan(app, sv, batch.as_ref(), &tokens[0].0).route,
            Route::Read
        );
        assert_eq!(
            plan(app, sv, batch.as_ref(), &tokens[1].0).route,
            Route::Write
        );
        // A writing batch never holds the writer across all its elements; a read-only batch holds
        // one read connection for all of them, not one per request
        let saves = parse(
            &json!([
                {"jsonrpc": "2.0", "id": 1, "method": "catalog.save", "params": {"type": "x"}},
                {"jsonrpc": "2.0", "id": 2, "method": "catalog.save", "params": {"type": "y"}}
            ])
            .to_string(),
        );
        let (read, write) = (
            plan(app, sv, saves.as_ref(), &tokens[0].0),
            plan(app, sv, saves.as_ref(), &tokens[1].0),
        );
        assert_eq!(
            (read.route, read.writes, read.lease),
            (Route::Read, 0, true)
        );
        assert_eq!(
            (write.route, write.writes, write.lease),
            (Route::Write, 2, false)
        );
    }

    /// Whom the trial run limits apply to and what they count. A delegated token is keyed by the
    /// login session it names (two tokens of one session share one key, with its user and label for
    /// the log), a stored token by its id (read-only unless its level is known to be `WRITE`, also
    /// when its row was not read before the plan: the strict side); a person and no token are not
    /// limited. Every trial run counts (a dry run, a trial method); a read and a write without
    /// `dryRun` count nothing. The key holds no token secret. Trial run messages run one at a time:
    /// while one's ticket lives, the next gets 1009; exceeding the count gives 1009 too.
    #[test]
    fn the_bounds_of_the_trial_runs_are_of_the_session_of_a_key() {
        let (state, anna) = served_with_anna();
        let (app, sv) = (state.app(), state.services());
        let caller_of = |t: &str| Caller {
            token: Some(t.to_string()),
            ..Caller::local()
        };
        let owner = |t: &str| dry_run_owner(&Presented::of(sv, &caller_of(t)), &caller_of(t));
        let read = delegated(&state, &anna, "READ");
        let again = call_as(
            &state,
            &anna,
            "session.agentToken.create",
            json!({"access": "READ", "label": "helper", "ttlSeconds": 120}),
        )["result"]["token"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_ne!(read, again);
        let session = owner(&read).unwrap_or_else(|| panic!("an owner"));
        assert_eq!(session.base, SINGLE_BASE);
        assert!(session.key.starts_with("delegated/"), "{session:?}");
        assert_eq!(session.label.as_deref(), Some("helper"));
        assert!(session.user.is_some());
        assert!(session.reading);
        assert_eq!(owner(&again), Some(session.clone()), "one session");
        let writing =
            owner(&delegated(&state, &anna, "WRITE")).unwrap_or_else(|| panic!("an owner"));
        assert!(!writing.reading);
        // A write token of the same login session shares the session's count: an agent does not get
        // a second budget by asking for the other level.
        assert_eq!(writing.key, session.key, "one session, one count");
        assert_eq!(owner(&anna), None, "a person");
        let stored = call_as(
            &state,
            &anna,
            "user.agentToken.create",
            json!({"label": "тест", "access": "READ"}),
        )["result"]["token"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let (id, secret) = engine::users::parse_agent_token(&stored).unwrap_or_default();
        let unread = owner(&stored).unwrap_or_else(|| panic!("an owner of an unread level"));
        assert_eq!(unread.key, format!("stored/{id}"));
        assert!(!unread.key.contains(secret), "no secret in the key");
        let write_level = Presented::Stored {
            base: SINGLE_BASE.into(),
            level: Some(TokenAccess::Write),
        };
        assert!(
            dry_run_owner(&write_level, &caller_of(&stored)).is_some_and(|o| !o.reading),
            "a stored token of writing"
        );
        assert_eq!(dry_run_owner(&Presented::Absent, &Caller::local()), None);
        takes_the_trial_runs(app, sv, &read, &anna);
    }

    /// The second half of [`the_bounds_of_the_trial_runs_are_of_the_session_of_a_key`]: what a
    /// message from the read-only token `read` takes from the limits, and that the user `anna`
    /// takes nothing.
    fn takes_the_trial_runs(app: &App, sv: &Services, read: &str, anna: &str) {
        let caller_of = |t: &str| Caller {
            token: Some(t.to_string()),
            ..Caller::local()
        };
        // What is taken: a trial run (a dry run, a trial method).
        let message = parse(
            &json!({"jsonrpc": "2.0", "id": 1, "method": "doc.save", "params": {"dryRun": true}})
                .to_string(),
        );
        for other in [
            json!({"jsonrpc": "2.0", "id": 3, "method": "doc.save", "params": {}}),
            json!({"jsonrpc": "2.0", "id": 6, "method": "doc.save", "params": {"dryRun": "true"}}),
        ] {
            let m = parse(&other.to_string());
            assert!(
                limit_dry_runs(
                    app,
                    sv,
                    m.as_ref(),
                    &Presented::of(sv, &caller_of(read)),
                    &caller_of(read),
                    1
                )
                .is_ok_and(|t| t.is_none()),
                "{other}"
            );
        }
        sv.dry_runs.set_per_minute(1);
        let presented = Presented::of(sv, &caller_of(read));
        let limit = || limit_dry_runs(app, sv, message.as_ref(), &presented, &caller_of(read), 1);
        let ticket = limit()
            .unwrap_or_else(|e| panic!("{e:?}"))
            .unwrap_or_else(|| panic!("a ticket"));
        // one at a time
        let e = limit().err().unwrap_or_else(|| panic!("one at a time"));
        assert_eq!(e.code(), 1009);
        assert!(e.message().contains("ще виконується"), "{}", e.message());
        drop(ticket);
        // The message's single dry run uses up the count of 1.
        let e = limit()
            .err()
            .unwrap_or_else(|| panic!("the bound of 1 is taken"));
        assert_eq!(e.code(), 1009);
        assert!(
            e.message().contains("не більше 1 за хвилину"),
            "{}",
            e.message()
        );
        // A person's message is never bounded.
        let person = Presented::of(sv, &caller_of(anna));
        assert!(
            limit_dry_runs(app, sv, message.as_ref(), &person, &caller_of(anna), 1)
                .is_ok_and(|t| t.is_none())
        );
        // A trial method is a trial run too: the bound of 1 of the key is taken.
        let trial = parse(
            &json!({"jsonrpc": "2.0", "id": 1, "method": "closing.month.preview", "params": {}})
                .to_string(),
        );
        assert!(
            limit_dry_runs(app, sv, trial.as_ref(), &presented, &caller_of(read), 1).is_err(),
            "counted"
        );
        // a read: nothing taken
        let reads = parse(
            &json!({"jsonrpc": "2.0", "id": 1, "method": "doc.list", "params": {}}).to_string(),
        );
        assert!(
            limit_dry_runs(app, sv, reads.as_ref(), &presented, &caller_of(read), 1)
                .is_ok_and(|t| t.is_none())
        );
    }

    /// A read-only token's dry run must be a message by itself: next to another dry run or a read
    /// it is 1001 on `dryRun`, before any counting; alone it passes.
    #[test]
    fn a_dry_run_of_reading_is_a_message_of_its_own() {
        let (state, anna) = served_with_anna();
        let (app, sv) = (state.app(), state.services());
        let read = delegated(&state, &anna, "READ");
        let caller_of = |t: &str| Caller {
            token: Some(t.to_string()),
            ..Caller::local()
        };
        let presented = Presented::of(sv, &caller_of(&read));
        let dry =
            json!({"jsonrpc": "2.0", "id": 1, "method": "doc.save", "params": {"dryRun": true}});
        for beside in [
            json!({"jsonrpc": "2.0", "id": 7, "method": "doc.post", "params": {"dryRun": true}}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "doc.list", "params": {}}),
        ] {
            let batch = parse(&json!([dry, beside]).to_string());
            let e = limit_dry_runs(app, sv, batch.as_ref(), &presented, &caller_of(&read), 1)
                .err()
                .unwrap_or_else(|| panic!("not alone: {beside}"));
            assert_eq!(e.code(), 1001);
            let wire = rpc_kit::failure(Id::null(), &e);
            let m = &wire["error"]["data"]["messages"][0];
            assert_eq!(m["field"], "dryRun", "{wire}");
            assert_eq!(m["code"], "TOO_MANY_ITEMS", "{wire}");
            assert!(
                m["message"]
                    .as_str()
                    .is_some_and(|t| t.contains("надсилають окремим запитом") && t.contains("їх 2")),
                "{wire}"
            );
        }
        let alone = parse(&dry.to_string());
        assert!(
            limit_dry_runs(app, sv, alone.as_ref(), &presented, &caller_of(&read), 1)
                .is_ok_and(|t| t.is_some())
        );
    }

    /// Only a method of the row `DesktopOnly` (`server.shutdown`) stops the
    /// server; the flag set by any other use case is not obeyed.
    #[test]
    fn only_a_method_of_the_desktop_stops_the_server() {
        let mut stops = Vec::new();
        for m in usecases::methods() {
            if shutdown_of(m, true) {
                stops.push(m.name());
            }
            assert!(!shutdown_of(m, false), "{}", m.name());
        }
        // The `DesktopOnly` rows: the person at this computer; only `server.shutdown` among them
        // asks to stop.
        assert_eq!(
            stops,
            [
                "server.shutdown",
                "server.consent.set",
                "server.updateCheck.set"
            ]
        );
    }

    /// The paths that are not a whole request. `resolve_caller`, the path of the channel's
    /// `ServerGate::open`, rejects a token whose claim was changed without a new tag before opening
    /// any database. `Ctx::with_base` runs step 1 again under the database mutex (rights that
    /// changed between the dispatcher's check and the use case give `ACCESS_CHANGED`), and a
    /// `Delegated` grant without its checked claim is rejected there, not let through.
    #[test]
    fn every_way_to_a_session_checks_the_seal() {
        let (state, anna) = served_with_anna();
        let (app, sv) = (state.app(), state.services());
        let roles = call_as(&state, &anna, "access.role.list", json!({}));
        let role: String = roles["result"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|r| r["code"].as_str().map(str::to_string))
            .find(|c| c != "administrator")
            .unwrap_or_else(|| panic!("a role but the administrator: {roles}"));
        let oleg = logged_in(&state, "Олег Петренко", Some(vec![role]));
        let t = delegated(&state, &oleg, "READ");
        let (base, rest) = t.split_once('.').unwrap_or_default();
        let mut p = rest.split('~');
        let (_, kid, payload, tag) = (p.next(), p.next(), p.next(), p.next());
        use base64::Engine as _;
        let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let mut env: Value =
            serde_json::from_slice(&b64.decode(payload.unwrap_or_default()).unwrap_or_default())
                .unwrap_or_default();
        env["v"]["a"] = json!("WRITE");
        let forged = format!(
            "{base}.agd_v2~{}~{}~{}",
            kid.unwrap_or_default(),
            b64.encode(env.to_string()),
            tag.unwrap_or_default()
        );
        let as_caller = |t: &str| Caller {
            token: Some(t.to_string()),
            ..Caller::local()
        };
        let before = sv.pool.acquisitions();
        let e = resolve_caller(app, sv, &as_caller(&forged), true).unwrap_err();
        assert_eq!(e.code(), 1007);
        assert_eq!(sv.pool.acquisitions(), before, "no base for a forged seal");
        // The real token through `Ctx::with_base`, the rights changed in between.
        let caller = as_caller(&t);
        let presented = Presented::of(sv, &caller);
        let info = resolve_caller(app, sv, &caller, false)
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_else(|| panic!("a session"));
        assert!(info.delegation.is_some());
        let d = Dispatch {
            app,
            sv,
            caller: &caller,
            presented: &presented,
            _sealed: (),
        };
        let ctx = Ctx::for_dispatch(&d, Some(info.clone()), false);
        assert!(ctx.with_base(SINGLE_BASE, |_| Ok(())).is_ok());
        // Other rights of Олег: the administrator.
        let me = call_as(&state, &oleg, "auth.status.get", json!({}));
        let id = me["result"]["session"]["user"]["id"].clone();
        let set = call_as(
            &state,
            &anna,
            "access.userRoles.set",
            json!({"user": id, "roles": ["administrator"]}),
        );
        assert!(set.get("result").is_some(), "{set}");
        let e = ctx.with_base(SINGLE_BASE, |_| Ok(())).unwrap_err();
        assert_eq!(e.data()["reason"], "ACCESS_CHANGED", "{e}");
        // A grant `Delegated` without its claim: refused.
        let mut bare = info;
        bare.delegation = None;
        let ctx = Ctx::for_dispatch(&d, Some(bare), false);
        let e = ctx.with_base(SINGLE_BASE, |_| Ok(())).unwrap_err();
        assert_eq!(e.data()["kind"], "NOT_LOGGED_IN", "{e}");
    }

    /// The routing of every engine method (the route is a property of the method's type): a read
    /// connection exactly for a handler that writes nothing, not even inside a dry run
    /// (`EngineExt::runs_on_reader`: a `Query`), and never by the published `read_only`. Every
    /// other method goes to the write connection: a `Trial` (`payroll.preview`, `integrity.start`)
    /// runs write code on the trial executor, although it publishes `x-effect: NONE`. Form commands
    /// that build a draft and store nothing («Заповнити», `doc.new`, `doc.copy`, `doc.recalculate`)
    /// are queries and use a reader.
    #[test]
    fn every_method_that_may_write_goes_to_the_write_connection() {
        let app = crate::build_app_of(&edition_community::EDITION, None).expect("app");
        for m in app.rpc_methods() {
            let (route, server) = route_of(&app, usecases::Methods::PROGRAM, m.name(), true);
            assert!(!server, "{} is a method of the engine", m.name());
            let info = m.ext();
            let expected = if info.runs_on_reader() {
                Route::Read
            } else {
                Route::Write
            };
            assert_eq!(route, expected, "{}", m.name());
            // A reader never runs a handler that writes.
            if route == Route::Read {
                assert!(
                    info.read_only && info.effect == Some(Effect::None),
                    "{}",
                    m.name()
                );
            }
        }
        // Print forms read on a reader (`Receipt::File`): a personal data export is recorded by a
        // short write after the lease, before the file is handed out.
        for print in [
            "print.document",
            "print.report",
            "print.reportXlsx",
            "print.catalogItem",
        ] {
            assert_eq!(
                route_of(&app, usecases::Methods::PROGRAM, print, true).0,
                Route::Read,
                "{print}"
            );
        }
        // The drafts of a form are read on a reader, a trial writes in its dry run on the writer.
        for draft in [
            "doc.new",
            "doc.copy",
            "doc.recalculate",
            "payroll.payrollAccrual.fill",
            "retail.inventory.fill",
        ] {
            assert_eq!(
                route_of(&app, usecases::Methods::PROGRAM, draft, true).0,
                Route::Read,
                "{draft}"
            );
        }
        assert_eq!(
            route_of(&app, usecases::Methods::PROGRAM, "payroll.preview", true).0,
            Route::Write
        );
        // The presence heartbeat is a read: its mark lives in process memory, and nothing is
        // written to the database.
        assert!(app.rpc_method("presence.set").is_some());
        assert_eq!(
            route_of(&app, usecases::Methods::PROGRAM, "presence.set", true).0,
            Route::Read
        );
        // `integrity.start` writes inside its dry run: the write connection
        assert_eq!(
            route_of(&app, usecases::Methods::PROGRAM, "integrity.start", true).0,
            Route::Write
        );
        // A batch with one write is a write.
        assert_eq!(Route::Read.and(Route::Write), Route::Write);
        assert_eq!(Route::Read.and(Route::Read), Route::Read);
        // Server methods have their own flag.
        for m in usecases::methods() {
            if let (route, true) = route_of(&app, usecases::Methods::PROGRAM, m.name(), true) {
                let expected = if m.ext().read_only {
                    Route::Read
                } else {
                    Route::Write
                };
                assert_eq!(route, expected, "{}", m.name());
            }
        }
    }

    /// «без сеансу» comes from each method's access, not a list of names: the engine's schema
    /// methods (`meta.*`, `api.*`, `rpc.discover`, `system.info.get`) and the server methods that
    /// need no session, namely the first ones, those the server administrator password admits
    /// without a session (server actions, deleting or resetting a database nobody can sign in to)
    /// and a user's first password. A message with a help method waits in the help queue, even a
    /// batch that also has a server method: the help index is never built on a login turn.
    #[test]
    fn a_message_with_the_help_waits_in_the_queue_of_the_help() {
        use usecases::Queue;
        let app = crate::build_app_of(&edition_community::EDITION, None).expect("app");
        for app_mode in [true, false] {
            for (methods, queue) in [
                (&["help.search"][..], Queue::Help),
                (&["help.page.get", "help.page.list"], Queue::Help),
                (&["help.search", "auth.status.get"], Queue::Help),
                (
                    &["auth.user.list", "help.page.get", "infobase.list"],
                    Queue::Help,
                ),
                (&["auth.status.get"], Queue::Server),
                (&["auth.login", "auth.user.list"], Queue::Server),
                (&[], Queue::Server),
            ] {
                assert_eq!(
                    queue_of(&app, usecases::Methods::PROGRAM, methods, app_mode),
                    queue,
                    "{methods:?}"
                );
            }
        }
    }

    /// The login screen consists of server methods a user calls without a session. A message
    /// without a session waits in the login queue only when it has nothing else: an engine method
    /// (the API description), a problem report, a server administrator action or an invalid element
    /// sends it to the other queue.
    #[test]
    fn the_login_screen_has_a_queue_of_its_own() {
        let app = crate::build_app_of(&edition_community::EDITION, Some(":memory:")).expect("app");
        let conn = app.open_in_memory().expect("db");
        let state = crate::AppState::new(app, conn);
        let (app, sv) = (state.app(), state.services());
        // The methods that rewrite a database and forget the live tokens.
        for method in REWRITE_A_BASE {
            assert!(
                usecases::Methods::PROGRAM
                    .find(app, method, true)
                    .is_some_and(|m| !m.ext().read_only),
                "{method} is a writing method of the server"
            );
        }
        for method in LOGIN_SCREEN {
            assert!(
                usecases::Methods::PROGRAM.find(app, method, true).is_some(),
                "{method} is a method of the server"
            );
            assert!(
                is_public(app, usecases::Methods::PROGRAM, method),
                "{method} needs no session"
            );
        }
        let anonymous = Caller::local();
        let queue = |body: &str| queue_without_session(app, sv, parse(body).as_ref(), &anonymous);
        let call = |m: &str| format!(r#"{{"jsonrpc":"2.0","method":"{m}","id":1}}"#);
        // `serve --db`: the login screen methods this mode has (no `infobase.*` or `server.*`, so
        // no consent and no new version check there)
        let here: Vec<&&str> = LOGIN_SCREEN
            .iter()
            .filter(|m| {
                usecases::Methods::PROGRAM
                    .find(app, m, sv.is_app_mode())
                    .is_some()
            })
            .collect();
        assert_eq!(
            here,
            [
                &"auth.status.get",
                &"auth.user.list",
                &"auth.login",
                &"auth.password.set"
            ],
            "{here:?}"
        );
        for m in here {
            assert_eq!(queue(&call(m)), QueueWithoutSession::Login, "{m}");
        }
        assert_eq!(queue(&call("infobase.list")), QueueWithoutSession::Rest);
        assert_eq!(
            queue(&format!(
                "[{},{}]",
                call("auth.status.get"),
                call("auth.login")
            )),
            QueueWithoutSession::Login
        );
        for m in [
            "rpc.discover",
            "system.info.get",
            "meta.reports",
            "bug.report",
            "infobase.create",
            "infobase.template.list",
        ] {
            assert_eq!(queue(&call(m)), QueueWithoutSession::Rest, "{m}");
        }
        assert_eq!(
            queue(&format!(
                "[{},{}]",
                call("auth.login"),
                call("rpc.discover")
            )),
            QueueWithoutSession::Rest
        );
        assert_eq!(
            queue(&format!("[{},7]", call("auth.login"))),
            QueueWithoutSession::Rest
        );
        assert_eq!(queue("{не json"), QueueWithoutSession::Rest);
        // A token that gave no session: its requests read the database again, so they take the few
        // turns.
        let stale = Caller {
            token: Some("local.abcdef".into()),
            ..Caller::local()
        };
        assert_eq!(
            queue_without_session(app, sv, parse(&call("auth.login")).as_ref(), &stale),
            QueueWithoutSession::Rest
        );
    }

    #[test]
    fn the_methods_without_a_session_are_named_by_their_access() {
        let app = crate::build_app_of(&edition_community::EDITION, None).expect("app");
        for m in app.rpc_methods() {
            let schema = m.name().starts_with("meta.")
                || m.name().starts_with("api.")
                || matches!(m.name(), "rpc.discover" | "system.info.get");
            assert_eq!(m.ext().access.is_anonymous(), schema, "{}", m.name());
            assert_eq!(
                is_public(&app, usecases::Methods::PROGRAM, m.name()),
                schema,
                "{}",
                m.name()
            );
        }
        let before = [
            "auth.status.get",
            "auth.user.list",
            "auth.login",
            "auth.name.login",
            "auth.firstUser.create",
            "infobase.list",
            "infobase.create",
            "infobase.template.list",
            "server.shutdown",
            "bug.report",
            "bug.token.get",
            // The server administrator password instead of a session
            "infobase.delete",
            "infobase.reset",
            "server.network.set",
            "server.adminPassword.set",
            "server.journal.list",
            "infobase.listAll",
            "bug.token.set",
            "bug.token.reset",
            "auth.password.set",
            // The server's reference data packs.
            "server.referenceData.upload",
            "server.referenceData.applyAll",
            // First-start consent and the new version check: before any database.
            "server.consent.get",
            "server.consent.set",
            "server.updateCheck.get",
            "server.updateCheck.set",
        ];
        for m in usecases::methods() {
            assert_eq!(
                is_public(&app, usecases::Methods::PROGRAM, m.name()),
                before.contains(&m.name()),
                "{}",
                m.name()
            );
        }
    }

    /// Every method routed to a read connection runs on a database's `query_only` connection
    /// without trying to write (called with empty params, which exercises what runs before input
    /// validation, and the whole of methods that take no params).
    #[test]
    fn every_method_routed_to_a_read_connection_runs_there() {
        let app = crate::build_app_of(&edition_community::EDITION, None).expect("app");
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("base.db");
        drop(app.open(&path).expect("base"));
        let mut reader = store::open(&path).expect("reader");
        app.prepare_connection(&mut reader).expect("prepare");
        reader
            .execute_batch("PRAGMA query_only=ON")
            .expect("query_only");
        let mut tried = 0;
        let mut wrote = Vec::new();
        let mut names: Vec<String> = app
            .rpc_methods()
            .filter(|m| route_of(&app, usecases::Methods::PROGRAM, m.name(), true).0 == Route::Read)
            .map(|m| m.name().to_string())
            .collect();
        names.sort();
        for name in names {
            tried += 1;
            if let Err(e) = app.call_as(&mut reader, engine::Actor::system(), &name, json!({})) {
                let text = e.to_string().to_lowercase();
                if text.contains("readonly") || text.contains("read-only") {
                    wrote.push(format!("{name}: {e}"));
                }
            }
        }
        assert!(tried > 50, "{tried}");
        assert!(wrote.is_empty(), "these read methods write: {wrote:#?}");
    }

    /// A server method that rewrites or removes a database file bypasses the connections whose
    /// writes clear the memory of live tokens, so it belongs to [`REWRITE_A_BASE`]. Every other
    /// writing server method is listed here as one that leaves the database files in place (any
    /// rows it writes in a database are seen on the connection). A new writing server method fails
    /// this test until it is classified.
    #[test]
    fn every_writing_method_of_the_server_is_classified_for_the_live_tokens() {
        const KEEPS_THE_FILES: &[&str] = &[
            // A new database, a copy into a new file, a name, the demo document rows, a daily copy,
            // showing the folder.
            "infobase.create",
            "infobase.rename",
            "infobase.copy",
            "infobase.demo.extend",
            "infobase.backup.create",
            "infobase.reveal",
            // The derived tables `drv_*` are rewritten from the books inside the database file, on
            // its write connection.
            "infobase.derived.rebuild",
            // Sessions through `AuthService` and database rows.
            "auth.firstUser.create",
            "auth.login",
            "auth.name.login",
            "auth.password.set",
            "auth.logout",
            "session.end",
            // The journal operation for a `WRITE` delegation, a database row.
            "session.agentToken.create",
            // The settings and the outbox of the server, the end of the process.
            "server.shutdown",
            "server.consent.set",
            "server.updateCheck.set",
            "server.network.set",
            "server.adminPassword.set",
            "bug.report",
            "bug.token.set",
            "bug.token.check",
            "bug.token.reset",
            // A reference data pack goes into the packs folder; its sets reach the databases
            // through the upgrade queue, on their write connections.
            "server.referenceData.upload",
            "server.referenceData.applyAll",
        ];
        let writing: Vec<&str> = usecases::methods()
            .filter(|m| !m.ext().read_only)
            .map(|m| m.name())
            .collect();
        let unclassified: Vec<&&str> = writing
            .iter()
            .filter(|m| !REWRITE_A_BASE.contains(m) && !KEEPS_THE_FILES.contains(m))
            .collect();
        assert!(
            unclassified.is_empty(),
            "writing methods of the server neither in REWRITE_A_BASE nor in KEEPS_THE_FILES: {unclassified:?}"
        );
        for m in KEEPS_THE_FILES {
            assert!(
                writing.contains(m),
                "{m} is not a writing method of the server"
            );
        }
    }

    /// A response field that an agent never gets (the table's `HiddenFromAgents` rows, for server
    /// and engine methods) is optional in the published result schema and says so, so the API
    /// description holds for both a person and an agent; a person still gets every such field.
    #[test]
    fn a_field_hidden_from_agents_is_optional_in_the_description() {
        let (state, anna) = served_with_anna();
        let doc = call_as(&state, &anna, "rpc.discover", json!({}))["result"].clone();
        let schemas = doc["components"]["schemas"].clone();
        let resolve = |mut s: Value| {
            while let Some(r) = s["$ref"].as_str() {
                let name = r.trim_start_matches("#/components/schemas/").to_string();
                s = schemas[name.as_str()].clone();
            }
            if s["type"] == "array" {
                s = s["items"].clone();
            }
            while let Some(r) = s["$ref"].as_str() {
                let name = r.trim_start_matches("#/components/schemas/").to_string();
                s = schemas[name.as_str()].clone();
            }
            s
        };
        let mut checked = Vec::new();
        for m in doc["methods"].as_array().into_iter().flatten() {
            let name = m["name"].as_str().unwrap_or_default();
            let mut fields: Vec<&str> = features::hidden_from_agents(name).to_vec();
            if let Some(Completion::HiddenFromAgents(more)) = features::completion(name) {
                fields.extend_from_slice(more);
            }
            for field in fields {
                let mut schema = resolve(m["result"]["schema"].clone());
                let path: Vec<&str> = field.split('.').collect();
                let (last, through) = path.split_last().unwrap_or((&"", &[]));
                for step in through {
                    schema = resolve(schema["properties"][*step].clone());
                }
                assert!(
                    schema["properties"].get(*last).is_some(),
                    "{name}: {field} is not in the schema of the result"
                );
                let required = schema["required"].as_array().cloned().unwrap_or_default();
                assert!(
                    !required.contains(&json!(last)),
                    "{name}: {field} is required, an agent never gets it"
                );
                checked.push(format!("{name} {field}"));
            }
        }
        // The fields checked, and the table is read at all.
        for must in [
            "session.list peer",
            "session.list agent",
            "audit.operation.list items.client",
            "audit.operation.get client",
        ] {
            assert!(checked.iter().any(|c| c == must), "{must}: {checked:?}");
        }
        // A person: the fields are there.
        let rows = call_as(&state, &anna, "session.list", json!({}))["result"].clone();
        assert!(
            rows.as_array().is_some_and(|r| !r.is_empty()
                && r.iter()
                    .all(|r| r.get("peer").is_some() && r.get("agent").is_some())),
            "{rows}"
        );
    }
}
