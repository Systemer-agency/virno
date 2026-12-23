//! The server administrator: neither a person nor a database user, but the password for server
//! actions (a new database and its first user, deleting or resetting a database nobody can sign in
//! to, network access, bug report tokens, the server journal). Like the administrators of a 1C
//! cluster, on desktop and server alike; a database role never allows these actions.
//!
//! * **Where the password comes from.** `OBLIK_SERVER_ADMIN_PASSWORD` (or its `_FILE`) while it is
//!   set; it is never written anywhere, and the program does not change it. Otherwise, the argon2id
//!   hash in the catalog (`pri_server_admins`, [`crate::catalog::admin`]), set at first start, from
//!   the program with the current password, or by `ledgerd server set-admin-password` on the
//!   machine. `ledgerd serve --db` has no catalog, so only the variable applies.
//! * **How a call carries it.** In the call's own [`PARAM`] param, with no session and no «logged
//!   in as the administrator of the server» state. The dispatcher checks it before the use case and
//!   removes it from the params (`crate::rpc`): a use case never sees it, and a log never gets it.
//! * **Until it is set**, only this computer can set it, in a profile where the loopback is the
//!   person who runs the program (`ledgerd app`). The `server` profile (`serve --data-dir`, where a
//!   local proxy makes every call «local») never allows it: use the variable or the console there.
//! * **Guessing.** Each attempt is atomically counted in the catalog as a failure before its
//!   password is checked, one count for all processes of the data directory: after 5 failures in a
//!   row from a network (/24 of IPv4, /64 of IPv6) comes a pause of 30 s that doubles up to 15 min,
//!   with at most 50 failures an hour from the whole network ([`crate::catalog::admin::reserve`]);
//!   a correct password clears its network's count. The hash is argon2id with the parameters used
//!   for people's passwords (`engine::users::hash_password`).
//! * **The server journal** records every action performed and every wrong password (`REFUSED`; the
//!   limiter bounds how many). A rejection before any password is checked (none given, not set,
//!   another computer, a pause) goes only to the process log, because an anonymous request must not
//!   grow a journal that is never cleaned.

use std::sync::Arc;

use engine::{AuthErrorKind, Error};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Value, json};
use subtle::ConstantTimeEq;

use crate::auth::{Caller, SessionInfo};
use crate::catalog::Catalog;
use crate::catalog::admin::{self, SetVia};
use crate::catalog::journal::{Action, Event, Via};
use crate::profile::ServerProfile;
use crate::services::Services;

/// The call param that carries the server administrator password.
pub const PARAM: &str = "serverPassword";

/// Where the server administrator password currently comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Source {
    /// `OBLIK_SERVER_ADMIN_PASSWORD`: the program does not change it.
    Environment,
    /// The hash in the catalog of the data directory.
    Catalog,
}

/// What `auth.status.get` reports about the server administrator (for the first start).
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// The password is set: the actions of the server ask for it.
    pub password_set: bool,
    /// Where it comes from; `null` if not set yet.
    pub source: Option<Source>,
    /// When it was set in the catalog (UTC); `null` if it is not in the catalog.
    pub set_at: Option<String>,
    /// The caller may set it now without the current one: it is not set and the call comes from
    /// this computer (the first start).
    pub can_set_first: bool,
}

/// The password the server checks against.
enum Expected {
    Environment(crate::config::Secret),
    Catalog(String),
}

/// The current server administrator password.
fn expected(sv: &Services) -> Result<Option<Expected>, Error> {
    if let Some(secret) = sv.server().admin_password {
        return Ok(Some(Expected::Environment(secret)));
    }
    let Ok(dir) = sv.bases() else {
        return Ok(None);
    };
    Ok(dir
        .catalog()
        .read(admin::stored)?
        .map(|s| Expected::Catalog(s.password_hash)))
}

/// [`Status`] for `caller`; `this_computer` comes from [`crate::usecases::Ctx::is_this_computer`].
pub fn status(sv: &Services, this_computer: bool) -> Result<Status, Error> {
    if sv.server().admin_password.is_some() {
        return Ok(Status {
            password_set: true,
            source: Some(Source::Environment),
            set_at: None,
            can_set_first: false,
        });
    }
    // `ledgerd serve --db` has no catalog, so only the variable gives the password there
    let stored = if sv.is_app_mode() {
        sv.bases()?.catalog().read(admin::stored)?
    } else {
        None
    };
    Ok(Status {
        password_set: stored.is_some(),
        source: stored.as_ref().map(|_| Source::Catalog),
        can_set_first: stored.is_none() && this_computer && sv.is_app_mode(),
        set_at: stored.map(|s| s.set_at),
    })
}

/// 1007 `FORBIDDEN` with the reason (`SERVER_PASSWORD`, `SERVER_PASSWORD_NOT_SET`).
pub fn forbidden(method: &str, reason: &str, message: impl Into<String>) -> Error {
    Error::Auth {
        kind: AuthErrorKind::Forbidden,
        message: message.into(),
        data: Some(json!({"method": method, "reason": reason})),
    }
}

/// The rejection for a server whose password is not set yet, saying how to set it in this profile.
pub fn not_set(sv: &Services, this_computer: bool, method: &str) -> Error {
    let how = if this_computer && sv.is_app_mode() {
        "Задайте його на екрані першого запуску програми"
    } else if sv.server().profile == ServerProfile::Desktop {
        // Another computer, or a page opened by the address, without the access token.
        "Перший раз його задають на комп'ютері, де встановлено chekchek: запустіть там програму ще раз — вона сама відкриє потрібну сторінку"
    } else {
        "Його задає оператор сервера: змінною оточення OBLIK_SERVER_ADMIN_PASSWORD або командою ledgerd server set-admin-password на машині сервера"
    };
    forbidden(
        method,
        "SERVER_PASSWORD_NOT_SET",
        format!("Пароль адміністратора програми ще не задано. {how}"),
    )
}

/// The catalog that counts the attempts: that of the data directory, or the in-memory counts of
/// `ledgerd serve --db` (which has no data directory).
fn limits(sv: &Services) -> Result<Arc<Catalog>, Error> {
    match sv.bases() {
        Ok(dir) => Ok(dir.catalog().clone()),
        Err(_) => sv.memory_catalog(),
    }
}

/// Checks the password `given` with a call of `method`: 1007 `SERVER_PASSWORD` if it is missing or
/// wrong, `SERVER_PASSWORD_NOT_SET` before one is set, 1006 while the address is paused for its
/// failures. A wrong password adds a `REFUSED` row to the server journal (`action` is what was
/// rejected).
pub fn verify(
    sv: &Services,
    caller: &Caller,
    who: Option<&SessionInfo>,
    this_computer: bool,
    method: &str,
    action: Action,
    given: Option<&str>,
) -> Result<(), Error> {
    let Some(expected) = expected(sv)? else {
        tracing::warn!(method, peer = %caller.peer, "серверна дія без заданого пароля адміністратора програми");
        return Err(not_set(sv, this_computer, method));
    };
    let Some(given) = given.filter(|g| !g.is_empty()) else {
        tracing::info!(method, peer = %caller.peer, "серверна дія без пароля адміністратора програми");
        return Err(forbidden(
            method,
            "SERVER_PASSWORD",
            "Цю дію виконує адміністратор програми: введіть пароль адміністратора програми",
        ));
    };
    let catalog = limits(sv)?;
    let peer = caller.peer.as_str();
    // The attempt counts as a failure before the check (one catalog transaction), so parallel
    // guesses from all processes cannot all get through before the first of them fails.
    let failures = catalog
        .write(|c| admin::reserve(c, peer))
        .inspect_err(|_| {
            tracing::warn!(
                method,
                peer,
                "пароль адміністратора програми: спроби з мережі призупинено"
            );
        })?;
    let right = match &expected {
        Expected::Environment(secret) => {
            let a = crate::auth::sha256_hex(given);
            let b = crate::auth::sha256_hex(secret.expose());
            bool::from(a.as_bytes().ct_eq(b.as_bytes()))
        }
        Expected::Catalog(hash) => engine::users::verify_password(given, hash),
    };
    if right {
        catalog.write(|c| admin::forget(c, peer))?;
        return Ok(());
    }
    tracing::warn!(
        method,
        peer,
        failures,
        "неправильний пароль адміністратора програми"
    );
    if let Ok(dir) = sv.bases() {
        dir.record(
            &Event::of_call(action, caller, who).refused().details(
                json!({"method": method, "reason": "SERVER_PASSWORD", "failures": failures}),
            ),
        );
    }
    Err(forbidden(
        method,
        "SERVER_PASSWORD",
        "Неправильний пароль адміністратора програми",
    ))
}

/// The length rules for people's passwords (`engine::users`): 6–128 characters.
pub fn check_length(field: &str, password: &str) -> Result<(), Error> {
    let n = password.chars().count();
    if n < engine::users::PASSWORD_MIN {
        return Err(Error::field(
            field,
            format!(
                "Пароль має бути щонайменше {} символів",
                engine::users::PASSWORD_MIN
            ),
        ));
    }
    if n > engine::users::PASSWORD_MAX {
        return Err(Error::field(
            field,
            format!(
                "Пароль має бути не довшим за {} символів",
                engine::users::PASSWORD_MAX
            ),
        ));
    }
    Ok(())
}

/// How a new server administrator password is written.
pub enum Write {
    /// The first one (none in the catalog yet): refused when another one came meanwhile.
    First,
    /// A change after the current one was checked.
    Change,
}

/// Writes the hash of `password` into `catalog` with a journal row, from the program (`caller`,
/// `who`) or the console (both `None`). The password itself goes nowhere.
pub fn set(
    catalog: &Catalog,
    password: &str,
    write: &Write,
    call: Option<(&Caller, Option<&SessionInfo>)>,
) -> Result<(), Error> {
    check_length("password", password)?;
    let hash = engine::users::hash_password(password)?;
    let (via, from, event) = match call {
        Some((caller, who)) => (
            SetVia::Ui,
            Some(caller.peer.clone()),
            Event::of_call(Action::AdminPasswordSet, caller, who),
        ),
        None => (
            SetVia::Console,
            None,
            Event::new(Action::AdminPasswordSet, Via::Console),
        ),
    };
    let first = matches!(write, Write::First);
    catalog.write(|c| {
        if first && admin::stored(c)?.is_some() {
            return Err(Error::business(
                "Пароль адміністратора програми щойно задано: введіть його",
            ));
        }
        admin::store(c, &hash, via, from.as_deref())?;
        crate::catalog::journal::record(
            c,
            &event.details(json!({"first": first, "via": via.code()})),
        )
    })
}

/// Journal row details for an action done with the server administrator password: no database user
/// did it.
pub fn by_server_admin(details: Value, server_admin: bool) -> Value {
    match (details, server_admin) {
        (Value::Object(mut map), true) => {
            map.insert("serverAdmin".into(), Value::Bool(true));
            Value::Object(map)
        }
        (other, _) => other,
    }
}
