//! `demo_production`: the VAT of the bakery (the timeline is in
//! `mod-demo/src/templates/production.rs`).

use engine::demo::{Demo, DemoPart, TaxDue, id_in};
use engine::kinds::Tax;
use engine::prelude::*;

use super::{kved, uktzed};
use crate::invoices::documents::{TAX_ADJUSTMENT, TAX_INVOICE};

const T: &str = "demo_production";

pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.demo(DemoPart::setup(
        T,
        40,
        "Таблиця даних платника ПДВ",
        data_table,
    ));
    m.demo(DemoPart::setup(
        T,
        70,
        "ПДВ грудня на початок року",
        opening,
    ));
    m.demo(DemoPart::month(T, 120, "ПДВ попереднього місяця до сплати", due).multi_year());
    m.demo(
        DemoPart::month(
            T,
            190,
            "Податкові накладні, вхідні податкові накладні",
            invoices,
        )
        .multi_year(),
    );
    m.demo(DemoPart::month(T, 210, "Реєстрація в ЄРПН", registration).multi_year());
}

fn data_table(demo: &mut Demo<'_, '_>) -> Result<()> {
    super::set_data_table(
        demo,
        &[
            uktzed("1905"),
            uktzed("1101"),
            uktzed("35.14"),
            kved("10.71"),
        ],
    )
}

/// VAT of December (63 600 − 24 000).
const OPENING_VAT: i64 = 39_600;

/// VAT of December, paid from СЕА on 20 January.
fn opening(demo: &mut Demo<'_, '_>) -> Result<()> {
    super::push_opening_vat(demo, Amount::from_int(OPENING_VAT))
}

/// 20th: the VAT of the previous month is paid from СЕА (in the first month of the calendar, the
/// opening balance). With the volume, a month without VAT payable (the credit carried forward) owes
/// nothing.
fn due(demo: &mut Demo<'_, '_>) -> Result<()> {
    let vat = demo.predefined(Tax::VAT)?;
    let payable = if demo.calendar_index() == 0 {
        Amount::from_int(OPENING_VAT)
    } else {
        super::payable(demo, demo.prev_period()?)?
    };
    if demo.volume().is_on() && !payable.is_positive() {
        return Ok(());
    }
    let (date, sea) = (demo.day(20)?, demo.r("bank.sea")?);
    demo.owe(TaxDue::new(date, sea, vat, payable)?);
    Ok(())
}

/// 28th: the month's tax invoices by the first event (п. 187.1 ПКУ), the suppliers' tax invoices
/// for the flour (`{m}/1`) and the energy (`{m}/2`), and the VAT payable left for the top-up of
/// СЕА. The adjustments for the month's returns of goods are left for the registration (the
/// receipts of the volume suppliers, for the volume part).
fn invoices(demo: &mut Demo<'_, '_>) -> Result<()> {
    let m = demo.month;
    let d28 = demo.day(28)?;
    let mut posted = Vec::new();
    for draft in super::generated(demo)? {
        posted.push(demo.post_json(draft)?);
    }
    for receipt in super::take_story_incoming(demo)? {
        let suffix = if receipt.kind == "flour" { "1" } else { "2" };
        let number = format!("{m}/{suffix}");
        let inv = super::incoming_invoice(demo, receipt.doc, d28, number, None, false)?;
        demo.post_json(inv)?;
    }
    super::leave_topup(demo)?;
    let adjustments = super::of_type(&posted, TAX_ADJUSTMENT)?;
    if !adjustments.is_empty() {
        demo.put("vat.adjustments", adjustments)?;
    }
    demo.put("vat.registration", super::of_type(&posted, TAX_INVOICE)?)
}

/// 28th (a document drawn up later, on its own date): the tax invoices are registered in ЄРПН, then
/// the adjustments (ЄРПН takes an adjustment only to a registered tax invoice, п. 192.1 ПКУ).
fn registration(demo: &mut Demo<'_, '_>) -> Result<()> {
    let d28 = demo.day(28)?;
    for doc in demo
        .take("vat.registration")
        .into_iter()
        // saturate: the demo database holds a value the template itself wrote; none means no list
        .flat_map(|l| l.as_array().cloned().unwrap_or_default())
    {
        let id = id_in(&doc)?;
        let on = super::submit_on(demo, id, d28)?;
        super::register_invoice(demo, id, on)?;
    }
    for doc in demo
        .take("vat.adjustments")
        .into_iter()
        // saturate: the demo database holds a value the template itself wrote; none means no list
        .flat_map(|l| l.as_array().cloned().unwrap_or_default())
    {
        let id = id_in(&doc)?;
        let on = super::submit_on(demo, id, d28)?;
        super::submit_adjustment(demo, id, on)?;
    }
    Ok(())
}
