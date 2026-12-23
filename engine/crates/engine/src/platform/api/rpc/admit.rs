//! Who may call: the actor of a call (a user who is disabled or does not exist in the database is
//! rejected) and the access step inside the call's transaction, the object part, which turns the
//! proof from the static part into the proof of access [`Granted`].

// All steps of the dispatcher stay at one level of abstraction.
#![deny(clippy::too_many_lines, clippy::cognitive_complexity)]

use rusqlite::Connection;

use super::plan::{CallPlan, Kind};
use super::tx::CallTx;
use crate::app::App;
use crate::ctx::Actor;
use crate::error::{AuthErrorKind, Error, Result};
use crate::platform::access::AccessView;
use crate::platform::api::access::key::{self, Static};
use crate::usecase::Granted;

/// Rejects (1007) a call by a user who is disabled or does not exist in the database.
pub(super) fn check_actor(conn: &Connection, actor: &Actor) -> Result<()> {
    if actor.is_system() {
        return Ok(());
    }
    let row: Option<(String, bool)> = rusqlite::OptionalExtension::optional(
        conn.prepare_cached("SELECT name, disabled FROM pri_core_users WHERE id = ?1")?
            .query_row([actor.user_id], |r| Ok((r.get(0)?, r.get(1)?))),
    )?;
    match row {
        None => Err(Error::auth(
            AuthErrorKind::UnknownUser,
            "Користувача не знайдено в цій базі. Увійдіть знову",
        )),
        Some((name, true)) => Err(Error::auth(
            AuthErrorKind::UserDisabled,
            format!("Користувача «{name}» вимкнено. Зверніться до колеги, щоб увімкнути його"),
        )),
        Some(_) => Ok(()),
    }
}

/// The access step inside the call's transaction `tx`: it checks the actor of a writing call again
/// (a call committed while this one waited for the lock may have disabled the user), then the
/// object part of `ACCESS` (the stored objects the params name), before the handler and before the
/// stored response of a `requestId`. The key carries the params the static part checked, and the
/// stored response and the handler take them from the proof.
pub(super) fn object<'m, K: Kind>(
    app: &App,
    passed: Static<'m>,
    view: &AccessView,
    tx: &CallTx<'_>,
    plan: &CallPlan<K>,
) -> Result<Granted<'m>> {
    if plan.operation().is_some() {
        check_actor(tx, passed.actor())?;
    }
    Ok(Granted::from_key(key::checked(passed, view, tx, app)?))
}
