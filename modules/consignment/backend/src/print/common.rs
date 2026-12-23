//! What the print forms of the module share: the common Typst body (`templates/consignment.typ`,
//! `/consignment.typ`) and its data ([`Form`], and the structure [`FormData`] that the template
//! reads), the items, the contract and the parties as printed, and the cost of the rows of a posted
//! document.
//!
//! Every form is a primary document (ст. 9 ч. 2 Закону № 996-XIV), with its name, number and date,
//! the organization and the counterparty, the contract (number and date), the content and the
//! volume of the operation in units, the positions and the names of the persons responsible on our
//! side (from the card of the organization) and lines to sign for the counterparty.

use engine::core_catalogs::ItemData;
use engine::kinds::{Contract, Counterparty, Item, Warehouse};
use engine::prelude::*;
use engine::typed::{Ref, TypedRow};
use print::data::{self, Frame, Signature, Table};
use print::format;
use serde::Serialize;

/// Shared blocks of the templates of the module.
const CONSIGNMENT_TYP: &str = include_str!("../../templates/consignment.typ");
/// Virtual path the templates import the shared blocks from.
const CONSIGNMENT_TYP_PATH: &str = "/consignment.typ";

/// The document a form prints (the forms of the module print documents only).
pub(crate) fn document<'a>(input: PrintInput<'a>, title: &str) -> Result<&'a Document> {
    match input {
        PrintInput::Document(doc) => Ok(doc),
        // A report, a catalog item is not printed by the forms of the module.
        PrintInput::Report { .. } | PrintInput::CatalogItem(_) => {
            Err(Error::internal(format!("«{title}» друкується з документа")))
        }
    }
}

/// An item as printed: name and unit.
pub(crate) struct ItemText {
    pub name: String,
    pub unit: String,
}

pub(crate) fn item_text(ctx: &PrintCtx<'_>, item: Option<Ref<Item>>) -> Result<ItemText> {
    let Some(id) = item else {
        return Ok(ItemText {
            name: String::new(),
            unit: String::new(),
        });
    };
    let Some(it) = ctx.catalog_item_opt(&id.id())? else {
        return Ok(ItemText {
            name: ctx.repr(&id.id().to_string())?,
            unit: String::new(),
        });
    };
    let unit = match it.data.read(ItemData::F.unit)? {
        Some(u) => ctx.repr(&u.id().to_string())?,
        None => String::new(),
    };
    Ok(ItemText {
        name: it.name,
        unit,
    })
}

/// «Договір комісії № К-15 від 01.03.2026» (the contract by its number and date).
pub(crate) fn contract_text(ctx: &PrintCtx<'_>, contract: Option<Ref<Contract>>) -> Result<String> {
    let Some(id) = contract else {
        return Ok(String::new());
    };
    let Some(c) = ctx.catalog_item_opt(&id.id())? else {
        return ctx.repr(&id.id().to_string());
    };
    // By its number and date (`engine::core_catalogs::contract_caption`).
    engine::core_catalogs::contract_caption_of(&c)
}

/// The name of a warehouse of the header.
pub(crate) fn warehouse_text(
    ctx: &PrintCtx<'_>,
    warehouse: Option<Ref<Warehouse>>,
) -> Result<String> {
    match warehouse {
        Some(w) => ctx.repr(&w.id().to_string()),
        None => Ok(String::new()),
    }
}

/// A document's counterparty with its details (`None` if blank).
pub(crate) fn counterparty(
    ctx: &PrintCtx<'_>,
    doc: &Document,
    counterparty: Option<Ref<Counterparty>>,
) -> Result<Option<Party>> {
    match counterparty {
        Some(cp) => Ok(Some(ctx.party(&cp.id(), doc.date)?)),
        None => Ok(None),
    }
}

/// The cost of each row of a table of a posted document, by its line (`line_no` = row + 1 of the
/// costing requests), taken from the entries that the costing calculator wrote; zero for a draft.
pub(crate) fn costs_by_line(
    ctx: &PrintCtx<'_>,
    doc: &Document,
    rows: usize,
) -> Result<Vec<Amount>> {
    let mut costs = vec![Amount::ZERO; rows];
    if doc.status != DocStatus::Posted {
        return Ok(costs);
    }
    for e in ctx.recorder_entries(&doc.id)? {
        if e.source != engine::stock::COSTING {
            continue;
        }
        if let Some(cost) = usize::try_from(e.line_no - 1)
            // saturate: an entry of the costing before the first line names no row
            .ok()
            .and_then(|i| costs.get_mut(i))
        {
            *cost += e.entry.amount;
        }
    }
    Ok(costs)
}

/// The unit price of a cost (for the «облікова ціна» columns).
pub(crate) fn unit_price(cost: Amount, qty: Qty) -> String {
    match cost.unit_price(qty).filter(|_| qty.is_positive()) {
        Some(p) => format::price(p),
        None => String::new(),
    }
}

/// What a form of the module prints (`consignment-form`): each form fills it, and [`Form::source`]
/// turns it into the data of the template.
#[derive(Default)]
pub(crate) struct Form {
    pub title: String,
    pub subtitle: String,
    pub parties: Vec<(String, Option<Party>)>,
    pub info: Vec<(String, String)>,
    pub sections: Vec<(String, Table)>,
    pub totals: Vec<(String, String)>,
    pub words: String,
    pub words_label: String,
    pub vat_words: String,
    pub signatures: Vec<Signature>,
    pub note: String,
}

/// A section of a form: its title and its table.
#[derive(Serialize)]
struct Section {
    title: String,
    table: Table,
}

/// The data of the shared body (`consignment-form` of `templates/consignment.typ`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FormData<'a> {
    frame: Frame,
    title: String,
    subtitle: Option<String>,
    number: &'a str,
    date: String,
    parties: Vec<(String, Option<Party>)>,
    info: Vec<(String, String)>,
    sections: Vec<Section>,
    totals: Vec<(String, String)>,
    words: String,
    words_label: String,
    vat_words: Option<String>,
    signatures: Vec<Signature>,
    comment: &'a str,
    note: String,
}

impl Form {
    /// Builds the source of a document's form: its frame (the watermark of a draft), number and
    /// date.
    pub fn source(
        self,
        ctx: &PrintCtx<'_>,
        doc: &Document,
        template: &'static str,
    ) -> Result<PrintSource> {
        let sections: Vec<Section> = self
            .sections
            .into_iter()
            .map(|(title, mut table)| {
                table.fit_width(data::PORTRAIT_WIDTH_MM);
                Section { title, table }
            })
            .collect();
        let file_name = data::document_file_name(&self.title, doc);
        let d = FormData {
            frame: Frame::document(ctx, doc, &self.title),
            subtitle: (!self.subtitle.is_empty()).then_some(self.subtitle),
            title: self.title,
            number: &doc.number,
            date: format::date_long(doc.date),
            parties: self.parties,
            info: self.info,
            sections,
            totals: self.totals,
            words: self.words,
            words_label: if self.words_label.is_empty() {
                "Усього на суму".to_string()
            } else {
                self.words_label
            },
            vat_words: (!self.vat_words.is_empty()).then_some(self.vat_words),
            signatures: self.signatures,
            comment: &doc.comment,
            note: self.note,
        };
        Ok(data::source(template, &d, file_name)?.with_file(CONSIGNMENT_TYP_PATH, CONSIGNMENT_TYP))
    }
}

/// The signature of our side: the head of the organization (position and name from its card).
pub(crate) fn our_signature(role: &str, org: &Party) -> Signature {
    Signature::head(role, org)
}

/// The counterparty's signature: blank lines «посада, підпис, прізвище».
pub(crate) fn their_signature(role: &str) -> Signature {
    Signature::new(role, "", &engine::kernel::SignatoryName::BLANK)
}
