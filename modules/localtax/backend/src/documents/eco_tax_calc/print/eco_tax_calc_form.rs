//! «Розрахунок екологічного податку» — the print form of `localtax.eco_tax_calc`: a primary
//! document with the mandatory details of ст. 9 Закону № 996-XIV (назва, дата, підприємство, зміст
//! і обсяг операції з одиницями виміру, посади й підписи відповідальних осіб) and the entries of
//! the document.

use engine::prelude::*;
use engine::typed::{FieldSet, Ref};
use print::data::{self, Col, Frame, Table};
use print::{format, words};

use crate::documents::eco_tax_calc::{ECO_DOC, EcoTaxHeader, EcoTaxTables, EcoTaxTotals};
use crate::model::catalogs::{EmissionSource, EmissionSourceData};
use crate::print::common::{CalcFormData, TEMPLATE, entries, quarter_text, signatures};

pub const ECO_FORM: &str = "localtax.eco_tax_calc_form";

pub struct EcoForm;

impl PrintForm for EcoForm {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(ECO_FORM, "Розрахунок екологічного податку")
            .document(ECO_DOC)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal("розрахунок друкується з документа"));
        };
        let title = "Розрахунок екологічного податку";
        let org = ctx.organization(&doc.org, doc.date)?;
        let h = EcoTaxHeader::read_draft(&doc.header).strict()?;
        let source = match h.source.map(|r: Ref<EmissionSource>| r.id()) {
            Some(id) => ctx.catalog_item(&id)?,
            None => {
                return Err(Error::field(
                    EcoTaxHeader::F.source.name(),
                    "Не вказано стаціонарне джерело",
                ));
            }
        };
        let card = source.data_draft::<EmissionSourceData>().strict()?;
        let mut t = Table::new(vec![
            Col::center("№"),
            Col::center("Код речовини"),
            Col::text("Забруднююча речовина", 2),
            Col::number("Обсяг викидів, т"),
            Col::number("Ставка, грн/т"),
            Col::number("Сума податку, грн"),
        ])
        .numbers();
        let mut notes = Vec::new();
        let lines = doc.table_draft(EcoTaxTables::F.emissions).strict()?;
        for (i, row) in lines.iter().enumerate() {
            let (code, name) = match row.pollutant {
                Some(p) => {
                    let item = ctx.catalog_item(&p.id())?;
                    (item.code, item.name)
                }
                None => (String::new(), String::new()),
            };
            // saturate: a blank field of a draft prints as zero, as the form shows it
            let amount = row.amount.unwrap_or_default();
            t.row(vec![
                (i + 1).to_string(),
                code,
                name.clone(),
                // saturate: a blank field of a draft prints as zero, as the form shows it
                format::decimal(row.volume.unwrap_or_default().value().decimal(), 0, 6),
                row.rate
                    .map(|r| format::decimal(r.value().decimal(), 2, 2))
                    // saturate: a blank field of a draft prints as zero, as the form shows it
                    .unwrap_or_default(),
                format::amount(amount),
            ]);
            if amount.is_zero() {
                notes.push(format!(
                    "Рядок {}: «{name}» — не оподатковується (викиди двоокису вуглецю не більше 500 т за рік, п. 240.7, 242.4 ПКУ)",
                    i + 1
                ));
            }
        }
        // Discharges, waste and sources of ionizing radiation go into rows of the same table; a
        // blank field of a draft prints blank.
        let mut n = lines.len();
        for row in doc.table_draft(EcoTaxTables::F.discharges).strict()? {
            n += 1;
            let (code, name) = item_of(ctx, row.pollutant.map(|p| p.id()))?;
            t.row(vec![
                n.to_string(),
                code,
                format!(
                    "Скид: {name} (Кос {})",
                    blank(row.pond_coefficient, |k| format::decimal(k.decimal(), 0, 2))
                ),
                blank(row.volume, |v| format::decimal(v.value().decimal(), 0, 6)),
                blank(row.rate, |r| format::decimal(r.value().decimal(), 2, 3)),
                blank(row.amount, format::amount),
            ]);
        }
        for row in doc.table_draft(EcoTaxTables::F.waste_placement).strict()? {
            n += 1;
            let (code, name) = item_of(ctx, row.waste_kind.map(|k| k.id()))?;
            t.row(vec![
                n.to_string(),
                code,
                format!(
                    "Відходи: {name} (Кт × Ко {})",
                    blank(row.place_coefficient, |k| format::decimal(
                        k.decimal(),
                        0,
                        2
                    ))
                ),
                blank(row.quantity, |q| format::decimal(q.decimal(), 0, 6)),
                blank(row.rate, |r| format::decimal(r.decimal(), 2, 2)),
                blank(row.amount, format::amount),
            ]);
        }
        for row in doc
            .table_draft(EcoTaxTables::F.radiation_sources)
            .strict()?
        {
            n += 1;
            t.row(vec![
                n.to_string(),
                String::new(),
                format!(
                    "Джерело іонізуючого випромінювання: {}, придбано {} (п. 249.7 ПКУ)",
                    blank(row.name, |n| n),
                    blank(row.acquired_on, format::date)
                ),
                blank(row.cost_without_vat, format::amount),
                String::new(),
                blank(row.amount, format::amount),
            ]);
        }
        t.fit_width(data::PORTRAIT_WIDTH_MM);
        let total = EcoTaxTotals::read_draft(&doc.totals)
            .strict()?
            .total
            // saturate: a blank field of a draft prints as zero, as the form shows it
            .unwrap_or_default();
        let data = CalcFormData {
            frame: Frame::document(ctx, doc, title),
            org,
            title,
            number: doc.number.clone(),
            date: format::date_long(doc.date),
            subtitle: format!("{} (ПКУ ст. 243–249; форма J0320106)", quarter_text(doc)),
            info: vec![
                ["Стаціонарне джерело".into(), source.name.clone()],
                // saturate: a blank text field of a draft prints blank, to be filled in by hand
                ["Дозвіл на викиди".into(), card.permit.unwrap_or_default()],
                [
                    "Код АТО за КАТОТТГ".into(),
                    // saturate: a blank text field of a draft prints blank, to be filled in by hand
                    card.katottg.map(|k| k.to_string()).unwrap_or_default(),
                ],
            ],
            lines: t.to_json(),
            totals: vec![["Усього податку".into(), format::amount(total)]],
            words: words::words_uah(total),
            notes,
            entries: entries(ctx, doc)?,
            signatures: signatures(ctx, doc)?,
        };
        data::source(TEMPLATE, &data, data::document_file_name(title, doc))
    }
}

/// A field of a draft row as text: blank when it is not filled.
fn blank<T>(v: Option<T>, show: impl FnOnce(T) -> String) -> String {
    match v {
        Some(x) => show(x),
        None => String::new(),
    }
}

/// The code and the name of a catalog item of a row (blank without one).
fn item_of(ctx: &PrintCtx<'_>, id: Option<Id>) -> Result<(String, String)> {
    Ok(match id {
        Some(id) => {
            let item = ctx.catalog_item(&id)?;
            (item.code, item.name)
        }
        None => (String::new(), String::new()),
    })
}
