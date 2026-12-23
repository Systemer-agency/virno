//! «Розподіл рядків» (`split_appendix`): the appendix of a document with rows split by «Розподілити
//! рядок». The shares or base values and the name of the measure are document data, so by design
//! they are printed with the document or in an accounting note. For every split row the appendix
//! lists its parts: their places, the share or base value of each and their parts of the row's
//! amount «Сума» (Закон № 996-XIV ст. 9 ч. 2: the content and the volume of the operation). The
//! engine supplies the texts (`engine::analytics::split::appendix`) and the form only lays them
//! out; `App::build` offers it for every document type whose rows can be split.

use engine::analytics::split::AppendixRow;
use engine::prelude::*;
use kernel::SignatoryName;
use serde::Serialize;

use crate::data::{self, Col, Frame, Signature, Table};
use crate::format;

/// The code of the print form: `App::build` offers it for every type with a split table
/// ([`PrintFormMeta::split_documents`]).
pub const SPLIT_APPENDIX: &str = "split_appendix";

const SPLIT_APPENDIX_TYP: &str = include_str!("../typ/split_appendix.typ");

const TITLE: &str = "Розподіл рядків";

/// A split row of the appendix: its heading, the kind of its shares, its parts.
#[derive(Serialize)]
struct RowBlock {
    heading: String,
    basis: String,
    table: Table,
}

/// The data of `split_appendix.typ`.
#[derive(Serialize)]
struct SplitAppendixData<'a> {
    frame: Frame,
    title: &'a str,
    number: &'a str,
    date: String,
    org: &'a Party,
    document: String,
    rows: Vec<RowBlock>,
    signatures: Vec<Signature>,
}

/// Builds the block of one split row. `currency` is the unit of the rows' amounts «Сума»: the
/// document currency (Закон № 996-XIV ст. 9 ч. 2: the measure of the operation).
fn row_block(r: &AppendixRow, currency: &str) -> RowBlock {
    let amount = r.amount.map(format::amount);
    let heading = match (&amount, r.item.is_empty()) {
        (Some(a), false) => format!("{}, рядок {}: {} — {a}", r.table, r.row, r.item),
        (Some(a), true) => format!("{}, рядок {} — {a}", r.table, r.row),
        (None, false) => format!("{}, рядок {}: {}", r.table, r.row, r.item),
        (None, true) => format!("{}, рядок {}", r.table, r.row),
    };
    let basis = match &r.measure {
        Some(m) => format!("за базою поділу, вимірник — {m}"),
        None => r.share.to_lowercase(),
    };
    let mut t = Table::new(vec![
        Col::center("№"),
        Col::text("Рахунок, аналітика частини", 4),
        Col::number(&r.share),
        Col::number(&format!("Сума, {currency}")),
    ])
    .size(80);
    for (i, p) in r.parts.iter().enumerate() {
        t.row(vec![
            (i + 1).to_string(),
            p.place.clone(),
            format::decimal(p.value(), 0, 4),
            // saturate: a row without its amount «Сума» prints an empty cell
            p.amount.map(format::amount).unwrap_or_default(),
        ]);
    }
    if let Some(a) = amount {
        t.bold_row(vec![String::new(), "Разом".to_string(), String::new(), a]);
    }
    RowBlock {
        heading,
        basis,
        table: t,
    }
}

/// «Розподіл рядків» of a document with split rows.
pub struct SplitAppendix;

impl PrintForm for SplitAppendix {
    /// No targets of its own: `App::build` adds every document type with a split table.
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(SPLIT_APPENDIX, TITLE).split_documents()
    }

    /// A document with no split rows has nothing to append.
    fn applies(&self, ctx: &PrintCtx<'_>, doc: &Document) -> Result<bool> {
        Ok(!engine::analytics::split::appendix(ctx, doc)?.is_empty())
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal(format!(
                "друкована форма «{SPLIT_APPENDIX}» друкує лише документи"
            )));
        };
        let label = ctx
            .app()
            .document_meta(&doc.doc_type)
            .map(|m| m.label.clone())
            // saturate: a document type without metadata has an empty label
            .unwrap_or_default();
        let org = ctx.organization(&doc.org, doc.date)?;
        let rows = engine::analytics::split::appendix(ctx, doc)?;
        // The amounts «Сума» of the rows are in the document currency, as the totals of the generic
        // form.
        let currency = match crate::generic::document_currency(ctx, doc)?.as_str() {
            "UAH" => "грн".to_string(),
            code => code.to_string(),
        };
        let data = SplitAppendixData {
            frame: Frame::document(ctx, doc, TITLE),
            title: TITLE,
            number: &doc.number,
            date: format::date_long(doc.date),
            org: &org,
            document: format!("{label} № {} від {}", doc.number, format::date(doc.date)),
            rows: rows.iter().map(|r| row_block(r, &currency)).collect(),
            signatures: vec![
                Signature::new("Склав", "Бухгалтер", &SignatoryName::BLANK),
                Signature::accountant("Перевірив", &org),
            ],
        };
        data::source(
            SPLIT_APPENDIX_TYP,
            &data,
            data::document_file_name(TITLE, doc),
        )
    }
}
