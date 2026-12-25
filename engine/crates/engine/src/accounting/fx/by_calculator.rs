//! `engine.fx_difference_by_calculator` — an exchange difference on the date of an operation is
//! booked only by the calculators of the exchange differences:
//! `fx_money` (currency money written off, [`super::money`]) and `fx_settlement` (a settled
//! currency debt, [`super::debt`]), and at the balance date by the closing step `fx_revaluation`
//! ([`super::revaluation`]).
//!
//! Law: НП(С)БО 21 «Вплив змін валютних курсів» п. 8 — the difference of a monetary item on the
//! date of an operation is that of its book value just before the operation, which depends on
//! every earlier operation with the item; only a calculator replays the item in the final
//! chronology (a document entered back-dated changes the later differences). A module that books
//! the difference in the posting of its document freezes it at the moment of the posting.
//!
//! The rule reads the entries of a posted document: an entry on 714, 945, 744 or 974 whose other
//! side is a monetary item — a currency account (money 30, 31, 33; settlements 36, 37, 63, 68;
//! loans 50, 60, 61; 684, 685, 377 …) moved in hryvnias only (its currency named with no amount
//! in it, as an exchange difference is: НП(С)БО 21 п. 4), or an advance 371 / 681 of a currency
//! contract (it keeps no currency amount) — is an exchange difference; a source other than the
//! calculators and the step is a defect of the program (Дт 312 Кт 714 / Дт 945 Кт 312 / Дт 362
//! Кт 714 in a posting). What the accountant entered — «Ручна операція», «Введення залишків» —
//! is taken as entered.
//!
//! Currency in transit (334) the document has itself sent there is not such an item: no other
//! operation moves it, its book value is known from the document alone (the rate of the day it left
//! the account, or of the balance sheet date passed since) and no calculator replays it — the
//! document that completes the exchange books the difference (a sale of currency of two bank days).

use kernel::Amount;
use serde::Serialize;

use crate::accounting::chart::acc;
use crate::accounting::invariants::SINCE;
use crate::accounting::invariants::links::value;
use crate::error::Result;
use crate::gl::GlEntry;
use crate::platform::integrity::{
    Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RecorderData,
    RuleMeta,
};

/// Code of the rule.
pub const FX_DIFFERENCE_BY_CALCULATOR: &str = "engine.fx_difference_by_calculator";

/// The accounts of the exchange differences: 714 «Дохід від операційної курсової різниці», 945
/// «Втрати від операційної курсової різниці», 744 «Дохід від неопераційної курсової різниці»,
/// 974 «Втрати від неопераційних курсових різниць» (Інструкція № 291).
const DIFFERENCE_ACCOUNTS: &[&str] = &[
    acc::OPERATING_EXCHANGE_GAINS.code(),
    acc::OPERATING_EXCHANGE_LOSSES.code(),
    acc::NON_OPERATING_EXCHANGE_GAINS.code(),
    acc::NON_OPERATING_EXCHANGE_LOSSES.code(),
];

/// The advance accounts of the settlements: they keep no currency amount, a difference on them
/// is that of a refunded currency advance (НП(С)БО 21 п. 6).
const ADVANCES: &[&str] = &[acc::ADVANCES_ISSUED.code(), acc::ADVANCES_RECEIVED.code()];

/// The writers of the exchange differences: the calculators and the closing step.
const WRITERS: &[&str] = &[super::money::CODE, super::debt::CODE, super::REVALUATION];

/// Document types taken as entered (Закон № 996-XIV ст. 9: the accountant answers for them).
const AS_ENTERED: &[&str] = &["opening_balance", "manual_operation"];

/// See the module documentation.
pub struct FxDifferenceByCalculator;

/// The details of a finding: the exchange difference a source other than the calculators wrote.
#[derive(Debug, Serialize)]
struct DifferenceEntry<'a> {
    /// The code of the program part that wrote the entry (`movements.source`; not a document: the
    /// recorder belongs to the finding).
    #[serde(rename = "source")]
    written_by: &'a str,
    /// The line of the entry in the recorder.
    line: i64,
    dr: &'a str,
    cr: &'a str,
    /// The monetary item of the entry ([`monetary_side`]).
    item: &'a str,
    amount: Amount,
}

/// The side of `e` that is a monetary item moved in hryvnias only, opposite an exchange difference
/// account (`None` if the entry is not an exchange difference).
fn monetary_side<'e>(chart: &crate::Chart, e: &'e GlEntry) -> Option<&'e str> {
    let difference = |a: &str| DIFFERENCE_ACCOUNTS.iter().any(|d| chart.is_under(a, d));
    let item = |a: &str, cur: Option<kernel::CurAmount>| {
        let hryvnia_only = cur.is_some_and(|c| c.amount().is_zero());
        (chart.get(a).is_some_and(|acc| acc.currency) && hryvnia_only)
            || ADVANCES.iter().any(|g| chart.is_under(a, g))
    };
    if difference(&e.cr) && item(&e.dr, e.dr_cur) {
        return Some(e.dr.as_str());
    }
    if difference(&e.dr) && item(&e.cr, e.cr_cur) {
        return Some(e.cr.as_str());
    }
    None
}

/// Whether the document itself has sent currency to 334: its transit is its own.
fn sends_in_transit(chart: &crate::Chart, doc: &RecorderData) -> bool {
    doc.entries.iter().any(|s| {
        chart.is_under(&s.entry.dr, acc::CASH_IN_TRANSIT_FOREIGN.code())
            && s.entry.dr_cur.is_some_and(|c| c.amount().is_positive())
    })
}

impl Invariant for FxDifferenceByCalculator {
    fn code(&self) -> &str {
        FX_DIFFERENCE_BY_CALCULATOR
    }

    fn label(&self) -> &str {
        "Курсову різницю на дату операції пише лише калькулятор курсових різниць"
    }

    fn norm(&self) -> &str {
        "НП(С)БО 21 п. 4, 8 (курсова різниця монетарної статті на дату операції — від її балансової оцінки за остаточною хронологією); Інструкція № 291, субрахунки 714, 945, 744, 974"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified(
                "НП(С)БО 21 «Вплив змін валютних курсів»",
                "п. 4, 8",
                2026,
                11,
                13,
            ))
            .also(Basis::verified(
                "Інструкція № 291",
                "субрахунки 714, 945, 744, 974",
                2026,
                11,
                20,
            ))
            .area("entry")
            .level(Level::L1)
            .gate(Gate::Commit)
            // The documents build the entries themselves: a defect of the program.
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerRecorder)
            .accounts(DIFFERENCE_ACCOUNTS)
            .violation_test(
                "engine/crates/engine/tests/it/integrity_core_rules.rs::an_exchange_difference_in_a_posting_is_rolled_back",
            )
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        if AS_ENTERED.contains(&doc.doc_type.as_str()) {
            return Ok(());
        }
        for s in &doc.entries {
            if WRITERS.contains(&s.source.as_str()) {
                continue;
            }
            let Some(item) = monetary_side(&ctx.chart, &s.entry) else {
                continue;
            };
            if ctx
                .chart
                .is_under(item, acc::CASH_IN_TRANSIT_FOREIGN.code())
                && sends_in_transit(&ctx.chart, doc)
            {
                continue;
            }
            let e = &s.entry;
            out.push(
                Finding::new(format!(
                    "Курсову різницю Дт {} Кт {} {} грн записало джерело «{}», а не калькулятор курсових різниць",
                    e.dr,
                    e.cr,
                    crate::accounting::format::amount(e.amount),
                    s.source
                ))
                .document(doc.id)
                .at(doc.date)
                .magnitude(e.amount.decimal())
                .details(value(&DifferenceEntry {
                    written_by: &s.source,
                    line: s.line_no,
                    dr: e.dr.as_str(),
                    cr: e.cr.as_str(),
                    item,
                    amount: e.amount,
                }))
                .cause("Проведення документа саме записало курсову різницю монетарної статті на дату операції: вона не перераховується, коли раніше введено документ заднім числом")
                .fix("Повідомте про помилку програми: курсову різницю на дату операції рахує калькулятор (НП(С)БО 21 п. 8)"),
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::{CurAmount, Currency};

    fn chart() -> crate::Chart {
        crate::Chart::from_accounts(crate::accounts::chart_291())
    }

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn a_difference_on_a_currency_item_is_found() {
        let chart = chart();
        let zero = CurAmount::zero(Currency::USD);
        // Дт 362 Кт 714 with the currency named: the difference of a receivable
        let e = GlEntry::new(
            acc::FOREIGN_CUSTOMERS.code(),
            acc::OPERATING_EXCHANGE_GAINS.code(),
            a("250"),
        )
        .dr_cur(zero);
        assert_eq!(
            monetary_side(&chart, &e),
            Some(acc::FOREIGN_CUSTOMERS.code())
        );
        // Дт 945 Кт 312: the money written off
        let e = GlEntry::new(
            acc::OPERATING_EXCHANGE_LOSSES.code(),
            acc::BANK_FOREIGN.code(),
            a("30"),
        )
        .cr_cur(zero);
        assert_eq!(monetary_side(&chart, &e), Some(acc::BANK_FOREIGN.code()));
        // Дт 945 Кт 681: a refunded currency advance (no currency amount on 681)
        let e = GlEntry::new(
            acc::OPERATING_EXCHANGE_LOSSES.code(),
            acc::ADVANCES_RECEIVED.code(),
            a("60"),
        );
        assert_eq!(
            monetary_side(&chart, &e),
            Some(acc::ADVANCES_RECEIVED.code())
        );
        // 744 / 974 too
        let e = GlEntry::new(
            acc::NON_OPERATING_EXCHANGE_LOSSES.code(),
            acc::FOREIGN_SUPPLIERS.code(),
            a("200"),
        )
        .cr_cur(zero);
        assert_eq!(
            monetary_side(&chart, &e),
            Some(acc::FOREIGN_SUPPLIERS.code())
        );
    }

    #[test]
    fn what_is_no_difference_is_left() {
        let chart = chart();
        // Money in a currency spent on an expense the accountant chose (an amount in the currency:
        // the money itself).
        let e = GlEntry::new(
            acc::OPERATING_EXCHANGE_LOSSES.code(),
            acc::BANK_FOREIGN.code(),
            a("410"),
        )
        .cr_cur(CurAmount::new(a("10"), Currency::USD));
        assert_eq!(monetary_side(&chart, &e), None);
        // a hryvnia account
        assert_eq!(
            monetary_side(
                &chart,
                &GlEntry::new(
                    acc::OPERATING_EXCHANGE_LOSSES.code(),
                    acc::BANK_UAH.code(),
                    a("10")
                )
            ),
            None
        );
        // the financial result
        assert_eq!(
            monetary_side(
                &chart,
                &GlEntry::new(
                    acc::OPERATING_EXCHANGE_GAINS.code(),
                    acc::OPERATING_RESULT.code(),
                    a("10")
                )
            ),
            None
        );
    }
}
