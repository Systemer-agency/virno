//! `user.agentToken.revoke {id}` — revokes an agent token: its next call gets 1007 `SESSION_ENDED`.
//! Only a person can revoke tokens: their own without any permission, those of another user with
//! `admin_users`.

use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::usecase::Consent;
use crate::usecase::{Command, ErrorCode};
use crate::users::AgentToken;

crate::input! {
    #[derive(Debug)]
    pub struct AgentTokenRevokeInput {
        id: ["trim", "required", "string", {"max_length": 64}],
    }
}

pub struct AgentTokenRevoke;

/// The user a token belongs to (`Subject::Via` of the access); `None` if there is no such token
/// (the handler answers 1004).
fn token_user(ctx: &crate::ctx::ReadCtx<'_>, id: &str) -> Result<Option<kernel::Id>> {
    match ctx.agent_token(id) {
        Ok(t) => Ok(Some(t.user.id)),
        Err(crate::error::Error::NotFound { .. }) => Ok(None),
        Err(e) => Err(e),
    }
}

impl Command for AgentTokenRevoke {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Access;
    const NAME: &'static str = "user.agentToken.revoke";
    /// Own token needs no permission, another user's needs `admin_users`.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::self_or(
        &crate::platform::access::ADMIN_USERS,
        crate::usecase::Subject::Via("id", token_user),
    );
    const DESCRIPTION: &'static str = "Відкликати токен агента";
    const AGENT: crate::usecase::AgentPolicy = crate::usecase::AgentPolicy::Never;
    const LABELS: &'static [(&'static str, &'static str)] = &[("id", "Токен агента")];
    const AUDIT_KIND: Option<crate::audit::AuditKind> = Some(crate::audit::AuditKind::Users);
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound, ErrorCode::Business];
    const CONSENT: Consent =
        Consent::Ask("Відкликати токен ШІ-агента: агент, що з ним працює, втратить доступ");
    type Input = AgentTokenRevokeInput;
    /// The id of the revoked token.
    type Output = kernel::Id;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<AgentToken>()
    }

    /// The revoked token as `user.agentToken.list` shows it.
    fn respond(
        &self,
        done: &kernel::Id,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<serde_json::Value> {
        Ok(serde_json::to_value(ctx.agent_token(&done.to_string())?)?)
    }

    fn execute(&self, input: AgentTokenRevokeInput, ctx: &mut WriteCtx<'_>) -> Result<kernel::Id> {
        let revoked = ctx.revoke_agent_token(&input.id)?;
        kernel::Id::parse(&revoked.id)
            .map_err(|_| crate::error::Error::internal("ід токена агента — не UUID"))
    }
}
