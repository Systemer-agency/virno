//! `access.role.list {includeDeleted?}` returns the database's roles, system and custom, sorted by
//! name in Ukrainian alphabetical order, each with its number of users.

use crate::error::Result;
use crate::platform::access::roles::RoleSummary;
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct AccessRoleListInput {
        includeDeleted: [{"default": false}, "boolean"],
    }
}

pub struct AccessRoleList;

impl Query for AccessRoleList {
    const NAME: &'static str = "access.role.list";
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::ADMIN_USERS);
    const DESCRIPTION: &'static str = "Ролі бази";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Speed = crate::usecase::Fast;
    type Input = AccessRoleListInput;
    type Output = Vec<RoleSummary>;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: AccessRoleListInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<Vec<RoleSummary>> {
        ctx.access_roles(input.include_deleted)
    }
}
