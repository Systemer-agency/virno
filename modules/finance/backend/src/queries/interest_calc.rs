//! `finance.interest.calculate`: the interest of a contract for the days `[from, to]` by interest
//! periods — the accruals of the closing, each period rounded once one function with the closing
//! ([`InterestPeriods`]) — and, within them, by segments that show how the amount is computed: the
//! basis of the report and the print form «Довідка-розрахунок відсотків». The interest of days
//! (`DAILY`) has segments of equal balance, rate and year base; the constant periodic rate
//! (`PERIODIC`) — one segment of the whole part: its interest is of the balance at the start of the
//! period and does not depend on the days the balance changed on.

use chrono::NaiveDate;
use engine::prelude::*;
use kernel::{Exact, Percent, Rounding};
use schemars::JsonSchema;
use serde::Serialize;

use super::interest_periods::{InterestPeriods, PeriodPart};
use super::timeline::{Fixed, Timeline};
use crate::domain::interest::{self, BaseDays};
use crate::model::at::At;
use crate::model::contract::FinContract;
use crate::model::terms::Terms;

/// Days `[from, to]` of an equal base, rate and year base, or the days of an interest period of
/// the constant periodic rate.
#[derive(Debug, Serialize, Clone, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "FinanceInterestSegment")]
pub struct InterestSegment {
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Days of the segment by the day count (30/360 weighs the 31st 0, the end of February up
    /// to 30); calendar days for the constant periodic rate.
    pub days: BaseDays,
    /// The principal the interest is charged on: of the days, for the constant periodic rate —
    /// at the start of the interest period.
    pub base: Amount,
    /// Rate, % a year.
    pub rate: Percent,
    /// Days in the year of the base: the interest is base × rate / 100 × days / year days.
    /// `None` — the constant periodic rate: the interest of a period is base × rate / 100 / 12.
    pub year_days: Option<BaseDays>,
    /// Days of the whole interest period of the constant periodic rate: a part of it accrues days /
    /// period days of its interest. `None`: the interest of days.
    pub period_days: Option<BaseDays>,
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
    /// How the periods are computed. The interest of days: segments of equal balance, rate and
    /// year base, never across the start of an interest period, each rounded on its own, so the
    /// segments of a period may differ from its amount by a kopeck. The constant periodic rate:
    /// one segment of every period part with the amount of the part.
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

/// `finance.interest.calculate {contract, from, to}`: the interest of the days `[from, to]` by
/// interest periods — the accruals of the closing over these days — and by the segments that
/// show how each is computed.
pub fn interest_calc(
    ctx: &ReadCtx<'_>,
    c: &FinContract,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<InterestCalc> {
    let tl = Timeline::load(ctx, c, At::end_of(to))?;
    let dc = c.terms.day_count;
    let mut periods: Vec<InterestPeriodPart> = Vec::new();
    let mut segments: Vec<InterestSegment> = Vec::new();
    for part in InterestPeriods::of(&tl, &c.terms).parts(from, to) {
        let days = match part.period.fixed {
            Some(fixed) => {
                let s = periodic_segment(&part, fixed, c.terms.rate);
                let days = s.days;
                segments.push(s);
                days
            }
            None => {
                segments.extend(daily_segments(&tl, &c.terms, part.from, part.to));
                // The day a deposit is placed is in its first period but earns nothing.
                BaseDays(
                    kernel::dates::days_through(part.from, part.to)
                        .filter(|d| !tl.deposit || tl.interest_base(*d).is_positive())
                        .map(|d| dc.weight(d))
                        .sum(),
                )
            }
        };
        periods.push(InterestPeriodPart {
            from: part.from,
            to: part.to,
            days,
            amount: part.amount,
        });
    }
    let total = periods.iter().fold(Amount::ZERO, |a, p| a + p.amount);
    Ok(InterestCalc {
        contract: c.id,
        from,
        to,
        day_count: dc.code(),
        periods,
        segments,
        total,
    })
}

/// The segment of a part of a period of the constant periodic rate: the whole part on the
/// balance at the start of the period with the accrual of the part.
fn periodic_segment(part: &PeriodPart, fixed: Fixed, rate: Percent) -> InterestSegment {
    let calendar = |a: NaiveDate, b: NaiveDate| BaseDays((b - a).num_days() + 1);
    InterestSegment {
        from: part.from,
        to: part.to,
        days: calendar(part.from, part.to),
        base: fixed.base,
        rate,
        year_days: None,
        period_days: Some(calendar(
            part.period.start,
            kernel::dates::prev_day(fixed.end),
        )),
        amount: part.amount,
        overdue: false,
    }
}

/// The segments of equal balance, rate and year base of the days `[from, to]` of one interest
/// period.
fn daily_segments(
    tl: &Timeline,
    terms: &Terms,
    from: NaiveDate,
    to: NaiveDate,
) -> Vec<InterestSegment> {
    let dc = terms.day_count;
    // A segment with its unrounded interest, rounded once when the segment is complete.
    let mut open: Vec<(InterestSegment, Exact)> = Vec::new();
    for d in kernel::dates::days_through(from, to) {
        let balance = tl.interest_base(d);
        let overdue = tl.overdue_at(d).min_of(balance);
        for (base, rate, is_overdue) in [
            (balance - overdue, terms.rate, false),
            (overdue, terms.overdue_rate(), true),
        ] {
            if !base.is_positive() || rate.is_zero() {
                continue;
            }
            let raw = interest::daily(base, rate, dc, d);
            let year = Some(BaseDays(dc.base(d)));
            // The days of the overdue principal go beside those of the principal not yet due.
            let same = open
                .iter_mut()
                .rev()
                .find(|(s, _)| s.overdue == is_overdue)
                .filter(|(s, _)| {
                    s.base == base
                        && s.rate == rate
                        && s.year_days == year
                        && s.to.succ_opt() == Some(d)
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
                        period_days: None,
                        amount: Amount::ZERO,
                        overdue: is_overdue,
                    },
                    raw,
                ));
            }
        }
    }
    open.into_iter()
        .map(|(mut s, raw)| {
            s.amount = raw.round(Rounding::Kopeck);
            s
        })
        .collect()
}
