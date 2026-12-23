//! `profitTax.taxLoss.get {org, year}`: the negative object of taxation of previous years on
//! January 1 (п. 140.4.4 ПКУ), computed from the closed December or entered by hand.

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;

use super::OrgYearInput;
use crate::queries::tax_losses::{TaxLossState, tax_loss_state};

pub struct TaxLossGet;

impl Query for TaxLossGet {
    const NAME: &'static str = "profitTax.taxLoss.get";
    /// The regime dialog on the closing screen needs `VIEW` of «Закриття місяця і року».
    const ACCESS: Access = Access::processor("closing.month", ProcAction::View);
    const DESCRIPTION: &'static str =
        "Від'ємне значення об'єкта оподаткування минулих років на 1 січня року";
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = OrgYearInput;
    type Output = TaxLossState;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: OrgYearInput, ctx: &engine::ReadCtx<'_>) -> Result<TaxLossState> {
        let year = super::check_year(input.year)?;
        super::require_org(ctx, &input.org)?;
        tax_loss_state(ctx, &input.org, year.get())
    }
}
