//! `report.variant.setDefault {report, variant?}` — sets the user's default variant of a report
//! (without `variant`, clears it); returns `{report, variant}`.

use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::platform::report::variants::{DefaultVariant, set_default};
use crate::usecase::Command;

crate::input! {
    #[derive(Debug)]
    pub struct RbVariantSetDefaultInput {
        report: ["required", "string", {"max_length": 64}],
        variant: "uuid",
    }
}

pub struct ReportVariantSetDefault;

impl Command for ReportVariantSetDefault {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "report.variant.setDefault";
    /// A variant in the database belongs to its report, so this needs the right to run the report.
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::report(crate::usecase::Target::Param("report"));
    const DESCRIPTION: &'static str = "Типовий варіант звіту для користувача";
    const LABELS: &'static [(&'static str, &'static str)] = super::VARIANT_LABELS;
    const AUDIT_KIND: Option<crate::audit::AuditKind> =
        Some(crate::audit::AuditKind::ReportVariants);
    type Input = RbVariantSetDefaultInput;
    type Output = DefaultVariant;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: RbVariantSetDefaultInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<DefaultVariant> {
        let variant = input.variant.map(|v| *v);
        set_default(ctx, &input.report, variant.as_ref())
    }
}
