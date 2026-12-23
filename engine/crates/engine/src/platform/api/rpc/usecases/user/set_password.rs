//! `user.setPassword {id, password, currentPassword?, mustChangePassword?}` — sets a password.
//! Changing your own existing password requires the current one. For another user,
//! `mustChangePassword` (default `false`) asks them to set their own at the first login. A password
//! cannot be cleared (a user without one does not log in): an empty one is 1001.

use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::usecase::Command;

crate::input! {
    #[derive(Debug)]
    pub struct UserSetPasswordInput {
        id: ["required", "uuid"],
        password: ["string", {"max_length": 128}],
        currentPassword: "string",
        mustChangePassword: "boolean",
    }
}

crate::receipt! {
    /// Whether the user has a password now: the receipt of `user.setPassword`.
    #[derive(schemars::JsonSchema)]
    pub struct SetPasswordOutput {
        pub id: kernel::Id,
        pub has_password: bool,
    }
}

pub struct UserSetPassword;

impl Command for UserSetPassword {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Access;
    const NAME: &'static str = "user.setPassword";
    /// Own password needs no permission, another user's needs `admin_users`.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::self_or(
        &crate::platform::access::ADMIN_USERS,
        crate::usecase::Subject::User("id"),
    );
    const DESCRIPTION: &'static str = "Задати пароль користувача";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const AUDIT_KIND: Option<crate::audit::AuditKind> = Some(crate::audit::AuditKind::Users);
    /// No such user; an agent user has no password (it works with tokens only).
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::Business,
    ];
    const SECRET_PARAMS: &'static [&'static str] = &["password", "currentPassword"];
    type Input = UserSetPasswordInput;
    type Output = SetPasswordOutput;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: UserSetPasswordInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<SetPasswordOutput> {
        let user = ctx.set_user_password(
            &input.id,
            input.password.as_deref(),
            input.current_password.as_deref(),
            input.must_change_password == Some(true),
        )?;
        Ok(SetPasswordOutput {
            id: user.id,
            has_password: user.has_password,
        })
    }
}
