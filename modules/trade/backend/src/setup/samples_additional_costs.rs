//! The sample «Додаткові витрати на придбання» document for the print samples
//! (`ledgerd print-samples`), made on demand (`print::samples::on_demand`) when a demo year has
//! none: the delivery of the goods of a posted receipt from a resident supplier, billed by the same
//! supplier on the day of the receipt and split by amount. Every call goes through the RPC methods
//! the clients use; the server runs the builder in a savepoint it rolls back, so the demo database
//! is never changed.

use std::collections::BTreeMap;

use engine::core_catalogs::{CounterpartyData, CounterpartyKind};
use engine::kinds::Counterparty;
use engine::prelude::*;
use engine::typed::Kind;
use serde::Serialize;

use crate::documents::additional_costs::AdditionalCostsHeader;
use crate::documents::codes::{ADDITIONAL_COSTS, PURCHASE_RECEIPT};
use crate::documents::common::GOODS;
use crate::documents::purchase_receipt::model::PurchaseReceiptHeader;

/// The builder (to `print::samples::Samples`, on demand).
pub(crate) fn sample() -> print::samples::SampleSet {
    print::samples::on_demand(&[ADDITIONAL_COSTS], |ctx, org, _year| {
        Ok(match additional_costs(ctx, org)? {
            Some(id) => BTreeMap::from([(ADDITIONAL_COSTS, id)]),
            None => BTreeMap::new(),
        })
    })
}

/// The params of `doc.new` «на підставі».
#[derive(Serialize)]
struct NewBasedOn<'a> {
    #[serde(rename = "type")]
    doc_type: &'static str,
    org: Id,
    date: &'a Value,
    #[serde(rename = "basedOn")]
    based_on: &'a Value,
}

/// The params of `doc.save`, posted.
#[derive(Serialize)]
struct Save<'a> {
    doc: &'a Value,
    post: bool,
}

/// A posted receipt of goods from a resident supplier (a contract in hryvnias, as the document
/// requires).
fn resident_receipt(ctx: &mut WriteCtx<'_>, org: Id) -> Result<Option<Value>> {
    let (h, c) = (PurchaseReceiptHeader::F, CounterpartyData::F);
    for item in print::samples::posted(ctx, org, PURCHASE_RECEIPT, None, 1000)? {
        let doc = print::samples::document(ctx, &item["id"])?;
        let cp = &doc["header"][h.counterparty.name()];
        if !cp.is_string() || doc["tables"][GOODS][0].is_null() {
            continue;
        }
        let party = print::samples::catalog_item(ctx, Counterparty::CODE, cp)?;
        if party["data"][c.kind.name()] != CounterpartyKind::Nonresident.code() {
            return Ok(Some(doc));
        }
    }
    Ok(None)
}

fn additional_costs(ctx: &mut WriteCtx<'_>, org: Id) -> Result<Option<Id>> {
    let Some(receipt) = resident_receipt(ctx, org)? else {
        return Ok(None);
    };
    let new = NewBasedOn {
        doc_type: ADDITIONAL_COSTS,
        org,
        date: &receipt["date"],
        based_on: &receipt["id"],
    };
    let mut d = ctx.call_method("doc.new", serde_json::to_value(new)?)?;
    let (a, h) = (AdditionalCostsHeader::F, PurchaseReceiptHeader::F);
    d["header"][a.counterparty.name()] = receipt["header"][h.counterparty.name()].clone();
    d["header"][a.contract.name()] = receipt["header"][h.contract.name()].clone();
    d["header"][a.supplier_number.name()] = Value::String("ТЗ-1".to_string());
    d["header"][a.supplier_date.name()] = receipt["date"].clone();
    d["header"][a.amount.name()] = Value::String("1000".to_string());
    let saved = ctx.call_method(
        "doc.save",
        serde_json::to_value(Save {
            doc: &d,
            post: true,
        })?,
    )?;
    Ok(Some(print::samples::id_of(&saved)?))
}
