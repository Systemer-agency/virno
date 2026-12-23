//! `user.update {id, version, name?, position?}` — renames a user or changes the position
//! (optimistic version: a stale form is 1005).

use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::usecase::Command;
use crate::users::User;

crate::input! {
    #[derive(Debug)]
    pub struct UserUpdateInput {
        id: ["required", "uuid"],
        version: ["required", "positive_integer"],
        name: ["trim", "string", {"max_length": 100}],
        position: ["trim", "string", {"max_length": 100}],
    }
}

pub struct UserUpdate;

impl Command for UserUpdate {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Access;
    const NAME: &'static str = "user.update";
    /// The database users (`admin_users`).
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::ADMIN_USERS);
    const DESCRIPTION: &'static str = "Зміна імені або посади користувача";
    /// No such user; changed by someone else (`version`); the name is taken.
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::Conflict,
        crate::usecase::ErrorCode::Business,
    ];
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const AUDIT_KIND: Option<crate::audit::AuditKind> = Some(crate::audit::AuditKind::Users);
    type Input = UserUpdateInput;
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

    fn execute(&self, input: UserUpdateInput, ctx: &mut WriteCtx<'_>) -> Result<kernel::Id> {
        ctx.update_user(
            &input.id,
            input.version,
            input.name.as_deref(),
            input.position.as_deref(),
        )
        .map(|u| u.id)
    }
}
