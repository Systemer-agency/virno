//! `report.variant.list {report?, kind?, search?, includeDeleted?}` — saved report variants, shared
//! by all users of the database, ordered by folder and name.

use crate::error::Result;
use crate::platform::access::PermCode;
use crate::platform::report::variants::{ListFilter, Variant, VariantKind, list};
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct RbVariantListInput {
        report: ["string", {"max_length": 64}],
        kind: {"one_of": VariantKind},
        search: ["trim", "string", {"max_length": 100}],
        includeDeleted: [{"default": false}, "boolean"],
    }
}

pub struct ReportVariantList;

impl Query for ReportVariantList {
    const NAME: &'static str = "report.variant.list";
    /// The variants of `report`; without it, those of the reports the caller can run (the handler
    /// filters).
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::report(crate::usecase::Target::Codes("report"));
    const DESCRIPTION: &'static str = "Збережені варіанти звітів";
    const LABELS: &'static [(&'static str, &'static str)] = super::VARIANT_LABELS;
    type Speed = crate::usecase::Fast;
    type Input = RbVariantListInput;
    type Output = Vec<Variant>;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: RbVariantListInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<Vec<Variant>> {
        let mut variants = list(
            ctx,
            &ListFilter {
                report: input.report.filter(|r| !r.trim().is_empty()),
                kind: input.kind.map(|k| k.get()),
                search: input.search.filter(|s| !s.is_empty()),
                include_deleted: input.include_deleted,
            },
        )?;
        // Without `report`, only the variants of the reports the caller can run (the dispatcher has
        // already checked a named report).
        let access = ctx.access();
        variants.retain(|v| access.can_code(&PermCode::report(&v.report)));
        Ok(variants)
    }
}
