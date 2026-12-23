//! `access.effective.get {user?, permission?}` returns a user's effective permissions (the caller's
//! own without `user`) and why the user has each: «через роль «Казначей» → «Банк і каса: робота»»,
//! «тягне «Проведення: Списання з рахунку»». With `permission`, only that one, whether held or not,
//! and the roles that grant it. With `brief`, only the user's roles and the number of permissions,
//! without the list: the client uses it to tell a user without roles «Вам ще не надано прав у цій
//! базі».

use crate::error::Result;
use crate::platform::access::roles::Effective;
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct AccessEffectiveGetInput {
        user: "uuid",
        permission: ["trim", "string"],
        brief: [{"default": false}, "boolean"],
    }
}

pub struct AccessEffectiveGet;

impl Query for AccessEffectiveGet {
    const NAME: &'static str = "access.effective.get";
    const ACCESS: crate::usecase::Access = crate::usecase::Access::self_or(
        &crate::platform::access::ADMIN_USERS,
        crate::usecase::Subject::User("user"),
    );
    const DESCRIPTION: &'static str = "Права користувача з поясненням";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Speed = crate::usecase::Fast;
    type Input = AccessEffectiveGetInput;
    type Output = Effective;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: AccessEffectiveGetInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<Effective> {
        let user = match input.user {
            Some(u) => u.into_inner(),
            None => ctx.actor().user_id,
        };
        let mut effective = ctx.access_effective(&user, input.permission.as_deref())?;
        if input.brief {
            effective.permissions.clear();
        }
        Ok(effective)
    }
}
