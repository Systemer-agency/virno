//! `report.variant.import {items: [{report, name, params, withInterval?}]}` — moves the params
//! variants the client kept in the browser into the database (`kind: params`). A name already taken
//! gets « (2)», « (3)»; returns `[{name, id, renamedTo?}]`.

use serde_json::Value;

use crate::ctx::WriteCtx;
use crate::error::{Error, Result};
use crate::platform::report::variants::{
    ImportedVariant, LocalVariant, VariantImported, import, imported_json,
};
use crate::usecase::Command;

crate::input! {
    #[derive(Debug)]
    pub struct RbVariantImportInput {
        items: ["required", {"list_of_objects": {
            report: ["required", "string", {"max_length": 64}],
            name: ["required", "trim", "string", {"max_length": 120}],
            params: ["required", "object"],
            withInterval: [{"default": false}, "boolean"],
        }}],
    }
    by_metadata { "items.params": crate::usecase::refs::ReportParams }
}

/// Most variants of one import.
const MAX_ITEMS: usize = 200;

pub struct ReportVariantImport;

impl Command for ReportVariantImport {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "report.variant.import";
    /// A variant is shared across the database, so it needs the special permission; running each
    /// item's report is checked in [`super::may_run`].
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::REPORT_VARIANTS);
    const DESCRIPTION: &'static str = "Перенесення локальних варіантів параметрів звітів у базу";
    const LABELS: &'static [(&'static str, &'static str)] = super::VARIANT_LABELS;
    const AUDIT_KIND: Option<crate::audit::AuditKind> =
        Some(crate::audit::AuditKind::ReportVariants);
    type Input = RbVariantImportInput;
    type Output = Vec<VariantImported>;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Vec<ImportedVariant>>()
    }

    /// The imported variants in the order of `items`, with the names they got.
    fn respond(
        &self,
        done: &Vec<VariantImported>,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<Value> {
        let out = done
            .iter()
            .map(|d| imported_json(ctx, d))
            .collect::<Result<Vec<_>>>()?;
        Ok(serde_json::to_value(out)?)
    }

    fn execute(
        &self,
        input: RbVariantImportInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<Vec<VariantImported>> {
        let items = input.items;
        if items.len() > MAX_ITEMS {
            return Err(Error::field(
                "items",
                "За один раз — не більше 200 варіантів",
            ));
        }
        for it in &items {
            super::may_run(ctx, Self::NAME, it.report.trim())?;
        }
        import(
            ctx,
            items
                .into_iter()
                .map(|it| LocalVariant {
                    report: it.report,
                    // saturate: an imported variant without a name has an empty one (checked when saved)
                    name: it.name.unwrap_or_default(),
                    params: Value::Object(it.params),
                    with_interval: it.with_interval,
                })
                .collect(),
        )
    }
}
