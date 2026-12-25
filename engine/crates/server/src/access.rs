//! The access check of a server method call: the checks that end in the key of the call ([`check`]
//! → [`Key`]), from which the dispatcher takes the proof of `rpc-kit` ([`rpc_kit::Granted`]) and,
//! from it, the handler of the method. This is a leaf module outside `usecases`: only it makes a
//! key, and no use case of the server is its descendant.

// Each function of the dispatcher stays at one level of abstraction.
#![deny(clippy::too_many_lines, clippy::cognitive_complexity)]

use engine::access::Special;
use engine::usecase::Access;
use engine::{App, Error};
use serde_json::Value;

use crate::auth::SessionInfo;
use crate::usecases::{Ctx, Method, Origin, Server, ServerAccess, server_password};

/// The permission of a server method in the database of the caller's session (`InBase` for that
/// database, `Base`), checked on the same connection on which the dispatcher checks the token, in
/// the same acquisition of the database (`crate::rpc::resolve_caller_then`), so the permission
/// needs no acquisition of its own. `None` means there is nothing to check here: the build has no
/// role store, the access is of another kind, or the `InBase` names a different database (then
/// [`check`] rejects with `WRONG_BASE`).
pub(crate) fn session_access(
    app: &App,
    m: &Method,
    params: &Value,
    conn: &rusqlite::Connection,
    info: &SessionInfo,
) -> Option<SessionVerdict> {
    if !app.has_role_source() {
        return None;
    }
    let access = match m.ext().access {
        ServerAccess::InBase(special, _) | ServerAccess::InBaseOrServerAdmin(special)
            if !m.ext().access.by_password(server_password(params)) =>
        {
            // An `id` that is not a text is refused by [`in_base`].
            let id = params.get("id").and_then(Value::as_str)?;
            if id != info.base {
                return None;
            }
            Access::Special(special)
        }
        ServerAccess::Base(access) => access,
        ServerAccess::Anonymous
        | ServerAccess::Local
        | ServerAccess::ServerAdmin(_)
        | ServerAccess::InBase(..)
        | ServerAccess::InBaseOrServerAdmin(_)
        | ServerAccess::ServerSetup
        | ServerAccess::FirstPassword(_) => {
            return None;
        }
    };
    Some(SessionVerdict {
        method: m.name().to_string(),
        result: app.check_access(conn, &info.actor(), m.name(), &access, params),
    })
}

/// The permission verdict for one method in the session's database, made only by [`session_access`]
/// (the field is private to this module): [`check`] accepts no verdict from outside, and a verdict
/// for another method does not count for this one.
#[derive(Debug)]
pub struct SessionVerdict {
    method: String,
    result: Result<(), Error>,
}

/// What the access check allowed the call to do: the actor of the server key. Made only here (the
/// field is private); the context of the call takes it from the proof
/// (`crate::ctx::Ctx::admit_proof`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Admitted {
    server_admin: bool,
}

impl Admitted {
    const SESSION: Admitted = Admitted {
        server_admin: false,
    };
    const SERVER_ADMIN: Admitted = Admitted { server_admin: true };

    /// Whether the call was admitted by the password of the server administrator
    /// ([`Ctx::server_admin`]).
    pub fn server_admin(self) -> bool {
        self.server_admin
    }
}

/// The key of one checked call of a server method: the method, what the check allowed and the
/// checked params. It is neither `Clone`, `Copy` nor `Default`. Its fields are private to this
/// module, a leaf outside `usecases`: privacy covers a module and its descendants, and no server
/// use case is a descendant of this one.
pub struct Key<'m> {
    method: &'m Method,
    admitted: Admitted,
    params: Value,
}

impl Key<'_> {
    /// The checked params (the strict params of the call are checked on them).
    pub fn params(&self) -> &Value {
        &self.params
    }
}

impl<'m> rpc_kit::Checked<'m, Server> for Key<'m> {
    fn into_parts(self) -> (&'m Method, Admitted, Value) {
        (self.method, self.admitted, self.params)
    }
}

/// Checks access to a server method before its use case (in `server_call`, which checks an agent
/// token too). It checks the origin for `ServerAdmin(Local)` and `InBase(_, Local)` (1007
/// `LOCAL_ONLY`; for `Local` the use case does it); the server administrator password for
/// `ServerAdmin`, for `InBaseOrServerAdmin` with `serverPassword` and for a change under
/// `ServerSetup` (`crate::server_admin`, 1007 `SERVER_PASSWORD`); the session in the database for
/// `InBase` and the permission there; and the access of `Base` in the session's database.
///
/// `given` is the `serverPassword` the dispatcher took out of `params` ([`take_server_password`]).
/// `checked` is the verdict of [`session_access`], reached while the caller's token was checked
/// (one acquisition of the database); it is returned here, in the order of the checks. Without it
/// (a caller resolved elsewhere) the permission is checked on a separate connection.
pub(crate) fn check<'m>(
    ctx: &Ctx<'_>,
    m: &'m Method,
    params: Value,
    given: Option<&str>,
    checked: Option<SessionVerdict>,
) -> Result<Key<'m>, Error> {
    let checked = checked.filter(|v| v.method == m.name()).map(|v| v.result);
    let admitted = admit(ctx, m, &params, given, checked)?;
    // Every call checks its params strictly, after the access check, as in the engine.
    let errors = m.ext().input_errors;
    let errors: &engine::usecase::InputErrorsFn = &errors;
    // Only some methods take `serverPassword` (`api::with_server_password`, as published in
    // OpenRPC). The dispatcher takes it out of `params` for every method, so for the others it goes
    // back in and counts as an unknown key like any other instead of being dropped.
    let stray = (given.is_some() && crate::api::takes_server_password(m.ext().access).is_none())
        .then(|| {
            let mut with = params.clone();
            if let Value::Object(map) = &mut with {
                map.insert(
                    crate::server_admin::PARAM.into(),
                    Value::String(String::new()),
                );
            }
            with
        });
    engine::platform::api::access::strict_params(
        ctx.app(),
        m.info(),
        // saturate: the check gets the params as they came, unless a server password was sent to a
        // method that does not take it
        stray.as_ref().unwrap_or(&params),
        Some(errors),
    )?;
    Ok(Key {
        method: m,
        admitted,
        params,
    })
}

/// Runs the checks of [`check`] in order.
fn admit(
    ctx: &Ctx<'_>,
    m: &Method,
    params: &Value,
    given: Option<&str>,
    checked: Option<Result<(), Error>>,
) -> Result<Admitted, Error> {
    let access = m.ext().access;
    let name = m.name();
    let local_only = |message: &str| ctx.require_this_computer(name, message);
    let password = |action| {
        crate::server_admin::verify(
            ctx.services(),
            ctx.caller(),
            ctx.who(),
            ctx.is_this_computer(),
            name,
            action,
            given,
        )
        .map(|()| Admitted::SERVER_ADMIN)
    };
    let action = m.ext().journal;
    match access {
        ServerAccess::Anonymous => Ok(Admitted::SESSION),
        // `server.shutdown` does its own check: -32601 on a server (the method does not exist
        // there), 1006 from another computer
        ServerAccess::Local => Ok(Admitted::SESSION),
        ServerAccess::ServerAdmin(origin) => {
            if origin == Origin::Local {
                local_only("Цю дію виконують лише на комп'ютері, де запущено програму")?;
            }
            password(action.ok_or_else(|| unmapped(name))?)
        }
        ServerAccess::ServerSetup => {
            let status = crate::server_admin::status(ctx.services(), ctx.is_this_computer())?;
            match status.source {
                Some(crate::server_admin::Source::Environment) => Err(Error::refused(
                    "Пароль адміністратора програми задано змінною оточення OBLIK_SERVER_ADMIN_PASSWORD: змінюють його там, де її задано",
                    serde_json::json!({"kind": "FIXED_BY_ENVIRONMENT"}),
                )),
                Some(crate::server_admin::Source::Catalog) => {
                    password(action.ok_or_else(|| unmapped(name))?)
                }
                None if status.can_set_first => Ok(Admitted::SESSION),
                None => Err(crate::server_admin::not_set(
                    ctx.services(),
                    ctx.is_this_computer(),
                    name,
                )),
            }
        }
        ServerAccess::InBaseOrServerAdmin(_) | ServerAccess::FirstPassword(_)
            if access.by_password(given) =>
        {
            password(action.ok_or_else(|| unmapped(name))?)
        }
        // The use case asks [`Ctx::may_set_first_password`], because only the database knows
        // whether the user has a password at all.
        ServerAccess::FirstPassword(_) => Ok(Admitted::SESSION),
        ServerAccess::InBase(special, origin) => in_base(ctx, m, params, special, origin, checked),
        ServerAccess::InBaseOrServerAdmin(special) => {
            in_base(ctx, m, params, special, Origin::Any, checked)
        }
        ServerAccess::Base(access) => {
            let Some(who) = ctx.who() else {
                return Ok(Admitted::SESSION);
            };
            if !ctx.app().has_role_source() {
                return Ok(Admitted::SESSION);
            }
            if let Some(verdict) = checked {
                return verdict.map(|()| Admitted::SESSION);
            }
            let actor = who.actor();
            let base = who.base.clone();
            ctx.with_base(&base, |conn| {
                ctx.app().check_access(conn, &actor, name, &access, params)
            })
            .map(|()| Admitted::SESSION)
        }
    }
}

/// The check for `InBase` (and `InBaseOrServerAdmin` without the password): it requires a session
/// in database `id`, this computer for `Origin::Local` and the special permission in that database.
fn in_base(
    ctx: &Ctx<'_>,
    m: &Method,
    params: &Value,
    special: &'static Special,
    origin: Origin,
    checked: Option<Result<(), Error>>,
) -> Result<Admitted, Error> {
    let local_only = |message: &str| ctx.require_this_computer(m.name(), message);
    let id = match params.get("id") {
        Some(Value::String(id)) => id.as_str(),
        // Input validation answers with 1001 (every `InBase` method requires `id`).
        None | Some(Value::Null) => return Ok(Admitted::SESSION),
        // The validation would turn a number into a text, and the method would run in a database
        // this check has not seen.
        Some(Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_)) => {
            return Err(Error::field("id", "Параметр «id» має бути текстом"));
        }
    };
    ctx.require_session_in(id)?;
    if origin == Origin::Local {
        local_only("Цю дію виконують лише на комп'ютері, де запущено програму")?;
    }
    let Some(who) = ctx.who() else {
        // A call without a token where the login is optional: «Система».
        return Ok(Admitted::SESSION);
    };
    if !ctx.app().has_role_source() {
        // Without a role store in the build every user is «Адміністратор», so the database is not
        // acquired just to find that out.
        return Ok(Admitted::SESSION);
    }
    if let Some(verdict) = checked {
        return verdict.map(|()| Admitted::SESSION);
    }
    let actor = who.actor();
    ctx.with_base(id, |conn| {
        ctx.app()
            .check_access(conn, &actor, m.name(), &Access::Special(special), params)
    })
    .map(|()| Admitted::SESSION)
}

/// The error for a server administrator password method that has no journal action
/// ([`journal_action`]): a build defect that the method test names.
fn unmapped(method: &str) -> Error {
    Error::internal(format!("метод «{method}» не має дії журналу серверних дій"))
}
