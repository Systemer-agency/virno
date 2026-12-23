//! `hr.disciplinary_order` — «Наказ про застосування дисциплінарного стягнення», document
//! `hr.disciplinary_action`.
//!
//! There is no standard form: it has the mandatory details of ст. 9 Закону № 996-XIV and ДСТУ
//! 4163:2020; the layout carries «(перевірити)» in its subtitle.

use crate::hr::print::common::data_value;
use chrono::NaiveDate;
use engine::prelude::*;
use engine::typed::TypedRow;
use print::{data, format};
use serde::Serialize;

use crate::domain::text::fmt_date;
use crate::hr::documents::disciplinary_action::{
    DISCIPLINARY_ACTION, DisciplinaryActionHeader, DisciplinaryBasis, DisciplinaryKind,
};
use crate::hr::print::common::{FREE_FORM, employee_of, executor, hr_officer, unverified};
use crate::print::common::{expect_document, head_signature, org_block, source};

pub const DISCIPLINARY_ORDER: &str = "hr.disciplinary_order";

const DISCIPLINARY_TEMPLATE: &str = include_str!("../../../../../templates/disciplinary_order.typ");

/// «Наказ про застосування дисциплінарного стягнення».
pub struct DisciplinaryOrder;

/// The data for the disciplinary order template.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct DisciplinaryOrderData {
    frame: Value,
    org: Value,
    number: String,
    date: String,
    subtitle: String,
    subject: String,
    employee: Value,
    division: String,
    violation: String,
    violation_date: String,
    discovery_date: String,
    verb: String,
    kind: &'static str,
    explanation: String,
    union: String,
    law: String,
    basis: String,
    head: Value,
    signatures: [Value; 2],
}

impl PrintForm for DisciplinaryOrder {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            DISCIPLINARY_ORDER,
            "Наказ про застосування дисциплінарного стягнення",
        )
        .document(DISCIPLINARY_ACTION)
        .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let title = "Наказ про застосування дисциплінарного стягнення";
        let doc = expect_document(input, title)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let (_, p, division) = employee_of(ctx, doc, doc.date)?;
        // A draft prints too: the fields are read one by one.
        let f = DisciplinaryActionHeader::F;
        let kind = doc.header.read(f.kind)?;
        let dismissal = kind == Some(DisciplinaryKind::Dismissal);
        let verb = if dismissal {
            format!(
                "Звільнити ({})",
                doc.header
                    .read(f.dismissal_basis)?
                    .map(DisciplinaryBasis::label)
                    // saturate: print: a missing or unreadable value prints as a blank cell (the
                    // document was checked when posted)
                    .unwrap_or_default()
            )
        } else {
            "Оголосити догану".to_string()
        };
        // saturate: print: a missing or unreadable value prints as a blank cell (the
        // document was checked when posted)
        let d = |v: Option<NaiveDate>| v.map(fmt_date).unwrap_or_default();
        let explanation = match (
            doc.header.read(f.explanation_date)?,
            doc.header.read(f.refusal_act_date)?,
        ) {
            (Some(e), _) => format!("письмові пояснення працівника від {}", fmt_date(e)),
            (None, Some(a)) => format!(
                "акт про відмову надати письмові пояснення від {}",
                fmt_date(a)
            ),
            _ => String::new(),
        };
        let data = data_value(&DisciplinaryOrderData {
            frame: data::document_frame(ctx, doc, title),
            org: org_block(&org),
            number: doc.number.clone(),
            date: format::date(doc.date),
            subtitle: unverified(FREE_FORM),
            subject: (if dismissal { "про застосування дисциплінарного стягнення у вигляді звільнення" } else { "про оголошення догани" }).to_string(),
            employee: p,
            division,
            // saturate: print: a missing or unreadable value prints as a blank cell (the
            // document was checked when posted)
            violation: doc.header.read(f.violation)?.unwrap_or_default(),
            violation_date: d(doc.header.read(f.violation_date)?),
            discovery_date: d(doc.header.read(f.discovery_date)?),
            verb,
            // saturate: print: a missing or unreadable value prints as a blank cell (the
            // document was checked when posted)
            kind: kind.map(DisciplinaryKind::label).unwrap_or_default(),
            explanation,
            // saturate: print: a missing or unreadable value prints as a blank cell (the
            // document was checked when posted)
            union: doc.header.read(f.union_consent)?.unwrap_or_default(),
            law: "ст. 147–149 КЗпП: стягнення застосовано не пізніше одного місяця з дня виявлення проступку (не рахуючи часу хвороби й відпустки) і не пізніше шести місяців з дня його вчинення; за проступок — одне стягнення.".to_string(),
            basis: (doc.comment.trim()).to_string(),
            head: head_signature(&org),
            signatures: [
                executor(ctx, "Виконавець"),
                hr_officer(ctx, &doc.org, doc.date, "Працівник кадрової служби")?,
            ],
        });
        Ok(source(
            DISCIPLINARY_TEMPLATE,
            data,
            data::document_file_name(title, doc),
        ))
    }
}
