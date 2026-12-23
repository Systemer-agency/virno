//! `hr.vacation_notices` — «Повідомлення про час початку щорічної відпустки» (ч. 11 ст. 10 Закону
//! «Про відпустки»: the employee is notified in writing not later than two weeks before the
//! vacation), document `hr.vacation_schedule`, not the default form.

use crate::hr::print::common::data_value;
use engine::prelude::*;
use engine::typed::TypedRow;
use print::{data, format};
use serde::Serialize;

use crate::hr::documents::vacation_schedule::print::vacation_schedule_print::{
    date_opt, plan_lines,
};
use crate::hr::documents::vacation_schedule::{VACATION_SCHEDULE, VacationScheduleHeader};
use crate::hr::print::common::{date_quoted_opt, executor, hr_officer, unverified};
use crate::print::common::{date_quoted, expect_document, head_signature, org_block, source};

pub const VACATION_NOTICES: &str = "hr.vacation_notices";

const NOTICES_TYP: &str = include_str!("../../../../../templates/vacation_notices.typ");

/// «Повідомлення про час початку щорічної відпустки» — a page per row of the schedule.
pub struct VacationNotices;

/// One vacation notice in the template data.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct VacationNotice {
    n: String,
    date: String,
    name: String,
    tab_number: String,
    position: String,
    division: String,
    text: String,
    notify_by: String,
}

/// Data for the vacation notice template.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct VacationNoticesData {
    frame: Value,
    org: Value,
    subtitle: String,
    notices: Vec<Value>,
    head: Value,
    officer: Value,
    executor: Value,
}

impl PrintForm for VacationNotices {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            VACATION_NOTICES,
            "Повідомлення про час початку щорічної відпустки",
        )
        .document(VACATION_SCHEDULE)
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, "Повідомлення про час початку щорічної відпустки")?;
        let title = "Повідомлення про час початку щорічної відпустки";
        let org = ctx.organization(&doc.org, doc.date)?;
        let year = doc
            .header
            .read(VacationScheduleHeader::F.year)?
            .map(kernel::Year::get)
            // saturate: print: a missing or unreadable value prints as a blank cell (the document
            // was checked when posted)
            .unwrap_or_default();
        let officer = hr_officer(ctx, &doc.org, doc.date, "Працівник кадрової служби")?;
        let mut notices = Vec::new();
        for (i, l) in plan_lines(ctx, doc)?.iter().enumerate() {
            let days = print::words::plural(
                l.days.unsigned_abs(),
                ["календарний день", "календарні дні", "календарних днів"],
            );
            notices.push(data_value(&VacationNotice {
                n: format!("{}/{}", doc.number, i + 1),
                // Non-breaking spaces keep the date on one line.
                // saturate: print: an absent or unreadable value prints as a blank cell of the form
                // (the document was checked when posted)
                date: l.notify_by.map(|d| date_quoted(d).replace(' ', "\u{a0}")).unwrap_or_default(),
                name: l.emp.name.clone(),
                tab_number: l.emp.code.clone(),
                position: l.position.clone(),
                division: l.division.clone(),
                text: format!(
                    "Відповідно до графіка відпусток на {year} рік ({} від {}) повідомляємо, що Ваша відпустка «{}» тривалістю {} {days} запланована з {} по {} включно.",
                    doc.number,
                    format::date(doc.date),
                    format::in_sentence(&l.kind),
                    l.days,
                    date_quoted_opt(l.start),
                    date_quoted_opt(l.end),
                ),
                notify_by: date_opt(l.notify_by),
            }));
        }
        let data = data_value(&VacationNoticesData {
            frame: data::document_frame(ctx, doc, title),
            org: org_block(&org),
            subtitle: unverified("Довільна форма (ст. 10 Закону «Про відпустки»)"),
            notices,
            head: head_signature(&org),
            officer,
            executor: executor(ctx, "Виконавець"),
        });
        Ok(source(
            NOTICES_TYP,
            data,
            data::document_file_name(title, doc),
        ))
    }
}
