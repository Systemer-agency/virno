//! `report.variant.listVersions {id}` — a variant's versions, newest first:
//! `[{version, action, name, changedAt, changedByName, spec}]`.

use crate::error::Result;
use crate::platform::report::variants::{VariantVersion, history};
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct RbVariantHistoryInput {
        id: ["required", "uuid"],
    }
}

pub struct ReportVariantListVersions;

impl Query for ReportVariantListVersions {
    const NAME: &'static str = "report.variant.listVersions";
    /// A saved variant is the report's: running its report.
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::report(crate::usecase::Target::Via("id", super::variant_report));
    const DESCRIPTION: &'static str = "Історія змін варіанта звіту";
    const LABELS: &'static [(&'static str, &'static str)] = super::VARIANT_LABELS;
    type Speed = crate::usecase::Fast;
    type Input = RbVariantHistoryInput;
    type Output = Vec<VariantVersion>;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: RbVariantHistoryInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<Vec<VariantVersion>> {
        history(ctx, &input.id)
    }
}
