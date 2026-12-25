//! `session.*`: who is working in the database now, and ending another user's session.

pub mod agent_token_create;
pub mod end;
pub mod list;

use engine::kernel::Id;
use engine::{Actor, App};
use serde_json::json;

use crate::auth::{AuthService, SessionInfo};
use crate::services::Services;

/// Ends a session: its row in its database (every process sees it on its next request) with its
/// presence ([`crate::auth::life::TokenLifeTx::end`]), and the journal (`SESSION_END` on behalf of
/// `by`). The owner learns of it from the 1007 on the next call (such as the `changes.since` poll),
/// with the reason and who ended it. Failures are only logged, since ending a session must not fail
/// the call that ends it.
pub fn end_session(app: &App, sv: &Services, s: &SessionInfo, reason: &str, by: &Actor) {
    let r = sv.with_base(app, &s.base, |conn| {
        end_on(app, sv, conn, s, reason, by, true)
    });
    if let Err(e) = r {
        tracing::warn!(session = %s.id, "сеанс не завершено коректно: {e}");
    }
}

/// Ends session `s` on `conn`, the connection to its database that the caller holds under that
/// database's mutex, so the session check and the end happen in one acquisition. Writes the row
/// and, with `journal`, the `SESSION_END` event and the `SESSION` feed change. A database about to
/// be deleted or replaced is not migrated for this, so it may have no journal of this version; its
/// feed gets `"*"`. `by` is who ended it, and it is always named: a call without a user is
/// «Система» ([`Actor::system`]), never the session owner, who did nothing.
pub fn end_on(
    app: &App,
    sv: &Services,
    conn: &mut rusqlite::Connection,
    s: &SessionInfo,
    reason: &str,
    by: &Actor,
    journal: bool,
) -> Result<(), engine::Error> {
    end_with(app, &sv.auth, conn, s, reason, by, journal)
}

/// [`end_on`] that takes the session service itself: the console (`ledgerd user set-password`) has
/// no [`Services`], only the database file.
fn end_with(
    app: &App,
    auth: &AuthService,
    conn: &mut rusqlite::Connection,
    s: &SessionInfo,
    reason: &str,
    by: &Actor,
    journal: bool,
) -> Result<(), engine::Error> {
    // Writes the row, the journal and the `session` feed change in one transaction.
    auth.write(conn, |tx| {
        tx.end(s, reason, Some(&by.user_id))?;
        if !journal {
            return Ok(());
        }
        app.write_user_event(
            tx.conn(),
            by,
            "session.end",
            &s.user_id,
            "SESSION_END",
            json!({"sessionId": s.id, "peer": s.peer, "reason": reason}),
        )?;
        record_change(app, tx.conn(), by, &s.id, "ENDED")
    })
}

/// Records the `session` change in the database feed: session `id` began (`LOGIN`), was ended by
/// its owner (`LOGOUT`), or was ended by someone else, by disabling the user, … (`ENDED`). Every
/// client with the «Сеанси» screen open re-reads `session.list`. Presence (who opened what) is not
/// in the feed; the screen re-reads the list while it is open.
pub(crate) fn record_change(
    app: &App,
    conn: &mut rusqlite::Connection,
    actor: &Actor,
    id: &str,
    action: &str,
) -> Result<(), engine::Error> {
    app.record_changes(conn, actor, &[engine::Change::new("SESSION", id, action)])
}

/// The reason of the sessions a change of the password ended:
/// 1007 `SESSION_ENDED` «Пароль змінено. Увійдіть з новим паролем» at their next
/// call, `SESSION_END` in the journal with it.
pub const PASSWORD_CHANGED: &str = "PASSWORD_CHANGED";

/// Ends on `conn` (database `base`, under its mutex) every open session of `user` other than
/// `except` (the session that changed its own password; `None` ends them all), because the call
/// holding the same mutex disabled the user (`USER_DISABLED`) or gave them another password
/// ([`PASSWORD_CHANGED`]). The sessions are read from the database, so those served by another
/// process (or before a restart) end too, as do idle rows, so that a longer idle limit set later
/// cannot reopen them. Their owners get 1007 with `reason` on their next call. Inside an open
/// transaction (`AuthService::write` nests), ending them is part of that transaction, so the
/// password and the session ends commit together or not at all. Returns how many were ended.
#[expect(
    clippy::too_many_arguments,
    reason = "the application, the sessions, the connection, the base, whose sessions, which one stays, why and who"
)]
pub fn end_user_sessions_on(
    app: &App,
    auth: &AuthService,
    conn: &mut rusqlite::Connection,
    base: &str,
    user: &Id,
    except: Option<&str>,
    reason: &str,
    by: &Actor,
) -> Result<usize, engine::Error> {
    // The user may be disabled already: the open rows of the user, not of the active users.
    let list = auth.open_sessions_of_user(conn, base, user)?;
    let mut ended = 0;
    for s in list.iter().filter(|s| except != Some(s.id.as_str())) {
        end_with(app, auth, conn, s, reason, by, true)?;
        ended += 1;
    }
    Ok(ended)
}

/// Runs a call that may set a password (`user.setPassword`, the dispatcher's
/// `After::EndSessionsOnPasswordChange` feature) on `conn` of `base` (with its mutex held) as
/// `actor`, and ends the sessions of the user whose password it set, all in **one transaction**. So
/// no call of an old session can happen between the new password and the end, either in this
/// process (the mutex) or in another (the commit). `call` returns its response and the user whose
/// password it set (`None` if it was rejected, in which case nothing ends). Changing your own
/// password keeps the session that changed it; changing someone else's ends all of theirs. If
/// ending a session fails, the password change is rolled back and the error is returned.
///
/// The write transaction is opened only on a connection that writes. The dispatcher puts a call on
/// a read connection (`PRAGMA query_only`) when its access is rejected before it runs (an agent
/// token never sets a password, `x-effect` ADMIN: `rpc::plan`). There the call returns its own
/// rejection (1007), like any rejected call, and nothing is written that could end a session (so it
/// is not -32603 «a readonly database»).
pub fn changing_password<T>(
    app: &App,
    auth: &AuthService,
    conn: &mut rusqlite::Connection,
    base: &str,
    actor: &Actor,
    call: impl FnOnce(&mut rusqlite::Connection) -> (T, Option<Id>),
) -> Result<T, engine::Error> {
    if reads_only(conn)? {
        let (out, changed) = call(conn);
        // A read connection writes no password; should a call ever say it set one there, its
        // sessions could not end with it: refused rather than answered.
        if changed.is_some() {
            return Err(engine::Error::internal(
                "пароль на з'єднанні читання: сеанси не завершено",
            ));
        }
        return Ok(out);
    }
    // The writer of the sessions owns the transaction: the memory of the live tokens learns the new
    // password and the ends after their commit.
    auth.write(conn, |tx| {
        let (out, changed) = call(tx.conn());
        if let Some(user) = changed {
            end_user_sessions_on(
                app,
                auth,
                tx.conn(),
                base,
                &user,
                own_session(actor, &user),
                PASSWORD_CHANGED,
                actor,
            )?;
        }
        Ok(out)
    })
}

/// Checks the current password a call changes the actor's own one with (`user.setPassword`,
/// `currentPassword`) as an attempt of a login ([`AuthService::attempt`]): an open session is no way
/// to try passwords without a pause. It runs before the call and outside its transaction, which a
/// refusal rolls back, so each call of a batch counts. The method checks the password again itself.
///
/// There is nothing to check for another user's password (the method needs a permission for it),
/// for a call without a current password, for a user who has none, and on a read connection
/// ([`changing_password`]: the call is refused there).
pub fn check_current_password(
    app: &App,
    auth: &AuthService,
    conn: &rusqlite::Connection,
    base: &str,
    actor: &Actor,
    peer: &str,
    params: &serde_json::Value,
) -> Result<(), engine::Error> {
    use serde_json::Value;
    let of_another = params
        .get("id")
        .and_then(Value::as_str)
        // saturate(input): an id that is not one names nobody else: the attempt counts for the actor
        .and_then(|id| Id::parse(id).ok())
        .is_some_and(|id| id != actor.user_id);
    if of_another || reads_only(conn)? {
        return Ok(());
    }
    let refuse = |text: &str| Err(engine::Error::field("currentPassword", text));
    let given = match params.get("currentPassword") {
        None | Some(Value::Null) => return Ok(()),
        Some(Value::String(given)) if given.is_empty() => return Ok(()),
        Some(Value::String(given)) => given,
        // The validation of the method would turn a number into a text and check it uncounted.
        Some(Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_)) => {
            return refuse("Поточний пароль має бути текстом");
        }
    };
    let Some(hash) = engine::ReadCtx::new(app, conn).user_password_hash(&actor.user_id)? else {
        return Ok(());
    };
    if auth.attempt(conn, base, &actor.user_id, peer, (given, &hash))? {
        Ok(())
    } else {
        refuse("Неправильний поточний пароль")
    }
}

/// Whether `conn` is a read connection of the pool (`store::set_query_only`).
fn reads_only(conn: &rusqlite::Connection) -> Result<bool, engine::Error> {
    Ok(store::is_query_only(conn)?)
}

/// The session to keep when `actor` set the password of `user`: the actor's own login session if it
/// is their own password, none for someone else's (an agent token never sets a password: `x-effect`
/// ADMIN, and its id is not a row of `sys_core_auth_sessions` anyway).
fn own_session<'a>(actor: &'a Actor, user: &Id) -> Option<&'a str> {
    if actor.user_id != *user || actor.agent.is_some() {
        return None;
    }
    actor.session_id.as_deref()
}

/// «Олег Петренко (з 10:12, 192.168.1.15), Ірина Гнатюк (з 09:40, цей комп'ютер)».
pub fn describe(list: &[SessionInfo]) -> String {
    list.iter()
        .map(|s| {
            let at = engine::audit::diff::when_text(&s.since);
            let peer = if s.peer == "local" {
                "цей комп'ютер".to_string()
            } else {
                s.peer.clone()
            };
            format!("{} (з {at}, {peer})", s.user_name)
        })
        .collect::<Vec<_>>()
        .join(", ")
}
