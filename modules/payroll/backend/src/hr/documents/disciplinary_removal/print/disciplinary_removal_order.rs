//! `hr.disciplinary_removal_order` — «Наказ про зняття дисциплінарного стягнення», document
//! `hr.disciplinary_removal`.
//!
//! There is no standard form: it has the mandatory details of ст. 9 Закону № 996-XIV and ДСТУ
//! 4163:2020; the layout carries «(перевірити)» in its subtitle.

use crate::hr::print::common::data_value;
use engine::prelude::*;
use engine::typed::TypedRow;
use print::{data, format};
use serde::Serialize;

use crate::domain::text::fmt_date;
use crate::hr::documents::disciplinary_action::DisciplinaryActionHeader;
use crate::hr::documents::disciplinary_removal::{DISCIPLINARY_REMOVAL, DisciplinaryRemovalHeader};
use crate::hr::print::common::{FREE_FORM, employee_of, executor, hr_officer, unverified};
use crate::print::common::{expect_document, head_signature, org_block, source};

pub const DISCIPLINARY_REMOVAL_ORDER: &str = "hr.disciplinary_removal_order";

const REMOVAL_TEMPLATE: &str =
    include_str!("../../../../../templates/disciplinary_removal_order.typ");

/// «Наказ про зняття дисциплінарного стягнення».
pub struct DisciplinaryRemovalOrder;

/// The data for the template of the order that removes a disciplinary action.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct DisciplinaryRemovalData {
    frame: Value,
    org: Value,
    number: String,
    date: String,
    subtitle: String,
    employee: Value,
    division: String,
    action: String,
    basis: String,
    law: String,
    head: Value,
    signatures: [Value; 2],
}

impl PrintForm for DisciplinaryRemovalOrder {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            DISCIPLINARY_REMOVAL_ORDER,
            "Наказ про зняття дисциплінарного стягнення",
        )
        .document(DISCIPLINARY_REMOVAL)
        .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let title = "Наказ про зняття дисциплінарного стягнення";
        let doc = expect_document(input, title)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let (_, p, division) = employee_of(ctx, doc, doc.date)?;
        let f = DisciplinaryRemovalHeader::F;
        let action = match doc.header.read(f.action)? {
            Some(a) => {
                let src = ctx.document(&a.id())?;
                let kind = src
                    .header
                    .read(DisciplinaryActionHeader::F.kind)?
                    .map(|k| k.label())
                    // saturate: print: a blank kind prints as a blank cell of the form
                    .unwrap_or_default();
                format!(
                    "{}, оголошене наказом {} від {}",
                    format::in_sentence(kind),
                    src.number,
                    fmt_date(src.date)
                )
            }
            None => String::new(),
        };
        let data = data_value(&DisciplinaryRemovalData {
            frame: data::document_frame(ctx, doc, title),
            org: org_block(&org),
            number: doc.number.clone(),
            date: format::date(doc.date),
            subtitle: unverified(FREE_FORM),
            employee: p,
            division,
            action,
            // saturate: print: a missing or unreadable value prints as a blank cell (the document
            // was checked when posted)
            basis: doc.header.read(f.basis)?.unwrap_or_default(),
            law: "ч. 2 ст. 151 КЗпП: працівник не допустив нового порушення трудової дисципліни і проявив себе як сумлінний працівник.".to_string(),
            head: head_signature(&org),
            signatures: [
                executor(ctx, "Виконавець"),
                hr_officer(ctx, &doc.org, doc.date, "Працівник кадрової служби")?,
            ],
        });
        Ok(source(
            REMOVAL_TEMPLATE,
            data,
            data::document_file_name(title, doc),
        ))
    }
}
