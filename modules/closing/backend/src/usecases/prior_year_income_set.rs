//! `profitTax.priorYearIncome.set {org, year, amount?}`: enters the income of `year − 1` (line 2280
//! of form 2-м, without indirect taxes), which decides the profit tax regime of `year` (ПКУ
//! пп. 134.1.1, п. 137.5). Without `amount` it removes the entered value, and the ledger is used
//! again.

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::{Access, DryRun};

use crate::queries::profit_tax_regime::{PriorIncomeEntered, set_prior_income};

engine::input! {
    #[derive(Debug)]
    pub struct SetPriorYearIncomeInput {
        org: ["required", "uuid"],
        year: ["required", "integer"],
        amount: ["amount"],
    }
}

pub struct PriorYearIncomeSet;

impl Command for PriorYearIncomeSet {
    const NAME: &'static str = "profitTax.priorYearIncome.set";
    /// The regime dialog is an action of the month on the closing screen: `RUN` of «Закриття місяця
    /// і року», which only the `period_closing` brick grants (`restricted_run`).
    const ACCESS: Access = Access::processor("closing.month", ProcAction::Run);
    const DESCRIPTION: &'static str =
        "Введення доходу попереднього року (рядок 2280) для визначення режиму податку на прибуток";
    /// An unknown organization; the year is closed.
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[
        engine::usecase::ErrorCode::NotFound,
        engine::usecase::ErrorCode::PeriodLocked,
    ];
    const DETAILS: &'static str = "Введення доходу попереднього року (рядок 2280) для визначення режиму податку на прибуток року year; без amount — видалити введене значення.";
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("year", "Рік"), ("amount", "Дохід попереднього року")];
    const AUDIT_KIND: Option<engine::audit::AuditKind> = Some(engine::audit::AuditKind::Closing);
    type Input = SetPriorYearIncomeInput;
    /// Changes an input of the next year's closing (its fingerprint).
    const EFFECT: WriteEffect = WriteEffect::Ledger;
    const DRY_RUN: DryRun = DryRun::Person;
    /// The response is a receipt of what was entered; `profitTax.regime.get` returns the regime.
    type Output = PriorIncomeEntered;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: SetPriorYearIncomeInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<PriorIncomeEntered> {
        let year = super::check_year(input.year)?;
        super::require_org(ctx, &input.org)?;
        set_prior_income(
            ctx,
            &input.org,
            year.get() - 1,
            input.amount.map(Valid::into_inner),
        )
    }
}
