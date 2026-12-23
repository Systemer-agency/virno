//! `hr.timesheet` — «Табель обліку використання робочого часу», типова форма № П-5 (наказ
//! Держкомстату України від 05.12.2008 № 489), landscape; the default form of the document
//! `hr.time_sheet`.
//!
//! As on the form, every employee takes two lines for each half of the month: the codes of the days
//! and the hours under them. The codes are the 30 codes of the form
//! ([`crate::hr::model::catalogs::time_code::CODES`], checked against the form, source:
//! https://zakon.rada.gov.ua/rada/show/v0489202-08). A day off or a non-working holiday is an empty
//! cell, since the form has no code for it.
//!
//! * **v2 timesheet** (table `cells`, [`cells::is_v2`]): the cells as entered; in the «лише
//!   відхилення» mode the other days come from the schedules ([`cells::effective_cells`]). Several
//!   codes of one day are printed together: `Р/РН` with the hours `8/2`.
//! * **v1 timesheet** (rows with only the worked days): every day is marked from the calendar and
//!   the posted documents: `Р` (01), or `РС` (02) for a part-time rate, with the hours of the day,
//!   and the absences by [`hr.time_code::code_of_absence_doc`]. When fewer days were worked than
//!   scheduled, the last scheduled days of the month are `І` (30), other reasons of absence (the
//!   reason is the note of the row).
//!
//! Totals of a row: days and hours worked (Р, РС, РВ), including the hours ВЧ (03), РН (04), НУ
//! (05), РВ (06), and the absences by code in days.

use crate::hr::model::work_rate::WorkRate;
use kernel::Hours;
use std::collections::BTreeMap;

use crate::domain::count::Tally;
use crate::hr::print::common::data_value;
use chrono::{Datelike, NaiveDate};
use engine::prelude::*;
use engine::typed::TypedRow;
use kernel::OnDate;
use print::{data, format};
use rust_decimal_macros::dec;
use serde::Serialize;

use crate::hr::documents::time_sheet::cells::{self, Cell};
use crate::hr::documents::time_sheet::{T_ROWS, TIMESHEET_DOC, TimesheetHeader, TimesheetRow};
use crate::hr::model::calendar::{Calendar, days};
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::model::catalogs::time_code::{self, TIME_CODE};
use crate::hr::queries::employment::{Absences, Timeline};
use crate::print::common::{
    date_quoted, expect_document, form_ref_489, org_block, position_text, source, terms_on,
};

pub const TIMESHEET: &str = "hr.timesheet";

const TEMPLATE: &str = include_str!("../../../../../templates/timesheet.typ");

/// Hours of a working day of the five-day week of the normal working time on `date` (ч. 1 ст. 50
/// КЗпП, `hr.week_hours_normal`: 40 / 5 = 8).
fn day_hours(ctx: &ReadCtx<'_>, date: NaiveDate) -> Result<kernel::Hours> {
    Ok(crate::hr::model::catalogs::work_schedule::five_day_hours(
        crate::hr::model::norms::keys::WEEK_HOURS_NORMAL.on(ctx, date)?,
    ))
}

/// A day off or a non-working holiday: no code on П-5, an empty cell.
pub const DAY_OFF: &str = "";

/// `(letter, digit, name)` of the 30 codes of П-5 in the order of the form.
pub fn codes() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    time_code::CODES.iter().map(|c| (c.letter, c.digit, c.name))
}

/// A mark of one day of a v1 timesheet: the code and the hours worked.
#[derive(Debug, Clone, PartialEq)]
pub struct DayMark {
    pub code: &'static str,
    pub hours: Option<Hours>,
}

impl DayMark {
    fn worked(&self) -> bool {
        self.hours.is_some()
    }
}

/// An employee's absence with its П-5 code.
#[derive(Debug, Clone, PartialEq)]
pub struct CodedAbsence {
    pub code: &'static str,
    pub from: NaiveDate,
    pub to: NaiveDate,
}

/// The day marks of a month for a v1 timesheet (`None` if not employed on that day).
pub fn day_marks(
    cal: &Calendar,
    tl: &Timeline,
    absences: &[CodedAbsence],
    p: Period,
    worked_days: i64,
    day_hours: kernel::Hours,
) -> Vec<Option<DayMark>> {
    let mut marks: Vec<Option<DayMark>> = days(p.first_day(), p.last_day())
        .map(|d| {
            let terms = tl.terms_on(d).map(OnDate::into_value)?;
            if let Some(a) = absences.iter().find(|a| a.from <= d && d <= a.to) {
                return Some(DayMark {
                    code: a.code,
                    hours: None,
                });
            }
            if !cal.is_working_day(d) {
                return Some(DayMark {
                    code: DAY_OFF,
                    hours: None,
                });
            }
            let part_time = terms.rate < WorkRate::new(dec!(1));
            Some(DayMark {
                code: if part_time { "РС" } else { "Р" },
                hours: Some(Hours::new(
                    (day_hours.value() * terms.rate.value())
                        .round_dp_with_strategy(2, kernel::ROUNDING)
                        .normalize(),
                )),
            })
        })
        .collect();
    let scheduled = marks.iter().flatten().filter(|m| m.worked()).tally();
    let mut missing = (scheduled - worked_days.max(0)).max(0);
    for m in marks.iter_mut().rev().flatten() {
        if missing == 0 {
            break;
        }
        if m.worked() {
            *m = DayMark {
                code: "І",
                hours: None,
            };
            missing -= 1;
        }
    }
    marks
}

fn hours_text(h: Decimal) -> String {
    format::decimal(h.normalize(), 0, 2)
}

fn hours_or_blank(h: Decimal) -> String {
    if h.is_zero() {
        String::new()
    } else {
        hours_text(h)
    }
}

/// An employee's absences with codes, from the posted vacations, sick leaves, maternity leaves,
/// suspensions and payments at average earnings (codes of [`hr.time_code::code_of_absence_doc`]).
fn coded_absences(ctx: &ReadCtx<'_>, absences: &Absences, emp: &Id) -> Result<Vec<CodedAbsence>> {
    absences
        .of(emp)
        .map(|a| {
            Ok(CodedAbsence {
                code: time_code::code_of_absence_doc(ctx, a)?,
                from: a.from,
                to: a.to,
            })
        })
        .collect()
}

/// One printed day: the codes and the hours under them.
#[derive(Debug, Clone, Default, PartialEq)]
struct DayCell {
    code: String,
    hours: String,
}

/// Totals of one employee as printed.
#[derive(Debug, Clone, Default, PartialEq)]
struct RowTotals {
    days: u32,
    hours: Decimal,
    evening: Decimal,
    night: Decimal,
    overtime: Decimal,
    weekend: Decimal,
    /// Days by absence code (incl. ВД, the business trip).
    absences: BTreeMap<String, u32>,
}

/// Order of a code on the form (its digit; other codes after the 30 of the form).
fn code_order(code: &str) -> String {
    time_code::by_letter(code)
        .map(|c| c.digit.to_string())
        .unwrap_or_else(|| format!("99{code}"))
}

/// `ТН – 3, В – 5` in the order of the form.
fn absence_text(absences: &BTreeMap<String, u32>) -> String {
    let mut v: Vec<(&String, &u32)> = absences.iter().collect();
    v.sort_by_key(|(c, _)| code_order(c));
    v.into_iter()
        .map(|(c, n)| format!("{c} – {n}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The printed day for the cells of one (employee, day) of a v2 timesheet: the hours of presence
/// first, then the «у тому числі» hours (ВЧ, РН, НУ), then the absences.
fn v2_day(cells: &[&Cell]) -> DayCell {
    let mut v: Vec<&&Cell> = cells.iter().collect();
    v.sort_by_key(|c| {
        let def = time_code::by_letter(&c.code);
        let rank = match def {
            Some(d) if d.presence && !d.add_on => 0,
            Some(d) if d.add_on => 1,
            _ => 2,
        };
        (rank, code_order(&c.code))
    });
    let code = v
        .iter()
        .map(|c| c.code.as_str())
        .collect::<Vec<_>>()
        .join("/");
    let hours: Vec<String> = v
        .iter()
        .filter_map(|c| {
            c.hours
                .filter(|h| !h.is_zero())
                .map(|h| hours_text(h.value()))
        })
        .collect();
    DayCell {
        code,
        hours: hours.join("/"),
    }
}

/// Totals of the cells of one employee of a v2 timesheet ([`cells::totals`]); the days of ВД are
/// counted by date, one per day.
fn v2_totals(cells: &[&Cell]) -> RowTotals {
    let t = cells::totals(cells);
    let mut absences: BTreeMap<String, u32> = t.absences.clone();
    let trips: std::collections::BTreeSet<NaiveDate> = cells
        .iter()
        .filter(|c| c.code == "ВД")
        .map(|c| c.date)
        .collect();
    if !trips.is_empty() {
        absences.insert("ВД".into(), trips.iter().day_count());
    }
    RowTotals {
        days: t.worked_days,
        hours: t.worked_hours.value(),
        evening: t.evening.value(),
        night: t.night.value(),
        overtime: t.overtime.value(),
        weekend: t.weekend.value(),
        absences,
    }
}

/// An employee of the timesheet with the days of the month.
struct PrintRow {
    emp: Employee,
    days: Vec<DayCell>,
    half1: (u32, Decimal),
    half2: (u32, Decimal),
    totals: RowTotals,
    note: String,
}

/// The rows of a v2 timesheet: employees in the order of the table `rows` (then the ones met
/// only in the cells).
fn v2_rows(ctx: &ReadCtx<'_>, doc: &Document, p: Period) -> Result<Vec<PrintRow>> {
    let cells = cells::effective_cells(ctx, doc)?;
    let mut order: Vec<Id> = Vec::new();
    let mut notes: BTreeMap<Id, String> = BTreeMap::new();
    let f = TimesheetRow::F;
    for r in doc.rows(T_ROWS) {
        if let Some(e) = r.read(f.employee)? {
            let e = e.id();
            if !order.contains(&e) {
                order.push(e);
            }
            // saturate: print: a missing or unreadable value prints as a blank cell (the document
            // was checked when posted)
            notes.insert(e, r.read(f.note)?.unwrap_or_default());
        }
    }
    for c in &cells {
        if !order.contains(&c.employee) {
            order.push(c.employee);
        }
    }
    // not-a-norm: form: form № П-5 (наказ Держкомстату № 489) prints the days of a month in two
    // rows, 01–15 and 16–31
    let mid = p.first_day() + chrono::Days::new(14);
    let mut out = Vec::new();
    for id in order {
        let emp = Employee::load(ctx, &id)?;
        let mine: Vec<&Cell> = cells
            .iter()
            .filter(|c| c.employee == id && Period::of(c.date) == p)
            .collect();
        let days_of: Vec<DayCell> = days(p.first_day(), p.last_day())
            .map(|d| {
                let day: Vec<&Cell> = mine.iter().copied().filter(|c| c.date == d).collect();
                v2_day(&day)
            })
            .collect();
        let half = |first: bool| {
            let part: Vec<&Cell> = mine
                .iter()
                .copied()
                .filter(|c| (c.date <= mid) == first)
                .collect();
            let t = cells::totals(&part);
            (t.worked_days, t.worked_hours.value())
        };
        out.push(PrintRow {
            half1: half(true),
            half2: half(false),
            totals: v2_totals(&mine),
            days: days_of,
            // saturate: print: a missing or unreadable value prints as a blank cell (the document
            // was checked when posted)
            note: notes.remove(&id).unwrap_or_default(),
            emp,
        });
    }
    Ok(out)
}

/// The rows of a v1 timesheet: the days marked from the calendar and the posted documents.
fn v1_rows(ctx: &ReadCtx<'_>, doc: &Document, p: Period) -> Result<Vec<PrintRow>> {
    let cal = Calendar::load(ctx)?;
    let hours = day_hours(ctx, p.first_day())?;
    let absences = Absences::load(ctx, &doc.org, None)?;
    let f = TimesheetRow::F;
    let mut out = Vec::new();
    for r in doc.rows(T_ROWS) {
        let Some(id) = r.read(f.employee)? else {
            continue;
        };
        let emp = Employee::load(ctx, &id.id())?;
        let tl = Timeline::load(ctx, &doc.org, &emp)?;
        let coded = coded_absences(ctx, &absences, &emp.id)?;
        // saturate: print: a missing or unreadable value prints as a blank cell (the document
        // was checked when posted)
        let worked = r.read(f.worked_days)?.unwrap_or_default().get();
        let marks = day_marks(&cal, &tl, &coded, p, worked, hours);
        let half = |range: std::ops::Range<usize>| {
            let ms: Vec<&DayMark> = marks[range].iter().flatten().collect();
            let d = ms.iter().filter(|m| m.worked()).day_count();
            let h: Decimal = ms.iter().filter_map(|m| m.hours.map(Hours::value)).sum();
            (d, h)
        };
        let mut totals = RowTotals {
            days: marks.iter().flatten().filter(|m| m.worked()).day_count(),
            hours: marks
                .iter()
                .flatten()
                .filter_map(|m| m.hours.map(Hours::value))
                .sum(),
            ..Default::default()
        };
        for m in marks.iter().flatten() {
            if !m.worked() && m.code != DAY_OFF {
                *totals.absences.entry(m.code.to_string()).or_insert(0) += 1;
            }
        }
        out.push(PrintRow {
            days: marks
                .iter()
                .map(|m| match m {
                    Some(m) => DayCell {
                        code: m.code.to_string(),
                        // saturate: print: a missing or unreadable value prints as a blank cell (the document
                        // was checked when posted)
                        hours: m.hours.map(|h| hours_text(h.value())).unwrap_or_default(),
                    },
                    None => DayCell::default(),
                })
                .collect(),
            half1: half(0..15),
            half2: half(15..marks.len()),
            totals,
            // saturate: print: a missing or unreadable value prints as a blank cell (the document
            // was checked when posted)
            note: r.read(f.note)?.unwrap_or_default(),
            emp,
        });
    }
    Ok(out)
}

/// The legend: the codes used with their digit codes and names (the 30 codes of the form, then
/// the codes of the catalog `hr.time_code` the enterprise added).
fn legend(ctx: &ReadCtx<'_>, used: &[String]) -> Result<Vec<Value>> {
    let mut out: Vec<Value> = codes()
        .filter(|(c, _, _)| used.iter().any(|u| u == c))
        .map(|(c, n, name)| json!(format!("{c} ({n}) — {name}")))
        .collect();
    for u in used {
        if time_code::by_letter(u).is_some() {
            continue;
        }
        match ctx.catalog_by_code(TIME_CODE, u)? {
            Some(item) => {
                let digit = item
                    .data
                    .read_or_default(time_code::TimeCodeData::F.digit_code)?;
                let name = item.name.to_lowercase();
                out.push(json!(if digit.is_empty() {
                    format!("{u} — {name}")
                } else {
                    format!("{u} ({digit}) — {name}")
                }));
            }
            None => out.push(json!(u)),
        }
    }
    Ok(out)
}

/// «Табель обліку використання робочого часу».
pub struct TimesheetForm;

/// Half a month in a П-5 row: the days and hours.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct HalfMonth {
    days: String,
    hours: String,
}

/// A П-5 row in the template data.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct TimesheetLine {
    n: String,
    tab_number: String,
    name: String,
    position: String,
    first: Vec<Value>,
    second: Vec<Value>,
    half1: Value,
    half2: Value,
    days: String,
    hours: String,
    evening: String,
    night: String,
    overtime: String,
    weekend: String,
    absent: String,
    note: String,
}

/// Data for the timesheet template (П-5).
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct TimesheetData {
    frame: Value,
    form_ref: Value,
    org: Value,
    number: String,
    date: String,
    from: String,
    to: String,
    period: String,
    division: String,
    norm: String,
    rows: Vec<Value>,
    total_days: String,
    total_hours: String,
    total_evening: String,
    total_night: String,
    total_overtime: String,
    total_weekend: String,
    total_absent: String,
    legend: Vec<Value>,
    signatures: Value,
    sign_date: String,
    compiled: String,
}

impl PrintForm for TimesheetForm {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(TIMESHEET, "Табель обліку використання робочого часу (П-5)")
            .document(TIMESHEET_DOC)
            .default_form()
            .landscape()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, "Табель обліку використання робочого часу")?;
        let title = "Табель обліку використання робочого часу";
        let h = TimesheetHeader::F;
        let p = doc.header.read_req(h.period)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let v2 = cells::is_v2(doc);
        let list = if v2 {
            v2_rows(ctx, doc, p)?
        } else {
            v1_rows(ctx, doc, p)?
        };
        let mut used: Vec<String> = Vec::new();
        let mut rows = Vec::new();
        let mut total = RowTotals::default();
        for (i, r) in list.iter().enumerate() {
            for d in &r.days {
                for c in d.code.split('/').filter(|c| !c.is_empty()) {
                    if !used.iter().any(|u| u == c) {
                        used.push(c.to_string());
                    }
                }
            }
            let tl = Timeline::load(ctx, &doc.org, &r.emp)?;
            let terms = terms_on(&tl, &r.emp, p.last_day());
            let (position, _) = position_text(ctx, terms.position.or(r.emp.position))?;
            let cell = |d: &DayCell| json!([d.code, d.hours]);
            let mut first: Vec<Value> = r.days[..15].iter().map(cell).collect();
            first.push(json!(["Х", ""]));
            let mut second: Vec<Value> = r.days[15..].iter().map(cell).collect();
            while second.len() < 16 {
                second.push(json!(["Х", ""]));
            }
            let half = |(d, h): (u32, Decimal)| {
                data_value(&HalfMonth {
                    days: d.to_string(),
                    hours: hours_text(h),
                })
            };
            let t = &r.totals;
            total.days += t.days;
            total.hours += t.hours;
            total.evening += t.evening;
            total.night += t.night;
            total.overtime += t.overtime;
            total.weekend += t.weekend;
            for (c, n) in &t.absences {
                *total.absences.entry(c.clone()).or_insert(0) += n;
            }
            rows.push(data_value(&TimesheetLine {
                n: (i + 1).to_string(),
                tab_number: r.emp.code.clone(),
                // The column «П.І.Б.» of the form П-5 (наказ Держкомстату № 489): the full name.
                name: r.emp.name.clone(),
                position,
                first,
                second,
                half1: half(r.half1),
                half2: half(r.half2),
                days: t.days.to_string(),
                hours: hours_text(t.hours),
                evening: hours_or_blank(t.evening),
                night: hours_or_blank(t.night),
                overtime: hours_or_blank(t.overtime),
                weekend: hours_or_blank(t.weekend),
                absent: absence_text(&t.absences),
                note: r.note.clone(),
            }));
        }
        used.sort_by_key(|c| code_order(c));
        let mut frame = data::document_frame(ctx, doc, title);
        frame["landscape"] = json!(true);
        let norm = match (
            v2,
            doc.header.read(h.norm_days)?.map(kernel::WorkingDays::get),
            doc.header.read(h.norm_hours)?.map(kernel::Hours::value),
        ) {
            (true, Some(d), Some(h)) => (d.max(0).unsigned_abs(), h),
            _ => {
                let n = Calendar::load(ctx)?.month_norm(p);
                (
                    u64::from(n),
                    day_hours(ctx, p.first_day())?.value() * Decimal::from(n),
                )
            }
        };
        let data = data_value(&TimesheetData {
            frame,
            form_ref: form_ref_489("П-5"),
            org: org_block(&org),
            number: doc.number.clone(),
            date: format::date(doc.date),
            from: format::date(p.first_day()),
            to: format::date(p.last_day()),
            period: format::period(p),
            // «назва структурного підрозділу» of П-5: the division of the document, if any
            division: crate::hr::print::common::item_name(
                ctx,
                doc.header.read(h.division)?.map(|r| r.id()),
            )?,
            norm: format!(
                "Норма робочого часу: {} {} ({} год.)",
                norm.0,
                print::words::plural(norm.0, ["робочий день", "робочі дні", "робочих днів"]),
                hours_text(norm.1)
            ),
            rows,
            total_days: total.days.to_string(),
            total_hours: hours_text(total.hours),
            total_evening: hours_or_blank(total.evening),
            total_night: hours_or_blank(total.night),
            total_overtime: hours_or_blank(total.overtime),
            total_weekend: hours_or_blank(total.weekend),
            total_absent: absence_text(&total.absences),
            legend: legend(ctx, &used)?,
            signatures: json!([
                data::signature(
                    "Відповідальна особа",
                    "",
                    &engine::kernel::SignatoryName::BLANK
                ),
                data::signature(
                    "Керівник структурного підрозділу",
                    "",
                    &engine::kernel::SignatoryName::BLANK
                ),
                // The HR officer of the accounting policy (`hr.hrOfficer`), as on the other
                // personnel forms.
                crate::hr::print::common::hr_officer(
                    ctx,
                    &doc.org,
                    doc.date,
                    "Працівник кадрової служби",
                )?,
            ]),
            sign_date: format!("«____» ____________ {} р.", p.last_day().year()),
            compiled: date_quoted(doc.date),
        });
        Ok(source(TEMPLATE, data, data::document_file_name(title, doc)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hr::queries::employment::{Event, Terms};
    use pretty_assertions::assert_eq;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn employed(from: &str, rate: Decimal) -> Timeline {
        Timeline::from_events(vec![(
            d(from),
            Event::Hire(Terms {
                salary: Amount::from_int(20000),
                rate: WorkRate::new(rate),
                position: None,
                division: None,
                schedule: None,
                expense_account: None,
                hourly: false,
                expense_item: None,
                dims: engine::analytics::Analytics::new(),
            }),
        )])
    }

    /// Day codes; a day off (an empty cell of the form) is `вих`, a day not employed is `-`.
    fn marks_text(marks: &[Option<DayMark>]) -> String {
        marks
            .iter()
            .map(|m| match m {
                None => "-",
                Some(m) if m.code == DAY_OFF => "вих",
                Some(m) => m.code,
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn days_of_march_2026() {
        // March 2026: the 1st is a Sunday; the working days are 2–6, 9–13, 16–20, 23–27, 30–31 (22
        // days). Under martial law 8 March (a Sunday) is an ordinary day off.
        let cal = Calendar::martial();
        let tl = employed("2025-01-01", dec!(1));
        let marks = day_marks(
            &cal,
            &tl,
            &[],
            "2026-03".parse().unwrap(),
            22,
            kernel::Hours::from_int(8),
        );
        assert_eq!(marks.len(), 31);
        assert_eq!(marks_text(&marks[..9]), "вих Р Р Р Р Р вих вих Р");
        let worked: Vec<_> = marks.iter().flatten().filter(|m| m.worked()).collect();
        assert_eq!(worked.len(), 22);
        assert!(worked.iter().all(|m| m.hours == Some(Hours::new(dec!(8)))));
    }

    #[test]
    fn absences_part_time_and_shortfall() {
        let cal = Calendar::martial();
        // Hired on 9 March at half rate (4 hours a day), sick 16–18 March, on vacation 23–29 March.
        let tl = employed("2026-03-09", dec!(0.5));
        let abs = vec![
            CodedAbsence {
                code: "ТН",
                from: d("2026-03-16"),
                to: d("2026-03-18"),
            },
            CodedAbsence {
                code: "В",
                from: d("2026-03-23"),
                to: d("2026-03-29"),
            },
        ];
        // scheduled: 9–13 (5), 19–20 (2), 30–31 (2) = 9 days; worked 8 → 31 March is «І»
        let marks = day_marks(
            &cal,
            &tl,
            &abs,
            "2026-03".parse().unwrap(),
            8,
            kernel::Hours::from_int(8),
        );
        assert!(marks[..8].iter().all(Option::is_none));
        assert_eq!(marks_text(&marks[8..13]), "РС РС РС РС РС");
        assert_eq!(marks[8].as_ref().unwrap().hours, Some(Hours::new(dec!(4))));
        assert_eq!(marks_text(&marks[15..18]), "ТН ТН ТН");
        assert_eq!(marks_text(&marks[22..29]), "В В В В В В В");
        assert_eq!(marks_text(&marks[29..]), "РС І");
        let worked = marks.iter().flatten().filter(|m| m.worked()).count();
        assert_eq!(worked, 8);
    }

    fn cell(code: &str, hours: Option<Decimal>) -> Cell {
        Cell {
            employee: Id::from_u128(1),
            date: d("2026-11-02"),
            code: code.into(),
            hours: hours.map(Hours::new),
            manual: false,
            source: None,
        }
    }

    #[test]
    fn several_codes_of_a_day_and_the_order_of_the_form() {
        // A night shift: 8 hours, 2 of them at night (РН 04 within Р 01).
        let (r, n) = (cell("РН", Some(dec!(2))), cell("Р", Some(dec!(8))));
        assert_eq!(
            v2_day(&[&r, &n]),
            DayCell {
                code: "Р/РН".into(),
                hours: "8/2".into()
            }
        );
        let v = cell("В", None);
        assert_eq!(
            v2_day(&[&v]),
            DayCell {
                code: "В".into(),
                hours: String::new()
            }
        );
        assert_eq!(v2_day(&[]), DayCell::default());
        let mut abs = BTreeMap::new();
        abs.insert("ТН".to_string(), 2);
        abs.insert("ДО".to_string(), 3);
        abs.insert("ВД".to_string(), 1);
        // The codes of the form are ВД 07, ДО 15, ТН 26.
        assert_eq!(absence_text(&abs), "ВД – 1, ДО – 3, ТН – 2");
    }

    #[test]
    fn the_codes_of_the_form_have_no_day_off_code() {
        assert_eq!(codes().count(), 30);
        assert!(codes().all(|(c, _, _)| c != "ВХ"));
        assert_eq!(
            codes().find(|(c, _, _)| *c == "ВД").map(|(_, n, _)| n),
            Some("07")
        );
    }
}
