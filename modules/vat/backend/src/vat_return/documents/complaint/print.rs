//! The printed copy of «Заява зі скаргою (Д6)»: the form of annex 6 to the VAT return (наказ МФУ
//! № 21 у ред. наказу № 400). It has the reporting period, the payer (рядки 02–04), the statement
//! of п. 201.10 ПКУ, the table with columns 1–9, the number of sheets of the copies, and the
//! signatures of the director and the chief accountant (ст. 9 Закону № 996-XIV). The electronic
//! form is filed with the return as J0215826 / F0215826.

use engine::prelude::*;
use print::data::{self, Col, Table};
use print::format;

use engine::typed::FieldSet;

use super::{COMPLAINT, ComplaintHeader, ROWS_TABLE};

pub const COMPLAINT_FORM: &str = "vat.complaint";

const TEMPLATE: &str = include_str!("../../../../templates/vat_complaint.typ");

pub struct ComplaintForm;

impl PrintForm for ComplaintForm {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(COMPLAINT_FORM, "Заява зі скаргою (Д6)")
            .document(COMPLAINT)
            .default_form()
            .landscape()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal("«Заява зі скаргою» друкується з документа"));
        };
        let org = ctx.organization(&doc.org, doc.date)?;
        let mut t = Table::new(vec![
            Col::center("№"),
            Col::text("Назва документа", 2),
            Col::text("Продавець / покупець", 3),
            Col::center("ІПН"),
            Col::center("Дата"),
            Col::center("Номер"),
            Col::number("Обсяг без ПДВ, грн"),
            Col::number("ПДВ, грн (+/-)"),
            Col::text("Опис помилок / порушення строків", 4),
        ])
        .numbers();
        for (i, r) in doc
            .table_draft(ROWS_TABLE)
            .strict()?
            .into_iter()
            .enumerate()
        {
            let cp = match r.counterparty {
                Some(id) => ctx.repr(&id.id().to_string())?,
                None => String::new(),
            };
            t.row(vec![
                (i + 1).to_string(),
                // saturate: a blank field of a draft prints blank
                r.kind.map(|k| k.label().to_string()).unwrap_or_default(),
                cp,
                // saturate: a blank field of a draft prints blank
                r.ipn.unwrap_or_default(),
                // saturate: a blank field of a draft prints blank
                r.doc_date.map(format::date).unwrap_or_default(),
                // saturate: a blank field of a draft prints blank
                r.doc_number.unwrap_or_default(),
                // saturate: a blank field of a draft prints as zero, as the form shows it
                format::amount(r.base.unwrap_or(Amount::ZERO)),
                // saturate: a blank field of a draft prints as zero, as the form shows it
                format::amount(r.vat.unwrap_or(Amount::ZERO)),
                // saturate: a blank field of a draft prints blank
                r.description.unwrap_or_default(),
            ]);
        }
        let period = Period::of(doc.date);
        let head = vec![
            json!(["02. Звітний (податковий) період", period.label_ua()]),
            json!(["03. Платник", org.full_name.clone()]),
            json!([format!("031. {}", org.code_label), org.code.clone()]),
            json!(["04. ІПН платника ПДВ", org.ipn.clone()]),
            json!([
                "Документ в обліку",
                format!("{} від {}", doc.number, format::date(doc.date))
            ]),
        ];
        let sheets = ComplaintHeader::read_draft(&doc.header)
            .strict()?
            .sheets
            // saturate: a draft without the number of sheets prints 0
            .unwrap_or(0);
        let summary = vec![json!([
            "Копії документів, що засвідчують факт сплати податку або отримання товарів / послуг, аркушів",
            if sheets > 0 {
                sheets.to_string()
            } else {
                String::new()
            }
        ])];
        let frame = data::document_frame(ctx, doc, "Заява зі скаргою (Д6)");
        let data = json!({
            "frame": frame,
            "formRef": [
                "Додаток 6",
                "до податкової декларації з податку на додану вартість",
                "(наказ Міністерства фінансів України від 28 січня 2016 року № 21",
                "у редакції наказу від 09 серпня 2024 року № 400)",
            ],
            "title": "Заява про допущення продавцем товарів / послуг помилок при зазначенні обов'язкових реквізитів податкової накладної та/або порушення продавцем / покупцем граничних строків реєстрації в Єдиному реєстрі податкових накладних податкової накладної та/або розрахунку коригування (Д6)",
            "head": head,
            "statement": "Відповідно до пункту 201.10 статті 201 розділу V Кодексу заявляю про допущення продавцем товарів / послуг помилок при зазначенні обов'язкових реквізитів податкової накладної та/або порушення продавцем / покупцем граничних строків реєстрації в Єдиному реєстрі податкових накладних податкової накладної та/або розрахунку коригування.",
            "rows": t.to_json(),
            "summary": summary,
            "signatures": print::generic::responsible_signatures(&org),
            "note": "Заява подається в електронній формі (J0215826 / F0215826) у складі декларації з ПДВ за звітний період з кваліфікованим електронним підписом; копії документів подаються до контролюючого органу в строки подання декларації (п. 201.10 ПКУ). Цей примірник — друкований вигляд.",
        });
        Ok(PrintSource::new(
            TEMPLATE,
            data,
            data::document_file_name("Заява зі скаргою Д6", doc),
        ))
    }
}
