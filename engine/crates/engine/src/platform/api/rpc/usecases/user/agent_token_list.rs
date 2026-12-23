//! `user.agentToken.list {user?, includeRevoked?}` — the agent tokens of the database users (of one
//! user with `user`), newest first. It never returns a secret, only the token's user, label, last 4
//! characters, access, who issued it and when it was used. A caller sees their own tokens without
//! any permission and other users' tokens with `admin_users`; without `user`, the list of a caller
//! lacking it holds only their own. Agents can never call it (`x-agent: NEVER`).

use schemars::JsonSchema;
use serde::Serialize;

use crate::error::Result;
use crate::usecase::Query;
use crate::users::AgentToken;

crate::input! {
    #[derive(Debug)]
    pub struct AgentTokenListInput {
        user: "uuid",
        includeRevoked: "boolean",
    }
}

/// The tokens.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AgentTokenListOutput {
    pub items: Vec<AgentToken>,
}

pub struct AgentTokenList;

impl Query for AgentTokenList {
    const NAME: &'static str = "user.agentToken.list";
    /// Own tokens need no permission, another user's need `admin_users`; without `user`, all tokens
    /// for `admin_users` and own ones otherwise (the handler).
    const ACCESS: crate::usecase::Access = crate::usecase::Access::self_or(
        &crate::platform::access::ADMIN_USERS,
        crate::usecase::Subject::User("user"),
    );
    const DESCRIPTION: &'static str = "Токени ШІ-агентів користувачів бази";
    const AGENT: crate::usecase::AgentPolicy = crate::usecase::AgentPolicy::Never;
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Speed = crate::usecase::Fast;
    type Input = AgentTokenListInput;
    type Output = AgentTokenListOutput;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: AgentTokenListInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<AgentTokenListOutput> {
        let me = &ctx.actor().user_id;
        let user = match input.user.as_deref() {
            Some(u) => Some(u),
            None if ctx.access().can(crate::platform::access::Perm::special(
                &crate::platform::access::ADMIN_USERS,
            )) =>
            {
                None
            }
            None => Some(me),
        };
        Ok(AgentTokenListOutput {
            // saturate: an optional parameter: revoked tokens are hidden unless asked
            items: ctx.agent_tokens(user, input.include_revoked.unwrap_or(false))?,
        })
    }
}
