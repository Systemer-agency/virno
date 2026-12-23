//! `report.variant.save {id?, version?, kind, report, name, description?, folder?, section?, spec,
//! template?}` — creates or changes a shared variant. Errors: 1001 (`name` «Варіант з такою
//! назвою вже є», `section`, `report`, `spec.*`), 1005 (a stale version), 1004.

use serde_json::Value;

use super::variant_get::VariantDetails;

use crate::ctx::WriteCtx;
use crate::error::{Error, Result};
use crate::platform::report::variants::{Draft, VariantAction, VariantKind, save};
use crate::usecase::Command;

crate::input! {
    #[derive(Debug)]
    pub struct RbVariantSaveInput {
        id: "uuid",
        version: "positive_integer",
        kind: ["required", {"one_of": VariantKind}],
        report: ["required", "string", {"max_length": 64}],
        name: ["required", "trim", "string", {"max_length": 120}],
        description: ["trim", "string", {"max_length": 1000}],
        folder: ["trim", "string", {"max_length": 80}],
        section: ["string", {"max_length": 32}],
        spec: ["required", "object"],
        template: ["string", {"max_length": 64}],
    }
    by_metadata { spec: crate::usecase::refs::VariantSpec }
}

pub struct ReportVariantSave;

impl Command for ReportVariantSave {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "report.variant.save";
    /// A variant is shared across the database, so it needs the special permission; running the
    /// report is checked in [`super::may_run`].
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::REPORT_VARIANTS);
    const DESCRIPTION: &'static str = "Збереження варіанта звіту (спільного для бази)";
    /// The variant was changed by someone else (`version`); an unknown report.
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::Conflict,
    ];
    const WORKFLOW: crate::usecase::Workflow = crate::usecase::Workflow {
        next: &["report.variant.list"],
        ..crate::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = super::VARIANT_LABELS;
    const AUDIT_KIND: Option<crate::audit::AuditKind> =
        Some(crate::audit::AuditKind::ReportVariants);
    type Input = RbVariantSaveInput;
    type Output = kernel::Id;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<VariantDetails>()
    }

    fn respond(&self, done: &kernel::Id, ctx: &dyn crate::InteractiveReads) -> Result<Value> {
        Ok(serde_json::to_value(super::variant_get::variant_json(
            ctx, done,
        )?)?)
    }

    fn execute(&self, input: RbVariantSaveInput, ctx: &mut WriteCtx<'_>) -> Result<kernel::Id> {
        super::may_run(ctx, Self::NAME, &input.report)?;
        let id = input.id.map(|v| *v);
        if id.is_some() && input.version.is_none() {
            return Err(Error::field(
                "version",
                "Не заповнено поле «Версія»: вкажіть версію варіанта, який змінюєте",
            ));
        }
        let kind = input.kind.get();
        let v = save(
            ctx,
            Draft {
                id,
                version: input.version,
                kind,
                report: input.report,
                // saturate: an optional parameter: the variant is saved with an empty name, description or folder (the form fills them)
                name: input.name.unwrap_or_default(),
                // saturate: an optional parameter: the variant is saved with an empty name, description or folder (the form fills them)
                description: input.description.unwrap_or_default(),
                // saturate: an optional parameter: the variant is saved with an empty name, description or folder (the form fills them)
                folder: input.folder.unwrap_or_default(),
                section: input.section.filter(|s| !s.trim().is_empty()),
                spec: Value::Object(input.spec),
                template: input.template.filter(|s| !s.trim().is_empty()),
            },
            VariantAction::Save,
        )?;
        Ok(v.id)
    }
}
