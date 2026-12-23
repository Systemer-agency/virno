//! Agent tokens on the server: the bearer token that an LLM agent or a script uses instead of a
//! login session.
//!
//! * A token is `<baseId>.agt_<id>_<secret>`: as in a login token, the prefix tells which database
//!   to open, and the database checks the rest (`engine::users`, the SHA-256 of the secret compared
//!   in constant time). The engine issues `agt_…` and the server puts the database id in front
//!   ([`with_base`]). It comes in `Authorization: Bearer`, like a login token.
//! * The call runs as the user who issued the token (the agent acts on their behalf with their
//!   access; a user of the kind `AGENT` of a database of 0.10.0 keeps its tokens), with the grant
//!   of the token, and is marked «через ШІ-агента» in the journal. The dispatcher checks the grant
//!   in one place, `engine::platform::api::access::authorize`: the engine for its methods, the
//!   server ([`authorize`]) for its own (`infobase.*`, `session.*`, … are administration, never for
//!   agents).
//! * An agent token is not a session: «Хто працює» does not list it, only a revocation or a
//!   disabled user ends it, and it never expires from idleness (it is long-lived).

use engine::platform::api::access::{self, MethodAccess};
use engine::{App, Error, ReadCtx};
use serde_json::Value;

use crate::auth::{Caller, SessionInfo};
use crate::usecases::Method;

/// The «session» of an agent token whose database is open in `conn` (`base` — the prefix of the
/// token): the user of the token with the grant; 1007 for an invalid, revoked or disabled one. Only
/// reads, so a read connection is enough; the use of the token is recorded later, as a service
/// write.
pub fn resolve(
    app: &App,
    conn: &rusqlite::Connection,
    base: &str,
    token: &str,
    caller: &Caller,
) -> Result<SessionInfo, Error> {
    let actor = ReadCtx::new(app, conn).agent_actor(token, &caller.peer)?;
    let grant = actor.agent.clone();
    let now = engine::Stamp::now().to_string();
    Ok(SessionInfo {
        // saturate: an actor without a session gets an empty session id in the session info
        id: actor.session_id.clone().unwrap_or_default(),
        base: base.to_string(),
        token_hash: String::new(),
        user_id: actor.user_id,
        user_name: actor.user_name,
        has_password: false,
        since: now.clone(),
        last_seen_at: now,
        peer: caller.peer.clone(),
        agent: if caller.agent.is_empty() {
            "агент".into()
        } else {
            caller.agent.clone()
        },
        grant,
        delegation: None,
    })
}

/// The level of the stored agent `token` of the database open in `conn`, read before its message is
/// planned: one read of its row by primary key on a read connection, the hash compared in constant
/// time. This is the same check as in [`resolve`] (`ReadCtx::agent_actor`), with nothing written.
/// `Ok(None)` means the token gives no session (unknown, a wrong secret, revoked, of a disabled
/// user): its every call is rejected with 1007, so it writes nothing. `Err` means the database
/// cannot tell right now.
pub fn level(
    app: &App,
    conn: &rusqlite::Connection,
    token: &str,
) -> Result<Option<engine::users::TokenAccess>, Error> {
    match ReadCtx::new(app, conn).agent_actor(token, "") {
        Ok(actor) => Ok(actor.agent.map(|g| g.access)),
        Err(Error::Auth { .. }) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Checks a server method called with an agent token, with the same function the engine runs for
/// its methods (the strict params apply to every call: `crate::access::check`).
pub fn authorize(who: Option<&SessionInfo>, m: &Method) -> Result<(), Error> {
    let Some(grant) = who.and_then(|s| s.grant.as_ref()) else {
        return Ok(());
    };
    access::authorize(
        grant,
        MethodAccess {
            name: m.name(),
            effect: m.ext().effect,
            agent: m.ext().agent,
            read_dry_run: false,
        },
        // A method of the server is never a dry run (`dryRun` is a plan of the engine).
        false,
    )
}

/// Puts the database id in front of the `token` in the response of `user.agentToken.create`, which
/// makes it the value of `Authorization: Bearer`.
pub fn with_base(response: &mut Value, base: &str) {
    let Some(token) = response.get_mut("result").and_then(|r| r.get_mut("token")) else {
        return;
    };
    if let Some(t) = token.as_str()
        && t.starts_with(engine::users::AGENT_TOKEN_PREFIX)
    {
        *token = Value::String(format!("{base}.{t}"));
    }
}
