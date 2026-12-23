//! `profitTax.regime.get {org, year}` returns the profit tax regime of a year: the income of the
//! previous year, the 40 млн грн limit, the reporting period and the differences in force (ПКУ
//! пп. 134.1.1, п. 137.4, п. 137.5).

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;

use super::OrgYearInput;
use crate::queries::profit_tax_regime::{ProfitTaxRegime, regime};

pub struct ProfitTaxRegimeGet;

impl Query for ProfitTaxRegimeGet {
    const NAME: &'static str = "profitTax.regime.get";
    /// The regime dialog on the closing screen needs `VIEW` of «Закриття місяця і року».
    const ACCESS: Access = Access::processor("closing.month", ProcAction::View);
    const DESCRIPTION: &'static str =
        "Режим податку на прибуток на рік за доходом попереднього року (поріг 40 млн грн)";
    /// An unknown organization.
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[engine::usecase::ErrorCode::NotFound];
    const DETAILS: &'static str = "Режим податку на прибуток на рік за доходом попереднього року (поріг 40 млн грн): звітний період і обов'язковість різниць.";
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = OrgYearInput;
    type Output = ProfitTaxRegime;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: OrgYearInput, ctx: &engine::ReadCtx<'_>) -> Result<ProfitTaxRegime> {
        let year = super::check_year(input.year)?;
        super::require_org(ctx, &input.org)?;
        regime(ctx, &input.org, year.get())
    }
}
