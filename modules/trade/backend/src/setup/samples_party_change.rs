//! Sample documents for replacing a party to an obligation, for the print samples
//! (`ledgerd print-samples`), made on demand (`print::samples::on_demand`): a demo year has no
//! «Переведення боргу», «Відступлення права вимоги», «Правонаступництво контрагента» or «Вимога про
//! повернення переплати». The samples are drafts dated 30 December of the year, «на підставі» the
//! latest sale of the year (its buyer and contract), with another buyer of the database as the new
//! party. A draft prints like a posted document and needs no debt on the date. Every call goes
//! through the RPC methods the clients use; the server runs the builder in a savepoint it rolls
//! back.

use std::collections::BTreeMap;

use engine::core_catalogs::ContractData;
use engine::kinds::Contract;
use engine::prelude::*;
use engine::typed::Kind;
use serde::Serialize;

use crate::documents::claim_assignment::{AssignmentRole, ClaimAssignmentHeader};
use crate::documents::codes::{
    CLAIM_ASSIGNMENT, DEBT_TRANSFER, REFUND_DEMAND, SALES_INVOICE, SUCCESSION,
};
use crate::documents::debt_transfer::{DebtTransferHeader, DebtTransferRole};
use crate::documents::refund_demand::RefundDemandHeader;
use crate::documents::sales_invoice::model::SalesInvoiceHeader;
use crate::documents::succession::{Reorganization, SuccessionHeader};

/// The builder (to `print::samples::Samples`, on demand).
pub(crate) fn sample() -> print::samples::SampleSet {
    print::samples::on_demand(
        &[DEBT_TRANSFER, CLAIM_ASSIGNMENT, SUCCESSION, REFUND_DEMAND],
        samples,
    )
}

/// The params of `catalog.list`.
#[derive(Serialize)]
struct CatalogList {
    #[serde(rename = "type")]
    catalog_type: &'static str,
    limit: u32,
}

/// The params of `doc.new`, «на підставі» or not.
#[derive(Serialize)]
struct New<'a> {
    #[serde(rename = "type")]
    doc_type: &'static str,
    org: Id,
    date: Date,
    #[serde(rename = "basedOn", skip_serializing_if = "Option::is_none")]
    based_on: Option<&'a Value>,
}

/// The params of `doc.save`, a draft.
#[derive(Serialize)]
struct Save<'a> {
    doc: &'a Value,
    post: bool,
}

/// A new document of `doc_type` on `date` (from `doc.new`).
fn new(
    ctx: &mut WriteCtx<'_>,
    doc_type: &'static str,
    org: Id,
    date: Date,
    based_on: Option<&Value>,
) -> Result<Value> {
    let params = New {
        doc_type,
        org,
        date,
        based_on,
    };
    ctx.call_method("doc.new", serde_json::to_value(params)?)
}

/// Saves a draft, its id.
fn save(ctx: &mut WriteCtx<'_>, doc: &Value) -> Result<Id> {
    let saved = ctx.call_method("doc.save", serde_json::to_value(Save { doc, post: false })?)?;
    print::samples::id_of(&saved)
}

fn samples(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<BTreeMap<&'static str, Id>> {
    let mut out = BTreeMap::new();
    let Some(sale) = print::samples::posted(ctx, org, SALES_INVOICE, Some(false), 1)?
        .into_iter()
        .next()
    else {
        return Ok(out);
    };
    let sale = print::samples::document(ctx, &sale["id"])?;
    let buyer = sale["header"][SalesInvoiceHeader::F.counterparty.name()].clone();
    // Another counterparty with a contract: the new party of the samples.
    let params = CatalogList {
        catalog_type: Contract::CODE,
        limit: 1000,
    };
    let contracts = ctx.call_method("catalog.list", serde_json::to_value(params)?)?;
    let by = ContractData::F.counterparty.name();
    let Some(other) = contracts["items"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|c| c["data"][by] != buyer && c["data"][by].is_string())
        .cloned()
    else {
        return Ok(out);
    };
    let (party, contract) = (other["data"][by].clone(), other["id"].clone());
    let date = Date::from_ymd_opt(year, 12, 30)
        .ok_or_else(|| Error::internal("зразок заміни сторони: некоректна дата"))?;

    let t = DebtTransferHeader::F;
    let mut transfer = new(ctx, DEBT_TRANSFER, org, date, Some(&sale["id"]))?;
    transfer["header"][t.role.name()] = Value::from(DebtTransferRole::Creditor.code());
    transfer["header"][t.new_counterparty.name()] = party.clone();
    transfer["header"][t.new_contract.name()] = contract.clone();
    transfer["header"][t.amount.name()] = Value::from("1200");
    transfer["header"][t.transfer_agreement.name()] =
        Value::from(format!("№ ПБ-1 від 30.12.{year}"));
    out.insert(DEBT_TRANSFER, save(ctx, &transfer)?);

    let a = ClaimAssignmentHeader::F;
    let mut assignment = new(ctx, CLAIM_ASSIGNMENT, org, date, Some(&sale["id"]))?;
    assignment["header"][a.role.name()] = Value::from(AssignmentRole::Assignor.code());
    assignment["header"][a.new_counterparty.name()] = party.clone();
    assignment["header"][a.amount.name()] = Value::from("1200");
    assignment["header"][a.price.name()] = Value::from("1100");
    assignment["header"][a.assignment_agreement.name()] =
        Value::from(format!("№ ВВ-1 від 30.12.{year}"));
    out.insert(CLAIM_ASSIGNMENT, save(ctx, &assignment)?);

    // The buyer of the sale and its contract: a draft prints in the contract currency.
    let r = RefundDemandHeader::F;
    let mut demand = new(ctx, REFUND_DEMAND, org, date, None)?;
    demand["header"][r.counterparty.name()] = buyer.clone();
    demand["header"][r.contract.name()] =
        sale["header"][SalesInvoiceHeader::F.contract.name()].clone();
    demand["header"][r.cur_amount.name()] = Value::from("300");
    demand["header"][r.party_document.name()] =
        Value::from(format!("Вимога покупця № 12 від 29.12.{year}"));
    demand["header"][r.refund_details.name()] =
        Value::from("UA213223130000026007233566001, АТ «Перший Банк»");
    out.insert(REFUND_DEMAND, save(ctx, &demand)?);

    let s = SuccessionHeader::F;
    let mut succession = new(ctx, SUCCESSION, org, date, None)?;
    succession["header"][s.counterparty.name()] = buyer;
    succession["header"][s.successor.name()] = party;
    succession["header"][s.reorganization.name()] = Value::from(Reorganization::Accession.code());
    succession["header"][s.basis.name()] =
        Value::from(format!("Передавальний акт від 20.12.{year}"));
    out.insert(SUCCESSION, save(ctx, &succession)?);
    Ok(out)
}
