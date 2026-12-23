//! `profitTax.capitalWithdrawalTax.get {org, year}`: the tax on withdrawn capital of a Дія Сіті
//! resident on the special conditions for the year. It gives the base, the used tax of
//! non-residents and the tax by kind of operation from 1 January to 31 December of the year (the
//! documents posted so far, including a later date of the year), the regime on 31 December, the
//! reporting period in force on 31 December and the deadlines of filing and payment of the period
//! that ends then. That period is the year, or the IV quarter with
//! `closing.diia_capital_tax_period = QUARTER` (ПКУ п. 49.18.2, п. 49.18.3, п. 57.1). If the status
//! is lost during the year, the period ends on the last day of the quarter in which it was lost
//! (пп. 137.10.8 «б») and the deadline is 40 days after it (a provisional decision, awaits
//! clarification).

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;

use super::OrgYearInput;
use crate::queries::capital_tax::{CapitalTaxSummary, summary};

pub struct CapitalWithdrawalTaxGet;

impl Query for CapitalWithdrawalTaxGet {
    const NAME: &'static str = "profitTax.capitalWithdrawalTax.get";
    /// The method of the processor «Податок на виведений капітал (Дія Сіті)»: `VIEW`.
    const ACCESS: Access =
        Access::processor("profitTax.capitalWithdrawalTax.get", ProcAction::View);
    const DESCRIPTION: &'static str =
        "Податок на виведений капітал резидента Дія Сіті на особливих умовах за рік";
    const DETAILS: &'static str = "Податок на виведений капітал резидента Дія Сіті на особливих умовах за рік: база і податок за видами операцій наростаючим підсумком, строки подання і сплати.";
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = OrgYearInput;
    type Output = CapitalTaxSummary;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: OrgYearInput, ctx: &engine::ReadCtx<'_>) -> Result<CapitalTaxSummary> {
        let year = super::check_year(input.year)?;
        super::require_org(ctx, &input.org)?;
        let to = year.last_day();
        summary(ctx, &input.org, to)
    }
}
