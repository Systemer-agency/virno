//! `session.list {}` — the sessions of the caller's base («Хто працює»): who, since when, from
//! which computer, and what each has open (`editing`). The list comes from `sys_core_auth_sessions`
//! of the database, so a session opened through another process or before a restart is included;
//! what each has open comes from the presence board of this process.

use engine::Error;
use engine::usecase::NoInput;

use crate::usecases::{Ctx, ServerUseCase};

/// What a session has open.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
pub struct OpenObject {
    /// `document:<id>` or `catalog:<id>`.
    pub object: String,
    pub label: String,
    /// What the window does with it.
    #[schemars(with = "engine::platform::presence::PresenceMode")]
    pub mode: String,
}

/// The user of a session.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
pub struct SessionRowUser {
    pub id: engine::kernel::Id,
    pub name: String,
}

/// A session in the current database.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SessionRow {
    pub id: String,
    pub user: SessionRowUser,
    pub since: String,
    pub last_seen_at: String,
    /// The address of the session's computer. Never returned to an agent token, stored or delegated
    /// (the `HiddenFromAgents` row of the «method → feature» table).
    #[serde(skip_serializing_if = "for_a_person")]
    pub peer: String,
    /// The browser and the system of the session. Never returned to an agent token, stored or
    /// delegated (the row `HiddenFromAgents` of the table «method → feature»).
    #[serde(skip_serializing_if = "for_a_person")]
    pub agent: String,
    /// Whether this is the caller's session.
    #[serde(rename = "self")]
    pub is_self: bool,
    pub editing: Vec<OpenObject>,
}

/// Never skips: a person always gets the field, and the dispatcher removes it from an agent's
/// response after the call (`crate::rpc::features`, `HiddenFromAgents`). The attribute is what
/// makes the field optional in the result description (`rpc.discover`), which holds for both
/// callers.
fn for_a_person<T>(_: &T) -> bool {
    false
}

#[derive(Default)]
pub struct List;

impl ServerUseCase for List {
    const NAME: &'static str = "session.list";
    const ACCESS: crate::usecases::ServerAccess =
        crate::usecases::ServerAccess::Base(engine::usecase::Access::Public);
    const DESCRIPTION: &'static str =
        "Сеанси поточної бази: хто працює, з якого комп'ютера, що відкрито";
    const APP_MODE_ONLY: bool = false;
    const READ_ONLY: bool = true;
    type Input = NoInput;
    type Output = Vec<SessionRow>;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, _input: NoInput, ctx: &mut Ctx<'_>) -> Result<Vec<SessionRow>, Error> {
        let me = ctx.session_info()?;
        let (app, services) = (ctx.app(), ctx.services());
        ctx.with_base(&me.base, |conn| {
            let sessions = services.auth.sessions_of(conn, &me.base)?;
            // What each has open: the live marks of `presence.set` on the board of this process.
            let live = engine::platform::presence::live(conn, crate::clock::now())?;
            let open: Vec<Vec<(String, String)>> = sessions
                .iter()
                .map(|s| {
                    live.iter()
                        .filter(|p| p.session_id == s.id)
                        .map(|p| (p.object.clone(), p.mode.clone()))
                        .collect()
                })
                .collect();
            Ok(rows(app, conn, &me, sessions, open))
        })
    }
}

/// The rows of `session.list`.
fn rows(
    app: &engine::App,
    conn: &rusqlite::Connection,
    me: &crate::auth::SessionInfo,
    sessions: Vec<crate::auth::SessionInfo>,
    open: Vec<Vec<(String, String)>>,
) -> Vec<SessionRow> {
    // The caller's session: a delegated token rests on the login session it was issued from
    // (`delegated:<label>:<session>` is not a row of `sys_core_auth_sessions`).
    let mine = match me.grant.as_ref().map(|g| &g.source) {
        Some(engine::users::GrantSource::Delegated { session_id, .. }) => session_id.as_str(),
        Some(engine::users::GrantSource::Stored { .. }) | None => me.id.as_str(),
    };
    sessions
        .into_iter()
        .zip(open)
        .map(|(s, open)| {
            let editing = open
                .into_iter()
                .map(|(object, mode)| OpenObject {
                    label: super::super::presence::object_label(app, conn, &object),
                    object,
                    mode,
                })
                .collect();
            SessionRow {
                is_self: s.id == mine,
                id: s.id,
                user: SessionRowUser {
                    id: s.user_id,
                    name: s.user_name,
                },
                since: s.since,
                last_seen_at: s.last_seen_at,
                peer: s.peer,
                agent: s.agent,
                editing,
            }
        })
        .collect()
}
