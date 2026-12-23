//! `demo_it_diia`: the VAT of the IT company: the landlord's tax invoice, the tax invoice of type
//! 14 for a nonresident's subscription (п. 208.2 ПКУ) and the tax invoice for the act to the
//! Ukrainian customer; the export of services is not an object of VAT (the timeline is in
//! `mod-demo/src/templates/it_diia.rs`).
//!
//! The office and the SaaS serve every contract of the company (the taxable act to the Ukrainian
//! customer and the export of services that is not an object of VAT), so both are used «частково в
//! оподатковуваних операціях» (ст. 199 ПКУ). The compensating liabilities are VAT × (100 − the
//! share of the previous year) %, and that share is entered in the accounting policy (the database
//! starts in the demo year, п. 199.2). «Сформувати ПН» draws up the consolidated tax invoice of
//! type 08 code 2, which is registered on the last day of the month. In December the annual
//! recalculation of п. 199.4 ПКУ takes the volumes of the months before the start of accounting,
//! and its adjustments are registered.

use engine::demo::{Demo, DemoPart, TaxDue, amount_of, id_in, id_of};
use engine::kinds::Tax;
use engine::prelude::*;
use engine::typed::{Body, Kind};

use super::{header_of, kved, uktzed};
use crate::invoices::documents::tax_invoice::{TaxInvoice, TaxInvoiceHeader};
use crate::model::codes::CreditUsage;

const T: &str = "demo_it_diia";

/// VAT payable for the month before the start of accounting (the opening balance from the previous
/// program): 20 000 − 8 000 (the type 14 invoice is both a liability and a credit).
const VAT_PAYABLE: i64 = 12_000;

/// The share of the taxable supplies of the previous year, percent (п. 199.2 ПКУ), from the
/// previous program (fictional): 1 200 000 / 10 000 000.
pub const PREVIOUS_YEAR_SHARE: &str = "12";

/// The volumes of one month of the year before the start of accounting, for the recalculation of
/// п. 199.4 ПКУ (fictional, from the previous program): the taxable act to the Ukrainian customer
/// and the export of services (`(taxable, total)`, lines 1.1 and 5 of the returns).
pub const PRIOR_MONTH_TAXABLE: i64 = 100_000;
pub const PRIOR_MONTH_TOTAL: i64 = 700_000;

pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.demo(DemoPart::setup(
        T,
        20,
        "Таблиця даних платника ПДВ",
        data_table,
    ));
    m.demo(DemoPart::setup(
        T,
        25,
        "Частка оподатковуваних операцій попереднього року (п. 199.2 ПКУ)",
        previous_year_share,
    ));
    m.demo(DemoPart::setup(
        T,
        60,
        "ПДВ попереднього місяця на початок обліку",
        opening,
    ));
    m.demo(DemoPart::month(T, 20, "Податкова накладна орендодавця", rent_invoice).multi_year());
    m.demo(DemoPart::month(T, 40, "Податкова накладна типу 14", reverse_charge).multi_year());
    m.demo(DemoPart::month(T, 90, "ПДВ попереднього місяця до сплати", due).multi_year());
    m.demo(
        DemoPart::month(
            T,
            180,
            "Податкова накладна українському замовнику",
            domestic_invoice,
        )
        .multi_year(),
    );
    m.demo(
        DemoPart::month(
            T,
            205,
            "Зведена ПН за ст. 199 ПКУ (тип 08, код 2)",
            consolidated_invoice,
        )
        .multi_year(),
    );
    m.demo(DemoPart::month(T, 210, "ПДВ до сплати для поповнення СЕА", leave_topup).multi_year());
    m.demo(
        DemoPart::month(T, 230, "Реєстрація податкової накладної", register_domestic).multi_year(),
    );
    m.demo(DemoPart::month(T, 295, "Реєстрація зведеної ПН", register_consolidated).multi_year());
    m.demo(
        DemoPart::month(
            T,
            300,
            "Річний перерахунок частки ПДВ (п. 199.4 ПКУ)",
            share_recalculation,
        )
        .multi_year(),
    );
}

/// Sets the previous year's share of taxable supplies in the VAT section of the demo year's policy
/// (п. 199.2 ПКУ: the database has no supplies of that year; the wizard «Нове підприємство» writes
/// the same).
fn previous_year_share(demo: &mut Demo<'_, '_>) -> Result<()> {
    let year = demo.year - 1;
    super::set_previous_share(demo, json!(PREVIOUS_YEAR_SHARE), year)
}

/// Before the top-up of СЕА: the month's consolidated tax invoice of type 08 code 2, on its last
/// day (Порядок № 1307 п. 11). The compensating liabilities of the rent and the SaaS are in line
/// 4.1 of the return, so the top-up covers its registration (п. 200¹.3 ПКУ).
fn consolidated_invoice(demo: &mut Demo<'_, '_>) -> Result<()> {
    let period = demo.period(demo.month)?;
    let created = super::generate(demo, period, true)?;
    let ids = super::of_type(&created, TaxInvoice::CODE)?;
    // The story's rent and SaaS give one in every month of the story; a later month without
    // purchases of mixed use has none.
    if ids.is_empty() && demo.story().contains(demo.running_period()?) {
        return Err(Error::business(
            "Демо-дані не створено: «Сформувати ПН» не склала зведену ПН за ст. 199 ПКУ",
        ));
    }
    demo.put("vat.consolidated", ids)
}

/// The company's return lines for liabilities (1.1, 4.1, 6.1) and for the credit (10.1, 13.1): the
/// top-up of СЕА covers them to the kopeck.
const LIABILITY_LINES: &[&str] = &["1.1", "4.1", "6.1"];
const CREDIT_LINES: &[&str] = &["10.1", "13.1"];

/// The VAT of the month for the top-up of СЕА, rounded up to a hryvnia: the return rounds line 25
/// to hryvnias, while the registration limit of СЕА (п. 200¹.3 ПКУ) takes the VAT of every document
/// with kopecks, and the consolidated tax invoice of ст. 199 has them.
fn leave_topup(demo: &mut Demo<'_, '_>) -> Result<()> {
    let period = demo.period(demo.month)?;
    let decl = super::declaration(demo, period)?;
    let exact = |code: &str| -> Result<Amount> {
        let line = decl["lines"]
            .as_array()
            .and_then(|l| l.iter().find(|l| l["code"] == code));
        match line {
            Some(l) if !l["exactVat"].is_null() => amount_of(l, "exactVat"),
            Some(l) => amount_of(l, "vat"),
            None => Ok(Amount::ZERO),
        }
    };
    let mut vat = Amount::ZERO;
    for code in LIABILITY_LINES {
        vat += exact(code)?;
    }
    for code in CREDIT_LINES {
        vat -= exact(code)?;
    }
    let rounded = Amount::new(vat.decimal().ceil());
    let amount = super::cover_registrations(demo, rounded)?;
    super::put_topup(demo, amount)
}

/// On the last day, the consolidated tax invoice is registered in ЄРПН.
fn register_consolidated(demo: &mut Demo<'_, '_>) -> Result<()> {
    let last = demo.last_day(demo.month)?;
    for id in demo
        .take("vat.consolidated")
        .and_then(|l| l.as_array().cloned())
        // saturate: the demo database holds a value the template itself wrote; none means no list
        .unwrap_or_default()
    {
        super::register_invoice(demo, id_in(&id)?, last)?;
    }
    Ok(())
}

/// Every December: «Річний перерахунок частки ПДВ (п. 199.4)» on the 31st, with its adjustments to
/// the consolidated tax invoices drawn up by «Сформувати ПН» and registered the same day. The year
/// in which the accounting started adds the volumes of its months before the start (п. 199.4 ПКУ:
/// the whole year); a later year is entirely in the database. The share of the year is left for the
/// policy of the next one (`vat.share.<year>`, the volume part).
fn share_recalculation(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !demo.yearly(12) {
        return Ok(());
    }
    let last = demo.last_day(12)?;
    let start = demo.plan().start;
    let before = if start.year() == demo.year {
        i64::from(start.month()) - 1
    } else {
        0
    };
    use crate::vat_return::documents::share_recalc as recalc;
    let f = recalc::ShareRecalcHeader::F;
    let mut header = Body::new();
    if before > 0 {
        header = header
            .text(
                f.prior_total_volume,
                Amount::from_int(PRIOR_MONTH_TOTAL * before),
            )
            .text(
                f.prior_taxable_volume,
                Amount::from_int(PRIOR_MONTH_TAXABLE * before),
            );
    }
    let doc = demo.post_new(
        recalc::SHARE_RECALC,
        last,
        header.into(),
        Body::new().into(),
    )?;
    let actual = f.actual_share.name();
    if !doc["header"][actual].is_null() {
        let key = format!("vat.share.{}", demo.year);
        demo.put(&key, doc["header"][actual].clone())?;
    }
    let period = demo.period(12)?;
    let created = super::generate(demo, period, true)?;
    for id in super::of_type(&created, crate::invoices::documents::TAX_ADJUSTMENT)? {
        super::register_invoice(demo, id, last)?;
    }
    Ok(())
}

fn data_table(demo: &mut Demo<'_, '_>) -> Result<()> {
    super::set_data_table(demo, &[uktzed("62.01"), kved("62.01")])
}

/// VAT of the previous month, paid from СЕА on the 20th.
fn opening(demo: &mut Demo<'_, '_>) -> Result<()> {
    super::push_opening_vat(demo, Amount::from_int(VAT_PAYABLE))
}

/// 1st: the landlord's tax invoice for the rent.
fn rent_invoice(demo: &mut Demo<'_, '_>) -> Result<()> {
    let m = demo.month;
    let d1 = demo.day(1)?;
    for receipt in super::take_story_incoming(demo)? {
        // The office serves the taxable and the export contracts (ст. 199 ПКУ).
        let inv = super::incoming_invoice(demo, receipt.doc, d1, format!("{m}/1"), None, true)?;
        demo.post_json(inv)?;
    }
    Ok(())
}

/// 3rd: the subscription of a nonresident. The place of supply is Ukraine (п. 186.3 ПКУ), so the
/// company charges the VAT itself by a tax invoice of type 14 registered the same day (ПКУ
/// п. 208.2, 198.1 «в»).
fn reverse_charge(demo: &mut Demo<'_, '_>) -> Result<()> {
    let Some(engine::demo::ReverseChargeReceipt(receipt)) = demo.take_handover()? else {
        return Ok(()); // no subscription this month
    };
    let d3 = demo.day(3)?;
    let mut ti = demo.based_on(TaxInvoice::CODE, receipt)?;
    // The SaaS serves the taxable and the export contracts (ст. 199 ПКУ).
    let h = header_of(&mut ti).set(TaxInvoiceHeader::F.credit_usage, CreditUsage::Mixed);
    ti["header"] = h.into();
    let ti = demo.post_json(ti)?;
    super::register_invoice(demo, id_of(&ti)?, d3)
}

/// 20th: the VAT of the previous month is paid from СЕА (in the first month of the calendar, that
/// of the opening balances).
fn due(demo: &mut Demo<'_, '_>) -> Result<()> {
    let vat_due: Amount = if demo.calendar_index() == 0 {
        Amount::from_int(VAT_PAYABLE)
    } else {
        super::payable(demo, demo.prev_period()?)?
    };
    if vat_due.is_positive() {
        let (date, sea) = (demo.day(20)?, demo.r("bank.sea")?);
        let vat = demo.predefined(Tax::VAT)?;
        demo.owe(TaxDue::new(date, sea, vat, vat_due)?);
    }
    Ok(())
}

/// 25th: the tax invoice for the act to the Ukrainian customer (registered on the 28th).
fn domestic_invoice(demo: &mut Demo<'_, '_>) -> Result<()> {
    let Some(engine::demo::InvoiceOfAct(act)) = demo.take_handover()? else {
        return Ok(()); // no act to the Ukrainian customer this month
    };
    let ti = demo.based_on(TaxInvoice::CODE, act)?;
    let ti = demo.post_json(ti)?;
    demo.put("vat.registration", id_of(&ti)?)
}

/// 28th: the tax invoice of the 25th is registered in ЄРПН.
fn register_domestic(demo: &mut Demo<'_, '_>) -> Result<()> {
    let Some(ti) = demo.take("vat.registration") else {
        return Ok(());
    };
    let ti = id_in(&ti)?;
    let d28 = demo.day(28)?;
    super::register_invoice(demo, ti, d28)
}
