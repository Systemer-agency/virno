//! Builds the sample «Річний перерахунок частки ПДВ (п. 199.4)» and «Заява зі скаргою (Д6)»
//! documents for the print samples (`ledgerd print-samples`, the server test
//! `every_print_form_prints_on_the_demo_year`).
//!
//! The demo year has no purchases used partly in taxable supplies. So the builder enters the share
//! of the year before (40 %, in the VAT section of the accounting policy) and adds, in December of
//! the demo year, the act of a lease (its first event) and the incoming tax invoice for the lease
//! of an office used in both kinds of supplies («Частково в оподатковуваних операціях»), the
//! consolidated tax invoice of type 08 code 2 and the recalculation of 31 December by the demo
//! year's supplies. It also adds an application with a complaint about a supplier that has not
//! registered its tax invoice. Catalog items get the suffix «(зразок)»; the server runs the builder
//! in a savepoint that it rolls back. Every document goes through the RPC methods the clients use.

use std::collections::BTreeMap;

use engine::acc;
use engine::core_catalogs::{
    CONTRACT_KIND_PURCHASE, ContractData, ContractVatMode, CounterpartyData, CounterpartyKind,
    ExpenseItemData, ExpenseKind, ItemData, ItemKind, Unit,
};
use engine::kinds::{Contract, Counterparty, ExpenseItem, Item};
use engine::prelude::*;
use engine::typed::{Body, Kind, Ref};
use engine::vat::VatRate;
use kernel::NetAmount;

use super::samples::post_doc;
use crate::invoices::documents::incoming_tax_invoice::{
    IncomingTaxInvoice, IncomingTaxInvoiceHeader,
};
use crate::invoices::documents::rows::{InvoiceQty, InvoiceRow, InvoiceTables};
use crate::invoices::documents::tax_invoice::{TaxInvoice, TaxInvoiceHeader};
use crate::model::codes::{Consolidated, CreditUsage, FirstEvent};
use crate::model::reasons::ReasonType;
use crate::vat_return::documents::complaint::{
    COMPLAINT, ComplaintHeader, ComplaintKind, ComplaintRow, ComplaintTables,
};
use crate::vat_return::documents::share_recalc::SHARE_RECALC;

/// Document types the builder covers.
pub const TYPES: &[&str] = &[SHARE_RECALC, COMPLAINT];

pub fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<print::samples::Samples>(print::samples::sample(TYPES, build));
}

fn id_of(v: &Value) -> Result<Id> {
    v["id"]
        .as_str()
        // saturate(own_value): demo database: the id in the server's own answer; a missing id is
        // reported just below (ok_or_else)
        .and_then(|s| Id::parse(s).ok())
        .ok_or_else(|| Error::internal("зразок перерахунку частки ПДВ: немає id"))
}

fn item(ctx: &mut WriteCtx<'_>, ty: &str, name: &str, data: Body) -> Result<Id> {
    let v = ctx.call_method(
        "catalog.save",
        json!({"type": ty, "item": {"name": name, "data": Value::from(data)}}),
    )?;
    id_of(&v)
}

/// The card of a legal entity that is a VAT payer.
fn vat_payer(edrpou: &str, ipn: &str) -> Body {
    let f = CounterpartyData::F;
    Body::new()
        .set(f.kind, CounterpartyKind::Legal)
        .set(f.edrpou, edrpou.into())
        .set(f.ipn, ipn.into())
        .set(f.vat_payer, true)
}

fn post(ctx: &mut WriteCtx<'_>, doc: Value) -> Result<Value> {
    ctx.call_method("doc.save", json!({"doc": doc, "post": true}))
}

/// Builds the samples for `org` in December of `year`.
pub fn build(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<BTreeMap<String, Id>> {
    let day = |d: u32| {
        Date::from_ymd_opt(year, 12, d)
            .ok_or_else(|| Error::internal("зразок перерахунку частки ПДВ: некоректний рік"))
    };
    let org_s = org.to_string();
    let service = ctx
        .require_catalog_by_code(Unit::CODE, Unit::SERVICE.code())?
        .id;
    // The share of the year before the demo year, entered as a payer that starts accounting in the
    // program would (п. 199.2 ПКУ; the demo database has no supplies of that year): 40 %.
    let jan = Date::from_ymd_opt(year, 1, 1)
        .ok_or_else(|| Error::internal("зразок перерахунку частки ПДВ: некоректний рік"))?;
    let mut policy = ctx.policy(&org, jan)?;
    let mut section = serde_json::Map::new();
    section.insert(crate::model::policy::SHARE_OPTION.into(), json!("40"));
    section.insert(
        crate::model::policy::SHARE_YEAR_OPTION.into(),
        json!(year - 1),
    );
    policy.merge_json(crate::model::MODULE, Value::Object(section));
    ctx.set_policy_with_warnings(&org, jan, &policy)?;
    // A lease used in both kinds of supplies (ст. 199 ПКУ).
    let landlord = item(
        ctx,
        Counterparty::CODE,
        "ТОВ «Офіс-центр» (зразок)",
        vat_payer("45000004", "450000040004"),
    )?;
    let i = ItemData::F;
    let office = item(
        ctx,
        Item::CODE,
        "Оренда офісного приміщення (зразок)",
        Body::new()
            .set(i.kind, ItemKind::Service)
            .set(i.unit, Ref::new(service))
            .set(i.vat_rate, VatRate::Twenty)
            .set(i.dkpp, "68.20".into()),
    )?;
    // The lease act is the first event of the purchase (п. 198.2 ПКУ), and the credit and the
    // compensating liabilities follow it.
    let c = ContractData::F;
    let lease = item(
        ctx,
        Contract::CODE,
        "Договір оренди офісу (зразок)",
        Body::new()
            .set(c.org, Ref::new(org))
            .set(c.counterparty, Ref::new(landlord))
            .set(c.kind, CONTRACT_KIND_PURCHASE.into())
            .set(c.vat_mode, ContractVatMode::Excluded),
    )?;
    let e = ExpenseItemData::F;
    let rent = item(
        ctx,
        ExpenseItem::CODE,
        "Оренда офісу (зразок)",
        Body::new()
            .set(e.account, acc::ADMINISTRATIVE_EXPENSES.account())
            .set(e.kind, ExpenseKind::Admin),
    )?;
    // The purchase document of goods and services of the application (`Cap::GoodsReceipt`,
    // «Надходження товарів і послуг»): the VAT module does not name a document of trade.
    let receipt = ctx
        .app()
        .documents_with(crate::model::sources::GOODS_RECEIPT)
        .first()
        .cloned()
        .ok_or_else(|| {
            Error::internal("зразок перерахунку частки ПДВ: немає документа надходження")
        })?;
    // `json!`, not a structure: this is a trade document, whose structure the VAT module cannot see
    // (module boundaries)
    post(
        ctx,
        json!({"type": receipt, "org": org_s, "date": day(1)?,
               "header": {"counterparty": landlord, "contract": lease, "vatMode": "EXCLUDED"},
               "tables": {"services": [{"item": office, "qty": "1", "price": "50000",
                                         "expense": {"analytics": {"expense_item": rent}}}]}}),
    )?;
    let r = InvoiceRow::F;
    let f = IncomingTaxInvoiceHeader::F;
    let header = Body::new()
        .set(f.counterparty, Ref::new(landlord))
        .set(f.contract, Ref::new(lease))
        .set(f.supplier_number, "41".into())
        .set(f.supplier_date, day(2)?)
        .set(f.registration_date, day(2)?)
        .set(f.credit_usage, CreditUsage::Mixed);
    let rows = Body::new().table(
        InvoiceTables::F.goods,
        [Body::new()
            .set(r.item, Ref::new(office))
            .set(r.qty, InvoiceQty::ONE)
            .set(
                r.price,
                crate::invoices::documents::rows::InvoicePrice::of_price(Price::from_int(50_000)),
            )
            .set(r.vat_rate, VatRate::Twenty)],
    );
    let incoming = post_doc(
        ctx,
        IncomingTaxInvoice::CODE,
        org,
        day(2)?,
        Some(header),
        Some(rows),
    )?;
    let incoming_id = id_of(&incoming)?;
    // The consolidated tax invoice of type 08 code 2 on the compensating liabilities of the lease.
    let events = crate::invoices::queries::first_event::load_special(
        &ctx.read(),
        &org,
        Date::from_ymd_opt(year, 12, 1).ok_or_else(|| Error::internal("некоректний рік"))?,
        Date::from_ymd_opt(year, 12, 31).ok_or_else(|| Error::internal("некоректний рік"))?,
    )?;
    let (gross, vat) = events
        .iter()
        .filter(|e| e.recorder == incoming_id)
        .fold((Amount::ZERO, Amount::ZERO), |(g, v), e| {
            (g + e.gross, v + e.vat)
        });
    if vat.is_positive() {
        let h = TaxInvoiceHeader::F;
        let header = Body::new()
            .set(h.first_event, FirstEvent::Other)
            .set(h.reason_type, ReasonType::NotObjectSupplies)
            .set(h.consolidated, Consolidated::PartialUse)
            .set(h.source_document, engine::typed::Link::new(incoming_id))
            .set(
                h.source_documents,
                vec![engine::typed::Link::new(incoming_id)],
            );
        let rows = Body::new().table(
            InvoiceTables::F.goods,
            [Body::new()
                .set(r.item, Ref::new(office))
                .set(r.qty, InvoiceQty::ONE)
                .set(r.amount, NetAmount::from_amount(gross - vat))
                .set(r.vat_rate, VatRate::Twenty)
                .set(r.vat, vat)],
        );
        post_doc(
            ctx,
            TaxInvoice::CODE,
            org,
            day(31)?,
            Some(header),
            Some(rows),
        )?;
    }
    let recalc = post_doc(ctx, SHARE_RECALC, org, day(31)?, None, None)?;
    // An application with a complaint on a supplier that has not registered its tax invoice.
    let supplier = item(
        ctx,
        Counterparty::CODE,
        "ТОВ «Постачальник» (зразок)",
        vat_payer("46000006", "460000060006"),
    )?;
    let k = ComplaintRow::F;
    let row = Body::new()
        .set(k.kind, ComplaintKind::TaxInvoice)
        .set(k.counterparty, Ref::new(supplier))
        .set(k.doc_date, day(3)?)
        .text(k.base, Amount::from_int(10_000))
        .text(k.vat, Amount::from_int(2_000))
        .set(
            k.description,
            "Продавець не зареєстрував податкову накладну в ЄРПН на першу подію (оплата), граничний строк реєстрації минув (п. 201.10 ПКУ)".into(),
        );
    let complaint = post_doc(
        ctx,
        COMPLAINT,
        org,
        day(31)?,
        Some(Body::new().set(ComplaintHeader::F.sheets, 2)),
        Some(Body::new().table(ComplaintTables::F.rows, [row])),
    )?;
    let mut out = BTreeMap::new();
    out.insert(SHARE_RECALC.to_string(), id_of(&recalc)?);
    out.insert(COMPLAINT.to_string(), id_of(&complaint)?);
    Ok(out)
}
