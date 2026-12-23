//! `org.diiaCityStatus.list {org}` returns every status record of an organization, oldest first.

use super::{DiiaCityStatusRecord, status_json};
use crate::accounting::tax_profile::diia_city::DiiaCityReadExt;
use crate::error::Result;
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct DiiaCityStatusHistoryInput {
        org: ["required", "uuid"],
    }
}

pub struct OrgDiiaCityStatusList;

impl Query for OrgDiiaCityStatusList {
    const NAME: &'static str = "org.diiaCityStatus.list";
    /// Reading the organization's status history requires reading its card.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::catalog(
        crate::platform::access::CatAction::Read,
        crate::usecase::Target::Id("org"),
    );
    const DESCRIPTION: &'static str = "Історія статусу Дія Сіті";
    type Speed = crate::usecase::Fast;
    type Input = DiiaCityStatusHistoryInput;
    type Output = Vec<DiiaCityStatusRecord>;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: DiiaCityStatusHistoryInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<Vec<DiiaCityStatusRecord>> {
        ctx.catalog_item_of("organization", &input.org)?;
        Ok(ctx
            .diia_city_history(&input.org)?
            .iter()
            .map(|(from, s)| status_json(&input.org, Some(*from), s))
            .collect())
    }
}
