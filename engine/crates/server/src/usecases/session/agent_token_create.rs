//! `session.agentToken.create {access, label, ttlSeconds?}` →
//! `{token, access, label, ttlSeconds, expiresAt}`: a person gives an agent a token delegated from
//! their own login session, valid for minutes, with their rights and never more, and without a
//! database row. The token dies when the session ends, the user is disabled, the rights or password
//! change, the database is restored or reset, or the process restarts (`crate::auth_delegated`).
//!
//! * Only a person, for themselves: `AgentPolicy::Never` (an agent token gets 1007 `FORBIDDEN`);
//!   the call's session is required here (`ServerAccess::Base` lets a call without a session
//!   through where login is optional); it must be a login session; and the input names no user.
//! * `WRITE` only on a user action (the call is not marked `background`), otherwise 1007
//!   `FORBIDDEN`, `reason: NEEDS_PERSON`. `READ` may be renewed in the background.
//! * Connections: everything is read on a read connection (`Ctx::with_base_read`), never through
//!   the write queue. The write connection is taken only for the journal operation of a `WRITE`
//!   issue (at most one per session and label in 15 minutes, checked again under the lock).
//! * The response is stored nowhere (a server use case has no `requestId`), so repeating the call
//!   issues another token. The process log gets one `oblik::auth` line per issue, without the
//!   token.

use std::time::Duration;

use engine::users::TokenAccess;
use engine::{AuthErrorKind, Error};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::json;

use crate::auth::SessionInfo;
use crate::auth_delegated::{self, DEFAULT_TTL, WRITES_AN_HOUR, stamp};
use crate::usecases::{Ctx, ServerUseCase};

engine::input! {
    pub struct AgentTokenCreateInput {
        access: ["required", {"one_of": TokenAccess}],
        label: ["required", "string", {"like": "^[a-z][a-z0-9-]{0,31}$"}],
        ttlSeconds: ["integer", {"number_between": [60, 600]}],
    }
}

/// A delegated token of the caller's session, shown only in this response.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DelegatedToken {
    // A `Secret`: serializing it marks the response, so it is never compressed.
    /// The `Authorization: Bearer` value for `/rpc` and the agent channels; sealed except for the
    /// database part before the first dot.
    pub token: engine::usecase::Secret<String>,
    pub access: TokenAccess,
    pub label: String,
    /// The lifetime in seconds; the client counts it from the response by its own clock.
    pub ttl_seconds: u64,
    /// UTC moment the token stops.
    pub expires_at: String,
}

/// How often an issue of `WRITE` of one session and label is an operation of the journal.
const JOURNAL_EVERY: u64 = 15 * 60;

#[derive(Default)]
pub struct SessionAgentTokenCreate;

impl ServerUseCase for SessionAgentTokenCreate {
    const NAME: &'static str = "session.agentToken.create";
    /// Who can sign in to the database (`x-effect: ACCESS`).
    const EFFECT: engine::usecase::Effect = engine::usecase::Effect::Access;
    const ACCESS: crate::usecases::ServerAccess =
        crate::usecases::ServerAccess::Base(engine::usecase::Access::Public);
    /// Why there is no screen for it (`x-apiOnly`).
    const API_ONLY: Option<&'static str> = Some(
        "Делегований токен від сеансу бере сам агент чи помічник; людина видає токени на екрані «Адміністрування → Користувачі → Токени агентів»",
    );
    const DESCRIPTION: &'static str =
        "Делегований токен агента від свого сеансу: на хвилини, з правами людини";
    const DETAILS: &'static str =
        "Лише людина собі; WRITE — лише дією людини (без background). Строк 60–600 с (300).";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("access", "Рівень"),
        ("label", "Мітка"),
        ("ttlSeconds", "Строк"),
    ];
    const APP_MODE_ONLY: bool = false;
    const AGENT: engine::usecase::AgentPolicy = engine::usecase::AgentPolicy::Never;
    const SINCE: &'static str = engine::usecase::API_NEXT;
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[engine::usecase::ErrorCode::Business];
    type Input = AgentTokenCreateInput;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::Credential);
    type Output = DelegatedToken;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: AgentTokenCreateInput,
        ctx: &mut Ctx<'_>,
    ) -> Result<DelegatedToken, Error> {
        // Checked in this order: there is a session, it is a person's, and for `WRITE` this is a
        // user action.
        let who = ctx.session_info()?;
        if who.grant.is_some() || who.token_hash.is_empty() {
            return Err(forbidden(
                "Делегований токен видає людина зі свого сеансу, а не агент",
                "ADMIN",
            ));
        }
        let access = input.access.get();
        if access == TokenAccess::Write && !ctx.activity() {
            return Err(forbidden(
                "Право запису агентові дає людина своєю дією: натисніть кнопку чи клавішу у вікні програми",
                "NEEDS_PERSON",
            ));
        }
        let out_of_term = || Error::field("ttlSeconds", "Строк — від 60 до 600 секунд");
        let ttl_seconds = match input.ttl_seconds {
            None => DEFAULT_TTL,
            Some(t) => u64::try_from(t).map_err(|_| out_of_term())?,
        };
        let ttl = channel::Ttl::new(Duration::from_secs(ttl_seconds)).map_err(|_| out_of_term())?;
        let (app, services) = (ctx.app(), ctx.services());
        let fields = ctx.with_base_read(&who.base, |conn| {
            auth_delegated::fields_of(app, conn, &who, access, &input.label)
        })?;
        let now = services.now();
        let issued = auth_delegated::seal(
            &services.keys(),
            &services.binding(),
            &fields,
            &who.token_hash,
            ttl,
            now,
        )?;
        if access == TokenAccess::Write {
            journal_write(ctx, &who, &input.label, ttl_seconds, now)?;
            let in_hour = services.delegations.write_issued(&who.id, now);
            if in_hour > WRITES_AN_HOUR {
                tracing::warn!(
                    target: "oblik::auth",
                    base = %who.base,
                    userId = %who.user_id,
                    sessionId = %who.id,
                    count = in_hour,
                    "забагато видач делегованого токена з правом запису за годину: можливо, вікно програми скомпрометовано"
                );
            }
        }
        // Logs one line per issue, whether or not requests are logged, and never the token.
        tracing::info!(
            target: "oblik::auth",
            base = %who.base,
            userId = %who.user_id,
            sessionId = %who.id,
            access = access.code(),
            label = %input.label,
            ttlSeconds = ttl_seconds,
            "видано делегований токен агента"
        );
        Ok(DelegatedToken {
            token: engine::usecase::Secret::new(issued.token),
            access,
            label: input.label,
            ttl_seconds,
            expires_at: stamp(issued.expires),
        })
    }
}

/// 1007 `FORBIDDEN` with `reason`.
fn forbidden(message: &str, reason: &str) -> Error {
    Error::Auth {
        kind: AuthErrorKind::Forbidden,
        message: message.to_string(),
        data: Some(json!({"method": SessionAgentTokenCreate::NAME, "reason": reason})),
    }
}

/// Writes the journal operation for a `WRITE` issue (by design): a user action, like a login, at
/// most one per session and label in [`JOURNAL_EVERY`]. It is first looked up on a read connection
/// (if found, nothing is written and no queue is joined), then looked up again under the write
/// connection lock and written.
fn journal_write(
    ctx: &Ctx<'_>,
    who: &SessionInfo,
    label: &str,
    ttl_seconds: u64,
    now: u64,
) -> Result<(), Error> {
    let since = stamp(now.saturating_sub(JOURNAL_EVERY));
    // Reads this user's operations of this method and session within the window (a few at most: one
    // per label in 15 minutes) and takes the label from their details here.
    let recent = |conn: &rusqlite::Connection| -> Result<bool, Error> {
        let mut stmt = conn.prepare_cached(
            "SELECT l.details FROM pri_core_audit_operations o JOIN pri_core_audit_entries l ON l.op_id = o.id
             WHERE o.user_id = ?1 AND o.method = ?2 AND o.session_id = ?3 AND o.at >= ?4
               AND l.action = 'AGENT_DELEGATION'
             ORDER BY o.id DESC",
        )?;
        let details = stmt.query_map(
            rusqlite::params![who.user_id, SessionAgentTokenCreate::NAME, who.id, since],
            |r| r.get::<_, String>(0),
        )?;
        for d in details {
            let d: serde_json::Value = serde_json::from_str(&d?)?;
            if d["label"] == label {
                return Ok(true);
            }
        }
        Ok(false)
    };
    if ctx.with_base_read(&who.base, |conn| recent(conn))? {
        return Ok(());
    }
    let app = ctx.app();
    ctx.with_base_write(&who.base, |conn| {
        if recent(conn)? {
            return Ok(());
        }
        app.write_user_event(
            conn,
            &who.actor(),
            SessionAgentTokenCreate::NAME,
            &who.user_id,
            "AGENT_DELEGATION",
            json!({"access": TokenAccess::Write.code(), "label": label, "ttlSeconds": ttl_seconds, "sessionId": who.id}),
        )
    })
}
