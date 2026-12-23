//! The sample «Коригування надходження» and «Товарно-транспортна накладна» documents for the print
//! samples (`ledgerd print-samples`), made on demand (`print::samples::on_demand`) when a demo year
//! has none: a discount of 10 % on the first goods row of the latest receipt of goods in hryvnias,
//! and a consignment note for the latest sale of goods, carried by the organization's own vehicle.
//! Every call goes through the RPC methods the clients use; the server runs the builder in a
//! savepoint it rolls back, so the demo database is never changed.

use std::collections::BTreeMap;

use engine::people::person::Person;
use engine::prelude::*;
use engine::typed::{AnyDocRef, Ref, TypedRow};
use kernel::{Exact, Percent};
use serde::Serialize;

use crate::documents::codes::{
    PURCHASE_ADJUSTMENT, PURCHASE_RECEIPT, SALES_INVOICE, TRANSPORT_NOTE,
};
use crate::documents::common::GOODS;
use crate::documents::purchase_adjustment::{AdjustmentRow, PurchaseAdjustmentHeader};
use crate::documents::purchase_receipt::PurchaseReceiptHeader;
use crate::documents::transport_note::TransportNoteHeader;

/// The builder (to `print::samples::Samples`, on demand).
pub(crate) fn sample() -> print::samples::SampleSet {
    print::samples::on_demand(&[PURCHASE_ADJUSTMENT, TRANSPORT_NOTE], |ctx, org, year| {
        let mut out = BTreeMap::new();
        if let Some(id) = adjustment(ctx, org, year)? {
            out.insert(PURCHASE_ADJUSTMENT, id);
        }
        if let Some(id) = transport_note(ctx, org, year)? {
            out.insert(TRANSPORT_NOTE, id);
        }
        Ok(out)
    })
}

/// The params of `doc.new` «на підставі».
#[derive(Serialize)]
struct NewBasedOn {
    #[serde(rename = "type")]
    doc_type: &'static str,
    org: Id,
    date: Date,
    #[serde(rename = "basedOn")]
    based_on: Id,
}

/// The params of `doc.save`, posted.
#[derive(Serialize)]
struct Save {
    doc: Value,
    post: bool,
}

/// The latest posted document of `doc_type` of `org` in `year` with goods that `fits`.
fn latest(
    ctx: &mut WriteCtx<'_>,
    org: Id,
    year: i32,
    doc_type: &str,
    fits: impl Fn(&mut WriteCtx<'_>, &Document) -> Result<bool>,
) -> Result<Option<Document>> {
    let (Some(first), Some(last)) = (
        Date::from_ymd_opt(year, 1, 1),
        Date::from_ymd_opt(year, 12, 31),
    ) else {
        return Ok(None);
    };
    let mut docs = ctx.all_documents(&DocFilter {
        org: Some(org),
        types: Some(vec![doc_type.to_string()]),
        status: Some(DocStatus::Posted),
        from: Some(first),
        to: Some(last),
        ..Default::default()
    })?;
    docs.sort_by_key(|d| std::cmp::Reverse((d.date, d.seq)));
    for d in docs {
        if !d.rows(GOODS).is_empty() && fits(ctx, &d)? {
            return Ok(Some(d));
        }
    }
    Ok(None)
}

/// Runs `doc.new` «на підставі» `base` on `date`, applies `edit`, saves and posts the document, and
/// returns its id.
fn post_based_on(
    ctx: &mut WriteCtx<'_>,
    doc_type: &'static str,
    org: Id,
    date: Date,
    base: AnyDocRef,
    edit: impl FnOnce(&mut Value) -> Result<()>,
) -> Result<Option<Id>> {
    let new = NewBasedOn {
        doc_type,
        org,
        date,
        based_on: base.id(),
    };
    let mut doc = ctx.call_method("doc.new", serde_json::to_value(new)?)?;
    edit(&mut doc)?;
    let saved = ctx.call_method("doc.save", serde_json::to_value(Save { doc, post: true })?)?;
    match saved["id"].as_str() {
        Some(s) => Ok(Some(
            Id::parse(s).map_err(|e| Error::internal(e.to_string()))?,
        )),
        None => Ok(None),
    }
}

/// A discount of 10 % on the first goods row of the latest receipt of goods in hryvnias, on
/// 28 December (or the date of the receipt when it is later).
fn adjustment(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<Option<Id>> {
    let Some(receipt) = latest(ctx, org, year, PURCHASE_RECEIPT, |ctx, d| {
        let Some(contract) = d.header.read(PurchaseReceiptHeader::F.contract)? else {
            return Ok(false);
        };
        let card = ctx.catalog_item(&contract.id())?;
        Ok(!engine::fx::is_foreign(&engine::fx::currency_of(
            ctx, &card,
        )?))
    })?
    else {
        return Ok(None);
    };
    let Some(day) = Date::from_ymd_opt(year, 12, 28) else {
        return Ok(None);
    };
    post_based_on(
        ctx,
        PURCHASE_ADJUSTMENT,
        org,
        day.max(receipt.date),
        AnyDocRef(receipt.id),
        |doc| {
            if let Some(header) = doc["header"].as_object_mut() {
                header.write(
                    PurchaseAdjustmentHeader::F.supplier_number,
                    "ДУ-1".to_string(),
                );
            }
            // The discount of the first row only: the other rows keep their prices, which an
            // adjustment refuses.
            if let Some(rows) = doc["tables"][GOODS].as_array_mut() {
                rows.truncate(1);
            }
            if let Some(row) = doc["tables"][GOODS][0].as_object_mut()
                && let Some(price) = row.read(AdjustmentRow::F.new_price)?
            {
                let lowered = (Exact::from(price) * Percent::from_int(90)).to_price();
                row.write(AdjustmentRow::F.new_price, lowered);
            }
            Ok(())
        },
    )
}

/// The consignment note of the latest sale of goods, carried by the organization's own vehicle.
fn transport_note(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<Option<Id>> {
    let Some(sale) = latest(ctx, org, year, SALES_INVOICE, |_, _| Ok(true))? else {
        return Ok(None);
    };
    // The driver is a fictional person card.
    let p = engine::accounting::people::person::PersonData::F;
    let card = engine::typed::Body::new()
        .set(p.last_name, "Петренко".to_string())
        .set(p.first_name, "Іван".to_string())
        .set(p.middle_name, "Іванович".to_string())
        .set(p.rnokpp, "3100000452".to_string());
    let driver: Ref<Person> = Ref::new(
        ctx.create_catalog_item(
            engine::people::PERSON,
            "",
            "Петренко Іван Іванович",
            card.into(),
        )?
        .id,
    );
    post_based_on(
        ctx,
        TRANSPORT_NOTE,
        org,
        sale.date,
        AnyDocRef(sale.id),
        |doc| {
            let h = TransportNoteHeader::F;
            if let Some(header) = doc["header"].as_object_mut() {
                header.write(h.place_of_issue, "м. Київ".to_string());
                header.write(h.own_transport, true);
                header.write(h.driver, driver);
                header.write(h.driver_license, "ВХА 123456".to_string());
                header.write(h.vehicle_make, "Renault".to_string());
                header.write(h.vehicle_model, "Master".to_string());
                header.write(h.vehicle_type, "Вантажний фургон".to_string());
                header.write(h.vehicle_reg_number, "АА 1234 ВС".to_string());
                header.write(h.loading_point, "Склад організації".to_string());
                header.write(h.unloading_point, "Склад покупця".to_string());
            }
            Ok(())
        },
    )
}
