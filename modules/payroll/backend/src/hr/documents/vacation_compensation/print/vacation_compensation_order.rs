//! `hr.vacation_compensation_order`: the order of the document `hr.vacation_compensation`, «Наказ
//! про виплату грошової компенсації за невикористані дні відпустки».
//!
//! There is no standard form, so it prints the mandatory details of a primary document (ст. 9
//! Закону № 996-XIV): the name of the organization, the title, the number and the date, the content
//! of the operation (the employee, the basis with the norm, the application, the days, the average
//! and the sum), and the signatures of the head, the accountant and the employee.

use crate::hr::print::common::data_value;
use engine::prelude::*;
use engine::typed::TypedRow;
use print::format;
use serde::Serialize;

use crate::hr::documents::vacation_compensation::{CompensationBasis, VacationCompensationHeader};
use crate::hr::queries::employment::doc_types;
use crate::payroll::{OrderData, employee_block};
use crate::print::common::expect_document;

/// Form `hr.vacation_compensation_order`.
pub struct VacationCompensationOrder;

/// The note section of the order.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct CompensationNote {
    note: String,
}

const TITLE: &str = "Наказ про виплату грошової компенсації за невикористані дні відпустки";

impl PrintForm for VacationCompensationOrder {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new("hr.vacation_compensation_order", TITLE)
            .document(doc_types::VACATION_COMPENSATION)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, TITLE)?;
        // A draft prints too: the fields are read one by one.
        let f = VacationCompensationHeader::F;
        let mut d = OrderData::new(TITLE, true);
        d.calc = true;
        d.subject = "про виплату грошової компенсації за невикористані дні відпустки".into();
        (d.employee, d.department) = employee_block(ctx, doc, doc.date)?;
        let basis = doc.header.read(f.basis)?;
        if let Some(b) = basis {
            d.line("Підстава", b.label(), None);
        }
        if let Some(a) = doc.header.read(f.request_date)? {
            d.line("Заява працівника", format!("від {}", format::date(a)), None);
        }
        if basis == Some(CompensationBasis::Conscription)
            && let Some(b) = doc.header.read(f.base_document)?
        {
            d.line("Наказ про призов", ctx.repr(&b.id().to_string())?, None);
        }
        if basis == Some(CompensationBasis::PartReplacement)
            && let Some(from) = doc.header.read(f.work_year_from)?
        {
            let kind = match doc.header.read(f.right_kind)? {
                Some(k) => k.label().to_lowercase(),
                None => String::new(),
            };
            d.line(
                "Робочий рік",
                format!("з {} ({kind} відпустка)", format::date(from)),
                None,
            );
        }
        if let Some(days) = doc.header.read(f.days)? {
            d.line("Днів компенсації", format!("{} к. дн.", days.get()), None);
        }
        if let Some(a) = doc.header.read(f.avg_daily)? {
            d.line("Середньоденна заробітна плата", format::amount(a), None);
        }
        if let Some(c) = doc.header.read(f.compensation)? {
            d.line("Компенсація", format::amount(c), None);
            d.words = ::print::words::words_uah(c);
        }
        let note = match basis {
            Some(CompensationBasis::PartReplacement) => {
                "За бажанням працівника частину щорічної відпустки замінено грошовою компенсацією; тривалість наданої щорічної та додаткових відпусток за робочий рік — не менше 24 календарних днів (ч. 5 ст. 24 Закону України «Про відпустки», ч. 5 ст. 83 КЗпП України)."
            }
            Some(CompensationBasis::Conscription) | None => {
                "Працівникові, призваному на військову службу, на підставі його заяви виплачується грошова компенсація за всі невикористані дні щорічної відпустки та додаткової відпустки працівникам, які мають дітей (ч. 2 ст. 24 Закону України «Про відпустки», ч. 2 ст. 83 КЗпП України)."
            }
        };
        d.sections.push(data_value(&CompensationNote {
            note: note.to_string(),
        }));
        d.build(ctx, doc)
    }
}
