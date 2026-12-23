//! `profitTax.taxLoss.set {org, year, amount}`: enters the negative object of taxation of previous
//! years on January 1 (п. 140.4.4 ПКУ); `0` removes the entered value.

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::{Access, DryRun};

use crate::queries::tax_losses::{TaxLossEntered, set_opening_tax_loss};

engine::input! {
    #[derive(Debug)]
    pub struct SetTaxLossInput {
        org: ["required", "uuid"],
        year: ["required", "integer"],
        amount: ["required", "amount"],
    }
}

pub struct TaxLossSet;

impl Command for TaxLossSet {
    const NAME: &'static str = "profitTax.taxLoss.set";
    /// The regime dialog is an action of the month on the closing screen: `RUN` of «Закриття місяця
    /// і року», which only the `period_closing` brick grants (`restricted_run`).
    const ACCESS: Access = Access::processor("closing.month", ProcAction::Run);
    const DESCRIPTION: &'static str = "Введення від'ємного значення об'єкта оподаткування минулих років на 1 січня року (0 — видалити)";
    /// Unknown organization, closed year, or a loss that contradicts the books.
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[
        engine::usecase::ErrorCode::NotFound,
        engine::usecase::ErrorCode::PeriodLocked,
        engine::usecase::ErrorCode::Business,
    ];
    const AUDIT_KIND: Option<engine::audit::AuditKind> = Some(engine::audit::AuditKind::Closing);
    type Input = SetTaxLossInput;
    /// Changes an input of the year's closing (its fingerprint), so the closed months need
    /// re-closing.
    const EFFECT: WriteEffect = WriteEffect::Ledger;
    const DRY_RUN: DryRun = DryRun::Person;
    /// The response is a receipt of what was entered; `profitTax.taxLoss.get` returns the state.
    type Output = TaxLossEntered;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: SetTaxLossInput, ctx: &mut WriteCtx<'_>) -> Result<TaxLossEntered> {
        let year = super::check_year(input.year)?;
        super::require_org(ctx, &input.org)?;
        set_opening_tax_loss(ctx, &input.org, year.get(), *input.amount)
    }
}
