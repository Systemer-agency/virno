//! «Акт приймання-передачі продукції з переробки та звіт про використання давальницької сировини»
//! (`consignment.processing_receipt_act`), the print form of «Надходження з переробки»: the
//! customer and the processor, the contract, the number and the date of the processor's report, the
//! products, the materials used with their cost, the returnable waste, the processor's services
//! with VAT, «Передав (переробник)» / «Прийняв (замовник)» (ЦКУ ст. 840 ч. 1; ст. 9 Закону
//! № 996-XIV).

use engine::prelude::*;
use engine::typed::{Kind, TypedRow};
use print::data::{Col, Table};
use print::{format, words};

use crate::documents::codes::ProcessingReceipt;
use crate::documents::processing_receipt::{
    MaterialLine, ProcessingReceiptHeader, ProcessingReceiptTables, ProcessingReceiptTotals,
    ProductLine, ServiceLine, WasteLine, line_or_first,
};
use crate::print::common::{
    Form, contract_text, costs_by_line, counterparty, document, item_text, our_signature,
    their_signature, warehouse_text,
};

/// Code of the form.
pub const PROCESSING_RECEIPT_ACT: &str = "consignment.processing_receipt_act";

const TITLE: &str =
    "Акт приймання-передачі продукції з переробки та звіт про використання давальницької сировини";
const TEMPLATE: &str = include_str!("../../../../templates/processing_receipt_act.typ");

fn table(cols: &[&str]) -> Table {
    let mut c = vec![
        Col::center("№"),
        Col::text("Найменування", 1),
        Col::center("Од. вим."),
    ];
    for t in cols {
        c.push(Col::number(t));
    }
    Table::new(c)
}

/// «Акт приймання-передачі продукції з переробки…».
pub struct ProcessingReceiptAct;

impl PrintForm for ProcessingReceiptAct {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(PROCESSING_RECEIPT_ACT, TITLE)
            .document(ProcessingReceipt::CODE)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = document(input, TITLE)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let h = ProcessingReceiptHeader::F;
        let t = ProcessingReceiptTables::F;
        let (p, m, s, w) = (
            ProductLine::F,
            MaterialLine::F,
            ServiceLine::F,
            WasteLine::F,
        );
        let mut products = table(&["Кількість"]);
        for (i, r) in doc.rows(t.products.name()).iter().enumerate() {
            let it = item_text(ctx, r.read(p.item)?)?;
            products.row(vec![
                (i + 1).to_string(),
                it.name,
                it.unit,
                // saturate: a blank field of a draft prints as zero, as the form shows it
                format::qty(r.read(p.qty)?.unwrap_or_default()),
            ]);
        }
        let materials_rows = doc.rows(t.materials.name());
        let costs = costs_by_line(ctx, doc, materials_rows.len())?;
        let mut materials = table(&["Кількість", "Рядок продукції", "Собівартість, грн"]);
        let mut materials_total = Amount::ZERO;
        for (i, (r, cost)) in materials_rows.iter().zip(costs).enumerate() {
            let it = item_text(ctx, r.read(m.item)?)?;
            materials_total += cost;
            materials.row(vec![
                (i + 1).to_string(),
                it.name,
                it.unit,
                // saturate: a blank field of a draft prints as zero, as the form shows it
                format::qty(r.read(m.qty)?.unwrap_or_default()),
                line_or_first(r.read(m.product_line)?).to_string(),
                format::amount(cost),
            ]);
        }
        let mut sections = vec![
            ("Отримана продукція".to_string(), products),
            ("Витрачена давальницька сировина".to_string(), materials),
        ];
        if !doc.rows(t.waste.name()).is_empty() {
            let mut waste = table(&["Кількість", "Ціна, грн", "Сума, грн"]);
            for (i, r) in doc.rows(t.waste.name()).iter().enumerate() {
                let it = item_text(ctx, r.read(w.item)?)?;
                waste.row(vec![
                    (i + 1).to_string(),
                    it.name,
                    it.unit,
                    // saturate: a blank field of a draft prints as zero, as the form shows it
                    format::qty(r.read(w.qty)?.unwrap_or_default()),
                    // saturate: a blank field of a draft prints as zero, as the form shows it
                    format::price(r.read(w.price)?.unwrap_or_default()),
                    // saturate: a blank field of a draft prints as zero, as the form shows it
                    format::amount(r.read(w.amount)?.unwrap_or_default()),
                ]);
            }
            sections.push(("Повернені зворотні відходи".to_string(), waste));
        }
        let mut services = table(&["Кількість", "Ціна, грн", "Сума, грн", "ПДВ, грн"]);
        for (i, r) in doc.rows(t.services.name()).iter().enumerate() {
            let it = item_text(ctx, r.read(s.item)?)?;
            services.row(vec![
                (i + 1).to_string(),
                it.name,
                it.unit,
                // saturate: a blank field of a draft prints as zero, as the form shows it
                format::qty(r.read(s.qty)?.unwrap_or_default()),
                // saturate: a blank field of a draft prints as zero, as the form shows it
                format::price(r.read(s.price)?.unwrap_or_default()),
                // saturate: a blank field of a draft prints as zero, as the form shows it
                format::amount(r.read(s.amount)?.unwrap_or_default()),
                // saturate: a blank field of a draft prints as zero, as the form shows it
                format::amount(r.read(s.vat_amount)?.unwrap_or_default()),
            ]);
        }
        sections.push(("Послуги переробника".to_string(), services));
        let totals = ProcessingReceiptTotals::F;
        // saturate: a blank field of a draft prints as zero, as the form shows it
        let total = doc.totals.read(totals.total)?.unwrap_or_default();
        // saturate: a blank field of a draft prints as zero, as the form shows it
        let vat = doc.totals.read(totals.vat)?.unwrap_or_default();
        let report = {
            let number = doc
                .header
                .read(h.processor_report_number)?
                // saturate: a blank text field of a draft prints blank, to be filled in by hand
                .unwrap_or_default();
            match (number.trim(), doc.header.read(h.processor_report_date)?) {
                ("", None) => String::new(),
                (n, Some(d)) if !n.is_empty() => format!("№ {n} від {}", format::date(d)),
                (n, None) => format!("№ {n}"),
                (_, Some(d)) => format!("від {}", format::date(d)),
            }
        };
        let form = Form {
            title: TITLE.into(),
            parties: vec![
                ("Замовник".into(), Some(org.clone())),
                (
                    "Переробник".into(),
                    counterparty(ctx, doc, doc.header.read(h.counterparty)?)?,
                ),
            ],
            info: vec![
                (
                    "Договір переробки".into(),
                    contract_text(ctx, doc.header.read(h.contract)?)?,
                ),
                ("Звіт переробника".into(), report),
                (
                    "Склад".into(),
                    warehouse_text(ctx, doc.header.read(h.warehouse)?)?,
                ),
            ],
            sections,
            totals: vec![
                (
                    "Сировина за собівартістю".into(),
                    format::amount(materials_total),
                ),
                (
                    "Вартість послуг переробки з ПДВ".into(),
                    format::amount(total),
                ),
                ("у т. ч. ПДВ".into(), format::amount(vat)),
            ],
            words: words::words_uah(total),
            words_label: "Вартість послуг переробки".into(),
            signatures: vec![
                their_signature("Передав (переробник)"),
                our_signature("Прийняв (замовник)", &org),
            ],
            ..Default::default()
        };
        form.source(ctx, doc, TEMPLATE)
    }
}
