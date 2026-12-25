//! Closing step 13 `finance.interest`: the interest up to the end of the month on every contract:
//! Дт 951/952 Кт 684, Дт 373 Кт 732 (П(С)БО 31; П(С)БО 15 п. 20: the period the interest belongs
//! to). It runs after `fx_revaluation` (10), so currency interest goes at the rate of the month end
//! with no revaluation remainder, and before the steps that close classes 7 and 9.
//!
//! The same step amortises the fee for granting a loan that is kept in the amortised cost of the
//! liability (`finance.feeRecognition = AMORTIZED`; НП(С)БО 13 п. 31): Дт 952 Кт the account of the
//! contract, down to what is left of the fee by the effective rate at the month end
//! ([`crate::queries::fee`]). The interest at the effective rate is the nominal interest (951) plus
//! this amortisation (952).

use chrono::NaiveDate;
use engine::acc;
use engine::kinds::ExpenseItem;
use engine::prelude::*;
use engine::typed::Kind;

use crate::domain::book_value::Carried;
use crate::model::at::At;
use crate::model::contract::{self, FinContract};
use crate::model::items::LOAN_FEES_ITEM;
use crate::queries::accrual;
use crate::queries::fee::{fees, unamortized_target};
use crate::queries::timeline::Timeline;
use crate::registers::{DebtPart, debt_movement};

/// Code of the step.
pub const INTEREST_STEP: &str = "finance.interest";

pub struct InterestStep;

impl ClosingStep for InterestStep {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        INTEREST_STEP
    }
    fn label(&self) -> &str {
        "Нарахування відсотків за кредитами, позиками, депозитами й орендою"
    }
    fn order(&self) -> u32 {
        13
    }
    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }
    fn posts_to(&self) -> &[&str] {
        // 952 and the accounts of the loans: the amortisation of a fee
        const {
            &[
                acc::INTEREST_EXPENSE.code(),
                acc::ACCRUED_INTEREST.code(),
                acc::ACCRUED_INCOME.code(),
                acc::INTEREST_RECEIVED.code(),
                acc::OTHER_FINANCIAL_OPERATIONS_INCOME.code(),
                acc::OTHER_FINANCIAL_EXPENSES.code(),
                acc::LONG_TERM_LOANS.code(),
                acc::LONG_TERM_LEASE_LIABILITIES.code(),
                acc::SHORT_TERM_BANK_LOANS_UAH.code(),
                acc::SHORT_TERM_BANK_LOANS_FOREIGN.code(),
                acc::DEFERRED_SHORT_TERM_BANK_LOANS_UAH.code(),
                acc::DEFERRED_SHORT_TERM_BANK_LOANS_FOREIGN.code(),
                acc::CURRENT_PORTION_OF_LONG_TERM_DEBT.code(),
            ]
        }
    }

    /// The interest by periods and the accrued interest on the debt.
    fn registers(&self) -> &[&str] {
        &[
            crate::registers::finance_accrual::ACCRUAL,
            crate::registers::finance_debt::DEBT,
        ]
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let read = cx.read();
        let date = period.last_day();
        let at = At::end_of(date);
        let mut out = StepOutcome::default();
        for c in contract::of_org(&read, org)? {
            amortize_fee(&read, &c, date, at, &mut out)?;
            if !c.bears_interest() {
                continue;
            }
            let tl = Timeline::load(&read, &c, at)?;
            let pending = accrual::pending(&read, &c, &tl, date, at)?;
            if pending.is_empty() {
                continue;
            }
            let rate = c.rate_on(&read, date)?;
            let (mut entries, mut movements) = (Vec::new(), Vec::new());
            // The step books the entries and the movements; the accrued total is what the repayment
            // needs (`debt_settlement`), not the closing.
            #[expect(
                unused_must_use,
                reason = "the closing books the accruals, not their total"
            )]
            accrual::post_accruals(&read, &c, &pending, rate, &mut entries, &mut movements)?;
            for e in entries {
                out.movements.entry(e);
            }
            for m in movements {
                out.movements.movement(m);
            }
        }
        out.skipped = out.movements.is_empty();
        Ok(out)
    }
}

/// Amortises the fee of a loan for the month ending `date`: the unamortised amount less what is
/// left of it by the effective rate, Дт 952 Кт the account of the contract; the hryvnias of the
/// principal in `finance.debt` grow by it. Does nothing if the amount is not positive (a later
/// schedule never brings an amortised fee back).
fn amortize_fee(
    read: &ReadCtx<'_>,
    c: &FinContract,
    date: NaiveDate,
    at: At,
    out: &mut StepOutcome,
) -> Result<()> {
    let f = fees(read, c, at)?;
    if !f.left.is_positive() {
        return Ok(());
    }
    let tl = Timeline::load(read, c, at)?;
    let amount = f.left - unamortized_target(c, &tl, f.paid, date);
    if !amount.is_positive() {
        return Ok(());
    }
    let chart = read.chart()?;
    let account = c.account();
    let item = read
        .catalog_by_code(ExpenseItem::CODE, LOAN_FEES_ITEM)?
        .map(|i| i.id);
    let fees = acc::OTHER_FINANCIAL_EXPENSES.code();
    out.movements.entry(
        GlEntry::between(
            engine::typed::Account::parse(fees, &chart)?,
            engine::typed::Account::parse(&account, &chart)?,
            amount,
        )
        .dr_subs(
            engine::analytics::resolve::slots_of(&chart, fees, &[(ExpenseItem::CODE, item)])
                .map(Option::unwrap_or_default)
                .to_vec(),
        )
        .cr_subs(c.subs(&chart, &account))
        .content(format!(
            "Амортизація комісії за кредитним договором {} за ефективною ставкою",
            c.title()
        )),
    );
    // The carried hryvnias grow by the amortisation; the nominal owed stays the same.
    out.movements.movement(debt_movement(
        c,
        DebtPart::Principal,
        1,
        Carried::new(c.cur(Amount::ZERO), amount),
    ));
    Ok(())
}
