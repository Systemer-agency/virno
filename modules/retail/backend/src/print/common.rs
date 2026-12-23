//! Helpers shared by several print forms of the module: the Typst blocks and layouts, the heading
//! of a document form, items, the store and its materially responsible person, signatures (the
//! commission of a count uses the shared `print::commission`) and the cells of a report form. The
//! forms themselves are in the folders of their documents (`documents/<code>/print/`) and reports
//! (`reports/<code>/print/`).

use engine::core_catalogs::ItemData;
use engine::kinds::Item;
use engine::people::Signatory;
use engine::prelude::*;
use engine::typed::{Ref, TypedRow};
use print::correspondence::Correspondence;
use print::data::{self, Table};
use print::format;
use serde::Serialize;

use crate::documents::fields::StoreField;
use crate::model::catalogs::Store;

/// Shared Typst blocks of the module.
pub(crate) const RETAIL_TYP: &str = include_str!("../../templates/retail.typ");
/// The layout of the documents.
pub(crate) const DOC_TEMPLATE: &str = include_str!("../../templates/retail_doc.typ");
/// The layout of the report forms.
pub(crate) const REPORT_TEMPLATE: &str = include_str!("../../templates/retail_report.typ");

/// A [`PrintSource`] with the module's shared blocks. `data` is the layout struct of the form
/// ([`Form`] or a cash order), and its JSON is the data of the template.
pub(crate) fn source(
    template: &'static str,
    data: &impl Serialize,
    file_name: String,
) -> Result<PrintSource> {
    let data = serde_json::to_value(data)?;
    Ok(PrintSource::new(template, data, file_name).with_file("/retail.typ", RETAIL_TYP))
}

/// The document a form prints.
pub(crate) fn document<'a>(input: PrintInput<'a>, title: &str) -> Result<&'a Document> {
    match input {
        PrintInput::Document(doc) => Ok(doc),
        PrintInput::Report { .. } | PrintInput::CatalogItem(_) => {
            Err(Error::internal(format!("«{title}» друкується з документа")))
        }
    }
}

/// The params and the result of the report a form prints.
pub(crate) fn report_input<'a>(
    input: PrintInput<'a>,
    title: &str,
) -> Result<(&'a Value, &'a ReportResult)> {
    match input {
        PrintInput::Report { params, result, .. } => Ok((params, result)),
        PrintInput::Document(_) | PrintInput::CatalogItem(_) => {
            Err(Error::internal(format!("«{title}» друкується зі звіту")))
        }
    }
}

/// A cell of a report row as text.
pub(crate) fn cell(row: &ReportRow, key: &str) -> String {
    match row.cells.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(v) => v.to_string(),
    }
}

/// An amount cell of a report row as printed (blank when empty).
pub(crate) fn amount_text(row: &ReportRow, key: &str) -> String {
    match row
        .cells
        .get(key)
        .and_then(Value::as_str)
        // saturate: a cell that is not an amount prints as zero
        .and_then(|s| s.parse::<Amount>().ok())
    {
        Some(a) => format::amount(a),
        None => String::new(),
    }
}

/// The store of the document being printed (from the field «Магазин» that every document of the
/// module starts with, `documents::fields::StoreField`).
pub(crate) fn store_of(ctx: &PrintCtx<'_>, doc: &Document) -> Result<Store> {
    let store = doc.header.read_req(StoreField::F.store)?;
    crate::documents::common::store_of(ctx, doc, store)
}

/// A two-cell layout line, used in `info`, the totals of a section and the lines of a summary
/// (`[label, value]` in the JSON of the template).
pub(crate) type Line = (String, String);

/// The data for the layouts `retail_doc.typ` (documents) and `retail_report.typ` (report forms):
/// the keys the templates read, in camelCase. A key that is `None` is not written, and the template
/// uses its default.
#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Form {
    pub frame: Value,
    pub org: Party,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval: Option<Approval>,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    pub info: Vec<Line>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub statement: Option<String>,
    pub sections: Vec<Section>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub words_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vat_words: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summaries: Option<Vec<Summary>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conclusion: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub closing_statement: Option<String>,
    pub signatures: Vec<Value>,
}

impl Form {
    /// A form with the frame, the organization and the title; the rest is empty.
    pub(crate) fn new(frame: Value, org: Party, title: &str) -> Self {
        Form {
            frame,
            org,
            approval: None,
            title: title.to_string(),
            subtitle: None,
            number: None,
            date: None,
            info: Vec::new(),
            statement: None,
            sections: Vec::new(),
            words: None,
            words_label: None,
            vat_words: None,
            summaries: None,
            conclusion: None,
            closing_statement: None,
            signatures: Vec::new(),
        }
    }

    /// The heading of a document form: the frame of the document, the organization, the title,
    /// the number and the date.
    pub(crate) fn document(ctx: &PrintCtx<'_>, doc: &Document, title: &str) -> Result<Self> {
        let org = ctx.organization(&doc.org, doc.date)?;
        let mut form = Form::new(data::document_frame(ctx, doc, title), org, title);
        form.number = Some(doc.number.clone());
        form.date = Some(format::date_long(doc.date));
        Ok(form)
    }

    /// The page in landscape orientation.
    pub(crate) fn landscape(mut self) -> Self {
        self.frame["landscape"] = Value::Bool(true);
        self
    }
}

/// «ЗАТВЕРДЖУЮ» block of the director of the organization.
#[derive(Serialize, Debug, Clone)]
pub(crate) struct Approval {
    pub position: &'static str,
    pub name: engine::kernel::SignatoryName,
    pub org: String,
}

/// A layout section: title, table, totals and note. `title`: `None` writes no key (the sections of
/// a report form); `Some(None)` writes the key without a title (`null`).
#[derive(Serialize, Debug, Clone)]
pub(crate) struct Section {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<Option<String>>,
    pub table: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub totals: Option<Vec<Line>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl Section {
    /// A table of a report form: no title, no totals.
    pub(crate) fn table(table: &Table) -> Self {
        Section {
            title: None,
            table: table.to_json(),
            totals: None,
            note: None,
        }
    }

    /// With a note under the table.
    pub(crate) fn note(mut self, note: &str) -> Self {
        self.note = Some(note.to_string());
        self
    }
}

/// A block of summary lines under the tables (`summaries` of the document layout).
#[derive(Serialize, Debug, Clone)]
pub(crate) struct Summary {
    pub title: String,
    pub lines: Vec<Line>,
}

impl Summary {
    pub(crate) fn new(title: &str, lines: Vec<Line>) -> Self {
        Summary {
            title: title.to_string(),
            lines,
        }
    }
}

/// A [`Line`] of a label and a value.
pub(crate) fn line(label: &str, value: String) -> Line {
    (label.to_string(), value)
}

/// A line of «Відображення в обліку»: the operation, named with the pair of accounts of the
/// document's entries that debit `dr` and credit `cr`, and their sum (the accounts and the amount
/// come from the entries, Закон № 996-XIV ст. 9 ч. 2). If the document has no such entries, the
/// line has the label and a blank amount.
pub(crate) fn entry_line(entries: &Correspondence, label: &str, dr: &str, cr: &str) -> Line {
    let pair = entries.select(|p| p.is(dr, cr));
    line(&pair.labelled(label), amount_cell(pair.total()))
}

/// An item as printed: name, item number (code) and unit.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct ItemText {
    pub name: String,
    pub code: String,
    pub unit: String,
}

pub(crate) fn item_text(ctx: &PrintCtx<'_>, item: Option<Ref<Item>>) -> Result<ItemText> {
    let Some(id) = item else {
        return Ok(ItemText {
            name: "Товари (сумовий облік)".into(),
            ..Default::default()
        });
    };
    let Some(it) = ctx.catalog_item_opt(&id.id())? else {
        return Ok(ItemText {
            name: ctx.repr(&id.to_string())?,
            ..Default::default()
        });
    };
    let unit = match it.data_draft::<ItemData>().strict()?.unit {
        Some(u) => ctx.repr(&u.to_string())?,
        None => String::new(),
    };
    Ok(ItemText {
        name: it.name,
        code: it.code,
        unit,
    })
}

/// The store with its address: «Магазин №1 (м. Київ, вул. Хрещатик, 1)».
pub(crate) fn store_text(store: &Store) -> String {
    if store.address.trim().is_empty() {
        store.name.clone()
    } else {
        format!("{} ({})", store.name, store.address.trim())
    }
}

/// The store's materially responsible person on the date `on`, from the employee record on the
/// card: the name from the person card and the position on that date.
pub(crate) fn store_mvo(ctx: &PrintCtx<'_>, store: &Store, on: Date) -> Result<Option<Signatory>> {
    engine::people::signatory_of(ctx, store.responsible, on)
}

/// «ЗАТВЕРДЖУЮ» block of the director of the organization.
pub(crate) fn approval(org: &Party) -> Approval {
    Approval {
        position: "Директор",
        name: org.director_name.clone(),
        org: org.name.clone(),
    }
}

/// A section of the document layout (the key `title` is written, `null` without one).
pub(crate) fn section(title: Option<&str>, table: &Table, totals: Vec<Line>) -> Section {
    Section {
        title: Some(title.map(str::to_string)),
        table: table.to_json(),
        totals: Some(totals),
        note: None,
    }
}

/// The `info` lines of the layout (empty values are skipped by the template).
pub(crate) fn info(items: &[(&str, String)]) -> Vec<Line> {
    items.iter().map(|(l, v)| line(l, v.clone())).collect()
}

/// A row amount as printed (blank for zero).
pub(crate) fn amount_cell(a: Amount) -> String {
    format::amount_or_blank(a)
}
