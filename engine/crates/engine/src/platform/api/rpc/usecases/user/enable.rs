//! `user.enable {id}` — enables a disabled user.

use super::UserIdInput;
use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::usecase::Command;
use crate::users::User;

pub struct UserEnable;

impl Command for UserEnable {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Access;
    const NAME: &'static str = "user.enable";
    /// The database users (`admin_users`).
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::ADMIN_USERS);
    const DESCRIPTION: &'static str = "Увімкнути вимкненого користувача";
    const WORKFLOW: crate::usecase::Workflow = crate::usecase::Workflow {
        inverse: Some("user.disable"),
        ..crate::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const AUDIT_KIND: Option<crate::audit::AuditKind> = Some(crate::audit::AuditKind::Users);
    type Input = UserIdInput;
    type Output = kernel::Id;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<User>()
    }

    fn respond(
        &self,
        done: &kernel::Id,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<serde_json::Value> {
        Ok(serde_json::to_value(ctx.user(done)?)?)
    }

    fn execute(&self, input: UserIdInput, ctx: &mut WriteCtx<'_>) -> Result<kernel::Id> {
        ctx.set_user_disabled(&input.id, false).map(|u| u.id)
    }
}
