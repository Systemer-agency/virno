//! The sample «Митна декларація (імпорт)» document for the print samples (`ledgerd print-samples`),
//! made on demand (`print::samples::on_demand`) when a demo year has no customs declaration to
//! print the certificate of: a second delivery under the import contract of the year, cleared by a
//! customs declaration the same day (8 December). Every call goes through the RPC methods the
//! clients use; the server runs the builder in a savepoint it rolls back, so the demo database is
//! never changed.

use std::collections::BTreeMap;

use engine::core_catalogs::{ContractData, CounterpartyData, CounterpartyKind};
use engine::kinds::{Contract, Counterparty};
use engine::prelude::*;
use engine::typed::Kind;
use serde::Serialize;

use crate::documents::codes::{CUSTOMS_DECLARATION, PURCHASE_RECEIPT};
use crate::documents::common::GOODS;
use crate::documents::customs_declaration::model::CustomsDeclarationHeader;
use crate::documents::model::{GoodsRow, LineFields};
use crate::documents::purchase_receipt::model::PurchaseReceiptHeader;

/// The builder (to `print::samples::Samples`, on demand).
pub(crate) fn sample() -> print::samples::SampleSet {
    print::samples::on_demand(&[CUSTOMS_DECLARATION], |ctx, org, year| {
        Ok(match customs_declaration(ctx, org, year)? {
            Some(id) => BTreeMap::from([(CUSTOMS_DECLARATION, id)]),
            None => BTreeMap::new(),
        })
    })
}

/// The params of `catalog.list`.
#[derive(Serialize)]
struct CatalogList {
    #[serde(rename = "type")]
    catalog_type: &'static str,
    limit: u32,
}

/// The params of `doc.new` «на підставі».
#[derive(Serialize)]
struct NewBasedOn<'a> {
    #[serde(rename = "type")]
    doc_type: &'static str,
    org: Id,
    date: Date,
    #[serde(rename = "basedOn")]
    based_on: &'a Value,
}

/// A new document of `doc.save`.
#[derive(Serialize)]
struct NewDoc {
    #[serde(rename = "type")]
    doc_type: &'static str,
    org: Id,
    date: Date,
    header: Value,
    tables: Value,
}

/// The params of `doc.save`, posted.
#[derive(Serialize)]
struct Save<'a, D: Serialize> {
    doc: &'a D,
    post: bool,
}

fn post<D: Serialize>(ctx: &mut WriteCtx<'_>, doc: &D) -> Result<Value> {
    ctx.call_method("doc.save", serde_json::to_value(Save { doc, post: true })?)
}

fn items(ctx: &mut WriteCtx<'_>, catalog_type: &'static str) -> Result<Vec<Value>> {
    let params = CatalogList {
        catalog_type,
        limit: 1000,
    };
    let list = ctx.call_method("catalog.list", serde_json::to_value(params)?)?;
    Ok(list["items"]
        .as_array()
        .cloned()
        .into_iter()
        .flatten()
        .collect())
}

/// A posted receipt of goods from a nonresident (an import).
fn import_receipt(ctx: &mut WriteCtx<'_>, org: Id) -> Result<Option<Value>> {
    let (h, c) = (PurchaseReceiptHeader::F, CounterpartyData::F);
    for item in print::samples::posted(ctx, org, PURCHASE_RECEIPT, None, 1000)? {
        let doc = print::samples::document(ctx, &item["id"])?;
        let cp = &doc["header"][h.counterparty.name()];
        if !cp.is_string() {
            continue;
        }
        let party = print::samples::catalog_item(ctx, Counterparty::CODE, cp)?;
        let nonresident = party["data"][c.kind.name()] == CounterpartyKind::Nonresident.code();
        if nonresident && !doc["tables"][GOODS][0].is_null() {
            return Ok(Some(doc));
        }
    }
    Ok(None)
}

/// The customs office among the counterparties and its contract.
fn customs_office(ctx: &mut WriteCtx<'_>) -> Result<Option<(Value, Value)>> {
    let Some(customs) = items(ctx, Counterparty::CODE)?.into_iter().find(|p| {
        p["name"]
            .as_str()
            .is_some_and(|n| n.to_lowercase().contains("митниц"))
    }) else {
        return Ok(None);
    };
    let by = ContractData::F.counterparty.name();
    Ok(items(ctx, Contract::CODE)?
        .into_iter()
        .find(|c| c["data"][by] == customs["id"])
        .map(|c| (customs["id"].clone(), c["id"].clone())))
}

fn customs_declaration(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<Option<Id>> {
    let Some(receipt) = import_receipt(ctx, org)? else {
        return Ok(None);
    };
    let Some((customs, contract)) = customs_office(ctx)? else {
        return Ok(None);
    };
    let date = |day: u32| {
        Date::from_ymd_opt(year, 12, day)
            .ok_or_else(|| Error::internal("зразок митної декларації: некоректна дата"))
    };
    // Takes the header of the receipt without the display values (`<field>$`).
    let mut header: Row = receipt["header"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(k, _)| !k.ends_with('$'))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let h = PurchaseReceiptHeader::F;
    header.insert(
        h.supplier_number.name().to_string(),
        Value::String(format!("INV-{year}-1208")),
    );
    header.insert(
        h.supplier_date.name().to_string(),
        serde_json::to_value(date(1)?)?,
    );
    let first = &receipt["tables"][GOODS][0];
    let (g, l) = (GoodsRow::F, LineFields::F);
    let mut row = Row::new();
    row.insert(g.item.name().to_string(), first[g.item.name()].clone());
    row.insert(l.qty.name().to_string(), Value::String("200".to_string()));
    row.insert(l.price.name().to_string(), first[l.price.name()].clone());
    let mut tables = Row::new();
    tables.insert(GOODS.to_string(), Value::Array(vec![Value::Object(row)]));
    let delivery = NewDoc {
        doc_type: PURCHASE_RECEIPT,
        org,
        date: date(8)?,
        header: Value::Object(header),
        tables: Value::Object(tables),
    };
    let delivery = post(ctx, &delivery)?;
    let new = NewBasedOn {
        doc_type: CUSTOMS_DECLARATION,
        org,
        date: date(8)?,
        based_on: &delivery["id"],
    };
    let mut d = ctx.call_method("doc.new", serde_json::to_value(new)?)?;
    let c = CustomsDeclarationHeader::F;
    d["header"][c.declaration_number.name()] =
        Value::String(format!("{:02}UA1001500012345A", year % 100));
    d["header"][c.counterparty.name()] = customs;
    d["header"][c.contract.name()] = contract;
    let saved = post(ctx, &d)?;
    Ok(Some(print::samples::id_of(&saved)?))
}
