//! `assets.taxDifferences.get {org, from, to}` — tax differences on depreciation for profit tax
//! (п. 138.1, 138.2 ПКУ), per asset and in total.

use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::ErrorCode;

use crate::queries::tax_differences::{TaxDifferences, tax_differences_checked};

engine::input! {
    #[derive(Debug)]
    pub struct TaxDifferencesInput {
        org: ["required", "uuid"],
        from: ["required", "date"],
        to: ["required", "date"],
    }
}

pub struct TaxDifferencesGet;

impl Query for TaxDifferencesGet {
    const NAME: &'static str = "assets.taxDifferences.get";
    /// The tax differences of the depreciation: the data of the report «Відомість нарахування
    /// амортизації».
    const ACCESS: Access = Access::report_of("assets.depreciation_sheet");
    const DESCRIPTION: &'static str = "Податкові різниці з амортизації (п. 138.1, 138.2 ПКУ)";
    /// No such organization (1004); the start of the period is later than its end (1001).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = TaxDifferencesInput;
    type Output = TaxDifferences;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: TaxDifferencesInput,
        ctx: &engine::ReadCtx<'_>,
    ) -> Result<TaxDifferences> {
        tax_differences_checked(ctx, &input.org, *input.from, *input.to)
    }
}
