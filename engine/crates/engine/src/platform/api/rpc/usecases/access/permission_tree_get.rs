//! `access.permissionTree.get {brick?}` returns the build's permission catalog for the role editor:
//! kinds → objects → actions, and the bricks (with `brick`, only its permissions).

use crate::error::Result;
use crate::platform::access::roles::PermissionTree;
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct AccessPermissionTreeGetInput {
        brick: ["trim", "string"],
    }
}

pub struct AccessPermissionTreeGet;

impl Query for AccessPermissionTreeGet {
    const NAME: &'static str = "access.permissionTree.get";
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Каталог прав для редактора ролей";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Speed = crate::usecase::Fast;
    type Input = AccessPermissionTreeGetInput;
    type Output = PermissionTree;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: AccessPermissionTreeGetInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<PermissionTree> {
        ctx.access_tree(input.brick.as_deref())
    }
}
