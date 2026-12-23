//! `finance.interest.calculate`: the interest of a contract for the days `[from, to]` by interest
//! periods (the accruals of the closing, each period rounded once by the same function as the
//! closing, [`InterestPeriods`]) and, within them, by segments of equal balance, rate and year
//! base. It is the basis of the report and the print form «Довідка-розрахунок відсотків».

use chrono::NaiveDate;
use engine::prelude::*;
use kernel::{Exact, Percent, Rounding};
use schemars::JsonSchema;
use serde::Serialize;

use super::interest_periods::InterestPeriods;
use super::timeline::Timeline;
use crate::domain::interest::{self, BaseDays};
use crate::model::at::At;
use crate::model::contract::FinContract;

/// Days `[from, to]` of an equal base, rate and year base.
#[derive(Debug, Serialize, Clone, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "FinanceInterestSegment")]
pub struct InterestSegment {
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Days of the segment under the day count (30/360 gives the 31st a weight of 0 and counts the
    /// end of February up to 30).
    pub days: BaseDays,
    /// The principal the interest is charged on.
    pub base: Amount,
    /// Rate, % a year.
    pub rate: Percent,
    /// Days in the year of the base.
    pub year_days: BaseDays,
    /// The interest of the segment rounded to a kopeck.
    pub amount: Amount,
    /// The overdue principal at the overdue rate.
    pub overdue: bool,
}

/// The part of one interest period within the days `[from, to]`: what the closing accrues for these
/// days (Дт 951 Кт 684 for a loan received, Дт 373 Кт 732 for a loan issued).
#[derive(Debug, Serialize, Clone, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "FinanceInterestPeriod")]
pub struct InterestPeriodPart {
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Days of the part under the day count.
    pub days: BaseDays,
    /// The accrual of the period over the days of the part (the period rounded once).
    pub amount: Amount,
}

/// The interest of a contract for the days `[from, to]` by interest periods and segments.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "FinanceInterestCalc")]
pub struct InterestCalc {
    pub contract: Id,
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// The day-count convention of the contract (`dayCount`).
    #[schemars(extend("enum" = <interest::DayCount as engine::codes::CodeEnum>::CODES))]
    pub day_count: &'static str,
    /// The interest periods within the days: the amounts of the closing; they add up to
    /// `total`.
    pub periods: Vec<InterestPeriodPart>,
    /// Segments of equal balance, rate and year base. A segment never crosses the start of an
    /// interest period. Each is rounded on its own, so the segments of a period may differ from its
    /// amount by a kopeck.
    pub segments: Vec<InterestSegment>,
    /// Interest of the days: the sum of `periods`.
    pub total: Amount,
}

impl InterestCalc {
    /// The segments of the period part `p`.
    pub fn segments_of<'a>(
        &'a self,
        p: &'a InterestPeriodPart,
    ) -> impl Iterator<Item = &'a InterestSegment> + 'a {
        self.segments
            .iter()
            .filter(move |s| p.from <= s.from && s.to <= p.to)
    }
}

/// `finance.interest.calculate {contract, from, to}`: the interest for the days `[from, to]` by
/// interest periods and by segments of equal balance, rate and year base.
pub fn interest_calc(
    ctx: &ReadCtx<'_>,
    c: &FinContract,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<InterestCalc> {
    let tl = Timeline::load(ctx, c, At::end_of(to))?;
    let periods = InterestPeriods::of(&tl, &c.terms);
    let dc = c.terms.day_count;
    // A segment with its unrounded interest, rounded once when the segment is complete.
    let mut open: Vec<(InterestSegment, Exact)> = Vec::new();
    for d in kernel::dates::days_through(from, to) {
        let balance = tl.balance_at(d);
        let overdue = tl.overdue_at(d);
        for (base, rate, is_overdue) in [
            (balance - overdue, c.terms.rate, false),
            (overdue, c.terms.overdue_rate(), true),
        ] {
            if !base.is_positive() || rate.is_zero() {
                continue;
            }
            let raw = interest::daily(base, rate, dc, d);
            let year = BaseDays(dc.base(d));
            let same = open.last_mut().filter(|(s, _)| {
                s.base == base
                    && s.rate == rate
                    && s.overdue == is_overdue
                    && s.year_days == year
                    && s.to.succ_opt() == Some(d)
                    // A segment never crosses the start of an interest period.
                    && periods.period_start_of(s.to) == periods.period_start_of(d)
            });
            if let Some((s, sum)) = same {
                s.to = d;
                s.days += BaseDays(dc.weight(d));
                *sum += raw;
            } else {
                open.push((
                    InterestSegment {
                        from: d,
                        to: d,
                        days: BaseDays(dc.weight(d)),
                        base,
                        rate,
                        year_days: year,
                        amount: Amount::ZERO,
                        overdue: is_overdue,
                    },
                    raw,
                ));
            }
        }
    }
    let segments: Vec<InterestSegment> = open
        .into_iter()
        .map(|(mut s, raw)| {
            s.amount = raw.round(Rounding::Kopeck);
            s
        })
        .collect();
    // The periods: the accruals of the closing over these days.
    let parts: Vec<InterestPeriodPart> = periods
        .parts(from, to)
        .into_iter()
        .map(|p| InterestPeriodPart {
            from: p.from,
            to: p.to,
            days: BaseDays(
                kernel::dates::days_through(p.from, p.to)
                    .map(|d| dc.weight(d))
                    .sum(),
            ),
            amount: p.amount,
        })
        .collect();
    let total = parts.iter().fold(Amount::ZERO, |a, p| a + p.amount);
    Ok(InterestCalc {
        contract: c.id,
        from,
        to,
        day_count: dc.code(),
        periods: parts,
        segments,
        total,
    })
}
