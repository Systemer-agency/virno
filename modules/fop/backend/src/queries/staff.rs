//! The entrepreneur's employees by day, for the limits of groups 1–2 (п. 291.4 ПКУ), tax holidays
//! (п. 295.5 ПКУ) and row 9 / `HNACTL` of the declaration.
//!
//! The employment periods come from the personnel records through the port
//! `engine::ports::Staffing` (provider: the payroll module; this module does not depend on the
//! crate): the hire and dismissal orders (a dismissal ends the employment the day before) and,
//! without orders, the hire and dismissal dates of the employee card (the base card `employee` of
//! the core, `engine::people`), which is the only source in an application without payroll.
//!
//! The count of persons in labour relations leaves out employees on maternity leave, on leave to
//! care for a child and those called up for military service during mobilization (п. 291.4 ПКУ,
//! останній абзац): the long absences of the port. The monthly averages of the port give no count
//! on every single day («одночасно»), which the limits of groups 1–2 need, so the module keeps its
//! own day-by-day reader.

use engine::accounting::people::EmployeeData;
use engine::kinds::Employee;
use engine::people::EMPLOYEE;
use engine::ports::{AbsenceKind, HrEvent, Staffing};
use engine::prelude::*;
use engine::typed::{Ref, TypedRow};
use kernel::dates;

/// An employee's employment interval (inclusive; `to = None` means it is open).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Employment {
    pub employee: Id,
    pub name: String,
    pub from: Date,
    pub to: Option<Date>,
    /// Days within the employment on which the person is not counted (maternity, child care,
    /// mobilization), as inclusive intervals.
    pub not_counted: Vec<(Date, Date)>,
}

impl Employment {
    /// In labour relations on the day (the job is kept during any leave).
    pub fn on(&self, d: Date) -> bool {
        self.from <= d && self.to.is_none_or(|t| d <= t)
    }

    /// Whether the person counts among those in labour relations on the day (п. 291.4 ПКУ).
    pub fn counted_on(&self, d: Date) -> bool {
        self.on(d) && !self.not_counted.iter().any(|(f, t)| *f <= d && d <= *t)
    }
}

/// The long absences left out of the count (п. 291.4 ПКУ): all of them, that is maternity, child
/// care up to 3 and 6 years (пп. 291.4.1 ПКУ: «відпустка по догляду за дитиною до досягнення нею
/// передбаченого законодавством віку») and mobilization.
const NOT_COUNTED: &[AbsenceKind] = &[
    AbsenceKind::Maternity,
    AbsenceKind::ChildCare,
    AbsenceKind::Mobilization,
];

/// The periods of `employee` not counted that overlap the days `from..=to` (the port reads the
/// absences of one employee).
fn not_counted(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    employee: Ref<Employee>,
    (from, to): (Date, Date),
) -> Result<Vec<(Date, Date)>> {
    let Some(staffing) = ctx.port::<dyn Staffing>() else {
        return Ok(Vec::new());
    };
    Ok(staffing
        .long_absences(ctx, org, employee, from, to)?
        .into_iter()
        .filter(|a| NOT_COUNTED.contains(&a.kind))
        .map(|a| (a.from, a.to))
        .collect())
}

/// The employment intervals of an organization's employees, with the uncounted periods that overlap
/// the days `from..=to` (the window the count is for).
pub fn employments(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<Vec<Employment>> {
    let mut out = Vec::new();
    // The employees of the organization, as a bounded page of the catalog.
    for emp in ctx.catalog_items_page(EMPLOYEE, Some(org))? {
        if emp.is_group || emp.deletion_mark {
            continue;
        }
        let not_counted = not_counted(ctx, org, Ref::new(emp.id), (from, to))?;
        let mut events: Vec<(Date, u8)> = Vec::new(); // 0 dismissal, 1 hire
        if let Some(staffing) = ctx.port::<dyn Staffing>() {
            for (date, event) in staffing.hr_events(ctx, org, engine::typed::Ref::new(emp.id))? {
                events.push((
                    date,
                    match event {
                        HrEvent::Hire => 1,
                        HrEvent::Dismissal => 0,
                    },
                ));
            }
        }
        if !events.iter().any(|(_, e)| *e == 1)
            && let Some(h) = emp.data.read(EmployeeData::F.hire_date)?
        {
            events.push((h, 1));
            if !events.iter().any(|(_, e)| *e == 0)
                && let Some(d) = emp.data.read(EmployeeData::F.dismissal_date)?
            {
                events.push((kernel::dates::next_day(d), 0));
            }
        }
        events.sort();
        let mut open: Option<Date> = None;
        for (d, e) in events {
            match e {
                1 => {
                    if open.is_none() {
                        open = Some(d);
                    }
                }
                _ => {
                    if let Some(f) = open.take()
                        && let Some(end) = d.pred_opt()
                        && end >= f
                    {
                        out.push(Employment {
                            employee: emp.id,
                            name: emp.name.clone(),
                            from: f,
                            to: Some(end),
                            not_counted: not_counted.clone(),
                        });
                    }
                }
            }
        }
        if let Some(f) = open {
            out.push(Employment {
                employee: emp.id,
                name: emp.name.clone(),
                from: f,
                to: None,
                not_counted: not_counted.clone(),
            });
        }
    }
    Ok(out)
}

/// The largest number of persons counted in labour relations on the same day within
/// `[from, to]` (п. 291.4 ПКУ: «одночасно»; without maternity, child care and mobilization).
pub fn max_simultaneous(list: &[Employment], from: Date, to: Date) -> i64 {
    // Count the persons of each day as `i64` from the start (a `bool` is 0 or 1), so no length is
    // converted.
    dates::days_through(from, to)
        .map(|d| list.iter().map(|e| i64::from(e.counted_on(d))).sum::<i64>())
        .fold(0, i64::max)
}

/// Employees who worked at least one day within `[from, to]`.
pub fn working_within(list: &[Employment], from: Date, to: Date) -> Vec<&Employment> {
    list.iter()
        .filter(|e| e.from <= to && e.to.is_none_or(|t| t >= from))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Date {
        Date::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn simultaneous_count() {
        let e = |from: &str, to: Option<&str>| Employment {
            employee: Id::new(),
            name: "Працівник".into(),
            from: d(from),
            to: to.map(d),
            not_counted: Vec::new(),
        };
        let list = vec![
            e("2026-01-10", Some("2026-02-15")),
            e("2026-02-16", None),
            e("2026-02-01", Some("2026-02-20")),
        ];
        assert_eq!(max_simultaneous(&list, d("2026-01-01"), d("2026-01-31")), 1);
        assert_eq!(max_simultaneous(&list, d("2026-02-01"), d("2026-02-28")), 2);
        assert_eq!(
            working_within(&list, d("2026-03-01"), d("2026-03-31")).len(),
            1
        );
    }

    #[test]
    fn leave_for_child_care_is_not_counted() {
        let mut on_leave = Employment {
            employee: Id::new(),
            name: "Працівниця".into(),
            from: d("2025-01-01"),
            to: None,
            not_counted: vec![(d("2026-02-10"), d("2026-03-31"))],
        };
        let list = vec![on_leave.clone()];
        assert_eq!(max_simultaneous(&list, d("2026-03-01"), d("2026-03-31")), 0);
        assert_eq!(max_simultaneous(&list, d("2026-02-01"), d("2026-02-28")), 1);
        // The job is kept, so the person is still in labour relations (п. 295.5 ПКУ: tax holidays).
        assert_eq!(
            working_within(&list, d("2026-03-01"), d("2026-03-31")).len(),
            1
        );
        on_leave.not_counted.clear();
        assert_eq!(
            max_simultaneous(&[on_leave], d("2026-03-01"), d("2026-03-31")),
            1
        );
    }
}
