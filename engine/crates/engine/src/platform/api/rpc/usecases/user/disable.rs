//! `user.disable {id}` — disables a user: login is rejected, the server ends the user's sessions,
//! and the name stays in the journal. The last active user and «Система» cannot be disabled.

use super::UserIdInput;
use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::usecase::Command;
use crate::usecase::Consent;
use crate::users::User;

pub struct UserDisable;

impl Command for UserDisable {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Access;
    const NAME: &'static str = "user.disable";
    /// The database users (`admin_users`).
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::ADMIN_USERS);
    const DESCRIPTION: &'static str =
        "Вимкнути користувача: без входу й сеансів, ім'я лишається в журналі";
    /// No such user; the last administrator cannot be disabled.
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::Business,
    ];
    const WORKFLOW: crate::usecase::Workflow = crate::usecase::Workflow {
        inverse: Some("user.enable"),
        ..crate::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const AUDIT_KIND: Option<crate::audit::AuditKind> = Some(crate::audit::AuditKind::Users);
    const CONSENT: Consent = Consent::Ask("Вимкнути користувача: його сеанси буде завершено");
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
        ctx.set_user_disabled(&input.id, true).map(|u| u.id)
    }
}
