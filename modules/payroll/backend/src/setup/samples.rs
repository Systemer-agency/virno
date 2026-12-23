//! Print samples (`ledgerd print-samples`, the server test
//! `every_print_form_prints_on_the_demo_year`) of the HR document types that the demo year has no
//! documents of: a salary change, a staffing table, a shift roster and a vacation schedule for
//! December of the demo year, posted on top of the demo organization. The server runs the builder
//! inside a savepoint that it rolls back, so the database never changes. A division created for the
//! staffing table gets the suffix «(зразок)».

use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::accounting::catalogs::DivisionData;
use engine::kinds::Division;
use engine::prelude::*;
use engine::typed::{Body, Kind, Ref};
use kernel::{Days, Hours, Year};
use rust_decimal_macros::dec;

use crate::hr::documents::salary_change::{
    SALARY_CHANGE, SalaryChangeHeader, SalaryChangeRow, SalaryChangeTables,
};
use crate::hr::documents::shift_roster::{
    SHIFT_ROSTER, ShiftCell, ShiftRosterHeader, ShiftRosterTables,
};
use crate::hr::documents::staff_schedule::{
    STAFF_SCHEDULE, StaffScheduleHeader, StaffScheduleKind, StaffScheduleTables, StaffUnitRow,
    StaffUnits,
};
use crate::hr::documents::vacation_schedule::{
    PlannedKind, ScheduleRow, VACATION_SCHEDULE, VacationScheduleHeader, VacationScheduleTables,
};
use crate::hr::model::calendar::{Calendar, days};
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::model::catalogs::position::POSITION;
use crate::hr::model::catalogs::work_schedule::{ScheduleKind, WORK_SCHEDULE, WorkScheduleData};
use crate::hr::queries::employment::Timeline;
use crate::print::common::terms_on;

/// The document types the builder covers.
pub const TYPES: &[&str] = &[
    SALARY_CHANGE,
    STAFF_SCHEDULE,
    SHIFT_ROSTER,
    VACATION_SCHEDULE,
];

fn date(year: i32, month: u32, day: u32) -> Result<NaiveDate> {
    NaiveDate::from_ymd_opt(year, month, day)
        .ok_or_else(|| Error::internal("зразок: некоректна дата"))
}

/// Staff employees of the organization working on the date with their terms, by name.
fn working(
    ctx: &ReadCtx<'_>,
    org: &Id,
    on: NaiveDate,
) -> Result<Vec<(Employee, crate::hr::queries::employment::Terms)>> {
    let mut out = Vec::new();
    for emp in Employee::list(ctx, org)? {
        if emp.employment.is_contractor() {
            continue;
        }
        let tl = Timeline::load(ctx, org, &emp)?;
        if tl.is_employed_on(on) {
            let terms = terms_on(&tl, &emp, on);
            out.push((emp, terms));
        }
    }
    out.sort_by_cached_key(|(emp, _)| engine::catalog::uk_sort_key(&emp.name));
    Ok(out)
}

/// Saves and posts a new document `doc` with the fields of `header` set over its defaults and
/// the table parts of `tables` (`{"<table>": [rows]}`) replaced.
pub(crate) fn save(
    ctx: &mut WriteCtx<'_>,
    mut doc: Document,
    header: Body,
    tables: Body,
) -> Result<Id> {
    for (k, v) in header.into_row() {
        doc.header.insert(k, v);
    }
    for (name, rows) in tables.into_row() {
        let rows = if let Value::Array(rows) = rows {
            rows.into_iter()
                .filter_map(|r| {
                    if let Value::Object(r) = r {
                        Some(r)
                    } else {
                        None
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        doc.tables.insert(name, rows);
    }
    Ok(ctx.save_document(doc, true)?.id)
}

/// Builds and posts the sample documents of December of `year`; returns them by type.
pub fn build(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<BTreeMap<String, Id>> {
    let mut out = BTreeMap::new();
    let first = date(year, 12, 1)?;
    let staff = working(&ctx.read(), &org, first)?;
    if staff.is_empty() {
        return Err(Error::business(format!(
            "зразок: на {} в організації немає працівників",
            kernel::format_date_ua(first)
        )));
    }

    // A salary change of 10 % from 1 December, rounded to the hryvnia, half away from zero
    // (`kernel::ROUNDING`).
    let r = SalaryChangeRow::F;
    let rows = staff.iter().take(3).map(|(e, t)| {
        let new = Amount::new(
            (t.salary.decimal() * dec!(1.1)).round_dp_with_strategy(0, kernel::ROUNDING),
        );
        Body::new()
            .set(r.employee, Ref::new(e.id))
            .set(r.new_salary, new)
    });
    let doc = ctx.new_document_on(SALARY_CHANGE, &org, None, Some(first))?;
    let h = SalaryChangeHeader::F;
    let id = save(
        ctx,
        doc,
        Body::new()
            .set(h.effective_date, first)
            .set(h.basis, "Рішення власника від 28.11 (зразок)".to_string()),
        Body::new().table(SalaryChangeTables::F.rows, rows),
    )?;
    out.insert(SALARY_CHANGE.to_string(), id);

    // A staffing table from 1 December with the positions of the employees in one division.
    let division = match ctx
        .read()
        .catalog_items(Division::CODE, Some(&org))?
        .into_iter()
        .next()
    {
        Some(d) => d.id,
        None => {
            let card = Body::new().set(DivisionData::F.org, Ref::new(org));
            ctx.create_catalog_item(
                Division::CODE,
                "",
                "Основний підрозділ (зразок)",
                card.into(),
            )?
            .id
        }
    };
    let mut by_position: BTreeMap<Id, (Decimal, Amount)> = BTreeMap::new();
    for (e, t) in &staff {
        if let Some(p) = t.position.or(e.position) {
            let entry = by_position
                .entry(p)
                .or_insert((Decimal::ZERO, Amount::ZERO));
            entry.0 += t.rate.value();
            if t.salary > entry.1 {
                entry.1 = t.salary;
            }
        }
    }
    if by_position.is_empty() {
        let p = ctx
            .create_catalog_item(POSITION, "", "Працівник (зразок)", Body::new().into())?
            .id;
        let t = &staff[0].1;
        by_position.insert(p, (t.rate.value(), t.salary));
    }
    // A position's rates are rounded up to a step of 0,25.
    let u = StaffUnitRow::F;
    let units = by_position.iter().map(|(p, (rates, salary))| {
        Body::new()
            .set(u.division, Ref::new(division))
            .set(u.position, Ref::new(*p))
            .set(u.units, StaffUnits::ceil_quarter(*rates))
            .set(u.salary, *salary)
    });
    {
        let doc = ctx.new_document_on(STAFF_SCHEDULE, &org, None, Some(first))?;
        let h = StaffScheduleHeader::F;
        let id = save(
            ctx,
            doc,
            Body::new()
                .set(h.kind, StaffScheduleKind::Full)
                .set(h.effective_date, first)
                .set(
                    h.basis,
                    "Наказ про затвердження штатного розпису (зразок)".to_string(),
                ),
            Body::new().table(StaffScheduleTables::F.units, units),
        )?;
        out.insert(STAFF_SCHEDULE.to_string(), id);
    }

    // A December shift roster on the sample's own roster schedule: 12-hour shifts, 08:00 / 20:00,
    // every other working day.
    let w = WorkScheduleData::F;
    let card = Body::new()
        .org(org)
        .set(w.kind, ScheduleKind::Roster)
        .set(w.weekly_hours, Hours::from_int(40));
    let schedule = ctx
        .create_catalog_item(
            WORK_SCHEDULE,
            "",
            "За графіком змінності (зразок)",
            card.into(),
        )?
        .id;
    {
        let cal = Calendar::load(&ctx.read())?;
        let c = ShiftCell::F;
        let mut cells = Vec::new();
        for (i, (e, _)) in staff.iter().take(2).enumerate() {
            for (k, d) in days(first, date(year, 12, 31)?)
                .filter(|d| cal.is_working_day(*d))
                .enumerate()
            {
                if (k + i) % 2 == 0 {
                    let start = if i == 0 { "08:00" } else { "20:00" };
                    cells.push(
                        Body::new()
                            .set(c.employee, Ref::new(e.id))
                            .set(c.date, d)
                            .set(c.start, start.to_string())
                            .set(c.hours, Hours::from_int(12)),
                    );
                }
            }
        }
        let doc = ctx.new_document_on(SHIFT_ROSTER, &org, None, Some(date(year, 11, 20)?))?;
        let h = ShiftRosterHeader::F;
        let id = save(
            ctx,
            doc,
            Body::new()
                .set(h.period, Period::of(first))
                .set(h.work_schedule, Ref::new(schedule)),
            Body::new().table(ShiftRosterTables::F.cells, cells),
        )?;
        out.insert(SHIFT_ROSTER.to_string(), id);
    }

    // A vacation schedule of the next year: 14 + 10 days of the annual vacation.
    let next = year + 1;
    let v = ScheduleRow::F;
    let part = |employee: Id, start: NaiveDate, days: i64| {
        Body::new()
            .set(v.employee, Ref::new(employee))
            .set(v.vacation_kind, PlannedKind::Annual)
            .set(v.planned_start, start)
            .set(v.days, Days::new(days))
    };
    let mut rows = Vec::new();
    for ((e, _), month) in staff.iter().take(3).zip(6_u32..) {
        rows.push(part(e.id, date(next, month, 1)?, 14));
        rows.push(part(e.id, date(next, month + 3, 1)?, 10));
    }
    let doc = ctx.new_document_on(VACATION_SCHEDULE, &org, None, Some(date(year, 12, 15)?))?;
    let year_of = Year::new(next).map_err(|e| Error::internal(e.to_string()))?;
    let id = save(
        ctx,
        doc,
        Body::new().set(VacationScheduleHeader::F.year, year_of),
        Body::new().table(VacationScheduleTables::F.rows, rows),
    )?;
    out.insert(VACATION_SCHEDULE.to_string(), id);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::testing::{TestApp, date as day};
    use print::testing::{assert_text, render_document};

    fn app() -> TestApp {
        TestApp::builder()
            .platform(print::PrintModule)
            .module(crate::PayrollModule)
            .today(day("2026-11-30"))
            .build()
    }

    /// The sample builder of `ledgerd print-samples` posts a document of every type it covers on
    /// an organization with employees, and each of them prints with its default form.
    #[test]
    fn samples_of_the_hr_documents_print() {
        let mut t = app();
        let org = t.org("ТОВ «Зразок кадрів»");
        let keeper = t.catalog("position", "Комірник", json!({}));
        for (code, name, rnokpp) in [
            ("0001", "Коваленко Ірина Петрівна", "3000000110"),
            ("0002", "Марченко Марина Олегівна", "3000000114"),
        ] {
            t.write(|ctx| {
                ctx.save_catalog_item(
                    crate::hr::model::catalogs::employee::EMPLOYEE,
                    CatalogItemInput {
                        id: None,
                        code: Some(code.into()),
                        name: Some(name.into()),
                        parent: None,
                        is_group: Some(false),
                        subtype: None,
                        data: json!({"org": org, "rnokpp": rnokpp, "salary": "15000",
                                     "expense": {"account": "92"}, "hireDate": "2025-01-01",
                                     "position": keeper})
                        .as_object()
                        .cloned(),
                        version: None,
                    },
                )
            });
        }
        let docs = t.write(|ctx| build(ctx, org, 2026));
        assert_eq!(
            docs.keys().map(String::as_str).collect::<Vec<_>>(),
            vec![
                SALARY_CHANGE,
                SHIFT_ROSTER,
                STAFF_SCHEDULE,
                VACATION_SCHEDULE
            ]
        );
        let expect = [
            (
                SALARY_CHANGE,
                "про зміну посадових окладів",
                "Довільна форма",
                "Коваленко Ірина Петрівна",
            ),
            (
                SHIFT_ROSTER,
                "ГРАФІК ЗМІННОСТІ",
                "Довільна форма",
                "Коваленко Ірина Петрівна",
            ),
            // 2 × 15 000,00 = 30 000,00; the model forms of наказ Мін'юсту № 1860/5 are checked
            (
                STAFF_SCHEDULE,
                "ШТАТНИЙ РОЗПИС",
                "додаток 4 до наказу Мін'юсту",
                "30 000,00",
            ),
            (
                VACATION_SCHEDULE,
                "ГРАФІК ВІДПУСТОК",
                "додаток 41 до наказу Мін'юсту",
                "Коваленко Ірина Петрівна",
            ),
        ];
        for (ty, title, mark, text) in expect {
            let form = render_document(&t, docs[ty], None);
            assert!(form.pages >= 1, "{ty}");
            assert_text(&form.text, &[title, mark, text]);
            // The internal mark is never printed.
            assert!(!form.text.contains("перевірити"), "{ty}: {}", form.text);
        }
        let notices = render_document(
            &t,
            docs[VACATION_SCHEDULE],
            Some(
                crate::hr::documents::vacation_schedule::print::vacation_notices::VACATION_NOTICES,
            ),
        );
        // Each employee has two rows in the schedule, and each row gets its own page.
        assert_eq!(notices.pages, 4);
        // П-2 of an employee without a natural person card keeps its blank lines to be filled in.
        let emp = t.read(|ctx| Ok(Employee::list(ctx, &org)?[0].id));
        let card = print::testing::render_report(
            &t,
            crate::hr::reports::hr_personal_card::print::personal_card::PERSONAL_CARD_REPORT,
            json!({"org": org, "employee": emp, "date": "2026-12-31"}),
            Some(crate::hr::reports::hr_personal_card::print::personal_card::PERSONAL_CARD),
        );
        assert_text(
            &card.text,
            &[
                "Типова форма № П-2",
                "Коваленко Ірина Петрівна",
                "Відомостей про військовий облік на дату заповнення немає",
            ],
        );
    }

    /// «Виконавець» is the user who prints; the system user leaves the line empty.
    #[test]
    fn the_executor_is_the_user_who_prints() {
        use base64::Engine as _;
        let mut t = app();
        let org = t.org("ТОВ «Зразок кадрів»");
        let emp = t.catalog(
            crate::hr::model::catalogs::employee::EMPLOYEE,
            "Коваленко Ірина Петрівна",
            json!({"org": org, "rnokpp": "3000000110", "salary": "15000",
                   "expense": {"account": "92"}, "hireDate": "2025-01-01"}),
        );
        let doc = t.post_doc(
            SALARY_CHANGE,
            org,
            "2026-11-25",
            json!({"effectiveDate": "2026-12-01"}),
            json!({"rows": [{"employee": emp, "newSalary": "16500"}]}),
        );
        let anna = t.user("Анна Виконавиця");
        let printed = t
            .call_as(&anna, "print.document", json!({"id": doc}))
            .expect("print");
        let pdf = base64::engine::general_purpose::STANDARD
            .decode(printed["base64"].as_str().expect("base64"))
            .expect("pdf");
        let text = print::testing::pdf_text(&pdf);
        assert_text(&text, &["Виконавець", "Анна ВИКОНАВИЦЯ"]);
        let by_system = render_document(&t, doc, None);
        assert!(!by_system.text.contains("Анна ВИКОНАВИЦЯ"));
    }
}
