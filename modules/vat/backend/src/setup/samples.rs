//! Builds the sample «Уточнюючий розрахунок з ПДВ» for the print samples (`ledgerd print-samples`,
//! the server test `every_print_form_prints_on_the_demo_year`).
//!
//! The demo accountant files the demo year's reports with the «подано» mark alone
//! (`regforms::demo`), so the journal has no VAT return file, while a clarifying calculation takes
//! column 4 from the filed file. The builder therefore files the demo organization's November
//! return as a program file instead of the mark: it removes the mark (`regforms.filing.set`),
//! exports the return (`regforms.export J0200126`) and dates it on the deadline, the day the mark
//! gave. Then it finds a forgotten shipment of 27 November: a tax invoice of 10 000,00 + VAT
//! 2 000,00 dated by the first event (п. 187.1 ПКУ). The deadline of the November return is 20
//! December, moved from a day off to the next working day (п. 203.1, 49.20 ПКУ), so the error is
//! corrected on 29 December by a clarifying calculation (п. 50.1 ПКУ): column 4 is the filed
//! return, column 5 the books, column 6 the difference. Catalog items get the suffix «(зразок)»;
//! the server runs the builder in a savepoint that it rolls back. Every document goes through the
//! RPC methods the clients use.

use std::collections::BTreeMap;

use engine::core_catalogs::{
    CONTRACT_KIND_SALE, ContractData, CounterpartyData, CounterpartyKind, ItemData, ItemKind, Unit,
};
use engine::kinds::{Contract, Counterparty, Item};
use engine::prelude::*;
use engine::typed::{Body, Kind, Ref};
use engine::vat::VatRate;
use kernel::NetAmount;

use crate::invoices::documents::rows::{InvoiceRow, InvoiceTables};
use crate::invoices::documents::tax_invoice::{TaxInvoice, TaxInvoiceHeader};
use crate::model::codes::FirstEvent;
use crate::vat_return::documents::vat_correction::{
    VAT_CORRECTION, VatCorrectionHeader, return_filing_deadline,
};

/// Document types the builder covers.
pub const TYPES: &[&str] = &[VAT_CORRECTION];

pub fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<print::samples::Samples>(print::samples::sample(TYPES, build));
}

fn id_of(v: &Value) -> Result<Id> {
    v["id"]
        .as_str()
        // saturate(own_value): demo database: the id in the server's own answer; a missing id is
        // reported just below (ok_or_else)
        .and_then(|s| Id::parse(s).ok())
        .ok_or_else(|| Error::internal("зразок уточнюючого розрахунку: немає id"))
}

fn item(ctx: &mut WriteCtx<'_>, ty: &str, name: &str, data: Body) -> Result<Id> {
    let v = ctx.call_method(
        "catalog.save",
        json!({"type": ty, "item": {"name": name, "data": Value::from(data)}}),
    )?;
    id_of(&v)
}

/// Saves and posts a document of `org` (`doc.save`): its header and tables, when it has them.
pub(super) fn post_doc(
    ctx: &mut WriteCtx<'_>,
    doc_type: &str,
    org: Id,
    date: Date,
    header: Option<Body>,
    tables: Option<Body>,
) -> Result<Value> {
    let mut doc = json!({"type": doc_type, "org": org, "date": date});
    if let Some(header) = header {
        doc["header"] = header.into();
    }
    if let Some(tables) = tables {
        doc["tables"] = tables.into();
    }
    // Computes the lines from the books with «Заповнити», as the form runs it.
    let doc = engine::demo::run_form_commands(ctx, doc, engine::demo::FormRun::Typed)?;
    ctx.call_method("doc.save", json!({"doc": doc, "post": true}))
}

/// Builds the clarifying calculation of November of `year` for `org`.
pub fn build(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<BTreeMap<String, Id>> {
    let bad_year = || Error::internal("зразок уточнюючого розрахунку: некоректний рік");
    let period = Period::new(year, 11).map_err(|_| bad_year())?;
    let shipped = Date::from_ymd_opt(year, 11, 27).ok_or_else(bad_year)?;
    let filed_on = {
        let read = ctx.read();
        return_filing_deadline(
            &read,
            &org,
            &engine::calendar::NormCalendar::load(&read)?,
            period,
        )?
    };
    let date = Date::from_ymd_opt(year, 12, 29).ok_or_else(bad_year)?;
    let org_s = org.to_string();

    // The demo accountant marked the November return filed on its deadline. A mark counts as a
    // filing, so a second «звітна» would be rejected (п. 50.1 ПКУ, `regforms::service`). Instead,
    // the same filing becomes the program's file, which supplies column 4 of the clarifying
    // calculation.
    let report = json!({"org": org_s, "form": "J0200126", "period": period.to_string()});
    let mut unmark = report.clone();
    unmark["filed"] = Value::Bool(false);
    ctx.call_method("regforms.filing.set", unmark)?;
    // Exports the November return as the books stand before the forgotten invoice.
    let exported = ctx.call_method("regforms.export", report)?;
    // The journal dates a file by the export day, which in a sample run is the real today. So the
    // sample dates the filing on the deadline, and the printed basis («декларація за …, подана …»)
    // is the same on every run. The caller's savepoint is rolled back.
    let package = exported["packageId"]
        .as_str()
        .ok_or_else(|| Error::internal("зразок уточнюючого розрахунку: немає пакета декларації"))?;
    let package = Id::parse(package).map_err(|_| {
        Error::internal("зразок уточнюючого розрахунку: некоректний пакет декларації")
    })?;
    // The return is filed on its deadline (the journal of the DPS forms is the table of `regforms`:
    // written through its API).
    regforms::journal::set_filled_on(ctx, &org, &package, filed_on)
        .map_err(|e| Error::internal(format!("зразок уточнюючого розрахунку: {e}")))?;

    let cp = CounterpartyData::F;
    let buyer = item(
        ctx,
        Counterparty::CODE,
        "ТОВ «Покупець» (зразок)",
        Body::new()
            .set(cp.kind, CounterpartyKind::Legal)
            .set(cp.edrpou, "41000321".into())
            .set(cp.ipn, "410003210001".into())
            .set(cp.vat_payer, true),
    )?;
    let c = ContractData::F;
    let contract = item(
        ctx,
        Contract::CODE,
        "Договір поставки № ЗР-1 (зразок)",
        Body::new()
            .set(c.counterparty, Ref::new(buyer))
            .set(c.kind, CONTRACT_KIND_SALE.into())
            .set(c.org, Ref::new(org)),
    )?;
    let unit = ctx
        .require_catalog_by_code(Unit::CODE, Unit::PCS.code())?
        .id;
    let i = ItemData::F;
    let goods = item(
        ctx,
        Item::CODE,
        "Стелаж складський (зразок)",
        Body::new()
            .set(i.kind, ItemKind::Goods)
            .set(i.unit, Ref::new(unit))
            .set(i.vat_rate, VatRate::Twenty)
            .set(i.uktzed, "9403".into()),
    )?;
    // The forgotten shipment: tax liabilities on the date of the first event (п. 187.1 ПКУ).
    let h = TaxInvoiceHeader::F;
    let r = InvoiceRow::F;
    let invoice = Body::new()
        .set(h.counterparty, Ref::new(buyer))
        .set(h.contract, Ref::new(contract))
        .set(h.first_event, FirstEvent::Shipment);
    let rows = Body::new().table(
        InvoiceTables::F.goods,
        [Body::new()
            .set(r.item, Ref::new(goods))
            .set(r.amount, NetAmount::from_amount(Amount::from_int(10_000)))
            .set(r.vat_rate, VatRate::Twenty)],
    );
    post_doc(
        ctx,
        TaxInvoice::CODE,
        org,
        shipped,
        Some(invoice),
        Some(rows),
    )?;

    let correction = Body::new().set(VatCorrectionHeader::F.period, period);
    let saved = post_doc(ctx, VAT_CORRECTION, org, date, Some(correction), None)?;
    let mut out = BTreeMap::new();
    out.insert(VAT_CORRECTION.to_string(), id_of(&saved)?);
    Ok(out)
}
