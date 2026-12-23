//! The sample «Коригування реалізації» document for the print samples (`ledgerd print-samples`, the
//! server test `every_print_form_prints_on_the_demo_year`).
//!
//! The demo year has no price adjustments after the shipment. The builder takes the latest posted
//! sale of goods of the demo organization in the demo year and posts on its basis an adjustment
//! that lowers the price of its first goods row by 10 %, dated 28 December (or the date of the sale
//! if that is later). The server runs it in a savepoint it rolls back, so the demo database is
//! never changed. Every call goes through the RPC methods the clients use.

use std::collections::BTreeMap;

use engine::prelude::*;
use engine::typed::TypedRow;
use serde::Serialize;

use crate::documents::codes::{SALES_ADJUSTMENT, SALES_INVOICE};
use crate::documents::common::GOODS;
use crate::documents::sales_adjustment::model::SalesAdjustmentHeader;

/// Document types the builder covers.
pub const TYPES: &[&str] = &[SALES_ADJUSTMENT];

pub fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<print::samples::Samples>(print::samples::sample(TYPES, build));
}

/// The parameters of `doc.new` «на підставі» a document.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NewBasedOn {
    #[serde(rename = "type")]
    doc_type: &'static str,
    org: String,
    date: String,
    based_on: String,
}

/// The parameters of `doc.save` with posting.
#[derive(Serialize)]
struct SaveAndPost {
    doc: Value,
    post: bool,
}

/// Builds the adjustment of the latest sale of goods of `org` in `year`.
pub fn build(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<BTreeMap<String, Id>> {
    let first = Date::from_ymd_opt(year, 1, 1)
        .ok_or_else(|| Error::internal("зразок коригування: некоректний рік"))?;
    let day = Date::from_ymd_opt(year, 12, 28)
        .ok_or_else(|| Error::internal("зразок коригування: некоректний рік"))?;
    let sales = ctx.all_documents(&DocFilter {
        org: Some(org),
        types: Some(vec![SALES_INVOICE.to_string()]),
        status: Some(DocStatus::Posted),
        from: Some(first),
        // saturate: 31 December exists in every year
        to: Some(Date::from_ymd_opt(year, 12, 31).unwrap_or(day)),
        ..Default::default()
    })?;
    let Some(sale) = sales
        .into_iter()
        .filter(|d| !d.rows(GOODS).is_empty())
        .max_by_key(|d| (d.date, d.seq))
    else {
        return Ok(BTreeMap::new());
    };
    let date = day.max(sale.date);
    let new = NewBasedOn {
        doc_type: SALES_ADJUSTMENT,
        org: org.to_string(),
        date: date.to_string(),
        based_on: sale.id.to_string(),
    };
    let mut doc = ctx.call_method("doc.new", serde_json::to_value(new)?)?;
    let price: Decimal = match &doc["tables"][GOODS][0]["price"] {
        // saturate: turned into the internal error right below
        Value::String(s) => s.parse().ok(),
        // saturate: turned into the internal error right below
        Value::Number(n) => n.to_string().parse().ok(),
        Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => None,
    }
    .ok_or_else(|| Error::internal("зразок коригування: у реалізації немає ціни товару"))?;
    let lowered = (price * Decimal::new(9, 1)).round_dp_with_strategy(2, kernel::ROUNDING);
    doc["tables"][GOODS][0]["price"] = json!(lowered.to_string());
    if let Some(header) = doc["header"].as_object_mut() {
        header.write(
            SalesAdjustmentHeader::F.basis,
            format!("Додаткова угода № 3 від {}", kernel::format_date_ua(date)),
        );
    }
    let save = SaveAndPost { doc, post: true };
    let saved = ctx.call_method("doc.save", serde_json::to_value(save)?)?;
    let id = saved["id"]
        .as_str()
        // saturate(own_value): demo database: the id in the server's own answer; a missing id is
        // reported just below (ok_or_else)
        .and_then(|s| Id::parse(s).ok())
        .ok_or_else(|| Error::internal("зразок коригування: doc.save не повернув id"))?;
    Ok(BTreeMap::from([(SALES_ADJUSTMENT.to_string(), id)]))
}
