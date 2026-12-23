//! «Звіт виробництва за зміну / Накладна на передачу готової продукції на склад» is the default
//! form of `production.output`: the division, the shift and the receiving warehouse; the products
//! with their codes, units, quantities, accounting (planned) price and amount; the works and
//! services; the materials written off by the norms (backflush) and the returnable waste; and the
//! signatures «Здав (майстер)», «Прийняв (комірник)», «Контролер ВТК».
//!
//! A product without a planned cost is received at a zero amount until the closing. The form does
//! not print that zero as the value of the operation (Art. 9 of Law 996-XIV: the measures of the
//! operation must be true). Before the closing, the price and the amount say that the closing makes
//! the valuation; after it, they show the actual cost of the document's batch (its receipt in
//! `stock` with the corrections of the closing).

use std::collections::BTreeMap;

use engine::kinds::{Item, Warehouse};
use engine::prelude::*;
use engine::stock::register::StockRecord;
use engine::typed::{AnyDocRef, FieldSet, Ref, RegisterRecord};
use kernel::Exact;
use print::data::{self, Col, Frame, Signature, Table};
use print::{format, words};
use serde::Serialize;

use crate::documents::PRODUCTION_OUTPUT;
use crate::documents::production_output::{
    MATERIALS, PRODUCTS, ProductLineDraft, ProductionOutputHeader, SERVICES, WASTE,
};
use crate::domain::calc::allocate;
use crate::print::common::{document, item_text, name, person_sign};

pub const PRODUCTION_REPORT_FORM: &str = "production.report_form";
const TITLE: &str = "Звіт виробництва за зміну (накладна на передачу продукції на склад)";
const TEMPLATE: &str = include_str!("../../../../templates/production_report.typ");

/// The data of the form (`templates/production_report.typ`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReportFormData<'a> {
    frame: Frame,
    title: &'a str,
    number: &'a str,
    date: String,
    org: Party,
    info: Vec<(&'a str, String)>,
    /// `None` if there are no rows; the section is then not printed.
    products: Option<Table>,
    /// `None` if there are no rows; the section is then not printed.
    services: Option<Table>,
    /// `None` if there are no rows; the section is then not printed.
    materials: Option<Table>,
    /// `None` if there are no rows; the section is then not printed.
    waste: Option<Table>,
    totals: [(&'a str, String); 1],
    words: Option<String>,
    note: String,
    signatures: [Signature; 3],
}

pub struct ProductionReportForm;

impl PrintForm for ProductionReportForm {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(PRODUCTION_REPORT_FORM, "Звіт виробництва за зміну")
            .document(PRODUCTION_OUTPUT)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = document(input, TITLE)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let h = ProductionOutputHeader::read_draft(&doc.header).strict()?;
        let product_rows = doc.table_draft(PRODUCTS).strict()?;
        let service_rows = doc.table_draft(SERVICES).strict()?;
        let material_rows = doc.table_draft(MATERIALS).strict()?;
        let waste_rows = doc.table_draft(WASTE).strict()?;
        let mut products = Table::new(vec![
            Col::center("№"),
            Col::text("Найменування продукції", 2),
            Col::center("Код"),
            Col::center("Од. вим."),
            Col::number("Кількість"),
            Col::number("Облікова ціна"),
            Col::number("Сума, грн"),
        ])
        .numbers();
        let mut total = Amount::ZERO;
        let actual = actual_of_unplanned(ctx, doc, &product_rows, h.warehouse)?;
        let (mut at_actual, mut pending) = (false, false);
        for (i, row) in product_rows.iter().enumerate() {
            let it = item_text(ctx, row.item)?;
            // saturate: a blank field of a draft prints as zero, as the form shows it
            let qty = row.qty.unwrap_or(Qty::ZERO);
            let mut title = it.name;
            if row.by_product == Some(true) {
                title = format!("{title} (супутня продукція)");
            }
            let (price, amount) = match actual.get(&i) {
                Some(Some(a)) => {
                    at_actual = true;
                    total += *a;
                    // saturate: a zero quantity prints no price
                    let unit = a.unit_price(qty).unwrap_or(Price::ZERO);
                    (
                        format!("{} (фактична)", format::price(unit)),
                        format::amount(*a),
                    )
                }
                Some(None) => {
                    pending = true;
                    (
                        "за фактичною".to_string(),
                        "під час закриття місяця".to_string(),
                    )
                }
                None => {
                    // saturate: a blank field of a draft prints as zero, as the form shows it
                    let a = row.planned_amount.unwrap_or(Amount::ZERO);
                    total += a;
                    (
                        // saturate: a blank field of a draft prints as zero, as the form shows it
                        format::price(row.planned_price.unwrap_or(Price::ZERO)),
                        format::amount(a),
                    )
                }
            };
            products.row(vec![
                (i + 1).to_string(),
                title,
                it.code,
                it.unit,
                format::qty(qty),
                price,
                amount,
            ]);
        }
        let mut note = String::from(
            "Продукцію оцінено за обліковою (плановою) собівартістю; коригування до фактичної собівартості здійснюється під час закриття місяця (НП(С)БО 9 п. 21)",
        );
        if at_actual {
            note.push_str(". Продукцію без планової собівартості оцінено за фактичною собівартістю за даними закриття місяця");
        }
        if pending {
            note.push_str(". Продукцію без планової собівартості прийнято в кількості; її фактична собівартість визначається під час закриття місяця");
        }
        let (totals, words) = if pending && total.is_zero() {
            (
                [("Сума", "визначається під час закриття місяця".to_string())],
                None,
            )
        } else if pending {
            (
                [(
                    "Усього без продукції, що оцінюється під час закриття місяця",
                    format::amount(total),
                )],
                None,
            )
        } else {
            (
                [("Усього", format::amount(total))],
                Some(words::words_uah(total)),
            )
        };
        products.fit_width(data::PORTRAIT_WIDTH_MM);
        let mut services = Table::new(vec![
            Col::center("№"),
            Col::text("Роботи, послуги", 2),
            Col::center("Код"),
            Col::center("Од. вим."),
            Col::number("Кількість"),
        ]);
        for (i, row) in service_rows.iter().enumerate() {
            let it = item_text(ctx, row.item)?;
            services.row(vec![
                (i + 1).to_string(),
                it.name,
                it.code,
                it.unit,
                // saturate: a blank field of a draft prints as zero, as the form shows it
                format::qty(row.qty.unwrap_or(Qty::ZERO)),
            ]);
        }
        services.fit_width(data::PORTRAIT_WIDTH_MM);
        let mut materials = Table::new(vec![
            Col::center("№"),
            Col::text("Матеріал", 2),
            Col::center("Од. вим."),
            Col::number("Кількість"),
            Col::number("Сума, грн"),
            Col::text("На продукт", 1),
        ]);
        for (i, row) in material_rows.iter().enumerate() {
            let it = item_text(ctx, row.item)?;
            // The cost column of the type: a posted document is read with the cost of its entries
            // in the rows, a draft with the estimate of its fill.
            // saturate: a blank field of a draft prints as zero, as the form shows it
            let amount = row.amount_estimate.unwrap_or(Amount::ZERO);
            materials.row(vec![
                (i + 1).to_string(),
                it.name,
                it.unit,
                // saturate: a blank field of a draft prints as zero, as the form shows it
                format::qty(row.qty.unwrap_or(Qty::ZERO)),
                format::amount(amount),
                name(ctx, row.product)?,
            ]);
        }
        materials.fit_width(data::PORTRAIT_WIDTH_MM);
        let mut waste = Table::new(vec![
            Col::center("№"),
            Col::text("Зворотні відходи", 2),
            Col::center("Од. вим."),
            Col::number("Кількість"),
            Col::number("Ціна можливого використання"),
            Col::number("Сума, грн"),
        ]);
        for (i, row) in waste_rows.iter().enumerate() {
            let it = item_text(ctx, row.item)?;
            waste.row(vec![
                (i + 1).to_string(),
                it.name,
                it.unit,
                // saturate: a blank field of a draft prints as zero, as the form shows it
                format::qty(row.qty.unwrap_or(Qty::ZERO)),
                // saturate: a blank field of a draft prints as zero, as the form shows it
                format::price(row.price.unwrap_or(Price::ZERO)),
                // saturate: a blank field of a draft prints as zero, as the form shows it
                format::amount(row.amount.unwrap_or(Amount::ZERO)),
            ]);
        }
        waste.fit_width(data::PORTRAIT_WIDTH_MM);
        // saturate: a blank text field of a draft prints blank, to be filled in by hand
        let text = |v: &Option<String>| v.clone().unwrap_or_default();
        let data = ReportFormData {
            frame: Frame::document(ctx, doc, "Звіт виробництва за зміну"),
            title: TITLE,
            number: &doc.number,
            date: format::date_long(doc.date),
            org,
            info: vec![
                ("Підрозділ-виробник", name(ctx, h.division)?),
                ("Зміна", text(&h.shift)),
                ("Склад-одержувач", name(ctx, h.warehouse)?),
                (
                    "Виробниче замовлення",
                    match h.order {
                        // saturate: a document without a title (deleted) shows blank
                        Some(o) => ctx.document_title(&o.id())?.unwrap_or_default(),
                        None => String::new(),
                    },
                ),
                ("Підстава", doc.comment.clone()),
            ],
            products: (!product_rows.is_empty()).then_some(products),
            services: (!service_rows.is_empty()).then_some(services),
            materials: (!material_rows.is_empty()).then_some(materials),
            waste: (!waste_rows.is_empty()).then_some(waste),
            totals,
            words,
            note,
            signatures: [
                person_sign(ctx, "Здав", "Майстер", h.master, doc.date)?,
                person_sign(ctx, "Прийняв", "Комірник", h.storekeeper, doc.date)?,
                person_sign(ctx, "Контролер ВТК", "", h.inspector, doc.date)?,
            ],
        };
        data::source(
            TEMPLATE,
            &data,
            data::document_file_name("Звіт виробництва", doc),
        )
    }
}

/// A product in a warehouse: the key of a receipt of the document in `stock`.
type StockKey = (Ref<Item>, Ref<Warehouse>);

/// The valuation, by row index, of the product rows received without a planned cost (not
/// by-products): the actual cost of the row once the closing has corrected the document's batch in
/// `stock`, `None` before that. An item's batch is split between its rows by quantity.
fn actual_of_unplanned(
    ctx: &PrintCtx<'_>,
    doc: &Document,
    products: &[ProductLineDraft],
    warehouse: Option<Ref<Warehouse>>,
) -> Result<BTreeMap<usize, Option<Amount>>> {
    let mut rows: BTreeMap<StockKey, Vec<(usize, Qty)>> = BTreeMap::new();
    let mut out = BTreeMap::new();
    for (i, row) in products.iter().enumerate() {
        if row.by_product == Some(true) || !row.planned_price.is_none_or(|v| v.is_zero()) {
            continue;
        }
        let (Some(item), Some(wh)) = (row.item, warehouse) else {
            continue;
        };
        out.insert(i, None);
        rows.entry((item, wh))
            .or_default()
            // saturate: a blank field of a draft prints as zero, as the form shows it
            .push((i, row.qty.unwrap_or(Qty::ZERO)));
    }
    if doc.status != DocStatus::Posted {
        return Ok(out);
    }
    let f = StockRecord::F;
    for ((item, wh), lines) in rows {
        let mut amount = Amount::ZERO;
        let mut corrected = false;
        for m in ctx.movements(
            &MovementQuery::new(StockRecord::CODE, doc.org).filter(
                DimFilter::new()
                    .dim(f.item, &item)
                    .dim(f.warehouse, &wh)
                    .dim(f.batch, &AnyDocRef(doc.id)),
            ),
        )? {
            if m.sign > 0 {
                amount += StockRecord::from_reg_row(&m.row)?.amount;
                corrected |= m.recorder_id != doc.id;
            }
        }
        if !corrected {
            continue;
        }
        let weights: Vec<Exact> = lines.iter().map(|(_, q)| Exact::from(*q)).collect();
        let parts = allocate(amount, &weights).unwrap_or_else(|_| vec![Amount::ZERO; lines.len()]);
        for ((i, _), a) in lines.iter().zip(parts) {
            out.insert(*i, Some(a));
        }
    }
    Ok(out)
}
