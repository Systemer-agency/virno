//! `demo_production`: the flour and energy bought and the bread sold (the timeline is in
//! `mod-demo/src/templates/production.rs`).
//!
//! The parts are the same every month, so in volume modes they repeat every year (`multi_year`), at
//! the month end as with the volume off: the sales after the bakery's output (the parts of
//! `mod-production`), the purchases before the payments of the cash part.

use engine::acc;
use engine::analytics::CostAddress;
use engine::demo::{Demo, DemoPart, id_of};
use engine::kinds::ExpenseItem;
use engine::prelude::*;
use engine::typed::{Body, Kind, Ref};

use super::{goods_row, one, service_row};
use crate::documents::purchase_receipt::model::{
    PurchaseReceipt, PurchaseReceiptHeader, PurchaseReceiptTables, ReceiptServiceRow,
};
use crate::documents::sales_invoice::model::{
    SalesInvoice, SalesInvoiceHeader, SalesInvoiceTables,
};

const T: &str = "demo_production";

/// Flour bought and used a month, kg; price with VAT (19.20; a price keeps 4 decimals).
const FLOUR_KG: i64 = 6000;
/// The price in ten-thousandths (19.20).
const FLOUR_PRICE: i64 = 192_000;
/// A sale of a half-month: bread and long loaves (the output of the half-month), prices with
/// VAT (31.20 and 26.40).
const BREAD_HALF: i64 = 4000;
const LOAF_HALF: i64 = 2500;
/// The prices in ten-thousandths (31.20, 26.40).
const BREAD_PRICE: i64 = 312_000;
const LOAF_PRICE: i64 = 264_000;
/// The sale with VAT: 4 000 × 31.20 + 2 500 × 26.40 = 190 800.00.
const SALE_TOTAL: &str = "190800";
/// Electricity and gas with VAT.
const ENERGY: i64 = 28_800;

pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.demo(DemoPart::month(T, 10, "Борошно від «Млин-Агро»", flour).multi_year())
        .demo(
            DemoPart::month(T, 110, "Продаж «Хлібному дому»", |d| {
                sale(d, "hlib", 15)
            })
            .multi_year(),
        )
        .demo(DemoPart::month(T, 140, "Електроенергія і газ", energy).multi_year())
        .demo(
            DemoPart::month(T, 180, "Продаж «Смак-Маркету»", |d| {
                sale(d, "smak", 28)
            })
            .multi_year(),
        );
}

/// 3rd — flour 6 000 kg × 19.20 with VAT from «Млин-Агро» (96 000.00 + VAT 19 200.00); paid on
/// the 20th.
fn flour(demo: &mut Demo<'_, '_>) -> Result<()> {
    let m = demo.month;
    let d3 = demo.day(3)?;
    let (mill, contract) = (demo.r("cp.mill")?, demo.r("contract.mill")?);
    let (raw, flour) = (demo.r("wh.raw")?, demo.r("item.flour")?);
    let f = PurchaseReceiptHeader::F;
    let header = Body::new()
        .set(f.counterparty, Ref::new(mill))
        .set(f.contract, Ref::new(contract))
        .set(f.warehouse, Ref::new(raw))
        .set(f.supplier_number, format!("ВН-{m:02}03"))
        .set(f.supplier_date, d3);
    let row = goods_row(
        flour,
        Qty::from_int(FLOUR_KG),
        Price::from_scaled(FLOUR_PRICE),
    );
    let receipt = demo.post(
        PurchaseReceipt::CODE,
        d3,
        header.into(),
        Body::new()
            .table(PurchaseReceiptTables::F.goods, [row])
            .into(),
    )?;
    leave_payable(demo, "flour", &receipt)
}

/// 25th — electricity and gas of the bakery 28 800.00 with VAT on 91 (variable overhead); paid
/// on the 27th.
fn energy(demo: &mut Demo<'_, '_>) -> Result<()> {
    let m = demo.month;
    let d25 = demo.day(25)?;
    let (power, contract) = (demo.r("cp.power")?, demo.r("contract.power")?);
    let (energy, shop) = (demo.r("item.energy")?, demo.r("division.shop")?);
    let utilities = demo.by_code(ExpenseItem::CODE, "utilities")?;
    let f = PurchaseReceiptHeader::F;
    let header = Body::new()
        .set(f.counterparty, Ref::new(power))
        .set(f.contract, Ref::new(contract))
        .set(f.supplier_number, format!("АКТ-Е{m:02}"))
        .set(f.supplier_date, d25);
    let s = ReceiptServiceRow::F;
    let row = service_row(energy, one(), Price::from_int(ENERGY)).set(
        s.expense,
        CostAddress::by_kind(
            acc::OVERHEADS.account(),
            [
                (ExpenseItem::CODE, utilities),
                (engine::kinds::Division::CODE, shop),
            ],
        )?,
    );
    let receipt = demo.post(
        PurchaseReceipt::CODE,
        d25,
        header.into(),
        Body::new()
            .table(PurchaseReceiptTables::F.services, [row])
            .into(),
    )?;
    leave_payable(demo, "energy", &receipt)
}

/// A receipt to pay in full (`payable.<role>`) and to get the supplier's tax invoice for
/// ([`engine::demo::IncomingInvoice`]).
fn leave_payable(demo: &mut Demo<'_, '_>, role: &str, receipt: &Value) -> Result<()> {
    let id = id_of(receipt)?;
    demo.put(
        &format!("payable.{role}"),
        json!({"doc": id, "amount": receipt["totals"]["total"]}),
    )?;
    super::leave_incoming(demo, id, role)
}

/// A sale of half a month's output (revenue from finished products on 701), to be paid by the
/// customer (`receivable.<customer>`): «Хлібний дім» on the 25th, «Смак-Маркет» on the 10th of
/// the next month.
fn sale(demo: &mut Demo<'_, '_>, customer: &str, day: u32) -> Result<()> {
    let date = demo.day(day)?;
    let (cp, contract) = (
        demo.r(&format!("cp.{customer}"))?,
        demo.r(&format!("contract.{customer}"))?,
    );
    let fg = demo.r("wh.fg")?;
    let (bread, loaf) = (demo.r("item.bread")?, demo.r("item.loaf")?);
    let f = SalesInvoiceHeader::F;
    let header = Body::new()
        .set(f.counterparty, Ref::new(cp))
        .set(f.contract, Ref::new(contract))
        .set(f.warehouse, Ref::new(fg));
    let rows = [
        goods_row(
            bread,
            Qty::from_int(BREAD_HALF),
            Price::from_scaled(BREAD_PRICE),
        ),
        goods_row(
            loaf,
            Qty::from_int(LOAF_HALF),
            Price::from_scaled(LOAF_PRICE),
        ),
    ];
    let sale = demo.post(
        SalesInvoice::CODE,
        date,
        header.into(),
        Body::new().table(SalesInvoiceTables::F.goods, rows).into(),
    )?;
    demo.put(
        &format!("receivable.{customer}"),
        json!({"doc": id_of(&sale)?, "amount": SALE_TOTAL}),
    )
}
