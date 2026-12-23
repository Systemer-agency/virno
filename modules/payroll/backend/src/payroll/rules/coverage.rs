//! The payroll covers the month (template Т6 `CoverageByDeadline`). The rules are checked for
//! closed months and for the month a closing is closing (the step «Перевірка зарплати» asks the
//! registry for them):
//!
//! * `payroll.month_accrued` (`Cl·Bus`): a month with employed staff has a posted monthly payroll:
//!   the month's wages are its expenses and liabilities (НП(С)БО 26 п. 4 **(unverified)**) and are
//!   paid no later than seven days after the month ends (КЗпП ст. 115 ч. 1; Закон № 108/95-ВР
//!   ст. 24 **(unverified)**). The event is the month, and its deadline is the seventh day of the
//!   next month; the closing stops on it with an error.
//! * `payroll.absences_accrued` (`Cl·Warn`): a sick leave closed in the month (the employer's days)
//!   and a leave paid by the average in the month are accrued by that month's payroll (a row of a
//!   monthly or first-half payroll names the absence document): КЗпП ст. 115; Закон «Про відпустки»
//!   ст. 21 **(unverified)**. It is a warning with no deadline.

use std::collections::BTreeSet;

use engine::invariants::{CoverageByDeadline, Deadline, Event, Uncovered};
use engine::prelude::*;
use engine::{Area, Basis, CheckCtx, Cost, Finding, Gate, Level, Outcome, RuleMeta};
use serde_json::json;

use crate::hr::Employee;
use crate::hr::{AbsenceKind, Absences, Timeline};
use crate::payroll::calc::{ACCRUAL_DOC, PayrollDocs, T_ACCRUALS, doc_period};
use crate::payroll::rules::{SINCE, closing_months};

/// Code of `payroll.month_accrued`.
pub const MONTH_ACCRUED_CODE: &str = "payroll.month_accrued";
/// Code of `payroll.absences_accrued`.
pub const ABSENCES_ACCRUED_CODE: &str = "payroll.absences_accrued";

/// The employees employed in month `p` (any day of it).
fn employed(ctx: &CheckCtx<'_>, org: &Id, p: Period) -> Result<Vec<(Employee, Timeline)>> {
    employed_in(&ctx.read, org, p)
}

/// The employees employed in month `p` (on any day of it): the months the payroll has to cover. The
/// rule `payroll.month_accrued` at closing and the indicator «Зарплату не нараховано» of
/// «Зарплата», counted as of today (`crate::review`), share this one definition ([`employed_of`]).
pub(crate) fn employed_in(
    read: &ReadCtx<'_>,
    org: &Id,
    p: Period,
) -> Result<Vec<(Employee, Timeline)>> {
    Ok(employed_of(staff(read, org)?, p))
}

/// The employees of an organization with their timelines: read once for several months
/// ([`employed_of`]).
pub(crate) fn staff(read: &ReadCtx<'_>, org: &Id) -> Result<Vec<(Employee, Timeline)>> {
    Employee::list(read, org)?
        .into_iter()
        .map(|emp| {
            let tl = Timeline::load(read, org, &emp)?;
            Ok((emp, tl))
        })
        .collect()
}

/// Those of `staff` employed in month `p` (any day of it).
pub(crate) fn employed_of(
    staff: impl IntoIterator<Item = (Employee, Timeline)>,
    p: Period,
) -> Vec<(Employee, Timeline)> {
    staff
        .into_iter()
        .filter(|(_, tl)| tl.employed_any(p.first_day(), p.last_day()))
        .collect()
}

/// The months of `from..=to` that have a posted monthly payroll («Нарахування зарплати»): what
/// covers a month for the rule `payroll.month_accrued` and the indicators «Зарплату не нараховано»
/// and «Критерії бронювання». The read is bounded: it takes the headers of the payrolls dated in
/// those months, using the index on type and date. A payroll's date belongs to its month (the
/// document's invariant, `PayrollAccrual::check`: «Дата документа має належати місяцю
/// нарахування»), so no payroll of these months is dated outside them.
pub(crate) fn accrued_months(
    read: &ReadCtx<'_>,
    org: &Id,
    from: Period,
    to: Period,
) -> Result<BTreeSet<Period>> {
    let heads = read.all_document_heads(&DocFilter {
        org: Some(*org),
        types: Some(vec![ACCRUAL_DOC.into()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        from: Some(from.first_day()),
        to: Some(to.last_day()),
        ascending: true,
        ..Default::default()
    })?;
    let mut out = BTreeSet::new();
    for d in &heads {
        if let Some(p) = doc_period(d)?
            && (from..=to).contains(&p)
        {
            out.insert(p);
        }
    }
    Ok(out)
}

/// One event per closing month with employees.
fn months_with_staff(ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<Vec<Event>> {
    let mut out = Vec::new();
    for p in closing_months(ctx, org, area)? {
        let n = employed(ctx, org, p)?.len();
        if n == 0 {
            continue;
        }
        out.push(Event {
            key: json!({"month": p}),
            date: p.last_day(),
            document: None,
            amount: kernel::Exact::new(Decimal::ONE),
            label: format!(
                "У місяці працює працівників: {n}, а проведеного документа «Нарахування зарплати» немає"
            ),
            deadline: None,
        });
    }
    Ok(out)
}

/// Whether the monthly payroll of the event's month is posted.
fn month_payroll(ctx: &CheckCtx<'_>, org: &Id, e: &Event, _deadline: Date) -> Result<Decimal> {
    let p = Period::of(e.date);
    Ok(if accrued_months(&ctx.read, org, p, p)?.contains(&p) {
        Decimal::ONE
    } else {
        Decimal::ZERO
    })
}

fn month_message(u: &Uncovered<'_>) -> String {
    format!(
        "Зарплату за {} не нараховано",
        Period::of(u.event.date).label_ua()
    )
}

fn month_finish(f: Finding, u: &Uncovered<'_>) -> Finding {
    f.cause(u.event.label.clone())
}

/// `payroll.month_accrued`.
pub const MONTH_ACCRUED: CoverageByDeadline = CoverageByDeadline::new(
    MONTH_ACCRUED_CODE,
    "Зарплату кожного місяця, в якому працюють працівники, нараховано",
    "КЗпП ст. 115 ч. 1 (зарплата виплачується не пізніше семи днів після закінчення періоду, за який здійснюється виплата); Закон № 108/95-ВР ст. 24 (норму ще звіряємо); НП(С)БО 26 «Виплати працівникам» п. 4 (поточні виплати — витрати періоду, в якому працівник виконав роботу; норму ще звіряємо)",
    months_with_staff,
    month_payroll,
    // Under ч. 1 ст. 115 КЗпП («не пізніше семи днів після закінчення періоду»), the deadline is
    // the number of days in the norm `payroll.salary_term_days` after the last day of the month
    // (the event date).
    Deadline::NormDays(crate::payroll::model::norms::SALARY_TERM_DAYS.code()),
)
.message(month_message)
.fix("Виконайте розрахунок зарплати за місяць і проведіть документ")
.finish(month_finish)
.meta(|m: RuleMeta| {
    m.norm(Basis::verified("КЗпП", "ст. 115 ч. 1", 2026, 10, 23))
        .also(Basis::new("Закон № 108/95-ВР", "ст. 24 (норму ще звіряємо)"))
        .also(Basis::new("НП(С)БО 26 «Виплати працівникам»", "п. 4 (норму ще звіряємо)"))
        .area("payroll")
        .level(Level::L3)
        // The former error of the step `payroll_missing`: the closing stops on it.
        .gate(Gate::Close)
        .outcome(Outcome::Business)
        .since(SINCE)
        .cost(Cost::PerOrgPeriod)
        .legal_paths(&[ACCRUAL_DOC])
});

/// The absences of the closing months the payroll has to accrue: a sick leave closed in the
/// month, a leave paid by the average overlapping it.
fn absences_due(ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<Vec<Event>> {
    let months = closing_months(ctx, org, area)?;
    if months.is_empty() {
        return Ok(Vec::new());
    }
    let absences = Absences::load(&ctx.read, org, None)?;
    let mut out = Vec::new();
    for p in months {
        for (emp, _) in employed(ctx, org, p)? {
            for a in absences.of(&emp.id) {
                let due = match a.kind {
                    AbsenceKind::Sick => p.contains(a.to),
                    // The days paid by the average: a leave, a business trip, the military service
                    // before 19.07.2022 (ч. 3 ст. 119 КЗпП).
                    AbsenceKind::AveragePaid | AbsenceKind::MilitaryAverage => {
                        a.from <= p.last_day() && p.first_day() <= a.to
                    }
                    AbsenceKind::PaidVacation
                    | AbsenceKind::UnpaidVacation
                    | AbsenceKind::UnpaidMandatory
                    | AbsenceKind::ChildCare
                    | AbsenceKind::Maternity
                    | AbsenceKind::Suspension
                    | AbsenceKind::Mobilization => false,
                };
                if !due {
                    continue;
                }
                out.push(Event {
                    key: json!({"employee": emp.id, "document": a.doc, "month": p}),
                    date: p.last_day(),
                    document: Some(a.doc),
                    amount: kernel::Exact::new(Decimal::ONE),
                    label: format!(
                        "{}: {} {} не нараховано в зарплаті за {}",
                        emp.name,
                        a.kind.label(),
                        a.number,
                        p.label_ua()
                    ),
                    deadline: Some(p.last_day()),
                });
            }
        }
    }
    Ok(out)
}

/// The absence document is the source of a row of a posted payroll (monthly or first-half).
fn absence_accrued(ctx: &CheckCtx<'_>, org: &Id, e: &Event, _deadline: Date) -> Result<Decimal> {
    let Some(absence) = e.document else {
        return Ok(Decimal::ONE);
    };
    // Reads the sources of the posted payroll rows once for the check; a failed read is an error of
    // the check, not «not accrued».
    let sources = ctx.shared_typed(
        &format!("payroll.absence_sources:{org}"),
        || -> Result<BTreeSet<Id>> {
            let docs = PayrollDocs::load(&ctx.read, org, None)?;
            let mut sources: BTreeSet<Id> = BTreeSet::new();
            for id in &docs.ids {
                add_sources(ctx.read.document(id)?.rows(T_ACCRUALS), &mut sources)?;
            }
            Ok(sources)
        },
    );
    let sources = match &*sources {
        Ok(s) => s,
        Err(e) => return Err(e.clone()),
    };
    Ok(if sources.contains(&absence) {
        Decimal::ONE
    } else {
        Decimal::ZERO
    })
}

/// Adds the source documents of a posted payroll's `rows` to `out`; a source that cannot be read is
/// an error, not a row without a source.
fn add_sources(rows: &[Row], out: &mut BTreeSet<Id>) -> Result<()> {
    for r in rows {
        if let Some(s) = r.get_id("sourceDoc")? {
            out.insert(s);
        }
    }
    Ok(())
}

fn absence_message(u: &Uncovered<'_>) -> String {
    u.event.label.clone()
}

/// A warning with no deadline: the template's `until` would turn it into a closing error the next
/// day.
fn absence_finish(mut f: Finding, _: &Uncovered<'_>) -> Finding {
    f.deadline = None;
    f
}

/// `payroll.absences_accrued`.
pub const ABSENCES_ACCRUED: CoverageByDeadline = CoverageByDeadline::new(
    ABSENCES_ACCRUED_CODE,
    "Лікарняні й відпустки за середнім заробітком місяця нараховано в зарплаті місяця",
    "КЗпП ст. 115 (строки виплати); Закон № 1105-XIV ст. 15 ч. 2 (перші п'ять днів непрацездатності — за рахунок роботодавця); Закон «Про відпустки» ст. 21 (норму ще звіряємо)",
    absences_due,
    absence_accrued,
    Deadline::Own,
)
.message(absence_message)
.cause("Документ проведено після розрахунку зарплати")
// The next month's payroll pays an absence that this month's payroll did not, with this month as
// the month of action (`payroll::calc::late::Late::rows`).
.fix("Повторіть розрахунок зарплати за місяць або нарахуйте зарплату наступного місяця: у ній буде нараховано лікарняний, відрядження й оплату за середнім заробітком з місяцем дії цього місяця")
.finish(absence_finish)
.meta(|m: RuleMeta| {
    m.norm(Basis::verified("КЗпП", "ст. 115", 2026, 10, 23))
        .also(Basis::verified("Закон № 1105-XIV", "ст. 15 ч. 2", 2026, 9, 29))
        .also(Basis::new("Закон України «Про відпустки»", "ст. 21 (норму ще звіряємо)"))
        .area("payroll")
        .level(Level::L3)
        // The former warning of the step `absence_not_accrued`.
        .gate(Gate::Close)
        .outcome(Outcome::Warn)
        .since(SINCE)
        .cost(Cost::PerOrgPeriod)
        .legal_paths(&[ACCRUAL_DOC])
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::payroll::documents::payroll_accrual::model::AccrualLine;
    use engine::typed::{Link, TypedRow};
    use rust_decimal_macros::dec;

    /// A payroll row with the fields that `fill` sets.
    fn row(fill: impl FnOnce(&mut Row)) -> Row {
        let mut r = Row::new();
        fill(&mut r);
        r
    }

    /// A row whose source cannot be read is an error of the rule, not a row without a source;
    /// skipping it would report the absence it pays as «не нараховано».
    #[test]
    fn an_unreadable_source_is_an_error_not_a_row_without_one() {
        let f = AccrualLine::F;
        let paid = Id::from_u128(7);
        let mut out = BTreeSet::new();
        add_sources(
            &[
                row(|r| r.write(f.source_doc, Link::new(paid))),
                row(|r| r.write(f.amount, Amount::new(dec!(1.00)))),
            ],
            &mut out,
        )
        .unwrap();
        assert_eq!(out, BTreeSet::from([paid]));
        // Not an identifier: what the typed writing cannot put, a stored row of another version
        // can.
        let broken = [row(|r| {
            r.insert(f.source_doc.name().into(), Value::Bool(true));
        })];
        assert!(add_sources(&broken, &mut BTreeSet::new()).is_err());
    }
}
