//! `demo_trade`, `demo_trade_retail`: the VAT of the trading year: the tax invoices by the first
//! event with their registration in ЄРПН (a suspended one explained, one registered late), the
//! suppliers' tax invoices and the VAT payable (the import VAT comes from the customs declaration
//! of `mod-trade`; the timeline is in `mod-demo/src/templates/trade.rs`).

use crate::invoices::documents::rows::InvoicePrice;
use engine::core_catalogs::Unit;
use engine::demo::{Demo, DemoPart, TaxDue, id_in, id_of};
use engine::kinds::Tax;
use engine::prelude::*;
use engine::typed::{Body, Kind, Ref, TypedRow};
use engine::vat::VatRate;
use kernel::NetAmount;

use super::{Late, kved, uktzed};
use crate::invoices::documents::incoming_tax_adjustment::{
    IncomingTaxAdjustment, IncomingTaxAdjustmentHeader,
};
use crate::invoices::documents::incoming_tax_invoice::{
    IncomingTaxInvoice, IncomingTaxInvoiceHeader,
};
use crate::invoices::documents::rows::{InvoiceQty, InvoiceRow, InvoiceTables};
use crate::invoices::documents::{TAX_ADJUSTMENT, TAX_INVOICE};
use crate::model::codes::{AdjustmentKind, AdjustmentReason};

const BOTH: [&str; 2] = ["demo_trade", "demo_trade_retail"];

/// The month whose tax invoice to the sole proprietor is registered in ЄРПН late (in the next
/// month, after the deadline); the month is closed once it is registered.
pub const LATE_REGISTRATION_MONTH: u32 = 11;

/// Text of the explanation to a suspended tax invoice.
const EXPLANATION: &str = "Пояснення щодо реєстрації ПН: разовий продаж власного легкового \
автомобіля (основний засіб, інв. № 0001), що використовувався в господарській діяльності з 2023 \
року. Додаються договір купівлі-продажу № КП-7, акт приймання-передачі та платіжна інструкція \
покупця. Код УКТ ЗЕД 8703 додано до таблиці даних платника ПДВ.";

pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    let part = |m: &mut ModuleBuilder<'_>, part: DemoPart| super::part_of(m, &BOTH, part);
    part(
        m,
        DemoPart::setup("", 40, "Таблиця даних платника ПДВ", data_table),
    );
    part(
        m,
        DemoPart::setup("", 60, "ПДВ грудня на початок року", opening),
    );
    part(
        m,
        DemoPart::month("", 360, "ПДВ попереднього місяця до сплати", due).multi_year(),
    );
    part(
        m,
        DemoPart::month(
            "",
            390,
            "Грудень: реєстрація із запізненням",
            late_registration,
        )
        .multi_year(),
    );
    part(
        m,
        DemoPart::month(
            "",
            470,
            "Податкові накладні, вхідні податкові накладні",
            invoices,
        )
        .multi_year(),
    );
    part(
        m,
        DemoPart::month("", 490, "Реєстрація в ЄРПН", registration).multi_year(),
    );
}

fn data_table(demo: &mut Demo<'_, '_>) -> Result<()> {
    super::set_data_table(
        demo,
        &[
            uktzed("1701"),
            uktzed("0901"),
            uktzed("0902"),
            uktzed("49.41"),
            kved("46.37"),
        ],
    )
}

/// VAT of December (declaration line 25), paid from СЕА on 20 January.
fn opening(demo: &mut Demo<'_, '_>) -> Result<()> {
    super::push_opening_vat(demo, Amount::from_int(24_400))
}

/// 20th: the VAT payable of the previous month is paid from СЕА (in the first month of the
/// calendar, December of the opening balances; in January of a later year, the December before it).
fn due(demo: &mut Demo<'_, '_>) -> Result<()> {
    let (date, sea) = (demo.day(20)?, demo.r("bank.sea")?);
    let vat = demo.predefined(Tax::VAT)?;
    if demo.calendar_index() == 0 {
        demo.owe(TaxDue::new(date, sea, vat, "24400")?);
        return Ok(());
    }
    let payable = super::payable(demo, demo.prev_period()?)?;
    if payable.is_positive() {
        demo.owe(TaxDue::new(date, sea, vat, payable)?);
    }
    Ok(())
}

/// The supplier's tax invoice of the January fixed assets of «Техноцентр» and of the February
/// low-value assets (entered from the supplier's tax invoice), posted on `on`.
fn assets_invoice(demo: &mut Demo<'_, '_>, on: chrono::NaiveDate) -> Result<()> {
    if demo.year != demo.story_year() {
        return Ok(());
    }
    let (rows, number, supplier_date) = match demo.month {
        1 => (
            vec![
                ("Сервер Dell PowerEdge T150", "8471500000", 48_000),
                (
                    "Автомобіль вантажний (фургон) Renault Master",
                    "8704219100",
                    360_000,
                ),
                ("Комплект офісних меблів", "9403300000", 24_000),
            ],
            "110",
            demo.date(1, 10)?,
        ),
        2 => (
            vec![
                ("Принтер лазерний", "8443321000", 12_000),
                ("Шафа металева архівна", "9403200000", 8_400),
            ],
            "216",
            demo.date(2, 16)?,
        ),
        _ => return Ok(()),
    };
    let pcs = demo.by_code(Unit::CODE, Unit::PCS.code())?;
    let r = InvoiceRow::F;
    let rows = rows.iter().map(|(name, code, amount)| {
        Body::new()
            .set(r.description, (*name).to_string())
            .set(r.uktzed, (*code).to_string())
            .set(r.unit, Ref::new(pcs))
            .set(r.qty, InvoiceQty::ONE)
            .set(r.price, InvoicePrice::of_price(Price::from_int(*amount)))
            .set(r.amount, NetAmount::from_amount(Amount::from_int(*amount)))
            .set(r.vat_rate, VatRate::Twenty)
    });
    let f = IncomingTaxInvoiceHeader::F;
    let header = Body::new()
        .set(f.counterparty, Ref::new(demo.r("cp.techno")?))
        .set(f.contract, Ref::new(demo.r("contract.techno")?))
        .set(f.supplier_number, number.to_string())
        .set(f.supplier_date, supplier_date)
        .set(f.registration_date, on);
    let tables = Body::new().table(InvoiceTables::F.goods, rows);
    demo.post(IncomingTaxInvoice::CODE, on, header.into(), tables.into())?;
    Ok(())
}

/// The 28th: tax invoices by the first event (drafts reviewed: the car gets its УКТЗЕД), the
/// incoming tax invoices of the receipts of the month (`vat.incoming`; a number of digits only,
/// п. 6 Порядку № 1307: the goods `{m}05`, the goods of the shop of the same supplier `{m}04`,
/// the rent `{m}`) and of the fixed assets, the VAT payable left for the top-up of СЕА. The corrections of the story (the car, the tea of March and September)
/// are of the story year; the receipts of the volume suppliers are left to the volume part.
fn invoices(demo: &mut Demo<'_, '_>) -> Result<()> {
    let month = demo.month;
    let story_year = demo.year == demo.story_year();
    let d28 = demo.day(28)?;
    let tea = demo.r("item.tea")?;
    let generated = super::generated(demo)?;
    let pcs = demo.by_code(Unit::CODE, Unit::PCS.code())?;
    let r = InvoiceRow::F;
    let mut posted = Vec::new();
    for mut draft in generated {
        if story_year {
            edit_rows(&mut draft, |row| {
                let code = row.read(r.uktzed)?;
                if !code.is_none_or(|s| s.trim().is_empty()) {
                    return Ok(row);
                }
                // The only shipment without an item is the sale of the car; its price is the amount
                // of the row (one car).
                let price = row
                    .read(r.amount)?
                    .and_then(|a| a.amount().unit_price(Qty::from_int(1)))
                    .map(InvoicePrice::of_price);
                Ok(Body::from_row(row)
                    .set(
                        r.description,
                        "Автомобіль легковий Skoda Octavia, 2023 р. в., б/в".into(),
                    )
                    .set(r.uktzed, "8703239013".into())
                    .set(r.unit, Ref::new(pcs))
                    .set(r.qty, InvoiceQty::ONE)
                    .set_or_null(r.price, price)
                    .into_row())
            })?;
        }
        posted.push(demo.post_json(draft)?);
    }
    let incoming = super::take_story_incoming(demo)?;
    if demo.once(9) {
        returned_tea(demo)?;
    }
    for receipt in &incoming {
        let number = match Some(receipt.kind.as_str()) {
            Some("rent") => month.to_string(),
            Some("shop") => format!("{month}04"),
            _ => format!("{month}05"),
        };
        let mut inv = super::incoming_invoice(demo, receipt.doc, d28, number, None, false)?;
        let is_tea =
            |row: &Row| -> Result<bool> { Ok(row.read(r.item)?.map(|i| i.id()) == Some(tea)) };
        if demo.once(3) {
            // The supplier's tax invoice has tea at 150.00 + VAT (the receipt was mistyped).
            edit_rows(&mut inv, |row| {
                if !is_tea(&row)? {
                    return Ok(row);
                }
                Ok(Body::from_row(row)
                    .set(r.price, InvoicePrice::of_price(Price::from_int(150)))
                    .set(r.amount, net(39_000))
                    .into_row())
            })?;
        }
        if demo.once(9) && receipt.kind == "goods" {
            // The 1 800.00 paid for the tea returned on 3 September is an advance with its own tax
            // invoice (`returned_tea`), so the supplier's tax invoice of the supply is for the part
            // above it, 241 800.00 (tea 250 kg × 150.00 net; п. 187.1 ПКУ).
            inv["comment"] = json!(
                "ПН постачальника — на перевищення поставки над авансом 1 800,00 з ПДВ (оплату повернутого 03.09 чаю зараховано в аванс, ПН № 903)"
            );
            // The «на підставі» fill gives every row its share of the part of the supply above the
            // advance; the supplier's invoice of this story names the whole sugar and coffee and
            // the rest of the tea (the advance was the returned tea).
            let src = demo.call("doc.get", json!({"id": receipt.doc}))?;
            // The quantity of an item received by the receipt (a document of trade, read as its
            // JSON: the module does not see the structure).
            let received = |item: Id| -> Option<Qty> {
                src["tables"]["goods"]
                    .as_array()?
                    .iter()
                    .find(|g| g["item"] == json!(item))
                    .and_then(|g| g["qty"].as_str())
                    // saturate: the demo database: a value the template itself wrote
                    .and_then(|q| q.parse::<Qty>().ok())
            };
            edit_rows(&mut inv, |row| {
                if is_tea(&row)? {
                    return Ok(Body::from_row(row)
                        .set(r.qty, InvoiceQty::of_qty(Qty::from_int(250)))
                        .set(r.amount, net(37_500))
                        .into_row());
                }
                let item = row.read(r.item)?;
                let qty = item.and_then(|i| received(i.id()));
                match (qty, row.read(r.price)?) {
                    (Some(qty), Some(price)) => Ok(Body::from_row(row)
                        .set(r.qty, InvoiceQty::of_qty(qty))
                        .set(
                            r.amount,
                            NetAmount::from_amount(InvoiceQty::of_qty(qty).times(price)),
                        )
                        .into_row()),
                    _ => Ok(row),
                }
            })?;
        }
        let saved = demo.post_json(inv)?;
        if receipt.kind == "goods" {
            demo.put("vat.goods_invoice", id_of(&saved)?)?;
        }
    }
    assets_invoice(demo, d28)?;
    super::leave_topup(demo)?;
    demo.put("vat.posted", posted)
}

/// September: tea is returned to «Солодкий світ» on the 3rd (10 kg × 150.00 + VAT, paid in August;
/// the money is credited as an advance for the next supply). On the date of the return the supplier
/// draws up an adjustment to the August tax invoice (п. 192.1 ПКУ; the buyer registers it and
/// decreases the tax credit, пп. 192.1.1 «б»: Дт 644 Кт 641 300.00) and a tax invoice on the
/// advance (п. 187.1 «а»: Дт 641 Кт 644 300.00). The September tax credit stays unchanged, −300 +
/// 300 (ІПК ДПС від 02.12.2020 № 4951/ІПК/99-00-05-06-02-06, ЗІР 101.04). Both are registered on
/// the 10th, within the buyer's term for registering the adjustment.
fn returned_tea(demo: &mut Demo<'_, '_>) -> Result<()> {
    let on = demo.day(10)?;
    let august = demo
        .get("vat.goods_invoice")
        .cloned()
        .ok_or_else(|| Error::internal("demo: no August tax invoice of «Солодкий світ»"))?;
    let returned = demo.date(9, 3)?;
    let (cp, contract, tea) = (
        demo.r("cp.sweets")?,
        demo.r("contract.sweets")?,
        demo.r("item.tea")?,
    );
    let r = InvoiceRow::F;
    let rows = Body::new().table(
        InvoiceTables::F.goods,
        [Body::new()
            .set(r.item, Ref::new(tea))
            .set(r.qty, InvoiceQty::of_qty(Qty::from_int(10)))
            .set(r.price, InvoicePrice::of_price(Price::from_int(150)))],
    );
    let a = IncomingTaxAdjustmentHeader::F;
    let adjustment = Body::new()
        .set(a.tax_invoice, engine::typed::Link::new(id_in(&august)?))
        .set(a.counterparty, Ref::new(cp))
        .set(a.contract, Ref::new(contract))
        .set(a.kind, AdjustmentKind::Decrease)
        .set(a.reason, AdjustmentReason::Return)
        .set(a.supplier_number, "904".into())
        .set(a.supplier_date, returned)
        .set(a.registration_date, on);
    demo.post_commented(
        IncomingTaxAdjustment::CODE,
        on,
        "РК постачальника до ПН № 805: повернення 03.09 10 кг чаю (пошкоджена упаковка)",
        adjustment.into(),
        rows.clone().into(),
    )?;
    let f = IncomingTaxInvoiceHeader::F;
    let invoice = Body::new()
        .set(f.counterparty, Ref::new(cp))
        .set(f.contract, Ref::new(contract))
        .set(f.supplier_number, "903".into())
        .set(f.supplier_date, returned)
        .set(f.registration_date, on);
    demo.post_commented(
        IncomingTaxInvoice::CODE,
        on,
        "ПН постачальника на аванс: оплату повернутого 03.09 чаю зараховано в оплату наступної поставки",
        invoice.into(),
        rows.into(),
    )?;
    Ok(())
}

/// A whole number of hryvnias without VAT.
fn net(hryvnias: i64) -> NetAmount {
    NetAmount::from_amount(Amount::from_int(hryvnias))
}

/// Applies `edit` to every goods row of a draft (keys that are set keep their place).
fn edit_rows(doc: &mut Value, mut edit: impl FnMut(Row) -> Result<Row>) -> Result<()> {
    let goods = InvoiceTables::F.goods.name();
    if let Some(rows) = doc["tables"][goods].as_array_mut() {
        for row in rows.iter_mut() {
            if let Value::Object(cells) = row {
                let cells = std::mem::take(cells);
                *row = Value::Object(edit(cells)?);
            }
        }
    }
    Ok(())
}

/// The date a tax invoice of the month is submitted to the register: the 28th, or the date of an
/// invoice drawn up later. The consolidated tax invoice of type 13 for a shortage (п. 198.5 ПКУ) is
/// dated the last day of the month.
fn submit_date(doc: &Value, d28: Date) -> Date {
    doc["date"]
        .as_str()
        // saturate: the demo database: a value the template itself wrote
        .and_then(|d| d.parse::<Date>().ok())
        .filter(|d| *d > d28)
        // saturate: the demo database: if the receipt has no later date, it is the 28th
        .unwrap_or(d28)
}

/// The registration of the tax invoices in ЄРПН on the 28th (a suspended one is explained on the
/// 30th), then of the adjustments, which the buyer registers when they decrease the liabilities.
/// The adjustments follow the tax invoices, because ЄРПН accepts an adjustment only to a tax
/// invoice registered by the submission date (п. 192.1, 201.10 ПКУ; Порядок ведення ЄРПН, ПКМУ
/// № 1246). In [`LATE_REGISTRATION_MONTH`] the tax invoice to the sole proprietor is posted but not
/// submitted (it is forgotten and registered late, `vat.late`) with its adjustments, and the month
/// stays open until then.
fn registration(demo: &mut Demo<'_, '_>) -> Result<()> {
    let month = demo.month;
    let d28 = demo.day(28)?;
    let posted = demo
        .take("vat.posted")
        .and_then(|l| l.as_array().cloned())
        // saturate: the demo database: a value the template itself wrote; no value means an empty
        // list
        .unwrap_or_default();
    let hold_back = if demo.once(LATE_REGISTRATION_MONTH) {
        demo.keep_open(month);
        Some(demo.r("cp.fop")?)
    } else {
        None
    };
    let mut held = None;
    for doc in posted.iter().filter(|d| d["type"] == TAX_INVOICE) {
        let doc_id = id_of(doc)?;
        if held.is_none() && hold_back.is_some_and(|cp| doc["header"]["counterparty"] == json!(cp))
        {
            held = Some(doc_id);
            continue;
        }
        let r = super::erpn_submit(demo, doc_id, submit_date(doc, d28))?;
        if r["status"] == "SUSPENDED" {
            // The 30th (the last day of February), not before the document.
            let last = demo.last_day(month)?;
            let d30 = demo
                .day(30.min(chrono::Datelike::day(&last)))?
                .max(submit_date(doc, d28));
            if !demo.volume().is_on() || is_car(doc) {
                // The car sold: its УКТЗЕД joins the table, the sale is explained.
                super::add_data_codes(demo, &["8703".to_string()])?;
                super::erpn_explain(demo, doc_id, EXPLANATION, d30)?;
            } else {
                super::volume::explain(demo, doc_id, d30)?;
            }
        }
    }
    let mut adjustments = Vec::new();
    for doc in posted.iter().filter(|d| d["type"] == TAX_ADJUSTMENT) {
        let doc_id = id_of(doc)?;
        if let Some(invoice) = held
            && doc["header"]["taxInvoice"] == json!(invoice)
        {
            adjustments.push(doc_id);
            continue;
        }
        super::submit_adjustment(demo, doc_id, submit_date(doc, d28))?;
    }
    if let Some(held) = held {
        demo.put(super::LATE, Late { held, adjustments })?;
    }
    Ok(())
}

/// The tax invoice of the car sold in October (its row of УКТЗЕД 8703).
fn is_car(doc: &Value) -> bool {
    doc["tables"]["goods"].as_array().is_some_and(|rows| {
        rows.iter()
            .any(|r| r["uktzed"].as_str().is_some_and(|c| c.starts_with("8703")))
    })
}

/// December: the tax invoice of 20 November to the sole proprietor (VAT 1 000.00), forgotten in
/// November, is registered on 21 December, 3 days after the deadline of 18 December (under martial
/// law the deadline for the second half of a month is the 18th of the next month). The penalty
/// under ПКУ ст. 120-1 is 2 % (up to 15 days), 20.00; the tax office assesses it, and the company
/// does not post it. Its adjustments, held back with it, are submitted right after it, and then
/// November is closed.
fn late_registration(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !demo.once(12) {
        return Ok(());
    }
    if let Some(late) = demo.take(super::LATE) {
        let late: Late = serde_json::from_value(late)?;
        let date = demo.day(21)?;
        let r = super::erpn_submit(demo, late.held, date)?;
        if r["status"] != "REGISTERED" {
            return Err(Error::business(format!(
                "Демо-дані не створено: податкову накладну не зареєстровано в ЄРПН: {}",
                // saturate: the demo database: if a rejection has no reason, the error names none
                r["reason"].as_str().unwrap_or_default()
            )));
        }
        for doc in late.adjustments {
            super::submit_adjustment(demo, doc, date)?;
        }
    }
    demo.close_month(LATE_REGISTRATION_MONTH)
}
