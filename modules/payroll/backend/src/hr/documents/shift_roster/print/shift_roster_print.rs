//! `hr.shift_roster_print` — «Графік змінності», document `hr.shift_roster`, landscape. There is no
//! standard form (ст. 58 КЗпП: the employer approves the roster and brings it to the employees not
//! later than a month before it takes effect); it is marked «(перевірити)».
//!
//! A grid of employees × days of the month: the start of the shift on the first line of a cell and
//! its hours on the second; the totals for the month (shifts, hours, including the night hours of
//! ст. 54 КЗпП and the evening hours of the policy); then the list of the employees with places for
//! their signature of acknowledgement and its date.

use std::collections::BTreeMap;

use crate::hr::print::common::data_value;
use chrono::{Datelike, Weekday};
use engine::prelude::*;
use engine::typed::TypedRow;
use kernel::Hours;
use print::{data, format};
use serde::Serialize;

use crate::hr::documents::shift_roster::{SHIFT_ROSTER, ShiftCell, ShiftRosterHeader, T_CELLS};
use crate::hr::model::calendar::days;
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::print::common::{approve, executor, hr_officer, item_name, unverified};
use crate::print::common::{date_quoted, expect_document, org_block, source};

pub const SHIFT_ROSTER_PRINT: &str = "hr.shift_roster_print";

const TEMPLATE: &str = include_str!("../../../../../templates/shift_roster.typ");

fn hours_text(h: Hours) -> String {
    format::decimal(h.value().normalize(), 0, 2)
}

fn blank_zero(h: Hours) -> String {
    if h.is_zero() {
        String::new()
    } else {
        hours_text(h)
    }
}

/// Shifts of one employee.
#[derive(Default)]
struct Line {
    starts: BTreeMap<u32, String>,
    hours: BTreeMap<u32, Hours>,
    night: Hours,
    evening: Hours,
}

/// «Графік змінності».
pub struct ShiftRosterPrint;

/// A roster row in the template data.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct RosterLine {
    n: String,
    name: String,
    tab_number: String,
    position: String,
    starts: Vec<String>,
    hours: Vec<String>,
    shifts: String,
    total: String,
    night: String,
    evening: String,
}

/// The data for the shift roster template.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct ShiftRosterData {
    frame: Value,
    org: Value,
    approve: Value,
    number: String,
    date: String,
    subtitle: String,
    period: String,
    schedule: String,
    division: String,
    days: Vec<String>,
    weekend: Vec<bool>,
    rows: Vec<Value>,
    total_shifts: String,
    total_hours: String,
    ack: Vec<Value>,
    notice: String,
    signatures: [Value; 2],
}

impl PrintForm for ShiftRosterPrint {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(SHIFT_ROSTER_PRINT, "Графік змінності")
            .document(SHIFT_ROSTER)
            .default_form()
            .landscape()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, "Графік змінності")?;
        let title = "Графік змінності";
        let h = ShiftRosterHeader::F;
        let c = ShiftCell::F;
        let p = doc.header.read_req(h.period)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let mut order: Vec<Id> = Vec::new();
        let mut lines: BTreeMap<Id, Line> = BTreeMap::new();
        for r in doc.rows(T_CELLS) {
            let (Some(emp), Some(date)) = (r.read(c.employee)?, r.read(c.date)?) else {
                continue;
            };
            let emp = emp.id();
            if Period::of(date) != p {
                continue;
            }
            if !order.contains(&emp) {
                order.push(emp);
            }
            let l = lines.entry(emp).or_default();
            let day = date.day();
            if let Some(start) = r.read(c.start)? {
                l.starts.insert(day, start);
            }
            // saturate: print: a missing or unreadable value prints as a blank cell (the document
            // was checked when posted)
            *l.hours.entry(day).or_insert(Hours::ZERO) += r.read(c.hours)?.unwrap_or_default();
            // saturate: print: a missing or unreadable value prints as a blank cell (the document
            // was checked when posted)
            l.night += r.read(c.night_hours)?.unwrap_or_default();
            // saturate: print: a missing or unreadable value prints as a blank cell (the document
            // was checked when posted)
            l.evening += r.read(c.evening_hours)?.unwrap_or_default();
        }
        let month_days: Vec<u32> = days(p.first_day(), p.last_day()).map(|d| d.day()).collect();
        let weekend: Vec<bool> = days(p.first_day(), p.last_day())
            .map(|d| matches!(d.weekday(), Weekday::Sat | Weekday::Sun))
            .collect();
        let mut rows = Vec::new();
        let mut ack = Vec::new();
        let (mut total_hours, mut total_shifts) = (Hours::ZERO, 0usize);
        for (i, id) in order.iter().enumerate() {
            let emp = Employee::load(ctx, id)?;
            // saturate: print: a missing or unreadable value prints as a blank cell (the document
            // was checked when posted)
            let l = lines.remove(id).unwrap_or_default();
            let hours: Hours = l.hours.values().copied().sum();
            let shifts = l.hours.values().filter(|h| !h.is_zero()).count();
            total_hours += hours;
            total_shifts += shifts;
            let position =
                crate::hr::print::common::position_on(ctx, &doc.org, &emp, p.last_day())?;
            rows.push(data_value(&RosterLine {
                n: (i + 1).to_string(),
                // The full name, as the column «П.І.Б.» of the timesheet П-5.
                name: emp.name.clone(),
                tab_number: emp.code.clone(),
                position,
                starts: month_days
                    .iter()
                    // saturate: print: a missing or unreadable value prints as a blank cell (the document
                    // was checked when posted)
                    .map(|d| l.starts.get(d).cloned().unwrap_or_default())
                    .collect::<Vec<_>>(),
                hours: month_days
                    .iter()
                    // saturate: print: a missing or unreadable value prints as a blank cell (the document
                    // was checked when posted)
                    .map(|d| l.hours.get(d).map(|h| blank_zero(*h)).unwrap_or_default())
                    .collect::<Vec<_>>(),
                shifts: shifts.to_string(),
                total: hours_text(hours),
                night: blank_zero(l.night),
                evening: blank_zero(l.evening),
            }));
            ack.push(json!([
                (i + 1).to_string(),
                emp.name.clone(),
                emp.code.clone(),
                "",
                ""
            ]));
        }
        let mut frame = data::document_frame(ctx, doc, title);
        frame["landscape"] = json!(true);
        let schedule = item_name(ctx, doc.header.read(h.work_schedule)?.map(|r| r.id()))?;
        let division = item_name(ctx, doc.header.read(h.division)?.map(|r| r.id()))?;
        let data = data_value(&ShiftRosterData {
            frame,
            org: org_block(&org),
            approve: approve(&org),
            number: doc.number.clone(),
            date: format::date(doc.date),
            subtitle: unverified("Довільна форма (ст. 58 КЗпП)"),
            period: format::period(p),
            schedule,
            division,
            days: month_days.iter().map(|d| d.to_string()).collect::<Vec<_>>(),
            weekend,
            rows,
            total_shifts: total_shifts.to_string(),
            total_hours: hours_text(total_hours),
            ack,
            notice: format!(
                "Графік доводиться до відома працівників не пізніше ніж за місяць до введення в дію (ст. 58 КЗпП): до {}.",
                date_quoted(
                    p.first_day()
                        .checked_sub_months(chrono::Months::new(1))
                        // saturate: print: a missing or unreadable value prints as a blank cell (the document
                        // was checked when posted)
                        .unwrap_or(p.first_day())
                )
            ),
            signatures: [
                executor(ctx, "Склав"),
                hr_officer(ctx, &doc.org, doc.date, "Працівник кадрової служби")?,
            ],
        });
        Ok(source(TEMPLATE, data, data::document_file_name(title, doc)))
    }
}
