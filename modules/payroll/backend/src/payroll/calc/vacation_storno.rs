//! Reverses the vacation pay for the days of an annual vacation granted in advance, when the
//! employee is dismissed before the end of the working year (LAW).
//!
//! * КЗпП п. 2 ч. 2 ст. 127, Закон «Про відпустки» ч. 1 ст. 22: the employer deducts from the wages
//!   «за дні відпустки, що були надані в рахунок невідпрацьованої частини робочого року»; «Кадри»
//!   reads the dismissals and the vacations ([`crate::hr::advance_dismissals`],
//!   [`crate::hr::vacation_months`]).
//! * Порядок № 4 (ред. наказу № 243), розд. II підрозд. 2 п. 1 allows negative sums in Д1 for
//!   «сторнованих сум відпускних», so the payroll of the month of the dismissal reverses the
//!   vacation pay for those days: a negative row of the vacation pay kind with the month of action
//!   of the vacation (taking the days from the last ones), at the unrounded daily average from
//!   which the vacation pay was computed. ESV of the vacation month is recomputed by its month of
//!   action; ПДФО and ВЗ of the dismissal month decrease with the income (ПКУ пп. 169.4.2 «в»: the
//!   recalculation at the final settlement).
//! * The employee's debt after the storno (the storno less the taxes it removed) stays on the debit
//!   of 661 and is withheld from the final settlement within 20 % of the wages to pay (КЗпП ч. 1
//!   ст. 128; [`crate::payroll::calc::taxes`]), with no posting of its own.

use engine::prelude::*;
use kernel::{FractionalDays, Rounding};

use crate::hr::{AdvanceDismissal, Employee};
use crate::payroll::calc::{AccrualRow, Env};
use crate::payroll::model::catalogs::accrual_kind::kind_codes;

/// A dismissal of the month whose days granted in advance are reversed (read by «Кадри»).
pub type Dismissal = AdvanceDismissal;

/// The note of a storno row starts with it: the payroll tells its rows by it (the limit of 20 %,
/// the warnings).
pub const STORNO_NOTE: &str = "Сторно відпускних";

/// Whether a row of the payroll is a storno of the vacation pay ([`storno_rows`]).
pub fn is_storno(r: &AccrualRow) -> bool {
    r.amount.is_negative() && r.note.starts_with(STORNO_NOTE)
}

/// The dismissals of month `p`, of all the employees, whose days granted in advance are reversed
/// (read once for the month's fill).
pub fn month_dismissals(env: &Env<'_>, p: Period) -> Result<Vec<AdvanceDismissal>> {
    let all: Vec<Id> = env.employees().map(|e| e.id).collect();
    crate::hr::advance_dismissals(env.ctx, &env.org, &all, p)
}

/// The employee's storno rows in the payroll of the month of `dismissals` ([module](self)). For
/// each dismissal of the employee, they are negative: the vacation pay of as many days as were
/// granted in advance, taken from the last days of the latest annual vacations, by their months of
/// action.
pub fn storno_rows(
    env: &Env<'_>,
    emp: &Employee,
    dismissals: &[AdvanceDismissal],
) -> Result<Vec<AccrualRow>> {
    let mine: Vec<&AdvanceDismissal> = dismissals.iter().filter(|d| d.employee == emp.id).collect();
    if mine.is_empty() {
        return Ok(Vec::new());
    }
    let kind = env.kinds.by_code(kind_codes::VACATION)?;
    let mut out = Vec::new();
    for dis in mine {
        let mut left = dis.days;
        for month in crate::hr::vacation_months(env.ctx, &env.org, emp, dis.date, kind.reference())?
        {
            if !left.is_positive() {
                break;
            }
            let take = left.min_of(FractionalDays::from(kernel::Days::new(month.days)));
            left -= take;
            let amount =
                (month.daily_exact * kernel::Exact::from(take.to_qty())).round(Rounding::Kopeck);
            let whole = take
                .ceil()
                .whole_days()
                .ok_or_else(|| Error::internal(format!("сторно відпускних: дні {take}")))?;
            let whole = whole.get();
            let mut row = AccrualRow::new(emp.reference(), kind.reference(), month.action, -amount);
            row.to = month.to;
            row.from = month
                .to
                .and_then(|to| to.checked_sub_days(chrono::Days::new((whole - 1).unsigned_abs())));
            row.days = whole;
            row.source = Some(dis.id);
            row.note = format!(
                "{STORNO_NOTE} за невідпрацьовані дні відпустки, наданої авансом, — {} (документ «Відпустка» № {} від {}): {} × {} = {} — звільнення № {} від {} (п. 2 ч. 2 ст. 127 КЗпП, ч. 1 ст. 22 Закону «Про відпустки»; Порядок № 4, розд. II підрозд. 2 п. 1)",
                take.format_ua(),
                month.number,
                kernel::format_date_ua(month.date),
                crate::domain::text::fmt_exact(month.daily_exact.decimal()),
                take.format_ua(),
                crate::domain::text::fmt_amount(amount),
                dis.number,
                kernel::format_date_ua(dis.date),
            );
            out.push(row);
        }
    }
    Ok(out)
}
