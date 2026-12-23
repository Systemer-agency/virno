//! A refund to the buyer of an advance received in an earlier tax period reduces the income of the
//! period in which the advance was included in the income, through a clarifying declaration of that
//! period; the income of the period of the refund is not reduced. ДПС says the same (ЗІР 107.01.07
//! № 42109, допоміжне джерело): «уточнити показники усіх попередньо поданих Декларацій, в яких до
//! доходів була включена така сума». The norm (пп. 5 п. 292.11 ПКУ) names no period. The tax period
//! of the 3rd group (and of a legal entity) is a quarter, of the 1st–2nd groups a year (п. 294.1
//! ПКУ), so the rule works for the quarters of a year too (the ЗІР uses the same wording).
//!
//! The calculator `fop.income` puts the date of the receipt on such a refund
//! (`queries::income::income_date`). This module adds what the closing of the month of the refund
//! needs: the change of the tax and of the levy already accrued for the earlier periods (the
//! difference of the declaration of that period as the data stood at the end of this month and of
//! the month before), and the declarations the accountant has to clarify.

use chrono::Datelike;
use engine::prelude::*;
use kernel::OnDate;
use kernel::{Year, dates};

use crate::domain::decl_period::DeclPeriod;
use crate::model::rates::YearRates;
use crate::model::status::{Group, Timeline};
use crate::queries::declaration::declaration_as_of;
use crate::queries::fixed_month::fixed_month_as_of;
use crate::queries::income::{income_date, prior_period_refunds};

/// A refund of an advance of an earlier period recorded in the month.
#[derive(Debug, Clone, PartialEq)]
pub struct PriorRefund {
    pub refund: Date,
    pub receipt: Date,
    pub amount: Amount,
}

/// The change of the tax already accrued for one earlier period.
#[derive(Debug, Clone, PartialEq)]
pub struct PriorAdjustment {
    /// The change of the single tax (a negative value is a reduction).
    pub single_tax: Amount,
    /// The change of the military levy of the 3rd group.
    pub military_levy: Amount,
    /// The declarations that included the advance in the income and need clarifying (п. 50.1 ПКУ).
    pub declarations: Vec<String>,
    /// In the same year, the declaration of the current period, whose rows 13 / 24 are taken from
    /// the last filed declaration of the previous period.
    pub next: Option<String>,
    pub refunds: Vec<PriorRefund>,
}

/// What is recalculated for a refund: the cumulative declaration of the 3rd group (a legal
/// entity) or the 15 % of a month of the 1st–2nd groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Cumulative(Year, DeclPeriod),
    Fixed(Period),
}

fn money(a: Amount) -> String {
    kernel::format_amount_ua(a)
}

fn date(d: Date) -> String {
    d.format("%d.%m.%Y").to_string()
}

/// The adjustments of the earlier periods for the refunds recorded in `period`.
pub fn prior_adjustments(
    ctx: &ReadCtx<'_>,
    org: &Id,
    timeline: &Timeline,
    period: Period,
) -> Result<Vec<PriorAdjustment>> {
    let rows = prior_period_refunds(ctx, org, period.first_day(), period.last_day())?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let mut targets: Vec<(Target, Date, Vec<PriorRefund>)> = Vec::new();
    for m in &rows {
        let Some(receipt) = income_date(m)? else {
            continue;
        };
        let Some(s) = timeline.on(receipt).map(OnDate::into_value) else {
            continue;
        };
        let target = if s.group.is_some_and(Group::is_fixed) {
            Target::Fixed(Period::of(receipt))
        } else if receipt.year() < period.year() {
            Target::Cumulative(Year::of(receipt), DeclPeriod::Year)
        } else {
            // In the same year the tax is accrued up to the previous quarter.
            match period
                .quarter_start()
                .month()
                .checked_sub(1)
                .and_then(DeclPeriod::of_month)
            {
                Some(dp) => Target::Cumulative(Year::of(receipt), dp),
                None => continue,
            }
        };
        let r = PriorRefund {
            refund: m.moment.date,
            receipt,
            amount: crate::queries::income::record(m)?.amount,
        };
        match targets.iter_mut().find(|(t, _, _)| *t == target) {
            Some((_, first, list)) => {
                *first = (*first).min(receipt);
                list.push(r);
            }
            None => targets.push((target, receipt, vec![r])),
        }
    }
    let now = period.last_day();
    let before = dates::prev_day(period.first_day());
    let mut out = Vec::new();
    for (target, first, refunds) in targets {
        let adj = match target {
            Target::Cumulative(year, dp) => {
                let rates = YearRates::load(ctx, year)?;
                let a = declaration_as_of(ctx, org, year, dp, now)?;
                let b = declaration_as_of(ctx, org, year, dp, before)?;
                // The declarations of the year from the quarter of the earliest receipt to the
                // period recalculated: each of them included the advance in the income.
                let declarations = [
                    DeclPeriod::Q1,
                    DeclPeriod::H1,
                    DeclPeriod::M9,
                    DeclPeriod::Year,
                ]
                .into_iter()
                .filter(|p| p.end_month() >= first.month() && p.end_month() <= dp.end_month())
                .map(|p| p.label_of(year))
                .collect();
                let next = (year == period.year_of())
                    .then(|| DeclPeriod::of_month(period.quarter_start().month() + 2))
                    .flatten()
                    .map(|p| p.label_of(year));
                PriorAdjustment {
                    single_tax: a.g3_tax(&rates) - b.g3_tax(&rates),
                    military_levy: a.levy_accrued() - b.levy_accrued(),
                    declarations,
                    next,
                    refunds,
                }
            }
            Target::Fixed(month) => {
                let tax = |k: Date| -> Result<Amount> {
                    Ok(fixed_month_as_of(ctx, org, timeline, month, Some(k))?
                        // A month before the start of the books has no excess tax of the books.
                        .or_before_start(|_| None)
                        // saturate: a month without the fixed tax has no excess
                        .map_or(Amount::ZERO, |f| f.excess_tax))
                };
                PriorAdjustment {
                    single_tax: tax(now)? - tax(before)?,
                    military_levy: Amount::ZERO,
                    declarations: vec![DeclPeriod::Year.label_of(month.year_of())],
                    next: None,
                    refunds,
                }
            }
        };
        out.push(adj);
    }
    Ok(out)
}

/// The closing's message for an adjustment (a warning: the accountant files the clarifying
/// declaration).
pub fn message(a: &PriorAdjustment) -> String {
    let refunds: Vec<String> = a
        .refunds
        .iter()
        .map(|r| {
            format!(
                "{} від {} (аванс, отриманий {})",
                money(r.amount),
                date(r.refund),
                date(r.receipt)
            )
        })
        .collect();
    let decls = a.declarations.join(", ");
    let change = |what: &str, v: Amount| {
        if v.is_negative() {
            format!("{what} за той період зменшено на {}", money(-v))
        } else {
            format!("{what} за той період збільшено на {}", money(v))
        }
    };
    let mut effects = Vec::new();
    if !a.single_tax.is_zero() {
        effects.push(change("єдиний податок", a.single_tax));
    }
    if !a.military_levy.is_zero() {
        effects.push(change("військовий збір", a.military_levy));
    }
    if effects.is_empty() {
        effects.push("змінюється дохід того періоду (ліміт групи), податок — ні".to_string());
    }
    let mut text = format!(
        "Повернення покупцю {} зменшує дохід періоду, у якому аванс включено до доходу, а не дохід періоду повернення (пп. 5 п. 292.11 ПКУ; ЗІР 107.01.07 № 42109). Подайте уточнюючу декларацію за {decls} (п. 50.1 ПКУ): {}",
        refunds.join("; "),
        effects.join(", ")
    );
    if let Some(next) = &a.next {
        text.push_str(&format!(
            ". Уточнюючу подайте до подання декларації за {next}: її рядки податку попереднього періоду (13 і 24, юридичної особи — 09 і 20) беруться з останньої поданої декларації, інакше повернення зменшить податок і в декларації за {next}, і в уточнюючій"
        ));
    }
    text
}
