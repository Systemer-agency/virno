//! Print helpers shared by several forms of the module (the general ones are in the `print` crate):
//! the document a form prints, items and names as printed, signatures, the costs of the costing
//! lines and a report table (for the commission, the shared `print::commission`).

use engine::core_catalogs::ItemData;
use engine::kinds::Item;
use engine::prelude::*;
use engine::typed::{Ref, TypedRow};
use print::data::{self, Frame, Signature, Table};
use serde::Serialize;

/// The document a form prints.
pub(crate) fn document<'a>(input: PrintInput<'a>, title: &str) -> Result<&'a Document> {
    match input {
        PrintInput::Document(doc) => Ok(doc),
        PrintInput::Report { .. } | PrintInput::CatalogItem(_) => {
            Err(Error::internal(format!("«{title}» друкується з документа")))
        }
    }
}

/// An item as printed: name, item number (the code of the catalog item) and unit.
#[derive(Debug, Clone, Default)]
pub(crate) struct ItemText {
    pub name: String,
    pub code: String,
    pub unit: String,
}

pub(crate) fn item_text(ctx: &PrintCtx<'_>, id: Option<Ref<Item>>) -> Result<ItemText> {
    let Some(id) = id else {
        return Ok(ItemText::default());
    };
    let Some(it) = ctx.catalog_item_opt(&id.id())? else {
        return Ok(ItemText {
            name: ctx.repr(&id.to_string())?,
            ..Default::default()
        });
    };
    let unit = match it.data.read(ItemData::F.unit)? {
        Some(u) => ctx.repr(&u.to_string())?,
        None => String::new(),
    };
    Ok(ItemText {
        name: it.name,
        code: it.code,
        unit,
    })
}

/// The cell for an optional value: the formatted value, or an empty cell if it is blank (a form
/// prints what the document holds and does not invent a zero).
pub(crate) fn cell<T>(value: Option<T>, format: impl FnOnce(T) -> String) -> String {
    match value {
        Some(v) => format(v),
        None => String::new(),
    }
}

/// Name of a referenced catalog item (empty for none).
pub(crate) fn name(ctx: &PrintCtx<'_>, id: Option<impl Into<Id>>) -> Result<String> {
    match id {
        Some(i) => ctx.repr(&i.into().to_string()),
        None => Ok(String::new()),
    }
}

/// The signature of a person named in the document. For the employee record `employee` it takes the
/// position on the date `on` (from the personnel records, else the card; `position` when it names
/// none) and the name from the person card as «Власне ім'я ПРІЗВИЩЕ». When nobody is named, it
/// leaves blank lines for signing by hand.
pub(crate) fn person_sign(
    ctx: &PrintCtx<'_>,
    role: &str,
    position: &str,
    employee: Option<Ref<engine::kinds::Employee>>,
    on: Date,
) -> Result<Signature> {
    let person = engine::people::signatory_of(ctx, employee, on)?;
    let mut s = Signature::of(role, person.as_ref());
    if s.position.trim().is_empty() {
        s.position = position.to_string();
    }
    Ok(s)
}

/// The signature of a person whose name is a text (the accountant on the organization card),
/// printed as «Власне ім'я ПРІЗВИЩЕ».
pub(crate) fn sign(role: &str, position: &str, full_name: &str) -> Signature {
    Signature::new(
        role,
        position,
        &engine::kernel::SignatoryName::of(full_name),
    )
}

/// The data of a note printed from a report (`templates/report_note.typ`): the frame, the
/// title, the date of composition, the organization, the table of the report, the note and the
/// signatures «Склав», «Перевірив».
#[derive(Serialize)]
pub(crate) struct ReportNote<'a> {
    pub frame: Frame,
    pub title: &'a str,
    pub subtitle: &'a str,
    pub date: String,
    pub org: &'a Party,
    pub lines: Value,
    pub note: &'a str,
    pub signatures: [Signature; 2],
}

impl<'a> ReportNote<'a> {
    /// The note of a report of a month: the table of `keys` of the result, landscape.
    pub fn of(
        result: &'a ReportResult,
        title: &'a str,
        date: Date,
        org: &'a Party,
        keys: &[&str],
        note: &'a str,
    ) -> Self {
        ReportNote {
            frame: Frame::report(title, &result.subtitle, true),
            title,
            subtitle: &result.subtitle,
            date: kernel::format_date_ua(date),
            org,
            lines: report_table(result, keys, true),
            note,
            signatures: [
                sign("Склав", "Бухгалтер", ""),
                sign("Перевірив", "Головний бухгалтер", &org.accountant),
            ],
        }
    }
}

/// A table of a report result: the visible columns, rows with their levels, the totals.
pub(crate) fn report_table(result: &ReportResult, keys: &[&str], landscape: bool) -> Value {
    let cols: Vec<data::Col> = keys
        .iter()
        .enumerate()
        .map(|(i, k)| {
            let c = result.columns.iter().find(|c| c.key == *k);
            // saturate: a column the result does not have prints blank
            let label = c.map(|c| c.label.clone()).unwrap_or_default();
            // saturate: a column the result does not have prints as text
            let ty = c.map(|c| c.col_type.as_str()).unwrap_or("string");
            if i == 0 {
                data::Col::text(&label, 3)
            } else if matches!(ty, "amount" | "qty" | "price" | "int") {
                data::Col::number(&label)
            } else {
                data::Col::text(&label, 1)
            }
        })
        .collect();
    let mut t = Table::new(cols).size(70);
    fn walk(t: &mut Table, rows: &[ReportRow], result: &ReportResult, keys: &[&str]) {
        for r in rows {
            let cells: Vec<String> = keys
                .iter()
                .map(|k| {
                    let ty = result
                        .columns
                        .iter()
                        .find(|c| c.key == *k)
                        .map(|c| c.col_type.clone())
                        .unwrap_or_else(|| "string".into());
                    r.cells
                        .get(*k)
                        .map(|v| print::generic::report_cell(&ty, v))
                        // saturate: a row without cells prints blank
                        .unwrap_or_default()
                })
                .collect();
            t.level_row(r.level, r.style != RowStyle::Normal, cells);
            walk(t, &r.children, result, keys);
        }
    }
    walk(&mut t, &result.rows, result, keys);
    let totals: Vec<String> = keys
        .iter()
        .enumerate()
        .map(|(i, k)| {
            if i == 0 {
                return "Разом".to_string();
            }
            let ty = result
                .columns
                .iter()
                .find(|c| c.key == *k)
                .map(|c| c.col_type.clone())
                .unwrap_or_else(|| "string".into());
            result
                .totals
                .get(*k)
                .map(|v| print::generic::report_cell(&ty, v))
                // saturate: a report without a result prints none
                .unwrap_or_default()
        })
        .collect();
    if totals.iter().skip(1).any(|s| !s.is_empty()) {
        t.bold_row(totals);
    }
    t.fit_width(if landscape {
        data::LANDSCAPE_WIDTH_MM
    } else {
        data::PORTRAIT_WIDTH_MM
    });
    t.to_json()
}
