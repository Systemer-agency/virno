//! `access.role.get {id | code}` returns a role card: its bricks, roles and permissions (unknown
//! ones marked), how many permissions it grants, its users and, for a copy, what its system source
//! grants that the copy does not.

use crate::error::Result;
use crate::platform::access::roles::RoleView;
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct AccessRoleGetInput {
        id: "uuid",
        code: ["trim", "string"],
    }
}

pub struct AccessRoleGet;

impl Query for AccessRoleGet {
    const NAME: &'static str = "access.role.get";
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::ADMIN_USERS);
    const DESCRIPTION: &'static str = "Роль: склад, права, користувачі";
    const DETAILS: &'static str = "Роль — за id або code.";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Speed = crate::usecase::Fast;
    type Input = AccessRoleGetInput;
    type Output = RoleView;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: AccessRoleGetInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<RoleView> {
        let id = input.id.map(|i| i.into_inner());
        let role = ctx.access_role_ref(id.as_ref(), input.code.as_deref())?;
        ctx.access_role_view(&role)
    }
}
