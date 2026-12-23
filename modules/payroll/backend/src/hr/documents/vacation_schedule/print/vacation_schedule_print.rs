//! Forms of the document `hr.vacation_schedule`:
//!
//! * `hr.vacation_schedule_print`: «Графік відпусток» after the model form (додаток 41 до наказу
//!   Мін'юсту від 09.07.2026 № 1860/5, minjust.gov.ua/n/22750; примірна, not mandatory; checked
//!   against the original on 05.11.2026), landscape. It has the columns of the model (the employee,
//!   the position, the kind and the days of the vacation, the working period the vacation is
//!   granted for, the planned period) plus the division, personnel number, the actual dates, the
//!   transfer and the date the employee was notified; «ЗАТВЕРДЖУЮ» of the head, the signature of
//!   the personnel service and «ПОГОДЖУЮ» of the trade union (ч. 10 ст. 10 Закону «Про відпустки»:
//!   the schedule is approved in agreement with the trade union or another representative body);
//! * `hr.vacation_notices`: «Повідомлення про час початку щорічної відпустки», one page per row of
//!   the schedule with a place for the signature of the employee. The employee is notified in
//!   writing no later than two weeks before the start set by the schedule (ч. 11 ст. 10 Закону «Про
//!   відпустки»); the date of the notice is `notifyBy` (policy `hr.vacationNoticeDays`).

use crate::hr::print::common::data_value;
use chrono::NaiveDate;
use engine::prelude::*;
use engine::typed::TypedRow;
use print::data::{self, Align, Col, Table};
use print::format;
use serde::Serialize;

use crate::hr::documents::vacation_schedule::{
    PlannedKind, ScheduleRow, T_ROWS, VACATION_SCHEDULE, VacationScheduleHeader,
};
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::print::common::{approve, executor, hr_officer, item_name, position_on};
use crate::hr::queries::employment::Timeline;
use crate::hr::queries::vacation_rights::{Subject, work_years};
use crate::print::common::{expect_document, source, terms_on};

pub const VACATION_SCHEDULE_PRINT: &str = "hr.vacation_schedule_print";
const SCHEDULE_TYP: &str = include_str!("../../../../../templates/vacation_schedule.typ");
/// A row of the schedule.
pub(crate) struct PlanLine {
    pub(crate) emp: Employee,
    pub(crate) division: String,
    pub(crate) position: String,
    pub(crate) kind: String,
    /// The working year the vacation is granted for (графа 5 of the model form).
    pub(crate) period: String,
    pub(crate) days: i64,
    pub(crate) start: Option<NaiveDate>,
    pub(crate) end: Option<NaiveDate>,
    pub(crate) notify_by: Option<NaiveDate>,
    pub(crate) notified_on: Option<NaiveDate>,
    pub(crate) note: String,
}

pub(crate) fn plan_lines(ctx: &ReadCtx<'_>, doc: &Document) -> Result<Vec<PlanLine>> {
    let f = ScheduleRow::F;
    let mut out = Vec::new();
    for r in doc.rows(T_ROWS) {
        let Some(id) = r.read(f.employee)? else {
            continue;
        };
        let emp = Employee::load(ctx, &id.id())?;
        let start = r.read(f.planned_start)?;
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        let at = start.unwrap_or(doc.date);
        let tl = Timeline::load(ctx, &doc.org, &emp)?;
        let terms = terms_on(&tl, &emp, at);
        // Under ст. 6, 7, 8 Закону «Про відпустки» the annual vacations are granted for a working
        // year; the leave of ст. 19 is not tied to it (filled in by hand).
        let kind = r.read(f.vacation_kind)?;
        let period = if kind == Some(PlannedKind::Children) {
            String::new()
        } else {
            let s = Subject::load(ctx, &doc.org, &emp, &tl, None, at)?;
            work_years(ctx, &s, at)?
                .last()
                .map(|y| format!("{}–{}", format::date(y.from), format::date(y.to)))
                // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                // checked when posted)
                .unwrap_or_default()
        };
        out.push(PlanLine {
            division: item_name(ctx, terms.division)?,
            position: position_on(ctx, &doc.org, &emp, at)?,
            // saturate: print: a missing or unreadable value prints as a blank cell (the document was
            // checked when posted)
            kind: kind.map(|k| k.label().to_string()).unwrap_or_default(),
            period,
            // saturate: print: a missing or unreadable value prints as a blank cell (the document was
            // checked when posted)
            days: r.read(f.days)?.map(kernel::Days::get).unwrap_or_default(),
            start,
            end: r.read(f.planned_end)?,
            notify_by: r.read(f.notify_by)?,
            notified_on: r.read(f.notified_on)?,
            // saturate: print: a missing or unreadable value prints as a blank cell (the document was
            // checked when posted)
            note: r.read(f.note)?.unwrap_or_default(),
            emp,
        });
    }
    Ok(out)
}

pub(crate) fn date_opt(d: Option<NaiveDate>) -> String {
    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
    // checked when posted)
    d.map(format::date).unwrap_or_default()
}

/// «Графік відпусток».
pub struct VacationSchedulePrint;

/// Data for the vacation schedule template.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct VacationSchedulePrintData {
    frame: Value,
    org: ScheduleOrg,
    approve: Value,
    number: String,
    date: String,
    subtitle: String,
    year: String,
    division: String,
    table: Value,
    signatures: Value,
}

/// The `org` of [`VacationSchedulePrintData`].
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct ScheduleOrg {
    full_name: String,
    name: String,
    code: String,
    address: String,
}

impl PrintForm for VacationSchedulePrint {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(VACATION_SCHEDULE_PRINT, "Графік відпусток")
            .document(VACATION_SCHEDULE)
            .default_form()
            .landscape()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, "Графік відпусток")?;
        let title = "Графік відпусток";
        let org = ctx.organization(&doc.org, doc.date)?;
        let year = doc
            .header
            .read(VacationScheduleHeader::F.year)?
            .map(kernel::Year::get)
            // saturate: print: a missing or unreadable value prints as a blank cell (the document was
            // checked when posted)
            .unwrap_or_default();
        let mut t = Table::new(vec![
            Col::fixed("№ з/п", 8, Align::Center),
            Col::text("Структурний підрозділ", 2),
            Col::text("Посада (професія)", 2),
            Col::text("Прізвище, ім'я, по батькові", 3),
            Col::fixed("Табель\u{ad}ний номер", 13, Align::Center),
            Col::text("Вид відпустки", 2),
            Col::fixed("Календар\u{ad}них днів", 14, Align::Right),
            Col::fixed(
                "Період роботи, за який надається відпустка",
                24,
                Align::Center,
            ),
            Col::fixed("заплано\u{ad}вана", 18, Align::Center),
            Col::fixed("закінчення", 18, Align::Center),
            Col::fixed("фактична", 18, Align::Center),
            Col::text("Перенесення відпустки (підстава, дата)", 2),
            Col::fixed("Повідомлено (дата, підпис)", 22, Align::Center),
            Col::text("Примітка", 1),
        ])
        .header_groups(vec![
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            Some("Дата відпустки".into()),
            Some("Дата відпустки".into()),
            Some("Дата відпустки".into()),
            None,
            None,
            None,
        ])
        .size(75)
        .numbers();
        let lines = plan_lines(ctx, doc)?;
        let mut total = 0i64;
        for (i, l) in lines.iter().enumerate() {
            total += l.days;
            t.row(vec![
                (i + 1).to_string(),
                l.division.clone(),
                l.position.clone(),
                l.emp.name.clone(),
                l.emp.code.clone(),
                l.kind.clone(),
                l.days.to_string(),
                l.period.clone(),
                date_opt(l.start),
                date_opt(l.end),
                String::new(),
                String::new(),
                date_opt(l.notified_on),
                l.note.clone(),
            ]);
        }
        t.bold_row(vec![
            String::new(),
            "Разом".into(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            total.to_string(),
        ]);
        t.fit_width(data::LANDSCAPE_WIDTH_MM);
        let mut frame = data::document_frame(ctx, doc, title);
        frame["landscape"] = json!(true);
        let division = item_name(
            ctx,
            doc.header
                .read(VacationScheduleHeader::F.division)?
                .map(|r| r.id()),
        )?;
        let data = data_value(&VacationSchedulePrintData {
            frame,
            org: ScheduleOrg {
                full_name: (if org.full_name.is_empty() {
                    &org.name
                } else {
                    &org.full_name
                })
                .to_string(),
                name: org.name.clone(),
                code: org.code.clone(),
                address: org.address.clone(),
            },
            approve: approve(&org),
            number: doc.number.clone(),
            date: format::date(doc.date),
            subtitle: "Примірна форма — додаток 41 до наказу Мін'юсту від 09.07.2026 № 1860/5"
                .to_string(),
            year: format!("на {year} рік"),
            division,
            table: t.to_json(),
            signatures: json!([
                executor(ctx, "Склав"),
                hr_officer(ctx, &doc.org, doc.date, "Працівник кадрової служби")?,
                data::signature(
                    "ПОГОДЖУЮ",
                    "Голова первинної профспілкової організації (представник трудового колективу)",
                    &engine::kernel::SignatoryName::BLANK,
                ),
            ]),
        });
        Ok(source(
            SCHEDULE_TYP,
            data,
            data::document_file_name(title, doc),
        ))
    }
}
