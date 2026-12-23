//! The days of an annual vacation granted in advance that the payroll of the dismissal month
//! reverses ([`crate::payroll::calc::vacation_storno`]): the posted dismissals of a month with such
//! days, and the last days of the employee's latest annual vacations with the unrounded daily
//! average their vacation pay was computed from.
//!
//! * КЗпП п. 2 ч. 2 ст. 127, Закон «Про відпустки» ч. 1 ст. 22: the deduction «за дні відпустки, що
//!   були надані в рахунок невідпрацьованої частини робочого року». There is none for the grounds
//!   of ч. 2, 3 ст. 22 ([`DismissalBasis::keeps_advance_vacation`]) and for the mark «Без сторно
//!   оплати відпустки» (study, retirement).

use crate::payroll::AccrualKindItem;
use chrono::NaiveDate;
use engine::prelude::*;
use engine::typed::{Ref, TypedRow};
use kernel::FractionalDays;

use crate::hr::documents::dismissal::{DismissalBasis, DismissalHeader};
use crate::hr::documents::vacation::{VacationHeader, VacationKind};
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::queries::employment::doc_types;

/// A posted dismissal of a month with the days of a vacation granted in advance to reverse.
#[derive(Debug, Clone, PartialEq)]
pub struct AdvanceDismissal {
    pub employee: Id,
    pub id: Id,
    pub number: String,
    pub date: NaiveDate,
    pub days: FractionalDays,
}

/// The posted dismissals in month `p` of the employees `employees` that have days of vacation
/// granted in advance for which the deduction is made (the order may be dated before the month, so
/// only the end of the month bounds it).
pub fn advance_dismissals(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    employees: &[Id],
    p: Period,
) -> Result<Vec<AdvanceDismissal>> {
    // Reads the employees' dismissals through the party index.
    let docs = crate::queries::page::posted_of_parties(
        ctx,
        org,
        &[doc_types::DISMISSAL],
        employees,
        None,
        Some(p.last_day()),
    )?;
    let f = DismissalHeader::F;
    let mut out = Vec::new();
    for d in &docs {
        let (Some(employee), Some(date)) =
            (d.header.read(f.employee)?, d.header.read(f.dismissal_date)?)
        else {
            continue;
        };
        if !p.contains(date) {
            continue;
        }
        if d.header
            .read(f.basis_code)?
            .is_some_and(DismissalBasis::keeps_advance_vacation)
            || d.header.read(f.no_advance_storno)? == Some(true)
        {
            continue;
        }
        let Some(days) = d.header.read(f.advance_vacation_days)? else {
            continue;
        };
        if days.is_positive() {
            out.push(AdvanceDismissal {
                employee: employee.id(),
                id: d.id,
                number: d.number.clone(),
                date,
                days,
            });
        }
    }
    Ok(out)
}

/// A month of an annual vacation: its days and the unrounded daily average of its vacation pay.
#[derive(Debug, Clone, PartialEq)]
pub struct VacationMonth {
    pub action: Period,
    pub to: Option<NaiveDate>,
    pub days: i64,
    pub daily_exact: kernel::Exact,
    pub number: String,
    pub date: NaiveDate,
}

/// The months of the employee's posted paid annual vacations (basic and additional) started up to
/// `on`, latest first (the latest month of the latest vacation comes first). `kind` is the id of
/// the accrual kind of the vacation pay. The daily average is read as the vacation document read it
/// (Порядок № 100, п. 7).
pub fn vacation_months(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    emp: &Employee,
    on: NaiveDate,
    kind: Ref<AccrualKindItem>,
) -> Result<Vec<VacationMonth>> {
    // Reads the employee's vacations through the party index.
    let docs = crate::queries::page::posted_of_parties(
        ctx,
        org,
        &[doc_types::VACATION],
        &[emp.id],
        None,
        Some(on),
    )?;
    let f = VacationHeader::F;
    let mut list: Vec<(NaiveDate, &Document)> = Vec::new();
    for d in &docs {
        if d.header.read(f.employee)?.map(|e| e.id()) != Some(emp.id) {
            continue;
        }
        if !matches!(
            d.header.read(f.vacation_kind)?,
            Some(VacationKind::Annual | VacationKind::Additional)
        ) {
            continue;
        }
        if let Some(start) = d.header.read(f.start_date)?
            && start <= on
        {
            list.push((start, d));
        }
    }
    list.sort_by_key(|(start, _)| std::cmp::Reverse(*start));
    let mut out = Vec::new();
    for (start, vac) in list {
        let avg = crate::hr::documents::vacation::vacation_average(ctx, vac, emp, start)?;
        let daily_exact = kernel::Exact::new(avg.daily_exact());
        let mut months: Vec<VacationMonth> = Vec::new();
        for r in vac.rows(crate::payroll::T_ACCRUALS) {
            let Some(row) = crate::payroll::AccrualRow::from_row(r, Period::of(start))? else {
                continue;
            };
            if row.kind == kind.id() && row.days > 0 {
                months.push(VacationMonth {
                    action: row.action,
                    to: row.to,
                    days: row.days,
                    daily_exact,
                    number: vac.number.clone(),
                    date: vac.date,
                });
            }
        }
        months.sort_by_key(|m| std::cmp::Reverse(m.action));
        out.extend(months);
    }
    Ok(out)
}
