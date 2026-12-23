//! Sample documents with the «Розподіл рядків» appendix (`split_appendix`) for the print samples
//! (`ledgerd print-samples`), made on demand when the demo year has no split row. The samples are a
//! custom analytic type «Напрям» (a dimension, not a cost object) with two values, allowed on the
//! organization's service revenue and expense accounts from the date of the documents, and a copy
//! of a posted sale and of a posted receipt with services, whose service row is split between the
//! two values by weights 1 : 3 (between the values of a dimension, so only arithmetic). Every call
//! goes through the RPC methods the clients use; the server runs the builder in a savepoint it
//! rolls back, so the demo database is never changed.

use std::collections::BTreeMap;

use engine::acc;
use engine::accounting::analytics::object::ANALYTIC_OBJECT;
use engine::accounting::analytics::types::ANALYTIC_TYPE;
use engine::prelude::*;
use serde::Serialize;
use serde_json::Value;

use crate::documents::codes::{PURCHASE_RECEIPT, SALES_INVOICE};
use crate::documents::common::SERVICES;

/// The builder (to `print::samples::Samples`, on demand).
pub(crate) fn sample() -> print::samples::SampleSet {
    print::samples::on_demand(&[SALES_INVOICE, PURCHASE_RECEIPT], split_samples)
}

/// `catalog.save {type, item}`.
#[derive(Serialize)]
struct SaveItem<T> {
    #[serde(rename = "type")]
    catalog_type: &'static str,
    item: T,
}

/// A card of a custom analytic type.
#[derive(Serialize)]
struct TypeItem {
    name: &'static str,
    data: TypeData,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TypeData {
    name_one: &'static str,
    name_many: &'static str,
    values: &'static str,
    may_be_cost_object: bool,
}

/// A value of the type: an analytic object of its subtype.
#[derive(Serialize)]
struct ObjectItem<'a> {
    name: &'static str,
    subtype: &'a str,
    data: OfOrg,
}

#[derive(Serialize)]
struct OfOrg {
    org: Id,
}

/// `analytics.rule.list {org, date}`.
#[derive(Serialize)]
struct RuleList<'a> {
    org: Id,
    date: &'a Value,
}

/// `analytics.rule.set {org, validFrom, rules}`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RuleSet<'a> {
    org: Id,
    valid_from: &'a Value,
    rules: Vec<Value>,
}

/// The rule of the sample type: it is allowed on the given accounts.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Rule {
    analytic_type: String,
    enabled: bool,
    accounts: Vec<Mask>,
}

#[derive(Serialize)]
struct Mask {
    mask: &'static str,
    presence: &'static str,
}

/// `doc.copy {id}`.
#[derive(Serialize)]
struct Copy<'a> {
    id: &'a Value,
}

/// `doc.save {doc, post}`: a draft is enough for the appendix, which reads the rows.
#[derive(Serialize)]
struct Save<'a> {
    doc: &'a Value,
    post: bool,
}

/// The split of a row: its parts by weights.
#[derive(Serialize)]
struct Split {
    share: &'static str,
    parts: Vec<Value>,
}

/// A part of a sale: the value of the dimension.
#[derive(Serialize)]
struct SalePart {
    analytics: BTreeMap<String, Id>,
    value: u32,
}

/// A part of a receipt: the cost address of the row with the value of the dimension.
#[derive(Serialize)]
struct ReceiptPart {
    expense: Value,
    value: u32,
}

/// The expense accounts the sample type is allowed on (and a receipt row is split on).
const EXPENSE_ACCOUNTS: [&str; 3] = [
    acc::OVERHEADS.code(),
    acc::ADMINISTRATIVE_EXPENSES.code(),
    acc::SELLING_EXPENSES.code(),
];

/// The weights of the two parts.
const WEIGHTS: [u32; 2] = [1, 3];

/// The first posted document of `doc_type` with a service row that `fits` accepts, and the index of
/// that row.
fn with_service_row(
    ctx: &mut WriteCtx<'_>,
    org: Id,
    doc_type: &str,
    fits: impl Fn(&Value) -> bool,
) -> Result<Option<(Value, usize)>> {
    for item in print::samples::posted(ctx, org, doc_type, Some(true), 1000)? {
        let doc = print::samples::document(ctx, &item["id"])?;
        let rows = doc["tables"][SERVICES]
            .as_array()
            .cloned()
            // saturate: a document without rows of services has none to split
            .unwrap_or_default();
        if let Some(i) = rows.iter().position(&fits) {
            return Ok(Some((doc, i)));
        }
    }
    Ok(None)
}

fn split_samples(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<BTreeMap<&'static str, Id>> {
    let expense_of = |row: &Value| {
        row["expense"]["account"]
            .as_str()
            .is_some_and(|a| EXPENSE_ACCOUNTS.contains(&a))
    };
    let sale = with_service_row(ctx, org, SALES_INVOICE, |row| row["item"].is_string())?;
    let receipt = with_service_row(ctx, org, PURCHASE_RECEIPT, expense_of)?;
    if sale.is_none() && receipt.is_none() {
        return Ok(BTreeMap::new());
    }
    // The copies are dated in the last month of the year, which is open for changes, as in the
    // other samples (`samples_party_change`). The month of the posted document may be closed
    // already (the demo database forbids changes up to its closed months).
    let date = Date::from_ymd_opt(year, 12, 30)
        .ok_or_else(|| engine::Error::internal("зразок розподілу рядка: некоректна дата"))?;
    let from = serde_json::to_value(date)?;

    // The type, its two values, and the rule of the organization from the date.
    let kind = ctx.call_method(
        "catalog.save",
        serde_json::to_value(SaveItem {
            catalog_type: ANALYTIC_TYPE,
            item: TypeItem {
                name: "Напрям (зразок друку)",
                data: TypeData {
                    name_one: "Напрям",
                    name_many: "Напрями",
                    values: "OWN_LIST",
                    may_be_cost_object: false,
                },
            },
        })?,
    )?;
    let Some(code) = kind["code"].as_str().map(str::to_string) else {
        return Err(engine::Error::internal("зразок: вид аналітики без коду"));
    };
    let mut values = Vec::new();
    for name in ["Мобільні застосунки", "Веб-сервіси"] {
        let saved = ctx.call_method(
            "catalog.save",
            serde_json::to_value(SaveItem {
                catalog_type: ANALYTIC_OBJECT,
                item: ObjectItem {
                    name,
                    subtype: &code,
                    data: OfOrg { org },
                },
            })?,
        )?;
        values.push(print::samples::id_of(&saved)?);
    }
    let in_force = ctx.call_method(
        "analytics.rule.list",
        serde_json::to_value(RuleList { org, date: &from })?,
    )?;
    // Keeps the rules in force as they are, because a type that is not passed is switched off from
    // the date.
    let mut rules: Vec<Value> = in_force["rules"]
        .as_array()
        .cloned()
        // saturate: an organization without rules in force gives an empty list
        .unwrap_or_default()
        .into_iter()
        .map(|mut r| {
            if let Some(o) = r.as_object_mut() {
                o.remove("name");
                o.remove("validFrom");
            }
            r
        })
        .collect();
    let mut accounts = vec![Mask {
        mask: acc::REVENUE_SERVICES.code(),
        presence: "ALLOWED",
    }];
    accounts.extend(EXPENSE_ACCOUNTS.map(|mask| Mask {
        mask,
        presence: "ALLOWED",
    }));
    rules.push(serde_json::to_value(Rule {
        analytic_type: code.clone(),
        enabled: true,
        accounts,
    })?);
    ctx.call_method(
        "analytics.rule.set",
        serde_json::to_value(RuleSet {
            org,
            valid_from: &from,
            rules,
        })?,
    )?;

    let mut out = BTreeMap::new();
    if let Some((doc, i)) = sale {
        let parts = values
            .iter()
            .zip(WEIGHTS)
            .map(|(v, value)| {
                serde_json::to_value(SalePart {
                    analytics: BTreeMap::from([(code.clone(), *v)]),
                    value,
                })
            })
            .collect::<std::result::Result<Vec<_>, _>>()?;
        out.insert(SALES_INVOICE, split_copy(ctx, &doc, i, &from, parts)?);
    }
    if let Some((doc, i)) = receipt {
        let row = &doc["tables"][SERVICES][i];
        let parts = values
            .iter()
            .zip(WEIGHTS)
            .map(|(v, value)| {
                let mut expense = row["expense"].clone();
                expense["analytics"][code.as_str()] = Value::String(v.to_string());
                serde_json::to_value(ReceiptPart { expense, value })
            })
            .collect::<std::result::Result<Vec<_>, _>>()?;
        out.insert(PURCHASE_RECEIPT, split_copy(ctx, &doc, i, &from, parts)?);
    }
    Ok(out)
}

/// A draft copy of `doc` on `date` with its service row `i` alone, split into `parts` by weights.
fn split_copy(
    ctx: &mut WriteCtx<'_>,
    doc: &Value,
    i: usize,
    date: &Value,
    parts: Vec<Value>,
) -> Result<Id> {
    let mut copy = ctx.call_method("doc.copy", serde_json::to_value(Copy { id: &doc["id"] })?)?;
    copy["date"] = date.clone();
    let mut row = copy["tables"][SERVICES][i].clone();
    row["split"] = serde_json::to_value(Split {
        share: "WEIGHT",
        parts,
    })?;
    copy["tables"][SERVICES] = Value::Array(vec![row]);
    let saved = ctx.call_method(
        "doc.save",
        serde_json::to_value(Save {
            doc: &copy,
            post: false,
        })?,
    )?;
    print::samples::id_of(&saved)
}
