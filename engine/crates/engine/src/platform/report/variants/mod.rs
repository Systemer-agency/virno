//! Saved variants of reports: shared by every user of the database, versioned with an optimistic
//! lock, deleted only by a mark, with an append-only history and a personal default variant per
//! report. The tables (`pri_core_report_variants` and its history and defaults) are part of the
//! core's base schema (`platform::schema`); the methods are `report.variant.*`.
//!
//! A variant is one of two kinds:
//! * `PARAMS`: the saved params of a ready report (the client's «Варіанти параметрів» and
//!   `report.variant.import`); any registered report without a [`VariantSpec`] accepts them;
//! * `BUILDER`: a spec of a report that declares how its specs are checked and what form they give
//!   ([`VariantSpec`], [`AppBuilder::report_variant_spec`]), that is, the report builder.
//!
//! The store belongs to the core because ordinary reports use it; the report builder plugs into it
//! only through [`VariantSpec`], so the core knows none of the builder's code.

mod store;

use std::sync::Arc;

use indexmap::IndexMap;
use serde_json::Value;

use crate::app::{App, AppBuilder};
use crate::ctx::ReadCtx;
use crate::error::{FieldError, Result};
use crate::meta::FieldMeta;
use crate::platform::meta::sections::Visibility;

pub use store::{
    DefaultVariant, Draft, ENTITY, ImportedVariant, ListFilter, LocalVariant, Variant,
    VariantAction, VariantImported, VariantKind, VariantProblem, VariantVersion, audit,
    current_user, default_of, get, get_opt, history, import, imported_json, list, mark_deleted,
    placements, problems, save, set_default, variant_form,
};

/// The settings of a `PARAMS` variant (`spec` of `report.variant.save`): the params of a ready
/// report, by its metadata, and whether the variant keeps the period. The handler reads the spec of
/// such a variant as this type (a single source), so an unknown key, or `params` that is not an
/// object, is an error of `spec.…` reported with the variant's other errors.
#[derive(Debug, Clone, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "ReportParamsVariantSpec", title = "Параметри готового звіту")]
pub struct ParamsVariantSpec {
    /// Параметри звіту за його метаданими
    #[schemars(with = "crate::usecase::refs::ReportParams")]
    pub params: serde_json::Map<String, Value>,
    /// Варіант зберігає й період звіту; без цього звіт відкривається за поточним періодом
    #[serde(default)]
    pub with_interval: bool,
}

impl crate::usecase::ParsedObject for ParamsVariantSpec {}

/// How the `BUILDER` variants of a report are checked and opened: the report builder provides it
/// for `report_builder.custom_report` ([`AppBuilder::report_variant_spec`]).
pub trait VariantSpec: Send + Sync {
    /// The format version of the specs written with a variant
    /// (`pri_core_report_variants.spec_version`).
    fn version(&self) -> u32;
    /// The errors of a spec against the current metadata, with paths from the root of the spec
    /// (`spec.rows[0].field`): saving rejects them all together (1001), and a stored variant shows
    /// them as its problems. `Err` means a failure other than an error in the spec.
    fn check(&self, ctx: &ReadCtx<'_>, spec: &Value) -> Result<Vec<FieldError>>;
    /// The report form fields of a variant with the spec (organization, period, quick filters…);
    /// `None` if the spec does not parse.
    fn form(&self, ctx: &ReadCtx<'_>, spec: Option<&Value>) -> Vec<FieldMeta>;
    /// The condition with which a variant placed in a menu section narrows the applicability of its
    /// report; `None` if it applies wherever the report does.
    fn visibility(&self, _app: &App, _spec: &Value) -> Option<Visibility> {
        None
    }
}

/// The specs of the reports that keep variants of kind `BUILDER`, by the report code.
#[derive(Default)]
pub(crate) struct VariantSpecs {
    specs: IndexMap<String, Arc<dyn VariantSpec>>,
    /// The `build` check is registered with the first spec.
    checked: bool,
}

impl crate::app::CoreBuilder<'_> {
    /// The report `report` keeps variants of kind `BUILDER`: their specs are checked and give
    /// the report form by `spec`. One spec per report; the report must be registered (`build`).
    pub fn report_variant_spec(
        &mut self,
        report: &str,
        spec: impl VariantSpec + 'static,
    ) -> &mut Self {
        let app = self.app();
        let slot = app.slot_mut::<VariantSpecs>();
        let twice = slot.specs.contains_key(report);
        if !twice {
            slot.specs.insert(report.to_string(), Arc::new(spec));
        }
        let first = !std::mem::replace(&mut slot.checked, true);
        if twice {
            let text = crate::platform::declare::d02_unique::twice(
                &app.current_module,
                "специфікацію варіантів звіту",
                report,
                None,
            );
            app.errors.push(text);
        }
        if first {
            app.build_step(check_specs);
        }
        self
    }
}

/// Checks that every report with a [`VariantSpec`] is registered.
fn check_specs(app: &mut AppBuilder, errors: &mut Vec<String>) {
    let Some(slot) = app.slot_ref::<VariantSpecs>() else {
        return;
    };
    for report in slot.specs.keys() {
        if !app.reports.contains_key(report) {
            errors.push(format!(
                "report variant spec of report `{report}`, which is not registered"
            ));
        }
    }
}

/// The spec of a report's `BUILDER` variants; `None` if the report keeps only params variants.
pub(crate) fn spec_of<'a>(app: &'a App, report: &str) -> Option<&'a dyn VariantSpec> {
    app.slot::<VariantSpecs>()?
        .specs
        .get(report)
        .map(|s| s.as_ref())
}

/// The reports that keep variants of kind `BUILDER`, in registration order.
pub(crate) fn spec_reports(app: &App) -> Vec<&str> {
    match app.slot::<VariantSpecs>() {
        Some(s) => s.specs.keys().map(String::as_str).collect(),
        None => Vec::new(),
    }
}
