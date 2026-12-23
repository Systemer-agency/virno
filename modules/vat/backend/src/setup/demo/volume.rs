//! The VAT volume layer in the templates of a VAT payer. The story's routine generates and
//! registers the tax invoices of the volume sales and their adjustments for the whole organization;
//! this layer adds:
//!
//! * **setup**: the УКТЗЕД/ДКПП codes of the volume goods and services (`vol.items`,
//!   `vol.services`) in the VAT payer's data table, as a payer declares what it supplies (so that
//!   the volume tax invoices are not suspended by the volume risk criterion, Порядок № 1165);
//! * **every day**: the suppliers' tax invoices for the receipts of the volume suppliers
//!   (`vat.incoming`, the suppliers of `vol.suppliers`). The supplier draws one up on the day of
//!   the receipt with its own number (`number`, `date` of the entry when the trade part gives them)
//!   and registers it after 0–60 days (most within three days, some after the month ends, so the
//!   tax credit falls into the next month, п. 198.6 ПКУ). The company books it on the day of
//!   registration. A receipt of a nonresident's services gets the company's own tax invoice of type
//!   14 (п. 208.2 ПКУ), registered the same day. Without volume suppliers there is nothing to do;
//! * **the end of a month**: every tax invoice and adjustment of the month is registered in ЄРПН
//!   (except the story's deliberately late one). A document the story's registration left out is
//!   submitted on the last day, and a suspended one is explained. If ЄРПН still does not accept a
//!   document, the seeding stops with the reason;
//! * **the IT company, 1 January of a later year**: the share of the taxable supplies of the year
//!   before (its annual recalculation, п. 199.4 ПКУ) goes into the VAT section of the policy, where
//!   п. 199.2 takes it for the new year's mixed-use purchases.
//!
//! The СЕА top-up in volume modes covers the documents still to be registered
//! ([`super::cover_registrations`]).

use chrono::{Datelike, NaiveDate};
use engine::core_catalogs::{Item, ItemData};
use engine::demo::vol::{VolItem, VolService, VolSupplier};
use engine::demo::{Demo, DemoDay, DemoPart, IncomingInvoice, id_of};
use engine::prelude::*;
use engine::typed::{Kind, TypedRow};
use serde::{Deserialize, Serialize};

use super::{header_of, month_documents, split_incoming};
use crate::invoices::documents::tax_invoice::TaxInvoiceHeader;
use crate::invoices::documents::{
    TAX_ADJUSTMENT, TAX_INVOICE,
    rows::{InvoiceRow, ROWS},
};
use crate::invoices::registers::erpn::{self, ErpnStatus, Submitted};
use crate::model::codes::CreditUsage;

/// The templates of a VAT payer.
const PAYERS: [&str; 4] = [
    "demo_trade",
    "demo_trade_retail",
    "demo_production",
    "demo_it_diia",
];
const TRADE: [&str; 2] = ["demo_trade", "demo_trade_retail"];
const IT: &str = "demo_it_diia";

/// The suppliers' tax invoices waiting for their registration (session key).
const PENDING: &str = "vat.vol.pending";
/// The last tax invoice number of every volume supplier in a year (session key).
const NUMBERS: &str = "vat.vol.numbers";

pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    super::part_of(
        m,
        &PAYERS,
        DemoPart::setup(
            "",
            205,
            "Коди номенклатури обсягу в таблиці даних платника ПДВ",
            data_codes,
        )
        .volume(),
    );
    super::part_of(
        m,
        &PAYERS,
        DemoPart::day(
            "",
            905,
            "Вхідні ПН постачальників обсягу, зареєстровані за день",
            supplier_invoices,
        ),
    );
    let check = |order| {
        DemoPart::month(
            "",
            order,
            "Усі ПН і РК місяця зареєстровано в ЄРПН",
            check_registration,
        )
        .volume()
    };
    super::part_of(m, &TRADE, check(495));
    super::part_of(m, &["demo_production"], check(215));
    super::part_of(m, &[IT], check(305));
    m.demo(
        DemoPart::month(
            IT,
            15,
            "1 січня: частка оподатковуваних операцій попереднього року в політиці",
            next_year_share,
        )
        .on_day(DemoDay::Of(1))
        .volume(),
    );
}

/// The data-table heading of a code: the four-digit group of an УКТЗЕД code (`1701` covers
/// `1701991000`), or a ДКПП code as it is.
fn heading(code: &str) -> String {
    let code = code.trim();
    match code.get(..4) {
        Some(group) if code.len() > 4 && code.bytes().all(|b| b.is_ascii_digit()) => {
            group.to_string()
        }
        Some(_) | None => code.to_string(),
    }
}

/// Setup: adds the codes of the volume goods and services to the data table.
fn data_codes(demo: &mut Demo<'_, '_>) -> Result<()> {
    let items: Vec<VolItem> = demo.vol()?;
    let services: Vec<VolService> = demo.vol()?;
    let ids: Vec<Id> = items
        .iter()
        .map(|i| i.item)
        .chain(services.iter().map(|s| s.item))
        .collect();
    let mut codes: Vec<String> = Vec::new();
    {
        let ctx = demo.ctx.read();
        let f = ItemData::F;
        for id in ids {
            let item = ctx.catalog_item_of(Item::CODE, &id)?;
            let code = [item.data.read(f.uktzed)?, item.data.read(f.dkpp)?]
                .into_iter()
                .flatten()
                .find(|c| !c.trim().is_empty());
            if let Some(code) = code.map(|c| heading(&c))
                && !codes.contains(&code)
            {
                codes.push(code);
            }
        }
    }
    if codes.is_empty() {
        return Ok(());
    }
    super::add_data_codes(demo, &codes)
}

/// A supplier's tax invoice waiting for its registration.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pending {
    /// The receipt.
    doc: Id,
    number: String,
    supplier_date: NaiveDate,
    /// The day the supplier registers it in ЄРПН (the company books it that day).
    registered: NaiveDate,
}

/// Days from the supplier's tax invoice to its registration: most within three days, some at
/// the deadline, a few late (the supplier's fine, ст. 120-1 ПКУ; the buyer's credit waits).
fn registration_delay(rng: &mut engine::demo::DemoRng) -> i64 {
    // saturate: the demo database: the weights are not empty
    match rng.weighted(&[700, 220, 60, 20]).unwrap_or(0) {
        0 => rng.range(0, 3),
        1 => rng.range(4, 12),
        2 => rng.range(13, 25),
        _ => rng.range(30, 60),
    }
}

/// The next tax invoice number of `cp` in `year`. A supplier numbers its tax invoices from the
/// start of the year across all its buyers, so ours form a rising sequence with gaps.
fn next_number(
    demo: &mut Demo<'_, '_>,
    rng: &mut engine::demo::DemoRng,
    cp: Id,
    year: i32,
) -> Result<String> {
    let key = format!("{cp}/{year}");
    // `json!`: a seeding session value (the numbers by `cp/year`), not a document
    let mut numbers = demo.get(NUMBERS).cloned().unwrap_or_else(|| json!({}));
    // saturate: the demo database: with no number yet, it starts from 0
    let last = numbers[&key].as_u64().unwrap_or(0);
    // saturate: the demo database: a step of 1..40 fits u64
    let next = last + u64::try_from(rng.range(1, 40)).unwrap_or(1);
    numbers[&key] = json!(next);
    demo.put(NUMBERS, numbers)?;
    Ok(next.to_string())
}

/// Runs every day for the suppliers' tax invoices of the volume receipts: gives new receipts a
/// number and a registration day, and books the tax invoices registered by today.
fn supplier_invoices(demo: &mut Demo<'_, '_>) -> Result<()> {
    let suppliers: Vec<VolSupplier> = demo.vol()?;
    if suppliers.is_empty() {
        return Ok(());
    }
    let today = demo.today_of_run();
    let mut pending: Vec<Pending> = demo.list_of(PENDING)?;
    let entries = demo.take_handovers::<IncomingInvoice>()?;
    let (story, volume) = split_incoming(demo, entries)?;
    demo.put_handovers(&story)?;
    let mut rng = demo.rng("vat.incoming");
    for entry in volume {
        let receipt = demo.ctx.read().document(&entry.doc)?;
        let check =
            crate::invoices::documents::based_on::incoming_invoice(&demo.ctx.read(), &receipt)?;
        if !check.available {
            if check.alternative.as_deref() == Some(TAX_INVOICE) {
                reverse_charge(demo, receipt.id, today)?;
            }
            // A supplier that is not a VAT payer, a receipt without VAT, an import: no tax invoice
            // of the supplier.
            continue;
        }
        // saturate: the demo database: without a date, it is the date of the receipt
        let supplier_date = entry.date.unwrap_or(receipt.date);
        let number = match entry.number.as_deref() {
            Some(n) if !n.trim().is_empty() => n.to_string(),
            _ => {
                let cp = receipt
                    .header
                    .get_id("counterparty")?
                    .ok_or_else(|| Error::internal("demo: a receipt without a supplier"))?;
                next_number(demo, &mut rng, cp, supplier_date.year())?
            }
        };
        let registered =
            (supplier_date + chrono::Duration::days(registration_delay(&mut rng))).max(today);
        pending.push(Pending {
            doc: receipt.id,
            number,
            supplier_date,
            registered,
        });
    }
    let (due, later): (Vec<Pending>, Vec<Pending>) =
        pending.into_iter().partition(|p| p.registered <= today);
    if later.is_empty() {
        demo.take(PENDING);
    } else {
        demo.put(PENDING, &later)?;
    }
    let mixed = demo.template == IT;
    for p in due {
        // The purchases of the IT company serve the taxable and the export contracts (ст. 199 ПКУ).
        let inv =
            super::incoming_invoice(demo, p.doc, today, p.number, Some(p.supplier_date), mixed)?;
        demo.post_json(inv)?;
    }
    Ok(())
}

/// Creates the type 14 tax invoice for a nonresident's services received today (п. 208.2 ПКУ) and
/// registers it the same day.
fn reverse_charge(demo: &mut Demo<'_, '_>, receipt: Id, today: NaiveDate) -> Result<()> {
    let mut ti = demo.based_on(TAX_INVOICE, receipt)?;
    if demo.template == IT {
        let h = header_of(&mut ti).set(TaxInvoiceHeader::F.credit_usage, CreditUsage::Mixed);
        ti["header"] = h.into();
    }
    let ti = demo.post_json(ti)?;
    super::register_invoice(demo, id_of(&ti)?, today)
}

/// The explanation text for a suspended volume tax invoice.
const EXPLANATION: &str = "Пояснення щодо реєстрації ПН: звичайна поставка товарів (послуг) \
покупцеві за договором поставки; товари придбано в постачальників — платників ПДВ, коди \
УКТ ЗЕД/ДКПП внесено до таблиці даних платника ПДВ. Додаються договір, видаткова накладна, \
товарно-транспортна накладна та платіжна інструкція покупця.";

/// Explains a suspended volume tax invoice on `date`, adding its codes to the data table; returns
/// the ЄРПН response.
pub(super) fn explain(demo: &mut Demo<'_, '_>, doc: Id, date: NaiveDate) -> Result<Value> {
    let mut codes: Vec<String> = Vec::new();
    for r in demo.ctx.read().document(&doc)?.rows(ROWS) {
        // saturate: the demo database: a row without УКТ ЗЕД has none
        let code = heading(&r.read(InvoiceRow::F.uktzed)?.unwrap_or_default());
        if !code.is_empty() {
            codes.push(code);
        }
    }
    super::add_data_codes(demo, &codes)?;
    super::erpn_explain(demo, doc, EXPLANATION, date)
}

/// At the end of a month, registers in ЄРПН every tax invoice and adjustment of the month, except
/// those the story holds back on purpose; what the story's registration did not submit is submitted
/// on the last day. A document that lacks registration limit in a month when nobody topped up СЕА
/// waits ([`super::waits_for_topup`]).
fn check_registration(demo: &mut Demo<'_, '_>) -> Result<()> {
    let period = demo.running_period()?;
    let last = period.last_day();
    let held = super::held_back(demo);
    let docs = month_documents(&demo.ctx.read(), demo.org, period)?;
    for d in docs.iter().filter(|d| !held.contains(&d.id)) {
        let on = d.date.max(last);
        match erpn_status(demo, d.id)? {
            ErpnStatus::Registered => continue,
            ErpnStatus::AwaitingBuyer => {
                super::register_by_buyer(demo, d.id, on)?;
            }
            ErpnStatus::Suspended => {
                explain(demo, d.id, on)?;
            }
            ErpnStatus::NotSubmitted | ErpnStatus::Rejected => {
                if is_adjustment(d) {
                    super::submit_adjustment(demo, d.id, on)?;
                } else {
                    let r = super::erpn_submit(demo, d.id, on)?;
                    if r["status"] == "SUSPENDED" {
                        explain(demo, d.id, on)?;
                    }
                }
            }
        }
        if erpn_status(demo, d.id)? != ErpnStatus::Registered {
            let rec = erpn::submission(&demo.ctx.read(), &d.id)?;
            let rejected = rec
                .as_ref()
                .is_some_and(|r| r.status == Submitted::Rejected);
            // saturate: the demo database: a record without a reason has none
            let reason = rec.as_ref().map(|r| r.reason.clone()).unwrap_or_default();
            let short = reason.contains("ліміту реєстрації");
            if super::waits_for_topup(demo, rejected && short) {
                continue;
            }
            // The document of the first event names the operation behind a rejection.
            let basis = match d.based_on {
                Some(b) => demo
                    .ctx
                    .read()
                    .document_title(&b)?
                    .map(|t| format!(" (на підставі «{t}»)"))
                    // saturate: no title: none named
                    .unwrap_or_default(),
                None => String::new(),
            };
            return Err(Error::business(format!(
                "Демо-дані не створено: {} {} від {}{basis} не зареєстровано в ЄРПН: {reason}",
                if is_adjustment(d) {
                    "розрахунок коригування"
                } else {
                    "податкову накладну"
                },
                d.number,
                crate::model::rates::ua_date(d.date),
            )));
        }
    }
    Ok(())
}

/// On 1 January of a year after the story year, writes the share of the year before (its annual
/// recalculation, left in `vat.share.<year>`) into the policy as the previous year's share
/// (п. 199.2, 199.4 ПКУ).
fn next_year_share(demo: &mut Demo<'_, '_>) -> Result<()> {
    if demo.month != 1 || demo.year <= demo.story_year() {
        return Ok(());
    }
    let before = demo.year - 1;
    let Some(share) = demo.get(&format!("vat.share.{before}")).cloned() else {
        return Ok(());
    };
    super::set_previous_share(demo, share, before)
}

/// The status of a document in ЄРПН (not submitted when it has no record).
fn erpn_status(demo: &Demo<'_, '_>, doc: Id) -> Result<ErpnStatus> {
    Ok(erpn::submission(&demo.ctx.read(), &doc)?
        // saturate: a document never submitted has no record: «не подано»
        .map_or(ErpnStatus::NotSubmitted, |r| r.status.status()))
}

/// The document is a tax adjustment.
fn is_adjustment(doc: &Document) -> bool {
    doc.doc_type == TAX_ADJUSTMENT
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_of_codes() {
        assert_eq!(heading("1701991000"), "1701");
        assert_eq!(heading("0902"), "0902");
        assert_eq!(heading("49.41"), "49.41");
        assert_eq!(heading(" "), "");
    }

    #[test]
    fn delays_stay_within_two_months() {
        let mut rng = engine::demo::DemoRng::from_key(&["test", "vat.incoming"]);
        let delays: Vec<i64> = (0..2000).map(|_| registration_delay(&mut rng)).collect();
        assert!(delays.iter().all(|d| (0..=60).contains(d)));
        let quick = delays.iter().filter(|d| **d <= 3).count();
        assert!((1200..=1600).contains(&quick), "{quick}");
    }
}
