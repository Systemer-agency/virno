//! The indexation base month of a newly hired employee and of an employee taken over without one
//! (п. 10-2, п. 5 Порядку № 1078; ст. 41 Закону № 4695-IX): the staffing tables, the new workplace
//! in the hire order, the salary month on the position card, the provisional rule for a new
//! position, the base months the accrual warns about, and an external combined job without the
//! certificate from the main place.

use chrono::NaiveDate;
use engine::prelude::*;
use engine::typed::TypedRow;
use kernel::OnDate;

use super::{BaseFrom, Reset, base_month, due, reset_month, resets};
use crate::hr::HR_REGISTER;
use crate::hr::Timeline;
use crate::hr::{Employee, EmploymentType};
use crate::hr::{HrTermsRecord, PositionHr};
use crate::model::policy::IndexationPartialMonth;

/// The base month for month `m` assumed without data. The employee has no own base month (card,
/// document `payroll.indexation_base`, a raise by a transfer order), so the month of the budget law
/// is taken. But they worked before the start of accounting in this database, and the program does
/// not know about a salary raise in the months between the law month and that start (п. 5 Порядку
/// № 1078: the month of a raise becomes the base month).
/// `Some((law month, first day of accounting))` means the indexation should be confirmed; `None`
/// means the base month is known (or there is no law month, or the employee came after the start).
pub fn assumed_base(
    ctx: &dyn PostingReads,
    org: &Id,
    emp: &Employee,
    m: Period,
) -> Result<Option<(Period, NaiveDate)>> {
    let (Some(law), Some(start)) = (
        reset_month(ctx, m.first_day())?,
        engine::closing::accounting_start(ctx, org)?,
    ) else {
        return Ok(None);
    };
    // No month strictly between the law month and the first month of accounting.
    if Period::of(start) <= law.next() {
        return Ok(None);
    }
    if !hire_date(ctx, org, emp, m)?.is_some_and(|h| h < start) {
        return Ok(None);
    }
    if resets(ctx, org, emp)?
        .iter()
        .any(|r| matches!(r, Reset::Set { .. }))
    {
        return Ok(None);
    }
    Ok((base_month(ctx, org, emp, m)? == Some(law)).then_some((law, start)))
}

/// The base month for month `m` of a newly hired employee, assumed without data. The employee has
/// no own base month (card, document, a raise by a transfer order) and was hired on or after the
/// start of accounting, in a month later than the month of the budget law. The staffing tables do
/// not show the month of the last raise of the position's salary (п. 10-2 Порядку № 1078: for a new
/// employee the CPI is counted from the month after it): there is no table (a ФОП keeps none), or
/// the position's salary has not changed since the first one. The law month is taken (the
/// indexation is accrued). The accrual warns, because the position may have been raised later, and
/// for a new position (a new workplace) the base month may be the month of the hire (unverified).
/// `Some((law month, hr.hire date))` means it is assumed; `None` means it is known.
pub fn assumed_new_hire_base(
    ctx: &dyn PostingReads,
    org: &Id,
    emp: &Employee,
    m: Period,
) -> Result<Option<(Period, NaiveDate)>> {
    let (Some(law), Some(hired)) = (
        reset_month(ctx, m.first_day())?,
        hire_date(ctx, org, emp, m)?,
    ) else {
        return Ok(None);
    };
    if Period::of(hired) <= law {
        return Ok(None);
    }
    if engine::closing::accounting_start(ctx, org)?.is_some_and(|start| hired < start) {
        // Hired before the start of accounting: `assumed_base` warns about it.
        return Ok(None);
    }
    if resets(ctx, org, emp)?
        .iter()
        .any(|r| matches!(r, Reset::Set { .. }))
        || position_month(ctx, org, emp, hired)?.is_some()
        || position_card_month(ctx, org, emp, hired)?.is_some()
        || new_position_month(ctx, org, emp, hired)?.is_some()
    {
        return Ok(None);
    }
    Ok((base_month(ctx, org, emp, m)? == Some(law)).then_some((law, hired)))
}

/// Whether an external combined job lacks the certificate from the main place of work while its
/// income of month `m` would otherwise be indexed. The indexation is then not accrued (п. 7 Порядку
/// № 1078), and the accrual says so.
pub fn external_without_certificate(
    ctx: &dyn PostingReads,
    org: &Id,
    emp: &Employee,
    m: Period,
    income: Amount,
) -> Result<bool> {
    if emp.employment != EmploymentType::ExternalCombo
        || emp.main_job_indexed_income.is_some()
        || !income.is_positive()
    {
        return Ok(false);
    }
    let as_main = Employee {
        employment: EmploymentType::Main,
        ..emp.clone()
    };
    Ok(due(
        ctx,
        org,
        &as_main,
        m,
        income,
        Decimal::ONE,
        IndexationPartialMonth::Actual,
        Amount::ZERO,
    )?
    .is_some_and(|d| d.amount.is_positive()))
}

/// The date of the last hire of the employee not later than month `m` (from the hire order in the
/// personnel register, else from the card).
pub(super) fn hire_date(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    emp: &Employee,
    m: Period,
) -> Result<Option<NaiveDate>> {
    let records = ctx.info_history(HR_REGISTER, Some(org), &[&emp.id.to_string()])?;
    let mut hired = None;
    for r in &records {
        if let Some(v) = r.value.as_object()
            && v.text_at(HrTermsRecord::F.event)? == "HIRE"
            && Period::of(r.period) <= m
        {
            hired = hired.max(Some(r.period));
        }
    }
    if hired.is_some() {
        return Ok(hired);
    }
    // The hire recorded in the card is the start of the first version of the employment.
    Ok(Timeline::load(ctx, org, emp)?
        .segments
        .iter()
        .find(|s| s.source.is_none())
        .map(|s| s.from))
}

/// The base month from the position of a newly hired employee (п. 10-2 Порядку № 1078: «для
/// новоприйнятих працівників … обчислення індексу споживчих цін для проведення індексації
/// здійснюється з місяця, наступного за місяцем підвищення тарифної ставки (посадового окладу), за
/// посадою, яку займає працівник»). It is the month of the staffing table (`hr.staff_schedule`, by
/// its date of effect, not later than the hire) that last set a new salary for the position of the
/// hire, or created the position. `None` when the staffing tables do not show it: the position is
/// not in any table, or its salary has not changed since the first table (an earlier raise is
/// unknown). Then the base month of the budget law applies.
fn position_month(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    emp: &Employee,
    hired: NaiveDate,
) -> Result<Option<Period>> {
    use crate::hr::STAFF_REGISTER;
    use crate::hr::T_STAFF_UNITS;
    // The hire order names the new workplace the employee takes («Дата створення нового робочого
    // місця»). The position and its salary were introduced then, which establishes the salary of
    // the position (п. 10-2 Порядку № 1078), just like a new position in a staffing table below. A
    // ФОП keeps no staffing table.
    if let Some(month) = crate::hr::new_workplace_month(ctx, org, emp, hired)? {
        return Ok(Some(month));
    }
    if ctx.app().document_meta(crate::hr::STAFF_SCHEDULE).is_none() {
        return Ok(None);
    }
    // Takes the position and the division from the terms on the day of the hire.
    let dims = Timeline::load(ctx, org, emp)?
        .dims_on(emp, hired)
        .into_value();
    let Some(position) = dims.position else {
        return Ok(None);
    };
    let division = dims.division;
    let mut records: Vec<_> = ctx
        .info_history(STAFF_REGISTER, Some(org), &["ORG"])?
        .into_iter()
        .filter(|r| r.period <= hired)
        .filter_map(|r| Some((r.period, r.recorder?)))
        .collect();
    records.sort_by_key(|(period, _)| *period);
    let mut prev: Option<Option<Amount>> = None;
    let mut month = None;
    for (period, recorder) in records {
        let doc = ctx.document(&recorder)?;
        let mut salary = None;
        for row in doc.rows(T_STAFF_UNITS) {
            if row.get_id("position")? == Some(position)
                && (division.is_none() || row.get_id("division")? == division)
            {
                salary = Some(row.get_amount("salary")?);
                break;
            }
        }
        if let (Some(before), Some(now)) = (prev, salary)
            && before != Some(now)
        {
            // A new salary of the position or a new position.
            month = Some(Period::of(period));
        }
        prev = Some(salary);
    }
    Ok(month)
}

/// The base month of a newly hired employee without an own base month, hired on `hired` in a month
/// later than the month of the budget law `law` (п. 10-2 Порядку № 1078: the CPI of a new employee
/// is counted from the month after the raise of the salary «за посадою, яку займає працівник»). The
/// sources, from the strongest evidence to the weakest:
/// 1. the staffing tables or the date of the new workplace in the hire order ([`position_month`]);
/// 2. the month named on the position card (`salaryMonth`), which is the accountant's own data;
/// 3. for a position that did not exist, the month in which the position was created and its salary
///    set. Without a staffing table the program recognizes such a position by a provisional rule:
///    nobody in this database held the position before the hire, and the hire is not earlier than
///    the start of accounting ([`new_position_month`]). The base month is then the month of the
///    hire, with a notice on the accrual and the field of the position card to set another month;
/// 4. otherwise the month of the budget law (with the notice of [`assumed_new_hire_base`]).
///
/// A month not later than the law month gives the law month (ст. 41 Закону № 4695-IX: January 2026
/// is the earliest base month).
pub(super) fn new_hire_base(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    emp: &Employee,
    hired: NaiveDate,
    law: Period,
) -> Result<(Period, BaseFrom)> {
    let candidates = [
        (position_month(ctx, org, emp, hired)?, BaseFrom::Position),
        (
            position_card_month(ctx, org, emp, hired)?,
            BaseFrom::PositionCard,
        ),
        (
            new_position_month(ctx, org, emp, hired)?,
            BaseFrom::NewPosition,
        ),
    ];
    for (month, from) in candidates {
        if let Some(month) = month {
            return Ok(if month > law {
                (month, from)
            } else {
                (law, BaseFrom::Law)
            });
        }
    }
    Ok((law, BaseFrom::Law))
}

/// The position the employee takes on `hired` (the hire order, else the card).
pub fn position_on(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    emp: &Employee,
    hired: NaiveDate,
) -> Result<Option<Id>> {
    let tl = Timeline::load(ctx, org, emp)?;
    Ok(tl
        .terms_on(hired)
        .map(OnDate::into_value)
        .and_then(|t| t.position)
        .or(emp.position))
}

/// The position card field `salaryMonth`: the month the salary of the position was set or last
/// raised, not later than the hire.
fn position_card_month(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    emp: &Employee,
    hired: NaiveDate,
) -> Result<Option<Period>> {
    let Some(position) = position_on(ctx, org, emp, hired)? else {
        return Ok(None);
    };
    let Some(item) = ctx.catalog_item_opt(&position)? else {
        return Ok(None);
    };
    Ok(item
        .data
        .read(PositionHr::F.salary_month)?
        .filter(|m| *m <= Period::of(hired)))
}

/// The field of the position card with the month of its salary.
pub const POSITION_SALARY_MONTH: &str = "salaryMonth";

/// The provisional rule for a new position without a staffing table. It gives the month of the hire
/// when the hire is not earlier than the start of accounting in this database and nobody else in
/// the organization held the position before it. For an employee without a position, the condition
/// is that nobody else worked before the hire (the first employee). An employee entered through the
/// opening data or hired before the start of accounting, and a position someone already held, keep
/// the month of the budget law. The residual risk (the position existed before the start of
/// accounting or stood vacant) is bounded by January 2026 (ст. 41 Закону № 4695-IX) and removed by
/// the notice and the field of the position card.
pub fn new_position_month(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    emp: &Employee,
    hired: NaiveDate,
) -> Result<Option<Period>> {
    if !engine::closing::accounting_start(ctx, org)?.is_some_and(|start| hired >= start) {
        return Ok(None);
    }
    if ctx.app().document_meta(crate::hr::STAFF_SCHEDULE).is_some()
        && !ctx
            .info_history(crate::hr::STAFF_REGISTER, Some(org), &["ORG"])?
            .iter()
            .all(|r| r.period > hired)
    {
        // A staffing table is kept: its rows decide (`position_month`).
        return Ok(None);
    }
    let position = position_on(ctx, org, emp, hired)?;
    for other in Employee::list(ctx, org)? {
        if other.id == emp.id {
            continue;
        }
        let tl = Timeline::load(ctx, org, &other)?;
        let held = tl.segments.iter().any(|s| {
            s.from < hired
                && match position {
                    Some(p) => s.terms.position.or(other.position) == Some(p),
                    None => true,
                }
        });
        if held {
            return Ok(None);
        }
    }
    Ok(Some(Period::of(hired)))
}

/// The base month of month `m` taken by the provisional rule for a new position:
/// `Some((base month, hire date))` while no own base month, staffing table or month on the position
/// card decides it. The accrual reports it and how to set another month.
pub fn assumed_new_position_base(
    ctx: &dyn PostingReads,
    org: &Id,
    emp: &Employee,
    m: Period,
) -> Result<Option<(Period, NaiveDate)>> {
    let (Some(law), Some(hired)) = (
        reset_month(ctx, m.first_day())?,
        hire_date(ctx, org, emp, m)?,
    ) else {
        return Ok(None);
    };
    if Period::of(hired) <= law
        || resets(ctx, org, emp)?
            .iter()
            .any(|r| matches!(r, Reset::Set { .. }))
        || position_month(ctx, org, emp, hired)?.is_some()
        || position_card_month(ctx, org, emp, hired)?.is_some()
    {
        return Ok(None);
    }
    let Some(month) = new_position_month(ctx, org, emp, hired)? else {
        return Ok(None);
    };
    Ok((base_month(ctx, org, emp, m)? == Some(month)).then_some((month, hired)))
}
