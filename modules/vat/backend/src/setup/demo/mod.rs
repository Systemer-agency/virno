//! The parts of the demo templates written by the module (`engine::demo`): the VAT payer's data
//! table, the tax invoices of every month by the first event and their registration in ЄРПН, the
//! suppliers' tax invoices of the receipts the trade part leaves in `vat.incoming`, and the VAT
//! payable left due (`TaxDue`) or for the top-up of СЕА (`vat.topup`).
//!
//! The story parts handle the years after the story year themselves (`.multi_year()`): the one-off
//! events of the story happen in its year only (`demo.once`), while the routine (the tax invoices
//! of the whole organization, their registration, the VAT due, the top-up of СЕА, the annual
//! recalculation of the share) repeats every month or year. The volume layer (`volume`) adds the
//! suppliers' tax invoices of the volume receipts, the codes of the volume items in the data table
//! and the check that every document of a month is registered.
//!
//! The parts save documents and cards through their structures ([`Body`]: the keys in the order and
//! the form that the snapshots of the demo databases keep); the parameters of the RPC methods
//! (`vat.erpn.*`, `vat.dataTable.*`, `policy.*`) stay `json!`, gathered in the helpers below.

mod it_diia;
mod production;
mod trade;
mod volume;

use crate::invoices::documents::tax_invoice::TaxInvoiceHeader;
use crate::model::reasons::ReasonType;
use chrono::NaiveDate;
use engine::acc;
use engine::accounting::docs::AccountLine;
use engine::demo::vol::VolSupplier;
use engine::demo::{Demo, DemoPart, IncomingInvoice, amount_of, id_of};
use engine::kinds::Tax;
use engine::prelude::*;
use engine::typed::{Body, Kind, SubcontoValue, TypedRow};
use serde::{Deserialize, Serialize};

use crate::invoices::documents::TAX_INVOICE;
use crate::invoices::documents::incoming_tax_invoice::{
    IncomingTaxInvoice, IncomingTaxInvoiceHeader,
};
use crate::invoices::registers::erpn::data_table::DataCode;
use crate::invoices::registers::erpn::{self, Submitted};
use crate::model::codes::CreditUsage;

/// Adds `part` to every template of `templates`, in their order.
fn part_of(m: &mut ModuleBuilder<'_>, templates: &[&'static str], part: DemoPart) {
    for template in templates {
        m.demo(DemoPart { template, ..part });
    }
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    production::register(m);
    it_diia::register(m);
    trade::register(m);
    volume::register(m);
    // This is the key under which the VAT part left the top-up of СЕА before the hand-over was
    // typed: a session saved back then still passes it to the cash part.
    m.demo_former_key::<engine::demo::VatTopup>("vat.topup");
    // These are the keys by which the VAT part took its hand-overs before they were typed: a
    // session saved back then still gives the receipts left and not yet taken to the part that
    // takes them.
    m.demo_former_key::<IncomingInvoice>("vat.incoming")
        .demo_former_key::<engine::demo::ReverseChargeReceipt>("vat.reverse_charge")
        .demo_former_key::<engine::demo::InvoiceOfAct>("vat.invoice_of");
}

/// The header of a draft (`doc.new`, «на підставі») for setting fields: the keys already set keep
/// their place, and a new key goes after them.
pub(crate) fn header_of(doc: &mut Value) -> Body {
    if let Value::Object(row) = doc["header"].take() {
        Body::from_row(row)
    } else {
        Body::new()
    }
}

/// A draft of the supplier's tax invoice «на підставі» a receipt, to be posted. It is booked on
/// `date` (the day it is registered in ЄРПН), with the supplier's number and the date it was drawn
/// up (`supplier_date`, the receipt's if `None`), and used partly in taxable supplies when `mixed`
/// (ст. 199 ПКУ).
pub(crate) fn incoming_invoice(
    demo: &mut Demo<'_, '_>,
    receipt: Id,
    date: NaiveDate,
    number: String,
    supplier_date: Option<NaiveDate>,
    mixed: bool,
) -> Result<Value> {
    let mut inv = demo.based_on(IncomingTaxInvoice::CODE, receipt)?;
    inv["date"] = json!(date);
    let f = IncomingTaxInvoiceHeader::F;
    let mut h = header_of(&mut inv)
        .set(f.supplier_number, number)
        .opt(f.supplier_date, supplier_date)
        .set(f.registration_date, date);
    if mixed {
        h = h.set(f.credit_usage, CreditUsage::Mixed);
    }
    inv["header"] = h.into();
    Ok(inv)
}

/// Sets the share of the taxable supplies of the previous year `year` (п. 199.2 ПКУ) in the VAT
/// section of the policy from 1 January of the running year (or from a later start of accounting,
/// `Demo::policy_from`). `share` is passed as it travels (the text of the template or the actual
/// share from the recalculation of that year).
pub(crate) fn set_previous_share(demo: &mut Demo<'_, '_>, share: Value, year: i32) -> Result<()> {
    let from = demo.policy_from()?.to_string();
    let mut policy = demo.call("policy.get", json!({"org": demo.org, "date": from}))?;
    if let Value::Object(o) = &mut policy {
        o.remove("validFrom");
        o.remove("org");
    }
    policy["vat"][crate::model::policy::SHARE_OPTION] = share;
    policy["vat"][crate::model::policy::SHARE_YEAR_OPTION] = json!(year);
    demo.call(
        "policy.set",
        json!({"org": demo.org, "validFrom": from, "policy": policy}),
    )?;
    Ok(())
}

/// The VAT return of `period` as the module computes it (`vat.declaration.get`).
pub(crate) fn declaration(demo: &mut Demo<'_, '_>, period: Period) -> Result<Value> {
    demo.call(
        "vat.declaration.get",
        json!({"org": demo.org, "period": period}),
    )
}

/// The VAT payable of `period` (declaration line 25).
pub(crate) fn payable(demo: &mut Demo<'_, '_>, period: Period) -> Result<Amount> {
    let decl = declaration(demo, period)?;
    amount_of(&decl, "payable")
}

/// Leaves `amount` for the cash part ([`engine::demo::VatTopup`]) to top up СЕА with.
pub(crate) fn put_topup(demo: &mut Demo<'_, '_>, amount: Amount) -> Result<()> {
    demo.leave(&engine::demo::VatTopup { amount })
}

/// Leaves the VAT payable of the running month for the cash part to top up СЕА with.
pub(crate) fn leave_topup(demo: &mut Demo<'_, '_>) -> Result<()> {
    let payable = payable(demo, demo.running_period()?)?;
    let amount = cover_registrations(demo, payable)?;
    put_topup(demo, amount)
}

/// The VAT payable before the start of accounting (line 25 of the last return of the previous
/// program): the credit balance of 641 «ПДВ» in the opening balances that the template collects
/// (`opening.accounts`), with `cr` as its shortest text.
pub(crate) fn push_opening_vat(demo: &mut Demo<'_, '_>, cr: Amount) -> Result<()> {
    let vat = demo.by_code(Tax::CODE, Tax::VAT.code())?;
    let f = AccountLine::F;
    let row = Body::new()
        .set(f.account, acc::TAXES.account())
        .set(f.sub1, SubcontoValue::Ref(vat))
        .text(f.cr, cr);
    demo.push("opening.accounts", Value::from(row))
}

/// The top-up of СЕА on the 28th that lets every document of the running month still to be
/// registered pass the registration limit (ΣНакл, п. 200¹.3 ПКУ). With the volume off it is the VAT
/// payable as the story computed it (its documents fit by construction). With the volume it is the
/// larger of the payable and the VAT by which the month's unregistered tax invoices and increasing
/// adjustments exceed the limit on the 28th, rounded up to a hryvnia (the suppliers' tax invoices
/// registered after the 28th count in the return, not in the limit of that day).
pub(crate) fn cover_registrations(demo: &mut Demo<'_, '_>, payable: Amount) -> Result<Amount> {
    if !demo.volume().is_on() {
        return Ok(payable);
    }
    let period = demo.running_period()?;
    let d28 = demo.day(28)?;
    let held = held_back(demo);
    let ctx = demo.ctx.read();
    let limit = crate::sea::balance(&ctx, &demo.org, d28)?.balance;
    let mut pending = Amount::ZERO;
    for d in month_documents(&ctx, demo.org, period)? {
        let increase = d.doc_type == TAX_INVOICE
            || crate::invoices::documents::tax_adjustment::is_increase(&d)?;
        // A blank reason is not type 14.
        let own = d.header.read(TaxInvoiceHeader::F.reason_type)?
            != Some(ReasonType::NonresidentServices);
        let registered =
            erpn::submission(&ctx, &d.id)?.is_some_and(|r| r.status == Submitted::Registered);
        if increase && own && !registered && !held.contains(&d.id) {
            pending += d
                .totals
                .read(crate::invoices::documents::rows::InvoiceTotals::F.vat)?
                // saturate: the demo database holds a value the template itself wrote; a blank VAT
                // is zero
                .unwrap_or(Amount::ZERO);
        }
    }
    let short = Amount::new((pending - limit).decimal().ceil());
    Ok(if short > payable { short } else { payable })
}

/// The posted tax invoices and adjustments of `period`, in order.
pub(crate) fn month_documents(ctx: &ReadCtx<'_>, org: Id, period: Period) -> Result<Vec<Document>> {
    Ok(
        crate::invoices::registers::erpn::simulator::issued_documents(
            ctx,
            &org,
            period.first_day(),
            period.last_day(),
        )?
        .into_iter()
        .filter(Document::is_posted)
        .collect(),
    )
}

/// The tax invoice the story holds back from ЄРПН on purpose (registered late) and its
/// adjustments (`vat.late`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Late {
    pub held: Id,
    pub adjustments: Vec<Id>,
}

/// The key of [`Late`].
pub(crate) const LATE: &str = "vat.late";

/// The documents the story holds back from ЄРПН on purpose ([`Late`]).
pub(crate) fn held_back(demo: &Demo<'_, '_>) -> Vec<Id> {
    let Some(late) = demo
        .get(LATE)
        // saturate: the demo database holds a value the template itself wrote; any other shape
        // counts as none
        .and_then(|v| serde_json::from_value::<Late>(v.clone()).ok())
    else {
        return Vec::new();
    };
    std::iter::once(late.held).chain(late.adjustments).collect()
}

/// Submits a document to ЄРПН on `date` (`vat.erpn.submit`): the answer of the register.
pub(crate) fn erpn_submit(demo: &mut Demo<'_, '_>, doc: Id, date: NaiveDate) -> Result<Value> {
    demo.call("vat.erpn.submit", json!({"id": doc, "date": date}))
}

/// Explains a suspended document on `date` (`vat.erpn.explain`): the answer of the register.
pub(crate) fn erpn_explain(
    demo: &mut Demo<'_, '_>,
    doc: Id,
    text: &str,
    date: NaiveDate,
) -> Result<Value> {
    demo.call(
        "vat.erpn.explain",
        json!({"id": doc, "text": text, "date": date}),
    )
}

/// The buyer registers a decreasing adjustment on `date` (`vat.erpn.registerByBuyer`).
pub(crate) fn register_by_buyer(demo: &mut Demo<'_, '_>, doc: Id, date: NaiveDate) -> Result<()> {
    demo.call("vat.erpn.registerByBuyer", json!({"id": doc, "date": date}))?;
    Ok(())
}

/// Registers a tax invoice in ЄРПН on `date`; anything but «registered» stops the seeding. With the
/// volume, a tax invoice suspended by the risk criteria (a total far above the average of the
/// story's months) is explained the same day, as an accountant does.
pub(crate) fn register_invoice(
    demo: &mut Demo<'_, '_>,
    doc: Id,
    date: chrono::NaiveDate,
) -> Result<()> {
    let mut r = erpn_submit(demo, doc, date)?;
    if r["status"] == "SUSPENDED" && demo.volume().is_on() {
        r = volume::explain(demo, doc, date)?;
    }
    if waits_for_topup(
        demo,
        r["status"] == "REJECTED" && !r["seaShortage"].is_null(),
    ) {
        return Ok(());
    }
    if r["status"] != "REGISTERED" {
        return Err(Error::business(format!(
            "Демо-дані не створено: податкову накладну не зареєстровано в ЄРПН: {}",
            // saturate: the demo database: a rejection without a reason gives none in the error
            r["reason"].as_str().unwrap_or_default()
        )));
    }
    Ok(())
}

/// The day a document of the month is submitted to ЄРПН: `on`, or the date of a document drawn
/// up later.
pub(crate) fn submit_on(
    demo: &Demo<'_, '_>,
    doc: Id,
    on: chrono::NaiveDate,
) -> Result<chrono::NaiveDate> {
    Ok(demo.ctx.read().document(&doc)?.date.max(on))
}

/// Whether a document waits for the top-up instead of stopping the seeding: with the volume, ЄРПН
/// did not accept it for lack of the registration limit (`rejected_for_sea_shortage`) and nobody
/// topped up СЕА this month (`vat.topup` left untaken: the cash part of the template has no top-up
/// in this month), as in a company whose accountant has not paid it yet.
pub(crate) fn waits_for_topup(demo: &Demo<'_, '_>, rejected_for_sea_shortage: bool) -> bool {
    demo.volume().is_on()
        && rejected_for_sea_shortage
        && demo.has_handover::<engine::demo::VatTopup>()
}

/// Submits an adjustment to ЄРПН on `date`; a decreasing one is registered by the buyer the same
/// day.
pub(crate) fn submit_adjustment(
    demo: &mut Demo<'_, '_>,
    doc_id: Id,
    date: chrono::NaiveDate,
) -> Result<()> {
    let r = erpn_submit(demo, doc_id, date)?;
    if r["status"] == "AWAITING_BUYER" {
        register_by_buyer(demo, doc_id, date)?;
    }
    Ok(())
}

/// Generates the month's tax invoices by the first event (п. 187.1 ПКУ) as drafts and returns them
/// in order, to review before posting.
pub(crate) fn generated(demo: &mut Demo<'_, '_>) -> Result<Vec<Value>> {
    let period = demo.running_period()?;
    generate(demo, period, false)
}

/// Runs «Сформувати ПН» for `period` (`vat.taxInvoice.generate`), posted or as drafts, and returns
/// the created documents in order as `Document` envelopes, without the signed sums of the response
/// (`signedTotal`, `signedVat`: a reading of the register, not a field of the document), so a draft
/// goes back to `doc.save` as it is (the strict params).
pub(crate) fn generate(demo: &mut Demo<'_, '_>, period: Period, post: bool) -> Result<Vec<Value>> {
    let generated = demo.call(
        "vat.taxInvoice.generate",
        json!({"org": demo.org, "period": period, "post": post}),
    )?;
    // saturate: the demo database: a response without the list created none
    let mut created = generated["created"].as_array().cloned().unwrap_or_default();
    for doc in &mut created {
        if let Value::Object(map) = doc {
            map.remove("signedTotal");
            map.remove("signedVat");
        }
    }
    Ok(created)
}

/// The identifiers of the posted documents of `doc_type` among `posted`.
pub(crate) fn of_type(posted: &[Value], doc_type: &str) -> Result<Vec<Id>> {
    posted
        .iter()
        .filter(|d| d["type"] == doc_type)
        .map(id_of)
        .collect()
}

/// Takes the story's receipts that the other parts left ([`IncomingInvoice`]) and leaves the
/// receipts of the volume suppliers (`vol.suppliers`) for the volume part, which numbers and dates
/// their tax invoices itself. With the volume off, every receipt is the story's.
pub(crate) fn take_story_incoming(demo: &mut Demo<'_, '_>) -> Result<Vec<IncomingInvoice>> {
    let all = demo.take_handovers::<IncomingInvoice>()?;
    let (story, volume) = split_incoming(demo, all)?;
    demo.put_handovers(&volume)?;
    Ok(story)
}

/// Splits the receipts of `entries` into the story's and the volume suppliers'.
pub(crate) fn split_incoming(
    demo: &Demo<'_, '_>,
    entries: Vec<IncomingInvoice>,
) -> Result<(Vec<IncomingInvoice>, Vec<IncomingInvoice>)> {
    let suppliers: Vec<VolSupplier> = demo.vol()?;
    if suppliers.is_empty() {
        return Ok((entries, Vec::new()));
    }
    let ctx = demo.ctx.read();
    let (mut story, mut volume) = (Vec::new(), Vec::new());
    for e in entries {
        let receipt = ctx.document(&e.doc)?;
        let cp = receipt.header.get_id("counterparty")?;
        if cp.is_some_and(|cp| suppliers.iter().any(|s| s.cp == cp)) {
            volume.push(e);
        } else {
            story.push(e);
        }
    }
    Ok((story, volume))
}

/// An УКТЗЕД/ДКПП code of the VAT payer's data table.
pub(crate) fn uktzed(code: &str) -> DataCode {
    DataCode {
        kind: "UKTZED".into(),
        code: code.into(),
    }
}

/// A КВЕД code of the VAT payer's data table.
pub(crate) fn kved(code: &str) -> DataCode {
    DataCode {
        kind: "KVED".into(),
        code: code.into(),
    }
}

/// Replaces the VAT payer's data table (`vat.dataTable.set`).
pub(crate) fn set_data_table(demo: &mut Demo<'_, '_>, codes: &[DataCode]) -> Result<()> {
    demo.call(
        "vat.dataTable.set",
        json!({"org": demo.org, "codes": codes}),
    )?;
    Ok(())
}

/// Adds УКТЗЕД/ДКПП codes to the VAT payer's data table (the codes already there stay).
pub(crate) fn add_data_codes(demo: &mut Demo<'_, '_>, codes: &[String]) -> Result<()> {
    let table = demo.call("vat.dataTable.get", json!({"org": demo.org}))?;
    // saturate: the demo database: a response without the codes has none
    let mut all: Vec<DataCode> = serde_json::from_value(table["codes"].clone()).unwrap_or_default();
    let mut added = false;
    for code in codes {
        let row = uktzed(code);
        if !all.contains(&row) {
            all.push(row);
            added = true;
        }
    }
    if added {
        set_data_table(demo, &all)?;
    }
    Ok(())
}
