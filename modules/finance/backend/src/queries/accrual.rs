//! Interest accrual: what each interest period still lacks up to a given day (its target by the
//! timeline minus what `finance.accrual` already has), and the entries and movements that post it
//! (Дт 951/952 Кт 684 by [`accrual_accounts`], Дт 373 Кт 732 / 733). The closing step `finance.interest`,
//! the payments of the `DebtSettlement` port and the contract state share it.

use chrono::NaiveDate;
use engine::core_catalogs::IncomeItem;
use engine::kinds::ExpenseItem;
use engine::prelude::*;
use engine::typed::Kind;
use kernel::{FxRate, Valued};

use super::balances::accrued;
use super::interest_periods::InterestPeriods;
use super::timeline::{Period, Timeline};
use crate::domain::book_value::Carried;
use crate::domain::interest::InterestMethod;
use crate::model::accounts::accrual_accounts;
use crate::model::at::At;
use crate::model::contract::FinContract;
use crate::model::fin_kind::FinKind;
use crate::model::items::{INTEREST_INCOME_ITEM, INTEREST_ITEM, LEASE_INTEREST_ITEM};
use crate::registers::{DebtPart, accrual_movement, debt_movement};

/// An accrual still to post for one period, in the contract currency.
#[derive(Debug, Clone, PartialEq)]
pub struct Pending {
    pub period: Period,
    pub amount: Amount,
    /// Last day accrued.
    pub through: NaiveDate,
}

/// The day up to which a payment on `date` accrues interest. For daily interest it is the day
/// before the payment (the repayment day is not charged). For the constant periodic rate it is the
/// payment day itself (a period's interest is recognised on its last day).
pub fn accrue_through(c: &FinContract, date: NaiveDate) -> NaiveDate {
    match c.terms.interest_method {
        InterestMethod::Daily => kernel::dates::prev_day(date),
        InterestMethod::Periodic => date,
    }
}

/// Accruals of every period up to the end of day `through` minus what the periods already
/// have.
pub fn pending(
    ctx: &dyn BoundedReads,
    c: &FinContract,
    tl: &Timeline,
    through: NaiveDate,
    at: At,
) -> Result<Vec<Pending>> {
    let mut out = Vec::new();
    if !c.bears_interest() {
        return Ok(out);
    }
    // Uses the same periods, and the same amount a period has accrued by a given day, as
    // «Довідка-розрахунок відсотків»: the statement's rows are the accruals of the closing.
    let periods = InterestPeriods::of(tl, &c.terms);
    for p in periods.periods() {
        if p.start > through {
            break;
        }
        let target = periods.accrued_through(p, through);
        let have = accrued(ctx, c, p.start, at)?.owed().amount();
        let diff = target - have;
        if !diff.is_zero() {
            out.push(Pending {
                period: p.clone(),
                amount: diff,
                through: InterestPeriods::last_day(p, through),
            });
        }
    }
    Ok(out)
}

/// The seeded expense item for a contract's interest.
pub fn interest_item(ctx: &dyn BoundedReads, c: &FinContract) -> Result<Option<Id>> {
    if let Some(r) = c.terms.interest_expense_item {
        return Ok(Some(r.id()));
    }
    let code = if c.kind == FinKind::LeaseInFinance {
        LEASE_INTEREST_ITEM
    } else {
        INTEREST_ITEM
    };
    Ok(ctx.catalog_by_code(ExpenseItem::CODE, code)?.map(|i| i.id))
}

/// Entries and register movements of the pending accruals at `rate` (the NBU rate of the
/// contract currency on their date). Returns the accrued amount in the contract currency with
/// its hryvnias.
pub fn post_accruals(
    ctx: &dyn BoundedReads,
    c: &FinContract,
    pending: &[Pending],
    rate: FxRate,
    entries: &mut Vec<GlEntry>,
    movements: &mut Vec<RegMovement>,
) -> Result<Valued> {
    let chart = ctx.chart()?;
    let (dr, cr) = accrual_accounts(c);
    let mut total = Valued::zero(c.currency());
    for p in pending {
        let value = Valued::at(c.cur(p.amount), &rate)?;
        let uah = value.uah();
        let text = format!(
            "Нараховано відсотки за договором {} за {}–{}",
            c.title(),
            kernel::format_date_ua(p.period.start),
            kernel::format_date_ua(p.through)
        );
        let e = if c.kind.is_liability() {
            let item = interest_item(ctx, c)?;
            let mut e = GlEntry::between(
                engine::typed::Account::parse(dr, &chart)?,
                engine::typed::Account::parse(cr, &chart)?,
                uah,
            )
            .dr_subs(
                engine::analytics::resolve::slots_of(&chart, dr, &[(ExpenseItem::CODE, item)])
                    .map(Option::unwrap_or_default)
                    .to_vec(),
            )
            .cr_subs(c.subs(&chart, cr));
            if c.is_foreign() {
                e = e.cr_cur(value.cur());
            }
            e
        } else {
            let item = ctx
                .catalog_by_code(IncomeItem::CODE, INTEREST_INCOME_ITEM)?
                .map(|i| i.id);
            GlEntry::between(
                engine::typed::Account::parse(dr, &chart)?,
                engine::typed::Account::parse(cr, &chart)?,
                uah,
            )
            .dr_subs(c.subs(&chart, dr))
            .cr_subs(
                engine::analytics::resolve::slots_of(&chart, cr, &[(IncomeItem::CODE, item)])
                    .map(Option::unwrap_or_default)
                    .to_vec(),
            )
        };
        entries.push(e.content(text));
        let sign = if p.amount.is_negative() { -1 } else { 1 };
        let abs = if p.amount.is_negative() {
            value.negated()
        } else {
            value
        };
        movements.push(accrual_movement(c, p.period.start, sign, abs));
        movements.push(debt_movement(
            c,
            DebtPart::Interest,
            sign,
            Carried::new(abs.cur(), abs.uah()),
        ));
        total = total.checked_add(value)?;
    }
    Ok(total)
}
