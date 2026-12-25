//! A contract's timeline at a given moment: the outstanding principal day by day, the schedule in
//! force (the latest posted «Графік платежів» of every date, or the schedule by the terms), the
//! interest periods and the overdue principal.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::cash::CashRecord;
use engine::prelude::*;
use engine::registers::RegKey;
use engine::typed::{Currencies, DimValue, RegisterRecord};
use kernel::{Exact, Percent, Rounding};

use crate::documents::finance_schedule::{ScheduleDoc, ScheduleHeader, ScheduleTables};
use crate::domain::interest::{self, DayCount, InterestMethod};
use crate::domain::schedule::Row as SchedRow;
use crate::model::at::At;
use crate::model::contract::FinContract;
use crate::model::fin_kind::FinKind;
use crate::model::terms::Terms;
use crate::registers::{DebtPart, DebtRecord};

fn include(at: &At, m: &StoredMovement) -> bool {
    at.bound.includes(m.moment) && at.exclude != Some(m.recorder_id)
}

/// Changes of the principal outstanding by day, in the contract currency (receipts of a loan
/// or a deposit increase it, repayments decrease it).
pub fn principal_events(
    ctx: &dyn engine::BoundedReads,
    c: &FinContract,
    at: At,
) -> Result<Vec<(NaiveDate, Amount)>> {
    let mut by_day: BTreeMap<NaiveDate, Amount> = BTreeMap::new();
    if let Some(account) = c.deposit_account() {
        // The key of the deposit account in `cash`: the kind «bank» (the first dimension) and the
        // account (the form of a schedule reads it).
        let f = CashRecord::F;
        let key = RegKey::of(engine::cash::HolderKind::Bank.dim_text()).eq(
            f.account.name(),
            engine::cash::HolderRef::new(account).dim_text(),
        );
        for m in ctx.key_movements(CashRecord::CODE, &c.org, &key, None, Some(at.bound))? {
            if !include(&at, &m) {
                continue;
            }
            let v = CashRecord::from_reg_row(&m.row)?.cur().amount();
            let signed = if m.sign < 0 { -v } else { v };
            *by_day.entry(m.moment.date).or_default() += signed;
        }
    } else {
        // The contract is the first dimension of `finance.debt`: one key.
        let key = RegKey::of(c.r().dim_text());
        let currencies = Currencies::of(ctx);
        for m in ctx.key_movements(DebtRecord::CODE, &c.org, &key, None, Some(at.bound))? {
            if !include(&at, &m) {
                continue;
            }
            let r = DebtRecord::from_movement_in(&m, &currencies)?;
            match r.part {
                DebtPart::Principal | DebtPart::Overdue => {}
                DebtPart::Interest => continue,
            }
            let v = r.cur_amount.amount();
            let signed = if m.sign < 0 { -v } else { v };
            // An opening balance counts from the last payment before the opening date.
            // saturate: a row without its own start begins on the movement date
            let date = r.from.unwrap_or(m.moment.date);
            *by_day.entry(date).or_default() += signed;
        }
    }
    Ok(by_day.into_iter().filter(|(_, v)| !v.is_zero()).collect())
}

/// A version of the schedule: a posted «Графік платежів» or the schedule by the terms.
#[derive(Debug, Clone)]
pub struct Version {
    pub doc: Option<Id>,
    pub date: NaiveDate,
    pub rows: Vec<SchedRow>,
}

/// The rows of a schedule document, in its contract's currency. Rows without a date are skipped; a
/// blank amount is zero.
pub fn doc_rows(ctx: &dyn engine::BoundedReads, doc: &Document) -> Vec<SchedRow> {
    let currencies = Currencies::of(ctx);
    let mut rows: Vec<SchedRow> = doc
        .table_draft_in(ScheduleTables::F.rows, &currencies)
        .value
        .into_iter()
        .filter_map(|r| {
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            let number = |v: Option<kernel::CurAmount>| v.map_or(Amount::ZERO, |a| a.amount());
            Some(SchedRow {
                date: r.date?,
                // saturate: a row without days has none
                days: r.days.map_or(0, |d| d.0),
                principal: number(r.principal),
                interest: number(r.interest),
                total: number(r.total),
                balance: number(r.balance),
            })
        })
        .collect();
    rows.sort_by_key(|r| r.date);
    rows
}

/// A contract's posted schedules within the bound, oldest first; if there are none, the schedule by
/// the contract terms.
pub fn versions(ctx: &dyn engine::BoundedReads, c: &FinContract, at: At) -> Result<Vec<Version>> {
    // By the index of the references: the schedules that name the contract.
    let code = <ScheduleDoc as engine::typed::Kind>::CODE;
    let mut docs: Vec<Document> = ctx
        .documents_naming(
            &c.org,
            engine::typed::AnyItemRef(c.id),
            code,
            ScheduleHeader::F.contract.name(),
        )?
        .into_iter()
        .filter(|d| {
            d.status == DocStatus::Posted
                && Some(d.id) != at.exclude
                && at.bound.includes(d.moment())
        })
        .collect();
    docs.sort_by_key(|d| d.moment());
    let mut out: Vec<Version> = docs
        .iter()
        .map(|d| Version {
            doc: Some(d.id),
            date: d.date,
            rows: doc_rows(ctx, d),
        })
        .collect();
    if out.is_empty() {
        out.push(Version {
            doc: None,
            // saturate: a contract without its start date: the version is the earliest
            date: c.terms.start.unwrap_or(NaiveDate::MIN),
            rows: c.terms.schedule(),
        });
    }
    Ok(out)
}

/// The rows in force: every version contributes its rows up to the date of the next one.
pub fn merged_rows(versions: &[Version]) -> Vec<SchedRow> {
    let mut out = Vec::new();
    for (i, v) in versions.iter().enumerate() {
        let next = versions.get(i + 1).map(|n| n.date);
        for r in &v.rows {
            if i > 0 && r.date <= v.date {
                continue;
            }
            if next.is_some_and(|n| r.date > n) {
                continue;
            }
            out.push(r.clone());
        }
    }
    out.sort_by_key(|r| r.date);
    out.dedup_by_key(|r| r.date);
    out
}

/// An interest period `[start, end)`.
#[derive(Debug, Clone, PartialEq)]
pub struct Period {
    pub start: NaiveDate,
    /// Exclusive end; `None` if open (after the last payment, while the debt is not repaid).
    pub end: Option<NaiveDate>,
    /// The payment date the period ends with.
    pub payment: Option<NaiveDate>,
    /// The interest of a period at the constant periodic rate (from the schedule).
    pub fixed: Option<Fixed>,
}

/// The interest of a period at the constant periodic rate. Such a period is always closed, so its
/// exclusive end is stored with the amount.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fixed {
    pub interest: Amount,
    pub end: NaiveDate,
    /// The liability at the start of the period the interest is charged on («на залишок
    /// зобов'язань на початок звітного періоду», НП(С)БО 14 розд. II п. 1): the payment of the
    /// period lowers the base of the next one.
    pub base: Amount,
}

/// Interest periods of a contract.
pub fn periods(c: &FinContract, rows: &[SchedRow]) -> Vec<Period> {
    let Some(start) = c.terms.start else {
        return Vec::new();
    };
    let mut out = Vec::new();
    match c.terms.interest_method {
        InterestMethod::Daily => {
            let mut from = start;
            for r in rows {
                if r.date <= from {
                    continue;
                }
                out.push(Period {
                    start: from,
                    end: Some(r.date),
                    payment: Some(r.date),
                    fixed: None,
                });
                from = r.date;
            }
            out.push(Period {
                start: from,
                end: None,
                payment: None,
                fixed: None,
            });
        }
        InterestMethod::Periodic => {
            let mut from = start;
            for r in rows {
                if r.date < from {
                    continue;
                }
                let end = kernel::dates::next_day(r.date);
                out.push(Period {
                    start: from,
                    end: Some(end),
                    payment: Some(r.date),
                    fixed: Some(Fixed {
                        interest: r.interest,
                        end,
                        base: r.balance + r.principal,
                    }),
                });
                from = end;
            }
        }
    }
    out
}

/// Principal, schedule and periods of a contract on a moment.
#[derive(Debug, Clone)]
pub struct Timeline {
    pub events: Vec<(NaiveDate, Amount)>,
    pub versions: Vec<Version>,
    pub rows: Vec<SchedRow>,
    pub periods: Vec<Period>,
    /// A bank deposit: the interest skips the day the money comes in ([`Timeline::interest_base`]).
    pub deposit: bool,
}

impl Timeline {
    pub fn load(ctx: &dyn engine::BoundedReads, c: &FinContract, at: At) -> Result<Timeline> {
        let events = principal_events(ctx, c, at)?;
        let versions = versions(ctx, c, at)?;
        let rows = merged_rows(&versions);
        let periods = periods(c, &rows);
        Ok(Timeline {
            events,
            versions,
            rows,
            periods,
            deposit: c.kind == FinKind::Deposit,
        })
    }

    /// Principal outstanding at the end of day `d`.
    pub fn balance_at(&self, d: NaiveDate) -> Amount {
        self.events
            .iter()
            .filter(|(date, _)| *date <= d)
            .map(|(_, v)| *v)
            .sum()
    }

    /// The principal that earns interest on day `d`. For a loan it is the balance at the end of the
    /// day. For a bank deposit neither the day the money comes in nor the day it leaves counts:
    /// «від дня, наступного за днем надходження вкладу у банк, до дня, який передує його поверненню
    /// вкладникові або списанню з рахунка» (ЦКУ ст. 1061 ч. 5), so it is the smaller of the balances
    /// at the start and at the end of the day.
    pub fn interest_base(&self, d: NaiveDate) -> Amount {
        let end = self.balance_at(d);
        if self.deposit {
            end.min_of(self.balance_at(kernel::dates::prev_day(d)))
        } else {
            end
        }
    }

    /// Principal of the schedule still due after day `d`.
    pub fn remaining_after(&self, d: NaiveDate) -> Amount {
        self.rows
            .iter()
            .filter(|r| r.date > d)
            .map(|r| r.principal)
            .sum()
    }

    /// Whether the schedule repays any principal. A custom schedule of an operating lease, or of a
    /// contract without dates, repays none, so nothing is ever overdue under it.
    fn schedules_principal(&self) -> bool {
        self.rows.iter().any(|r| r.principal.is_positive())
    }

    /// Principal whose due date has passed and which is not repaid at the end of day `d`.
    pub fn overdue_at(&self, d: NaiveDate) -> Amount {
        if !self.schedules_principal() {
            return Amount::ZERO;
        }
        (self.balance_at(d) - self.remaining_after(d)).max_of(Amount::ZERO)
    }

    /// The due date the overdue principal at `d` dates from.
    pub fn overdue_since(&self, d: NaiveDate) -> Option<NaiveDate> {
        let overdue = self.overdue_at(d);
        if !overdue.is_positive() {
            return None;
        }
        // Finds the earliest due date whose principal, accumulated backwards from the latest one,
        // covers the overdue amount.
        let mut left = overdue;
        let mut since = None;
        for r in self.rows.iter().rev().filter(|r| r.date <= d) {
            if !left.is_positive() {
                break;
            }
            if r.principal.is_positive() {
                left -= r.principal;
                since = Some(r.date);
            }
        }
        since
    }

    /// Unrounded interest of the days `[from, to)` on the actual balances: the normal rate on
    /// the principal not yet due, the overdue rate on the overdue principal.
    pub fn raw_interest(&self, terms: &Terms, from: NaiveDate, to: NaiveDate) -> Exact {
        let dc: DayCount = terms.day_count;
        let rate: Percent = terms.rate;
        let mut total = Exact::ZERO;
        let mut d = from;
        while d < to {
            let balance = self.interest_base(d);
            if balance.is_positive() {
                let overdue = self.overdue_at(d).min_of(balance);
                let normal = balance - overdue;
                total += interest::daily(normal, rate, dc, d);
                total += interest::daily(overdue, terms.overdue_rate(), dc, d);
            }
            d = kernel::dates::next_day(d);
        }
        total
    }

    /// Interest of `period` accrued through the end of day `through`.
    pub fn period_target(&self, terms: &Terms, period: &Period, through: NaiveDate) -> Amount {
        if through < period.start {
            return Amount::ZERO;
        }
        match period.fixed {
            Some(Fixed {
                interest: fixed,
                end,
                ..
            }) => {
                let last = kernel::dates::prev_day(end);
                if through >= last {
                    return fixed;
                }
                let all = (end - period.start).num_days();
                let passed = (through - period.start).num_days() + 1;
                if all <= 0 {
                    return fixed;
                }
                let whole = |n: i64| Exact::from(Amount::from_int(n));
                (Exact::from(fixed) * whole(passed))
                    .checked_div(whole(all))
                    // saturate: the term has at least one day
                    .unwrap_or(Exact::ZERO)
                    .round(Rounding::Kopeck)
            }
            None => {
                let to = match period.end {
                    Some(e) => e.min(kernel::dates::next_day(through)),
                    None => kernel::dates::next_day(through),
                };
                self.raw_interest(terms, period.start, to)
                    .round(Rounding::Kopeck)
            }
        }
    }

    /// The period a day belongs to.
    pub fn period_of(&self, d: NaiveDate) -> Option<&Period> {
        self.periods
            .iter()
            .find(|p| p.start <= d && p.end.is_none_or(|e| d < e))
    }

    /// The next schedule row after `d`.
    pub fn next_row(&self, d: NaiveDate) -> Option<&SchedRow> {
        self.rows.iter().find(|r| r.date > d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn later_versions_replace_the_rows_after_their_date() {
        let d = |s: &str| kernel::parse_date(s).unwrap();
        let row = |date: &str, p: i64| SchedRow {
            date: d(date),
            days: 0,
            principal: Amount::from_int(p),
            interest: Amount::ZERO,
            total: Amount::from_int(p),
            balance: Amount::ZERO,
        };
        let v1 = Version {
            doc: None,
            date: d("2026-01-02"),
            rows: vec![
                row("2026-04-01", 5),
                row("2026-05-01", 5),
                row("2026-06-01", 5),
            ],
        };
        let v2 = Version {
            doc: None,
            date: d("2026-04-15"),
            rows: vec![row("2026-05-01", 3), row("2026-06-01", 3)],
        };
        let rows = merged_rows(&[v1, v2]);
        let got: Vec<(NaiveDate, Amount)> = rows.iter().map(|r| (r.date, r.principal)).collect();
        assert_eq!(
            got,
            vec![
                (d("2026-04-01"), Amount::from_int(5)),
                (d("2026-05-01"), Amount::from_int(3)),
                (d("2026-06-01"), Amount::from_int(3))
            ]
        );
    }
}
