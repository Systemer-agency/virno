//! The example of the print guide, compiled and tested: a module form for a test
//! document type, from the Rust data to the PDF. Keep the guide and this file in sync.

use engine::prelude::*;
use engine::testing::{FnDocument, TestApp};
use pretty_assertions::assert_eq;
use print::PrintModule;
use print::data::{self, Col, Table};
use print::testing::{assert_text, document_source, render_document};
use print::{format, words};

// ---- the module side ------------------------------------------------------------------------

/// In a module: `const TEMPLATE: &str = include_str!("../../templates/works_act.typ");`
const TEMPLATE: &str = r#"
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#doc-title(d.title, number: d.number, date: d.date)
#parties(("Виконавець", d.contractor), ("Замовник", d.customer))
#data-table(d.lines)
#keep({
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  amount-words(d.words, vat: d.vatWords)
  signatures(d.signatures)
})
"#;

pub struct WorksAct;

impl PrintForm for WorksAct {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new("works_act", "Акт виконаних робіт")
            .document("test_works")
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal("акт друкується з документа"));
        };
        let title = "Акт виконаних робіт";
        let contractor = ctx.organization(&doc.org, doc.date)?;
        let customer = ctx.party(&doc.header.req_id("counterparty", "Замовник")?, doc.date)?;
        let mut lines = Table::new(vec![
            Col::center("№"),
            Col::text("Найменування робіт", 1),
            Col::number("Кількість"),
            Col::number("Ціна"),
            Col::number("Сума"),
        ]);
        let mut total = Amount::ZERO;
        for (i, row) in doc.rows("works").iter().enumerate() {
            let amount = row.get_amount("amount")?;
            total += amount;
            lines.row(vec![
                (i + 1).to_string(),
                row.text_of("name", "Найменування робіт")?,
                format::qty(row.get_qty("qty")?),
                format::price(row.get_price("price")?),
                format::amount(amount),
            ]);
        }
        lines.fit_width(data::PORTRAIT_WIDTH_MM);
        let data = json!({
            "frame": data::document_frame(ctx, doc, title),
            "title": title,
            "number": doc.number,
            "date": format::date_long(doc.date),
            "contractor": contractor,
            "customer": customer,
            "lines": lines.to_json(),
            "totals": [["Усього", format::amount(total)]],
            "words": words::words_uah(total),
            "vatWords": "без ПДВ",
            "signatures": [
                data::signature("Від виконавця", "Директор", &contractor.director_name),
                data::signature("Від замовника", "", &kernel::SignatoryName::BLANK),
            ],
        });
        Ok(PrintSource::new(
            TEMPLATE,
            data,
            data::document_file_name(title, doc),
        ))
    }
}

// ---- a test document type and the tests -------------------------------------------------------

fn works_type() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::new("test_works", "Роботи", "Роботи", "test")
            .number_prefix("АВР-")
            .not_postable()
            .field(FieldMeta::reference("counterparty", "Замовник", "counterparty").required())
            .table(TableMeta::new(
                "works",
                "Роботи",
                vec![
                    FieldMeta::string("name", "Найменування"),
                    FieldMeta::qty("qty", "Кількість"),
                    FieldMeta::price("price", "Ціна"),
                    FieldMeta::amount("amount", "Сума"),
                ],
            )),
        |_, _| Ok(MovementSet::new()),
    )
    .with_recalc(|_ctx, doc| {
        for row in doc.rows_mut("works") {
            let sum = row.get_price("price")? * row.get_qty("qty")?;
            row.put("amount", sum);
        }
        Ok(())
    })
}

#[test]
fn the_guide_example_prints() {
    let mut t = TestApp::builder()
        .platform(PrintModule)
        .configure(|app| {
            app.document(works_type());
            app.print_form(WorksAct);
        })
        .build();
    let org = t.catalog(
        "organization",
        "ТОВ «Майстер»",
        json!({"edrpou": "12345678", "director": "Сидоренко Олена Петрівна"}),
    );
    let customer = t.counterparty("ТОВ «Замовник»");
    let doc = t.doc_json(
        "test_works",
        org,
        "2026-04-30",
        json!({"counterparty": customer}),
        json!({"works": [
            {"name": "Монтаж стелажів", "qty": "3", "price": "1500"},
            {"name": "Налаштування обладнання", "qty": "1.5", "price": "800"},
        ]}),
    );
    let saved = t.save_doc(doc, false);
    let id = Id::parse(saved["id"].as_str().unwrap()).unwrap();

    // data: 3 × 1 500.00 = 4 500.00; 1.5 × 800.00 = 1 200.00; total 5 700.00
    let src = document_source(&t, id, None);
    assert_eq!(
        src.file_name,
        "Акт виконаних робіт АВР-000001 від 30.04.2026.pdf"
    );
    assert_eq!(
        src.data["lines"]["rows"][1],
        json!(["2", "Налаштування обладнання", "1,5", "800,00", "1 200,00"])
    );
    assert_eq!(src.data["totals"], json!([["Усього", "5 700,00"]]));
    assert_eq!(src.data["words"], "П'ять тисяч сімсот гривень 00 копійок");
    // A document type that is never posted has no watermark.
    assert_eq!(src.data["frame"]["watermark"], Value::Null);

    // render
    let form = render_document(&t, id, None);
    assert_eq!(form.pages, 1);
    assert_text(
        &form.text,
        &[
            "Акт виконаних робіт № АВР-000001 від 30 квітня 2026 р.",
            "Виконавець:",
            "Монтаж стелажів",
            "Усього:",
            "5 700,00",
            "П'ять тисяч сімсот гривень 00 копійок",
            "Олена СИДОРЕНКО",
        ],
    );
}
