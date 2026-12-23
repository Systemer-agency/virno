//! `report.variant.get {id}` — a variant with its spec, the params of the report form and the
//! spec's problems against the current metadata (`[{path, message}]`); 1004 if unknown.

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::error::Result;
use crate::meta::FieldMeta;
use crate::platform::report::variants::{Variant, VariantProblem, get, problems, variant_form};
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct RbVariantGetInput {
        id: ["required", "uuid"],
    }
}

/// A variant with its spec, the params of the report form and the problems of the spec.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(rename = "ReportVariantDetails")]
pub struct VariantDetails {
    #[serde(flatten)]
    pub variant: Variant,
    #[schemars(with = "crate::usecase::refs::ReportSpec")]
    pub spec: Value,
    /// The fields of the report form: for a builder variant, organization, period and quick filters
    /// `q.<id>`; for a params variant, the report's params.
    pub params: Vec<FieldMeta>,
    pub problems: Vec<VariantProblem>,
}

pub struct ReportVariantGet;

impl Query for ReportVariantGet {
    const NAME: &'static str = "report.variant.get";
    /// A saved variant is the report's: running its report.
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::report(crate::usecase::Target::Via("id", super::variant_report));
    const DESCRIPTION: &'static str = "Варіант звіту з налаштуваннями й параметрами форми";
    const LABELS: &'static [(&'static str, &'static str)] = super::VARIANT_LABELS;
    type Speed = crate::usecase::Fast;
    type Input = RbVariantGetInput;
    type Output = VariantDetails;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: RbVariantGetInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<VariantDetails> {
        variant_json(ctx, &input.id)
    }
}

/// The JSON of `report.variant.get` (also the result of `report.variant.save`).
pub(crate) fn variant_json(
    ctx: &dyn crate::InteractiveReads,
    id: &kernel::Id,
) -> Result<VariantDetails> {
    let v = get(ctx, id)?;
    let params = variant_form(ctx, &v);
    let problems = problems(ctx, &v)?;
    Ok(VariantDetails {
        spec: v.spec.clone(),
        variant: v,
        params,
        problems,
    })
}
