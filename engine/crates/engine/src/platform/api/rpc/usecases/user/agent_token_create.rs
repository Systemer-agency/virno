//! `user.agentToken.create {label?, access}` — the calling user issues a long-lived agent token to
//! **themselves**: an LLM agent or a script calls the API with it on that user's behalf and with
//! that user's access. The token appears only in this answer; the database keeps its SHA-256. Only
//! a person can issue tokens (`x-agent: NEVER`: an agent token cannot), and «Система» issues none.
//! The token belongs to the caller and reads what the caller reads.

use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::usecase::{Command, ErrorCode, Secret};
use crate::users::{IssuedAgentToken, NewAgentToken, TokenAccess};

crate::input! {
    #[derive(Debug)]
    pub struct AgentTokenCreateInput {
        label: ["trim", "string", {"max_length": 100}],
        access: ["required", {"one_of": TokenAccess}],
    }
}

pub struct AgentTokenCreate;

crate::receipt! {
    /// What `user.agentToken.create` wrote: the token (a [`Secret`]: the receipt is
    /// never kept, a repeat of its `requestId` is refused) and its public id.
    pub struct AgentTokenIssued {
        pub token: Secret<String>,
        pub id: kernel::Id,
    }
}

impl Command for AgentTokenCreate {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Access;
    const NAME: &'static str = "user.agentToken.create";
    const DESCRIPTION: &'static str =
        "Видати собі токен ШІ-агента (показується один раз): агент діятиме від вашого імені";
    const DETAILS: &'static str = "Видати собі токен ШІ-агента (показується один раз): агент діє від вашого імені й бачить усе, що бачите ви; «Система» токена не видає (1006).";
    const AGENT: crate::usecase::AgentPolicy = crate::usecase::AgentPolicy::Never;
    /// Anyone who has logged in can issue a token to themselves; the agent has that person's roles.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const AUDIT_KIND: Option<crate::audit::AuditKind> = Some(crate::audit::AuditKind::Users);
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::Business, ErrorCode::Conflict];
    // The answer is the token and the database keeps only its hash: the receipt holds a `Secret`,
    // so it is not stored for a repeat with the same `requestId`, and the repeat is rejected.
    const SECRET_REPEAT: &'static str = "Токен уже видано цим запитом; видайте новий";
    type Input = AgentTokenCreateInput;
    type Output = AgentTokenIssued;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<IssuedAgentToken>()
    }

    /// The token and the token as `user.agentToken.list` shows it.
    fn respond(
        &self,
        done: &AgentTokenIssued,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<serde_json::Value> {
        Ok(serde_json::to_value(IssuedAgentToken {
            token: done.token.clone(),
            info: ctx.agent_token(&done.id.to_string())?,
        })?)
    }

    fn execute(
        &self,
        input: AgentTokenCreateInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<AgentTokenIssued> {
        let issued = ctx.create_agent_token(NewAgentToken {
            // saturate: an optional parameter: a token without a label has an empty one
            label: input.label.unwrap_or_default(),
            access: input.access.get(),
        })?;
        Ok(AgentTokenIssued {
            id: kernel::Id::parse(&issued.info.id)
                .map_err(|_| crate::error::Error::internal("ід токена агента — не UUID"))?,
            token: issued.token,
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::usecase::CommandReceipt;

    /// The token is given once (`x-receipt: CREDENTIAL`): a receipt that holds a
    /// [`super::Secret`] is a credential, not a record of fields.
    #[test]
    fn the_receipt_of_a_new_token_is_a_credential() {
        const { assert!(<super::AgentTokenIssued as CommandReceipt>::SECRET) };
        assert_eq!(
            <super::AgentTokenIssued as CommandReceipt>::KIND,
            "CREDENTIAL"
        );
    }
}
