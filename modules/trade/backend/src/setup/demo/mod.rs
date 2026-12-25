//! The parts of the demo templates that this module writes (`engine::demo`): the purchases and
//! sales of every template (receipts, invoices, acts, returns, the offset of debts). A document
//! that the cash module pays later is left as `payable.<role>` (`{doc, amount}`), and a receipt
//! with a supplier's tax invoice as an `engine::demo::IncomingInvoice` for the VAT part (a typed
//! hand-over, [`leave_incoming`]). The volume layer of every template is `volume.rs`: the Day parts
//! of the purchases and sales for the volume master data of `engine::demo::vol`.
//!
//! The document structures write the document bodies ([`Body`]), with keys in a fixed order, so the
//! demo databases stay byte for byte the same. What one part hands to another (`payable.<role>`,
//! `receivable.<role>`) stays `json!`: it is seeding state that the parts of other modules read,
//! not a document body (an amount keeps the form in which the reader pays it).

mod fop3;
mod it_diia;
mod production;
mod trade;
mod volume;

use chrono::NaiveDate;
use engine::demo::Demo;
use engine::fields::Row;
use engine::prelude::*;
use engine::typed::{Body, Ref, TableId, TypedRow};
use serde::Serialize;

use crate::documents::model::{GoodsRow, LineFields, ServiceRow};

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    fop3::register(m);
    production::register(m);
    it_diia::register(m);
    trade::register(m);
    volume::register(m);
}

/// A goods row: the item, quantity and price (in this order; the rows of every trade document use
/// the same names).
fn goods_row(item: Id, qty: Qty, price: Price) -> Body {
    Body::new()
        .set(GoodsRow::F.item, Ref::new(item))
        .set(LineFields::F.qty, qty)
        .set(LineFields::F.price, price)
}

/// A row of services: the item, the quantity and the price (in this order).
fn service_row(item: Id, qty: Qty, price: Price) -> Body {
    Body::new()
        .set(ServiceRow::F.item, Ref::new(item))
        .set(LineFields::F.qty, qty)
        .set(LineFields::F.price, price)
}

/// One unit of a service.
fn one() -> Qty {
    Qty::from_int(1)
}

/// The header of a document of a response (`doc.new`, «на підставі», `doc.get`) as a body to
/// set fields of: the keys set keep their place, the new ones follow.
fn header_of(doc: &mut Value) -> Body {
    if let Value::Object(row) = doc["header"].take() {
        Body::from_row(row)
    } else {
        Body::new()
    }
}

/// The rows of table `table` of a document in a response.
fn rows_of<T: ?Sized>(doc: &Value, table: TableId<T, impl Sized>) -> Vec<Row> {
    doc["tables"][table.name()]
        .as_array()
        .map(|rows| rows.iter().filter_map(|r| r.as_object().cloned()).collect())
        // saturate: the demo database: a document without the table has no rows
        .unwrap_or_default()
}

/// Replaces the rows of the table `table` of a document of a response (the table keeps its
/// place among the tables).
fn put_rows<T: ?Sized>(
    doc: &mut Value,
    table: TableId<T, impl Sized>,
    rows: impl IntoIterator<Item = Body>,
) {
    let tables = if let Value::Object(row) = doc["tables"].take() {
        Body::from_row(row)
    } else {
        Body::new()
    };
    doc["tables"] = tables.table(table, rows).into();
}

/// The item of a goods or service row (`None` if there is none; a damaged value is an error of the
/// field).
fn item_of(row: &Row) -> Result<Option<Id>> {
    Ok(row.read(GoodsRow::F.item)?.map(|r| r.id()))
}

/// A new document for the platform's `doc.save`: its type, organization and date, then its body.
#[derive(Serialize)]
struct NewDoc<'a> {
    #[serde(rename = "type")]
    doc_type: &'a str,
    org: Id,
    date: NaiveDate,
    header: Value,
    tables: Value,
}

/// The parameters of `doc.save` without posting.
#[derive(Serialize)]
struct SaveDoc<'a> {
    doc: NewDoc<'a>,
}

/// The parameters of `doc.get`.
#[derive(Serialize)]
struct DocGet {
    id: Id,
}

/// Saves a document `doc_type` of the organization without posting it (a customer invoice);
/// returns the stored document.
fn save_draft(
    demo: &mut Demo<'_, '_>,
    doc_type: &str,
    date: NaiveDate,
    header: Body,
    tables: Body,
) -> Result<Value> {
    let doc = NewDoc {
        doc_type,
        org: demo.org,
        date,
        header: header.into(),
        tables: tables.into(),
    };
    demo.call("doc.save", serde_json::to_value(SaveDoc { doc })?)
}

/// An amount one part of the seeding hands to another (`alfa.due`): missing or empty → zero, as
/// `engine::demo::amount_of` reads a field of a response.
fn amount_in(v: &Value) -> Result<Amount> {
    match v {
        Value::Null => Ok(Amount::ZERO),
        Value::String(s) if s.is_empty() => Ok(Amount::ZERO),
        Value::String(s) => s
            .parse()
            .map_err(|_| Error::internal(format!("некоректна сума «{s}»"))),
        Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_) => {
            Err(Error::internal(format!("некоректна сума {v}")))
        }
    }
}

/// The day `days` after `date` (a term of payment of the volume layer).
pub(super) fn days_after(date: NaiveDate, days: u32) -> NaiveDate {
    date + chrono::Duration::days(i64::from(days))
}

/// Picks one of the return reasons from the random stream.
pub(super) fn pick_reason(
    rng: &mut engine::demo::DemoRng,
    reasons: &[&'static str],
) -> &'static str {
    reasons[rng.index(reasons.len())]
}

/// Whether the day is a working day (the volume layer acts on the working days).
pub(super) fn working(d: NaiveDate) -> bool {
    kernel::dates::is_weekday(d)
}

/// A price literal of a template (`"100000"`).
fn price_of(text: &str) -> Result<Price> {
    text.parse()
        .map_err(|e| Error::internal(format!("ціна «{text}» шаблону: {e}")))
}

/// Leaves the receipt `doc` for the VAT part, which registers its supplier's tax invoice
/// ([`engine::demo::IncomingInvoice`]; `kind` is the role of the receipt in the story).
pub(crate) fn leave_incoming(demo: &mut Demo<'_, '_>, doc: Id, kind: &str) -> Result<()> {
    demo.push_handover(&engine::demo::IncomingInvoice {
        doc,
        kind: kind.to_string(),
        date: None,
    })
}

/// Leaves the receipt `doc` of the volume with the date of its supplier's tax invoice for the VAT
/// part ([`engine::demo::IncomingInvoice`]). The number of the tax invoice is the supplier's own,
/// not the one of the consignment note: the VAT part gives it.
pub(crate) fn leave_dated_incoming(
    demo: &mut Demo<'_, '_>,
    doc: Id,
    date: NaiveDate,
) -> Result<()> {
    demo.push_handover(&engine::demo::IncomingInvoice {
        doc,
        kind: "vol".to_string(),
        date: Some(date),
    })
}
