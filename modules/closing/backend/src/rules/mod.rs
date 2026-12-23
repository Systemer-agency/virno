//! The rules of the profit tax and of the deferred taxes:
//!
//! | Code | Level · target | What |
//! |---|---|---|
//! | `closing.profit_tax_equals_rate_times_object` | L3 · In·Bug | recomputing the step «Нарахування податку на прибуток» of a closed month gives the same result (Т10) |
//! | `closing.deferred_tax_balances` | L3 · In·Warn | recomputing the step «Відстрочені податки» of a closed month gives the same result (Т10) |
//! | `closing.doubtful_reserve_within_receivable` | L3 · In·Warn | the reserve on 38 for a debtor ≤ the debtor's receivable: the bills received, 36 and 37 (Т4) |
//! | `closing.dividends_paid_capital_tax` | L3 · In·Warn | dividends paid by a Дія Сіті resident on the special conditions are charged with ПнВК on the date of the payment, on the amount before the taxes are withheld |
//! | `closing.tax_differences_when_required` | L3 · Cl·Bus | a payer with an income above 40 млн грн applies the differences: without the data of the tax depreciation the tax is not computed |
//!
//! The arithmetic of the tax (18 % × max(0, the result ± the differences − the loss of the previous
//! years), cumulative within the year) is the step itself (`closing::profit_tax`) and its
//! accounting scenarios. The recomputation rule guarantees that a closed month keeps what the step
//! computes from its inputs.

pub mod dividend_advance_paid;
pub mod dividends_capital_tax;
pub mod doubtful_reserve;
pub mod notices;
pub mod tax_differences;

use engine::closing::StepRecompute;
use engine::platform::closing::StepKind;
use engine::prelude::*;

use crate::closing::steps::{DeferredTaxStep, ProfitTaxStep};
use engine::{Basis, Cost, Gate, Level, Outcome, RuleMeta};

pub use dividend_advance_paid::DividendAdvancePaid;
pub use dividends_capital_tax::DividendsPaidCapitalTax;
pub use doubtful_reserve::DOUBTFUL_RESERVE_WITHIN_RECEIVABLE;
pub use tax_differences::TAX_DIFFERENCES_WHEN_REQUIRED;

/// The program version that introduced the rules.
pub(crate) const SINCE: &str = "0.5.0";
/// The edition of the Tax Code against which the references were checked.
pub(crate) const RPKU: kernel::trace::Redaction = (2026, 11, 1);

/// `closing.profit_tax_equals_rate_times_object` (Т10 + Т5).
pub const PROFIT_TAX_RECOMPUTE: StepRecompute = StepRecompute {
    code: "closing.profit_tax_equals_rate_times_object",
    label: "Податок на прибуток закритого періоду відтворюється повторним розрахунком: ставка × об'єкт оподаткування наростаючим підсумком",
    norm: "ПКУ пп. 134.1.1 (об'єкт — фінансовий результат до оподаткування, скоригований на різниці), п. 136.1 (ставка 18 %), п. 137.4 (наростаючим підсумком з початку року)",
    steps: &[ProfitTaxStep::CODE],
    meta: |m: RuleMeta| {
        m.norm(Basis::verified(
            "Податковий кодекс України",
            "пп. 134.1.1, п. 136.1",
            RPKU.0,
            RPKU.1,
            RPKU.2,
        ))
        .also(Basis::new("Податковий кодекс України", "п. 137.4"))
        .area("closing")
        .level(Level::L3)
        .gate(Gate::Integrity)
        .outcome(Outcome::Bug)
        .since(SINCE)
        .cost(Cost::PerOrgPeriod)
        .legal_paths(&[engine::closing::MONTH_CLOSING])
        .violation_test(engine::closing::recompute::VIOLATION_TEST)
    },
};

/// `closing.deferred_tax_balances` (Т10): 17 / 54 = temporary differences × rate, as the step
/// computes them.
pub const DEFERRED_TAX_RECOMPUTE: StepRecompute = StepRecompute {
    code: "closing.deferred_tax_balances",
    label: "Відстрочені податкові активи і зобов'язання (17, 54) закритого періоду відтворюються повторним розрахунком",
    norm: "НП(С)БО 17 «Податок на прибуток» (тимчасові різниці × ставка) (норму ще звіряємо); Інструкція № 291 рах. 17, 54",
    steps: &[DeferredTaxStep::CODE],
    meta: |m: RuleMeta| {
        m.norm(Basis::new("НП(С)БО 17", "п. 4–9"))
            .also(Basis::verified(
                "Інструкція № 291",
                "рах. 17, 54",
                2025,
                12,
                23,
            ))
            .area("closing")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .legal_paths(&[engine::closing::MONTH_CLOSING])
    },
};

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    notices::register(m);
    m.rule(PROFIT_TAX_RECOMPUTE);
    m.rule(DEFERRED_TAX_RECOMPUTE);
    m.rule(DOUBTFUL_RESERVE_WITHIN_RECEIVABLE);
    m.rule(DividendsPaidCapitalTax);
    m.rule(DividendAdvancePaid);
    tax_differences::register(m);
}
