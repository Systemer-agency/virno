//! The compensation of unused vacation days. One calculation serves the dismissal (ч. 1 ст. 24
//! Закону «Про відпустки»), the call-up (ч. 2 ст. 24) and the replacement of a part of the annual
//! vacation (ч. 5 ст. 24): the average of Порядок № 100 (п. 2 абз. 1, п. 7) by the days. Since
//! 12.09.2023 (абз. 2 п. 2, постанова КМУ № 957; the norm `payroll.compensation_base_2023`), the
//! days the employee earned by 31.12.2023 are compensated by the payments of 2023, which makes two
//! rows of the accrual, each rounded (the letter of Мінекономіки of 01.02.2024: «саму компенсацію
//! ділити на дві частини»). [`crate::hr::queries::vacation_rights::days_before_2024`] tells which
//! days were earned by 31.12.2023 (a working year across that date).

use chrono::NaiveDate;
use engine::explain::Subject;
use engine::prelude::*;
use engine::typed::Ref;
use kernel::FractionalDays;
use kernel::Percent;
use kernel::trace::{Calc, Source, Trace, Unit, Val};
use rust_decimal_macros::dec;

use crate::hr::documents::common::preview_inputs;
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::model::norms::keys as norms;
use crate::hr::queries::vacation_rights::{Rights, days_before_2024};
use crate::payroll::explain_average as rule;
use crate::payroll::{AccrualRow, Average, T_ACCRUALS};

/// One part of the compensation: its days and its average.
struct Part {
    days: i64,
    avg: Average,
    /// The days earned by 31.12.2023, by the payments of 2023 (абз. 2 п. 2 Порядку № 100).
    before_2024: bool,
}

/// The rows of the compensation of a document and what its header shows.
pub struct Compensation {
    /// One row, or two when a part of the days was earned by 31.12.2023.
    pub rows: Vec<AccrualRow>,
    /// Traces for the compensation field, the daily average and the cells of the rows (their
    /// indices start at `first_row`).
    pub traces: Vec<(Subject, Option<Trace>)>,
    pub amount: Amount,
    /// The daily average of the 12 months (the part after 31.12.2023), or of the only part.
    pub avg_daily: Amount,
    /// The text of the calculation (the field «Розрахунок»).
    pub notes: Vec<String>,
    /// Warnings on the average field about gaps in the 12-month base, when that average is computed
    /// (the part after 31.12.2023); these are the warnings of the open document. With them go the
    /// fingerprints of the bases (the calculation stamp, [`crate::domain::average_stamp`]).
    pub gaps: Option<Vec<FieldError>>,
    pub prints: Vec<serde_json::Value>,
}

/// Computes the compensation of `days` unused days paid on `date` (the average is that of the month
/// of payment, Порядок № 100, п. 2). When the norm `payroll.compensation_base_2023` is in force on
/// `date`, the days are split by the employee's rights `r` into those earned by 31.12.2023 and the
/// others. `days_field` is the days field of the form, `compensation_field` and `avg_field` are its
/// amount and average fields; `first_row` is the index of the first row in the accrual table;
/// `kind` is the accrual kind of the compensation.
#[expect(
    clippy::too_many_arguments,
    reason = "the dismissal and the compensation pass their own fields, rows and rights"
)]
pub fn compensate(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    emp: &Employee,
    r: Option<&Rights>,
    date: NaiveDate,
    days: i64,
    rounding: crate::hr::model::policy::VacationDaysRounding,
    names: (&str, &str, &str),
    first_row: usize,
    kind: Id,
) -> Result<Compensation> {
    let (days_field, compensation_field, avg_field) = names;
    let cut = norms::compensation_base_last_day(ctx, date)?;
    let before = match (r, cut) {
        (Some(r), Some(cut)) => {
            let earned = days_before_2024(
                ctx,
                r,
                FractionalDays::from(kernel::Days::new(days)),
                rounding,
                cut,
            )?;
            match earned.whole_days() {
                Some(d) => d.get().clamp(0, days),
                None => 0,
            }
        }
        (Some(_), None) | (None, _) => 0,
    };
    let mut parts = Vec::new();
    let (mut gaps, mut prints) = (None, Vec::new());
    if before > 0
        && let Some(cut) = cut
    {
        // The gaps are the warnings of the document (`gap_warnings`).
        let (avg, print) = preview_inputs(ctx, doc, emp, |i| {
            let r = i.order_100_rights_before_2024(ctx, date, cut)?;
            let print = i.base_print(r.average())?;
            Ok((r.preliminary(), print))
        })?;
        prints.extend(print);
        parts.push(Part {
            days: before,
            avg,
            before_2024: true,
        });
    }
    if days > before {
        let (avg, warned, print) = preview_inputs(ctx, doc, emp, |i| {
            let r = i.order_100(ctx, date)?;
            let print = i.base_print(r.average())?;
            Ok((r.gap_warnings(avg_field), r.preliminary(), print))
        })
        .map(|(w, a, p)| (a, w, p))?;
        gaps = Some(warned);
        prints.extend(print);
        parts.push(Part {
            days: days - before,
            avg,
            before_2024: false,
        });
    }
    let ex = ctx.explain();
    let mut traces = Vec::new();
    let mut rows = Vec::new();
    let mut notes = Vec::new();
    // The compensation with its trace (rule `payroll.vacation_compensation`): `average × days` for
    // each part, and the header field is their sum.
    let part_t = |c: &mut Calc, p: &Part, days_src: Source| -> Val {
        let n = c.days("days", p.days, || days_src);
        let hundred = c.operand("percent", dec!(100), Unit::Percent, Source::Constant);
        p.avg.pay_t(c, &n, &hundred)
    };
    let mut field = ex.calc();
    let mut vals = Vec::new();
    let mut amount = Amount::ZERO;
    for (j, p) in parts.iter().enumerate() {
        let i = first_row + j;
        let src = if parts.len() == 1 {
            Source::field(days_field)
        } else {
            Source::field(format!("{T_ACCRUALS}/{i}/days"))
        };
        let v = part_t(&mut field, p, src);
        vals.push(v);
        let mut c = ex.calc();
        let v = part_t(&mut c, p, Source::field(format!("{T_ACCRUALS}/{i}/days")));
        let part_amount = v.amount();
        amount += part_amount;
        if ex.is_on() {
            traces.push((
                Subject::cell(T_ACCRUALS, i, "amount"),
                c.finish(rule::VACATION_COMPENSATION, &v),
            ));
        }
        let mut row = AccrualRow::new(
            emp.reference(),
            Ref::new(kind),
            Period::of(date),
            part_amount,
        );
        row.to = Some(date);
        row.days = p.days;
        row.base = Some(p.avg.daily);
        row.percent = Some(Percent::new(dec!(100)));
        row.note = if p.before_2024 {
            format!(
                "Компенсація {} дн. невикористаної відпустки, право на які набуто до 31.12.2023, — з виплат 2023 року (абз. 2 п. 2 Порядку № 100); {}",
                p.days,
                p.avg.explain()
            )
        } else {
            format!(
                "Компенсація {} дн. невикористаної відпустки; {}",
                p.days,
                p.avg.explain()
            )
        };
        notes.push(if parts.len() == 1 {
            p.avg.explain()
        } else if p.before_2024 {
            format!("{} дн., набуті до 31.12.2023: {}", p.days, p.avg.explain())
        } else {
            format!("{} дн.: {}", p.days, p.avg.explain())
        });
        rows.push(row);
    }
    if ex.is_on() && !vals.is_empty() {
        let total = if vals.len() == 1 {
            vals.remove(0)
        } else {
            field.sum(&vals)
        };
        traces.push((
            Subject::field(compensation_field),
            field.finish(rule::VACATION_COMPENSATION, &total),
        ));
    }
    let shown = parts.last().map(|p| (p.avg.daily, p.avg.shown_trace()));
    let avg_daily = match &shown {
        Some(s) => s.0,
        None => Amount::ZERO,
    };
    if ex.is_on()
        && let Some((_, t)) = shown
    {
        traces.push((Subject::field(avg_field), t));
    }
    Ok(Compensation {
        rows,
        traces,
        amount,
        avg_daily,
        notes,
        gaps,
        prints,
    })
}

/// Warns about months of 2023 with no earnings in the program when part of the days is compensated
/// by the payments of 2023 (абз. 2 п. 2 Порядку № 100). The average of that part is then taken from
/// the salary (п. 4) until the «Початкові дані для середнього заробітку» of 2023 are entered
/// ([`Average::missing`]).
pub fn before_2024_gap_warning(
    ctx: &dyn PostingReads,
    doc: &Document,
    r: Option<&Rights>,
    date: NaiveDate,
    days: i64,
    rounding: crate::hr::model::policy::VacationDaysRounding,
    field: &str,
) -> Result<Vec<engine::notice::Notice>> {
    let Some(r) = r else {
        return Ok(Vec::new());
    };
    if days <= 0 {
        return Ok(Vec::new());
    }
    let Some(cut) = norms::compensation_base_last_day(ctx, date)? else {
        return Ok(Vec::new());
    };
    let before = days_before_2024(
        ctx,
        r,
        FractionalDays::from(kernel::Days::new(days)),
        rounding,
        cut,
    )?;
    if !before.is_positive() {
        return Ok(Vec::new());
    }
    let w = crate::hr::documents::common::average_gap_warning(ctx, doc, field, |i| {
        i.order_100_rights_before_2024(ctx, date, cut)
            .map(|r| r.gap_warnings(field))
    })?;
    // Gaps in the 2023 average keep their own gap code (one rule covers the gaps of an average,
    // `AverageResult::gap_warnings`); the message names the days before 2024.
    crate::payroll::PayrollNotice::kept(w)?
        .into_iter()
        .map(|n| {
            let prefixed = format!(
                "Компенсація днів, набутих до 31.12.2023 (абз. 2 п. 2 Порядку № 100), — з виплат 2023 року: {}",
                n.message()
            );
            crate::payroll::PayrollNotice::of_message(&FieldError {
                message: prefixed,
                ..n.into_field_error()
            })
            .ok_or_else(|| Error::internal("a gap of the average without its code"))
        })
        .collect()
}
