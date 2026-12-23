//! The context of a call to a server method (the last row of the proof table): what a server use
//! case can touch, and how it runs in it. This is a leaf module outside `usecases`. Rust privacy
//! covers a module and its descendants, and the server's use cases are descendants of `usecases`,
//! so anything private here is private to every one of them:
//!
//! * the caller's session ([`Ctx::who`]) and the server administrator password checked for the call
//!   ([`Ctx::server_admin`]) are private fields: a handler reads them and cannot change them. Only
//!   the dispatcher builds the context ([`Ctx::for_dispatch`] takes the dispatcher of the request,
//!   which only `crate::rpc` makes), and the password gets into it only from the access proof
//!   ([`Ctx::admit_proof`] takes `rpc_kit::Granted`, which only the key of `crate::access` gives);
//! * running a use case (the kit checks its params, then its `execute` runs) is private ([`run`]):
//!   the registry gets a method whose handler only the proof opens ([`method`]), so no use case can
//!   use the runner to run another one past that one's access.

// Each function of the dispatcher stays at one level of abstraction.
#![deny(clippy::too_many_lines, clippy::cognitive_complexity)]

use engine::access::Special;
use engine::usecase::{Access, InputCtx, Validate};
use engine::{App, Error};
use serde_json::Value;

use crate::auth::{AuthMode, Caller, SessionInfo};
use crate::rpc::Dispatch;
use crate::services::Services;
use crate::usecases::{ADMIN_SETS_PASSWORD, Granted, Method, ServerUseCase, Serves};

/// Work of a use case that must not run inside the call (network calls): it runs after the
/// call, and its result replaces the result `execute` returned.
pub type Deferred = Box<dyn FnOnce() -> Result<Value, Error> + Send>;

/// What a use case can touch. Everything that the access of the call and the server privileges
/// depend on is a private field read through methods, so a use case cannot replace it: the
/// application (its store of roles), the services (the profile: whether the loopback is «this
/// computer»), the caller, its session and the server administrator password. The output of the use
/// case (`shutdown_requested`, `deferred`) remains a field it sets.
pub struct Ctx<'a> {
    /// [`Ctx::app`].
    app: &'a App,
    /// The database pool, the directory, the logins: no lock is held while a use case runs.
    /// [`Ctx::services`].
    services: &'a Services,
    /// Set by `server.shutdown`: the server stops after answering.
    pub shutdown_requested: bool,
    /// Who sent the request: [`Ctx::caller`].
    caller: &'a Caller,
    /// The login session of the caller (`None` without a token): [`Ctx::who`].
    who: Option<SessionInfo>,
    /// [`Deferred`] work of the call (`bug.report`: the delivery to GitHub).
    pub deferred: Option<Deferred>,
    /// The dispatcher checked the server administrator password for this call
    /// (`crate::server_admin`): a server action, done without a session in the database it touches
    /// (`ServerAccess::InBaseOrServerAdmin`). [`Ctx::server_admin`].
    server_admin: bool,
    /// The call is a user action (`crate::rpc::is_activity_call`: not marked `background` and not a
    /// method of `NOT_ACTIVITY`): [`Ctx::activity`].
    activity: bool,
}

impl<'a> Ctx<'a> {
    /// Builds the context of a call of the dispatcher `d` for the session `who` before its access
    /// is checked, so without the server administrator password ([`Ctx::admit_proof`]). `activity`:
    /// the call is a user action (`crate::rpc::is_activity_call`).
    pub(crate) fn for_dispatch(
        d: &Dispatch<'a>,
        who: Option<SessionInfo>,
        activity: bool,
    ) -> Ctx<'a> {
        Ctx {
            app: d.app,
            services: d.sv,
            shutdown_requested: false,
            caller: d.caller,
            who,
            deferred: None,
            server_admin: false,
            activity,
        }
    }

    /// The application: the metadata, the engine, its store of roles.
    pub fn app(&self) -> &'a App {
        self.app
    }

    /// The database pool, the directory, the logins, the server profile.
    pub fn services(&self) -> &'a Services {
        self.services
    }

    /// Who sent the request: its address and client (`peer`, `agent`, [`Caller::is_local`]).
    pub fn caller(&self) -> &'a Caller {
        self.caller
    }
}

impl Ctx<'_> {
    /// Records what the access proof of the call admits (`crate::access::Admitted`): that the
    /// server administrator password was checked. The proof is made only from the key of
    /// `crate::access`, so a handler can never set the flag itself.
    pub(crate) fn admit_proof(&mut self, granted: &Granted<'_>) {
        self.server_admin = granted.actor().server_admin();
    }

    /// The login session of the caller (`None` without a token, or with a token that gave no
    /// session).
    pub fn who(&self) -> Option<&SessionInfo> {
        self.who.as_ref()
    }

    /// Whether the dispatcher checked the server administrator password for this call
    /// (`crate::server_admin`): a server action, done without a session in the database it touches
    /// (`ServerAccess::InBaseOrServerAdmin`).
    pub fn server_admin(&self) -> bool {
        self.server_admin
    }

    /// Whether the call is a user action: the client did not mark it `background` (the window had
    /// input in the last 5 minutes). The server sees only the client's mark: an agent is given the
    /// right to write only on such a call.
    pub fn activity(&self) -> bool {
        self.activity
    }
    /// The actor of the call: the session user or «Система».
    pub fn actor(&self) -> engine::Actor {
        self.who
            .as_ref()
            .map_or_else(|| engine::Actor::system().clone(), SessionInfo::actor)
    }

    /// A method on a single database `id` (rename, reset, delete, copy, restore, its backups, the
    /// demo filling) needs a session in **that** database: a role in database A allows nothing in
    /// database B. A session of another database gets 1007 `WRONG_BASE`; without a token the call
    /// is allowed only when login is optional.
    pub fn require_session_in(&self, id: &str) -> Result<(), Error> {
        if self.server_admin {
            return Ok(());
        }
        match &self.who {
            Some(s) if s.base == id => Ok(()),
            Some(_) => Err(Error::auth(
                engine::AuthErrorKind::WrongBase,
                "Дію над цією базою виконує лише той, хто в ній працює: увійдіть у неї",
            )),
            None if self.services.auth.mode() == AuthMode::Optional => Ok(()),
            None => Err(crate::auth::not_logged_in()),
        }
    }

    /// Whether the request comes from «this computer»: the loopback, in a profile where that means
    /// the user who runs the program (`desktop`, `single`; never `server`, `crate::profile`). This
    /// is the only such condition in the server: every use case and the dispatcher ask it.
    pub fn is_this_computer(&self) -> bool {
        self.caller.is_local() && self.services.server().profile.loopback_is_privileged()
    }

    /// A server action only this computer may do: elsewhere 1007 `FORBIDDEN` with
    /// `reason: LOCAL_ONLY` and the Ukrainian `message`.
    pub fn require_this_computer(&self, method: &str, message: &str) -> Result<(), Error> {
        if self.is_this_computer() {
            return Ok(());
        }
        Err(Error::Auth {
            kind: engine::AuthErrorKind::Forbidden,
            message: message.to_string(),
            data: Some(serde_json::json!({"method": method, "reason": "LOCAL_ONLY"})),
        })
    }

    /// Whether the caller may set the first password of a user of database `base` who has none
    /// (`ServerAccess::FirstPassword`): from this computer ([`Ctx::is_this_computer`], the user at
    /// the screen of `ledgerd app`), as the server administrator (`serverPassword`, checked by the
    /// dispatcher), or with a session in that database that has `special` («Користувачі й ролі»;
    /// every user where the build has no roles). `conn` is the connection of that database, with
    /// its mutex held. Anyone else on the network would take over the user's account: 1007
    /// `FORBIDDEN`, `reason: ADMIN_SETS_PASSWORD`.
    pub fn may_set_first_password(
        &self,
        conn: &rusqlite::Connection,
        base: &str,
        method: &str,
        special: &'static Special,
        params: &Value,
    ) -> Result<(), Error> {
        if self.server_admin || self.is_this_computer() {
            return Ok(());
        }
        if let Some(who) = self.who.as_ref().filter(|s| s.base == base)
            && (!self.app.has_role_source()
                || self
                    .app
                    .check_access(
                        conn,
                        &who.actor(),
                        method,
                        &Access::Special(special),
                        params,
                    )
                    .is_ok())
        {
            return Ok(());
        }
        Err(Error::Auth {
            kind: engine::AuthErrorKind::Forbidden,
            message: ADMIN_SETS_PASSWORD.to_string(),
            data: Some(serde_json::json!({"method": method, "reason": "ADMIN_SETS_PASSWORD"})),
        })
    }

    /// The caller's session, or 1007.
    pub fn session_info(&self) -> Result<SessionInfo, Error> {
        self.who.clone().ok_or_else(crate::auth::not_logged_in)
    }

    /// Runs `f` on the connection of database `id` (opened on first use), under its mutex. If the
    /// caller works in this database, its session is first checked again under the same mutex: the
    /// dispatcher checked it under an earlier lock, and a restore, a reset or the end of the
    /// session may have happened since.
    pub fn with_base<T>(
        &self,
        id: &str,
        f: impl FnOnce(&mut rusqlite::Connection) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.in_base(id, Connection::OfTheMessage, f)
    }

    /// [`Ctx::with_base`] on a read connection, without the write queue. The session is checked
    /// again first, under the same mutex.
    pub fn with_base_read<T>(
        &self,
        id: &str,
        f: impl FnOnce(&mut rusqlite::Connection) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.in_base(id, Connection::Read, f)
    }

    /// [`Ctx::with_base`] on the write connection, through the queue of the database.
    pub fn with_base_write<T>(
        &self,
        id: &str,
        f: impl FnOnce(&mut rusqlite::Connection) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.in_base(id, Connection::Write, f)
    }

    fn in_base<T>(
        &self,
        id: &str,
        connection: Connection,
        f: impl FnOnce(&mut rusqlite::Connection) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let me = self.who.as_ref().filter(|s| s.base == id);
        // The check writes nothing (the connection may be a read one): if the session ends, that is
        // written through the queue afterwards, and the call is rejected.
        let mut ends = None;
        let run = |conn: &mut rusqlite::Connection| {
            if let Some(s) = me
                && let Some(checked) = self.check_again(conn, id, s)?
            {
                ends = Some(checked);
                return Err(crate::auth::not_logged_in());
            }
            f(conn)
        };
        let (app, services) = (self.app, self.services);
        let out = match connection {
            Connection::OfTheMessage => services.with_base(app, id, run),
            Connection::Read => services.with_base_read(app, id, run),
            Connection::Write => services.with_base_write(app, id, run),
        };
        match ends {
            Some(checked) => Err(crate::rpc::settle(self.services, id, "", Ok(checked))
                .err()
                .unwrap_or_else(crate::auth::not_logged_in)),
            None => out,
        }
    }

    /// Checks the caller's session `s` again on `conn` of its database `id`, writing nothing:
    /// `Some` means the session of a user ends now (its end is written afterwards). A delegated
    /// token runs its whole step 1 again (the code `k`, the generation, the rights, the password,
    /// the term), not only the session row. A `Delegated` grant without its
    /// [`crate::auth_delegated::Verified`] (a `SessionInfo` assembled bypassing the check) is
    /// rejected, not let through. A stored agent token is checked against its row once per call and
    /// not again here.
    fn check_again(
        &self,
        conn: &rusqlite::Connection,
        id: &str,
        s: &SessionInfo,
    ) -> Result<Option<crate::auth::Checked>, Error> {
        use engine::users::GrantSource;
        match (s.grant.as_ref().map(|g| &g.source), &s.delegation) {
            (Some(GrantSource::Delegated { .. }), Some(v)) => crate::auth_delegated::resolve(
                self.app,
                conn,
                v,
                &self.services.binding(),
                &self.caller.peer,
                &self.caller.agent,
                self.services.auth.idle_limit(),
                self.services.now(),
            )
            .map(|_| None),
            (Some(GrantSource::Delegated { .. }), None) => Err(crate::auth::not_logged_in()),
            (Some(GrantSource::Stored { .. }), _) => Ok(None),
            (None, _) if s.token_hash.is_empty() => Ok(None),
            (None, _) => {
                let checked = self
                    .services
                    .auth
                    .check_hash(conn, id, &s.token_hash, false)?;
                Ok(
                    matches!(checked.write, Some(crate::auth::SessionWrite::End(_)))
                        .then_some(checked),
                )
            }
        }
    }
}

/// The connection [`Ctx::with_base`] and its kin take.
#[derive(Debug, Clone, Copy)]
enum Connection {
    /// The connection that the route of the message calls for: a read connection when it only
    /// reads, otherwise the write connection through the queue
    /// (`crate::services::Services::with_base`).
    OfTheMessage,
    /// A read connection, no queue.
    Read,
    /// The write connection through the queue.
    Write,
}

/// The server registry method for the use case `U`: its description (the [`Serves`] bridge) and its
/// handler [`run`], which only the access proof opens (`rpc_kit::Granted::run`).
pub(crate) fn method<U: ServerUseCase>() -> Method {
    Method::new(rpc_kit::info::<Serves<U>>(), run::<U>)
}

/// The input field errors of `U` for `params`, without running it ([`ServerExt::input_errors`]).
///
/// [`ServerExt::input_errors`]: crate::usecases::ServerExt::input_errors
pub(crate) fn input_errors<U: ServerUseCase>(app: &App, params: &Value) -> Vec<engine::FieldError> {
    let checked = rpc_kit::object_params(params.clone())
        .map_err(Error::from)
        .and_then(|p| U::Input::validate(p, &InputCtx::new(app, U::LABELS)));
    match checked {
        Err(Error::Validation { messages }) => messages,
        // saturate: only field errors are returned here; any other input error belongs to the
        // handler and is raised when it runs
        Ok(_) | Err(_) => Vec::new(),
    }
}

/// The handler of `U`: takes the params as an object of named fields (`rpc_kit::object_params`:
/// otherwise −32602 «Некоректні параметри: параметри мають бути об'єктом з іменованими полями»;
/// `null` becomes `{}`), checks the input with the kit's rules (all field errors at once, 1001 with
/// Ukrainian messages), then runs `execute`. It is private: a use case reaches another one only
/// through the registry and the proof.
fn run<U: ServerUseCase>(ctx: &mut Ctx<'_>, params: Value) -> Result<Value, Error> {
    let params = rpc_kit::object_params(params)?;
    let input = U::Input::validate(params, &InputCtx::new(ctx.app, U::LABELS))?;
    let output = U::default().execute(input, ctx)?;
    Ok(serde_json::to_value(output)?)
}
