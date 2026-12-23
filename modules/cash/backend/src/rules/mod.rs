//! The module's rules of the books, one per file, declared on the templates of the core. The
//! closing step `cash.control` calls them through the registry (one check, one rule) rather than
//! repeating the same checks itself.
//!
//! | Code | Level · target | Template | What |
//! |---|---|---|---|
//! | `cash.desk_limit` | L3 · Cl·Warn | Т4 | the balance of a hryvnia cash desk at the end of each day ≤ the limit of the desk (without a limit, 0,00; cash for wages does not count for 5 working days, nor does cash handed over on the next working day) |
//! | `cash.settlement_limit` | L2 · Cm·Warn | Т4 | cash settlements with a counterparty in a day ≤ the maximum amount (10 000 / 50 000 грн) |
//! | `cash.accountable_report_before_next` | L2 · Cm·Warn | Т4 | a new advance is given only after the report on the previous one |
//! | `cash.accountable_overdue_is_income` | L3 · Cl·Warn | Т6 | an advance not covered by a report or a return by the end of the month after the month in which the trip or the action ended is the person's income (пп. 164.2.11 ПКУ) |
//! | `cash.tax_payee_known` | L3 · In·Warn | — | the card of a tax (ПДФО, ПДВ, the profit tax, ЄСВ) paid by its payment details names the payee |
//!
//! The policy controls of documents (`cash.cashLimitControl`, `cash.accountableControl` in the mode
//! «помилка») still reject the document (1001) themselves: the policy may make a control stricter
//! than the rule, never weaker.

pub mod accountable_overdue;
pub mod accountable_report_before_next;
pub mod desk_limit;
pub mod notices;
pub mod settlement_limit;
pub mod tax_payee_known;

use engine::prelude::*;

pub use accountable_overdue::ACCOUNTABLE_OVERDUE_IS_INCOME;
pub use accountable_report_before_next::ACCOUNTABLE_REPORT_BEFORE_NEXT;
pub use desk_limit::DESK_LIMIT;
pub use settlement_limit::SETTLEMENT_LIMIT;
pub use tax_payee_known::TaxPayeeKnown;

/// The program version that introduced the rules.
pub(crate) const SINCE: &str = "0.8.0";

/// The version of Положення НБУ № 148 that the references were checked against.
pub(crate) const NBU148: kernel::trace::Redaction = (2024, 8, 29);

/// The codes of the rules the step `cash.control` asks the registry for.
pub const STEP_RULES: &[&str] = &[
    desk_limit::CODE,
    settlement_limit::CODE,
    accountable_report_before_next::CODE,
    accountable_overdue::CODE,
];

/// Registers the rules.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.rule(DESK_LIMIT);
    m.rule(SETTLEMENT_LIMIT);
    m.rule(ACCOUNTABLE_REPORT_BEFORE_NEXT);
    m.rule(ACCOUNTABLE_OVERDUE_IS_INCOME);
    m.rule(TaxPayeeKnown);
    m.notices::<notices::CashNotice>();
}
