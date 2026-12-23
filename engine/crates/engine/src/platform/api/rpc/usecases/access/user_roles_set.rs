//! `access.userRoles.set {user, roles}` gives a user exactly these roles (codes, in this order;
//! with `[]`, none, so the user has only basic access). It is rejected if it would leave the
//! database without an enabled user with «Користувачі й ролі». Returns the user's effective
//! permissions.

use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::platform::access::roles::Effective;
use crate::usecase::{Command, ErrorCode};

crate::input! {
    #[derive(Debug)]
    pub struct AccessUserRolesSetInput {
        user: ["required", "uuid"],
        roles: ["required", {"list_of": ["required", "string"]}],
    }
}

pub struct AccessUserRolesSet;

impl Command for AccessUserRolesSet {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Access;
    const NAME: &'static str = "access.userRoles.set";
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::ADMIN_USERS);
    const DESCRIPTION: &'static str = "Ролі користувача";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const AUDIT_KIND: Option<crate::audit::AuditKind> = Some(crate::audit::AuditKind::Users);
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound, ErrorCode::Business];
    type Input = AccessUserRolesSetInput;
    type Output = kernel::Id;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Effective>()
    }

    fn respond(
        &self,
        done: &kernel::Id,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<serde_json::Value> {
        Ok(serde_json::to_value(ctx.access_effective(done, None)?)?)
    }

    fn execute(
        &self,
        input: AccessUserRolesSetInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<kernel::Id> {
        let user = input.user.into_inner();
        ctx.set_access_user_roles(&user, &input.roles).map(|_| user)
    }
}
