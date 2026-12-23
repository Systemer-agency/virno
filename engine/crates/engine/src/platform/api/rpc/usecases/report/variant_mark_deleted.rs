//! `report.variant.markDeleted {id, mark, version}` — sets or clears the deletion mark of a variant
//! (variants are never deleted physically, the history keeps every version).

use super::variant_get::VariantDetails;

use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::platform::report::variants::mark_deleted;
use crate::usecase::Command;

crate::input! {
    #[derive(Debug)]
    pub struct RbVariantMarkDeletedInput {
        id: ["required", "uuid"],
        mark: ["required", "boolean"],
        version: ["required", "positive_integer"],
    }
}

pub struct ReportVariantMarkDeleted;

impl Command for ReportVariantMarkDeleted {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "report.variant.markDeleted";
    /// A variant is shared across the database, so it needs the special permission; running its
    /// report is checked in [`super::may_run`].
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::REPORT_VARIANTS);
    const DESCRIPTION: &'static str = "Позначка на вилучення варіанта звіту";
    const LABELS: &'static [(&'static str, &'static str)] = super::VARIANT_LABELS;
    const AUDIT_KIND: Option<crate::audit::AuditKind> =
        Some(crate::audit::AuditKind::ReportVariants);
    type Input = RbVariantMarkDeletedInput;
    type Output = kernel::Id;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<VariantDetails>()
    }

    fn respond(
        &self,
        done: &kernel::Id,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<serde_json::Value> {
        Ok(serde_json::to_value(super::variant_get::variant_json(
            ctx, done,
        )?)?)
    }

    fn execute(
        &self,
        input: RbVariantMarkDeletedInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<kernel::Id> {
        if let Some(crate::usecase::ObjectRef::Report(report)) =
            super::variant_report(&ctx.read(), &input.id.to_string())?
        {
            super::may_run(ctx, Self::NAME, &report)?;
        }
        let v = mark_deleted(ctx, &input.id, input.mark, input.version)?;
        Ok(v.id)
    }
}
