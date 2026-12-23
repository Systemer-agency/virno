//! `demo_trade`, `demo_trade_retail`: the purchases and sales of the trading year (the timeline is
//! in `mod-demo/src/templates/trade.rs`).
//!
//! In volume modes the story keeps going after the story year, so every part is multi-year: the
//! monthly routine (the order of «Альфа-Маркет», the goods and the rent, the sales to «Бета-Опт»
//! and to the sole proprietor) repeats, and the one-off events ([`Demo::once`]) stay in the story
//! year. The parts stay at the month end in story order, as with the volume off: the cash part
//! reads what they leave for the month (`alfa.due`, `beta.shipped`, `payable.goods`) in that order,
//! and the import needs the customs payment first and the April sale from «Поділ» the transfer of
//! the month, so no part is anchored to its day ([`DemoPart::on_day`]) alone. `beta.shipped_period`
//! is the month of the last shipment to «Бета-Опт» as a period, for the payment across the year
//! boundary (`beta.shipped` keeps the month).

use engine::acc;
use engine::analytics::CostAddress;
use engine::demo::{Demo, DemoPart, amount_of, id_in, id_of};
use engine::kinds::{Contract, Counterparty, ExpenseItem, Warehouse};
use engine::prelude::*;
use engine::typed::{Body, Kind, Ref};
use serde::Serialize;

use super::{
    DocGet, amount_in, goods_row, header_of, item_of, one, put_rows, rows_of, save_draft,
    service_row,
};
use crate::documents::customer_invoice::model::{CustomerInvoice, CustomerInvoiceHeader};
use crate::documents::customer_return::model::{
    CustomerReturn, CustomerReturnHeader, CustomerReturnTables,
};
use crate::documents::customs_declaration::model::{CustomsDeclaration, CustomsDeclarationHeader};
use crate::documents::debt_offset::model::{DebtOffset, DebtOffsetHeader};
use crate::documents::model::LineFields;
use crate::documents::purchase_receipt::model::{
    PurchaseReceipt, PurchaseReceiptHeader, PurchaseReceiptTables, ReceiptServiceRow,
};
use crate::documents::sales_invoice::model::{
    SalesInvoice, SalesInvoiceHeader, SalesInvoiceTables,
};
use crate::documents::supplier_return::model::{
    SupplierReturn, SupplierReturnHeader, SupplierReturnTables,
};

const TRADE: &str = "demo_trade";
const RETAIL: &str = "demo_trade_retail";
const BOTH: [&str; 2] = [TRADE, RETAIL];

/// Purchase price of tea (incl. VAT) typed by mistake in the March receipt; corrected in July.
const MISTYPED_TEA_PRICE: i64 = 186;
/// Purchase price of tea (incl. VAT).
const TEA_PRICE: i64 = 180;
/// Monthly purchase from «Солодкий світ» incl. VAT.
const SWEETS: i64 = 243_600;
const RENT: i64 = 24_000;
/// September: 10 kg of tea × 180.00 returned to «Солодкий світ» (paid in August: counted against
/// the September receipt).
const TEA_RETURN: i64 = 1_800;
/// May: 10 kg of coffee × 480.00 returned by «Альфа-Маркет».
const COFFEE_RETURN: i64 = 4_800;
/// August: «Офіс-Центр» buys 20 kg of coffee × 480.00; the debt is offset against the rent.
const OFFICE_COFFEE: i64 = 9_600;

pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    let part = |m: &mut ModuleBuilder<'_>, part: DemoPart| {
        for template in BOTH {
            m.demo(DemoPart { template, ..part });
        }
    };
    part(
        m,
        DemoPart::setup("", 20, "Розділ політики «Рахунки торгівлі»", policy),
    );
    part(
        m,
        DemoPart::month("", 10, "Рахунок «Альфа-Маркету»", alfa_invoice).multi_year(),
    );
    part(
        m,
        DemoPart::month(
            "",
            90,
            "Вересень: повернення постачальнику",
            supplier_return,
        )
        .multi_year(),
    );
    part(
        m,
        DemoPart::month("", 130, "Товари й оренда", purchases).multi_year(),
    );
    m.demo(DemoPart::month(RETAIL, 140, "Товари магазину", shop_purchase).multi_year());
    part(
        m,
        DemoPart::month(
            "",
            230,
            "Липень: виправлення березневої накладної",
            correction,
        )
        .multi_year(),
    );
    part(
        m,
        DemoPart::month("", 240, "Продаж «Альфа-Маркету»", alfa_sale).multi_year(),
    );
    part(
        m,
        DemoPart::month("", 260, "Квітень: імпорт кави", import_receipt).multi_year(),
    );
    part(
        m,
        DemoPart::month("", 280, "Серпень: продаж «Офіс-Центру»", office_sale).multi_year(),
    );
    part(
        m,
        DemoPart::month("", 310, "Травень: повернення від покупця", customer_return).multi_year(),
    );
    part(
        m,
        DemoPart::month("", 340, "Продаж «Бета-Опту»", beta_sale).multi_year(),
    );
    part(
        m,
        DemoPart::month("", 380, "Продаж ФОП", fop_sale).multi_year(),
    );
    part(
        m,
        DemoPart::month("", 440, "Серпень: взаємозалік", debt_offset).multi_year(),
    );
}

/// A trading company: revenue from goods goes to 702 «Дохід від реалізації товарів» (701 is for a
/// manufacturer's finished products, Наказ 291), set in the core's section of goods and services
/// accounts (`item_accounts`).
fn policy(demo: &mut Demo<'_, '_>) -> Result<()> {
    // `json!`, not a structure: a section of the accounting policy handed to `mod-demo`
    // (`policy.sections`), not a body of fields
    demo.push(
        "policy.sections",
        json!({"section": engine::stock::accounts::POLICY_KEY, "value": {"goodsRevenue": "702"}}),
    )
}

/// The month of the bank statement of the story year: its payments come from the file without a
/// reference to an invoice.
fn statement_month(demo: &Demo<'_, '_>) -> bool {
    demo.year == demo.story_year()
        && demo.get("bank.statement_month").and_then(Value::as_u64) == Some(u64::from(demo.month))
}

/// The monthly order of «Альфа-Маркет»: goods 408 000.00 and delivery 3 600.00 incl. VAT (the
/// tables of the invoice and of the sale without one alike).
fn alfa_order(demo: &Demo<'_, '_>) -> Result<Body> {
    let t = SalesInvoiceTables::F;
    let goods = [
        ("item.sugar", 1600, 60),
        ("item.coffee", 500, 480),
        ("item.tea", 240, 300),
    ]
    .into_iter()
    .map(|(item, qty, price)| {
        Ok(goods_row(
            demo.r(item)?,
            Qty::from_int(qty),
            Price::from_int(price),
        ))
    })
    .collect::<Result<Vec<Body>>>()?;
    let delivery = service_row(demo.r("item.delivery")?, one(), Price::from_int(3600));
    Ok(Body::new()
        .table(t.goods, goods)
        .table(t.services, [delivery]))
}

/// «Рахунок покупцю» to «Альфа-Маркет» for the month's order (an invoice is not posted). In the
/// month of the bank statement the payment comes without a reference to an invoice, so the sale is
/// entered directly (`alfa.invoice` is the month's invoice, if any).
fn alfa_invoice(demo: &mut Demo<'_, '_>) -> Result<()> {
    if statement_month(demo) {
        demo.take("alfa.invoice");
        return Ok(());
    }
    let (date, due) = (demo.day(2)?, demo.day(25)?);
    let f = CustomerInvoiceHeader::F;
    let header = Body::new()
        .set(f.counterparty, Ref::new(demo.r("cp.alfa")?))
        .set(f.contract, Ref::new(demo.r("contract.alfa")?))
        .set(f.warehouse, Ref::new(demo.r("wh.main")?))
        .set(f.due_date, due);
    let tables = alfa_order(demo)?;
    let saved = save_draft(demo, CustomerInvoice::CODE, date, header, tables)?;
    demo.put("alfa.invoice", id_of(&saved)?)
}

/// September: on the 3rd, 10 kg of tea from the August receipt go back to «Солодкий світ» (damaged
/// packaging): cost Дт 631 Кт 281, VAT Дт 631 Кт 644. August is paid, so instead of refunding the
/// 1 800.00 the supplier keeps it as an advance for the next supply (Дт 371 Кт 631), and the return
/// says so (`creditAsAdvance`). The return is a recalculation of the consideration (п. 192.1 ПКУ),
/// hence the supplier's adjustment of the August tax invoice. The credited money is an advance
/// (п. 187.1 «а»), hence the supplier's tax invoice on it. The tax invoice of the September supply
/// covers only the part above the advance. `mod-vat` enters the incoming documents.
fn supplier_return(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !demo.once(9) {
        return Ok(());
    }
    let Some(receipt) = demo.get("trade.goods_receipt").cloned() else {
        return Ok(());
    };
    let tea = demo.r("item.tea")?;
    let returned = demo.day(3)?;
    let mut ret = demo.based_on(SupplierReturn::CODE, id_in(&receipt)?)?;
    ret["date"] = json!(returned);
    let f = SupplierReturnHeader::F;
    let h = header_of(&mut ret)
        .set(
            f.reason,
            "Пошкоджена упаковка (акт про розбіжності № 7)".into(),
        )
        .set(f.credit_as_advance, true);
    ret["header"] = h.into();
    let goods = SupplierReturnTables::F.goods;
    let mut rows: Vec<Body> = Vec::new();
    for r in rows_of(&ret, goods) {
        if item_of(&r)? == Some(tea) {
            rows.push(Body::from_row(r).set(LineFields::F.qty, Qty::from_int(10)));
        }
    }
    put_rows(&mut ret, goods, rows);
    demo.post_json(ret)?;
    Ok(())
}

/// 5th: goods from «Солодкий світ»; 6th: the act for the office rent. Both are paid on the 26th
/// (`payable.goods`, `payable.rent`), with the suppliers' tax invoices on the 28th.
fn purchases(demo: &mut Demo<'_, '_>) -> Result<()> {
    let month = demo.month;
    let tea_price = if demo.once(3) {
        MISTYPED_TEA_PRICE
    } else {
        TEA_PRICE
    };
    let (d5, d6) = (demo.day(5)?, demo.day(6)?);
    let (f, t) = (PurchaseReceiptHeader::F, PurchaseReceiptTables::F);
    let header = Body::new()
        .set(f.counterparty, Ref::new(demo.r("cp.sweets")?))
        .set(f.contract, Ref::new(demo.r("contract.sweets")?))
        .set(f.warehouse, Ref::new(demo.r("wh.main")?))
        .set(f.supplier_number, format!("ВН-{month:02}05"))
        .set(f.supplier_date, d5);
    let rows = [
        ("item.sugar", 1800, 36),
        ("item.coffee", 550, 240),
        ("item.tea", 260, tea_price),
    ]
    .into_iter()
    .map(|(item, qty, price)| {
        Ok(goods_row(
            demo.r(item)?,
            Qty::from_int(qty),
            Price::from_int(price),
        ))
    })
    .collect::<Result<Vec<Body>>>()?;
    let goods = demo.post(
        PurchaseReceipt::CODE,
        d5,
        header.into(),
        Body::new().table(t.goods, rows).into(),
    )?;
    let rent_item = demo.by_code(ExpenseItem::CODE, "rent")?;
    let header = Body::new()
        .set(f.counterparty, Ref::new(demo.r("cp.office")?))
        .set(f.contract, Ref::new(demo.r("contract.office")?))
        .set(f.supplier_number, format!("АКТ-{month:02}"))
        .set(f.supplier_date, d6);
    let row = service_row(demo.r("item.rent")?, one(), Price::from_int(RENT)).set(
        ReceiptServiceRow::F.expense,
        CostAddress::by_kind(
            acc::ADMINISTRATIVE_EXPENSES.account(),
            [(ExpenseItem::CODE, rent_item)],
        )?,
    );
    let rent = demo.post(
        PurchaseReceipt::CODE,
        d6,
        header.into(),
        Body::new().table(t.services, [row]).into(),
    )?;
    let (goods, rent) = (id_of(&goods)?, id_of(&rent)?);
    if demo.once(3) {
        demo.put("trade.march_receipt", goods)?;
    }
    demo.put("trade.goods_receipt", goods)?;
    let mut goods_due = Amount::from_int(SWEETS);
    if demo.once(9) {
        // The returned tea was paid in August: the supplier counts it against this receipt.
        goods_due -= Amount::from_int(TEA_RETURN);
    }
    let rent_due = Amount::from_int(RENT);
    demo.put("payable.goods", json!({"doc": goods, "amount": goods_due}))?;
    demo.put("payable.rent", json!({"doc": rent, "amount": rent_due}))?;
    super::leave_incoming(demo, goods, "goods")?;
    super::leave_incoming(demo, rent, "rent")
}

/// The shop of `demo_trade_retail`: its own goods, bought for it from «Солодкий світ»
/// into the main warehouse (prices with VAT): 5 November — ground coffee 200 pcs × 45.00,
/// 2 December — green tea 100 pcs × 78.00; paid on the 26th (`payable.shop`).
fn shop_purchase(demo: &mut Demo<'_, '_>) -> Result<()> {
    if demo.year != demo.story_year() {
        return Ok(());
    }
    let (day, number, item, qty, price) = match demo.month {
        11 => (5, "ВН-1105/К", "shop.coffee", 200, 45),
        12 => (2, "ВН-1202/Ч", "shop.tea", 100, 78),
        _ => return Ok(()),
    };
    let date = demo.day(day)?;
    let f = PurchaseReceiptHeader::F;
    let header = Body::new()
        .set(f.counterparty, Ref::new(demo.r("cp.sweets")?))
        .set(f.contract, Ref::new(demo.r("contract.sweets")?))
        .set(f.warehouse, Ref::new(demo.r("wh.main")?))
        .set(f.supplier_number, number.into())
        .set(f.supplier_date, date);
    let row = goods_row(demo.r(item)?, Qty::from_int(qty), Price::from_int(price));
    let receipt = demo.post(
        PurchaseReceipt::CODE,
        date,
        header.into(),
        Body::new()
            .table(PurchaseReceiptTables::F.goods, [row])
            .into(),
    )?;
    let id = id_of(&receipt)?;
    demo.put(
        "payable.shop",
        json!({"doc": id, "amount": receipt["totals"]["total"]}),
    )?;
    super::leave_incoming(demo, id, "shop")
}

/// The parameters of `closing.month.reopen` (a method of `mod-closing`: the module sees only its
/// RPC name).
#[derive(Serialize)]
struct MonthReopen {
    org: Id,
    period: Period,
}

/// July: the reconciliation act with «Солодкий світ» for the first half-year shows that the
/// March receipt has tea at 186.00 instead of 180.00 per kg. March–June are reopened, the
/// receipt is corrected (the cost of tea of the April and May sales is recalculated) and the
/// months are closed again.
fn correction(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !demo.once(7) {
        return Ok(());
    }
    let Some(receipt) = demo.get("trade.march_receipt").cloned() else {
        return Ok(());
    };
    let tea = demo.r("item.tea")?;
    let period = demo.period(3)?;
    let reopen = MonthReopen {
        org: demo.org,
        period,
    };
    demo.call("closing.month.reopen", serde_json::to_value(reopen)?)?;
    let get = DocGet {
        id: id_in(&receipt)?,
    };
    let mut doc = demo.call("doc.get", serde_json::to_value(get)?)?;
    let goods = PurchaseReceiptTables::F.goods;
    if doc["tables"][goods.name()].is_array() {
        let rows: Vec<Body> = rows_of(&doc, goods)
            .into_iter()
            .map(|r| {
                let fix = item_of(&r)? == Some(tea);
                let row = Body::from_row(r);
                Ok(if fix {
                    row.set(LineFields::F.price, Price::from_int(TEA_PRICE))
                } else {
                    row
                })
            })
            .collect::<Result<_>>()?;
        put_rows(&mut doc, goods, rows);
    }
    doc["comment"] = json!("Виправлено ціну чаю за актом звірки з постачальником за I півріччя");
    demo.post_json(doc)?;
    for month in 3..=6 {
        demo.close_month(month)?;
    }
    Ok(())
}

/// 12th — the monthly shipment to «Альфа-Маркет», «на підставі» the invoice when there is one;
/// what the customer owes for it is `alfa.due`.
fn alfa_sale(demo: &mut Demo<'_, '_>) -> Result<()> {
    let date = demo.day(12)?;
    let sale = match demo.get("alfa.invoice").cloned() {
        Some(invoice) => {
            let mut sale = demo.based_on(SalesInvoice::CODE, id_in(&invoice)?)?;
            sale["date"] = json!(date);
            demo.post_json(sale)?
        }
        None => {
            let tables = alfa_order(demo)?;
            let header = sale_header(
                Ref::new(demo.r("cp.alfa")?),
                Ref::new(demo.r("contract.alfa")?),
                Ref::new(demo.r("wh.main")?),
            );
            demo.post(SalesInvoice::CODE, date, header.into(), tables.into())?
        }
    };
    demo.put("alfa.sale", id_of(&sale)?)?;
    demo.put("alfa.due", amount_of(&sale["totals"], "total")?)
}

/// April: the goods (1 000 kg × 5.00 USD) are cleared on the 15th by the customs declaration «Митна
/// декларація (імпорт)» on the basis of the receipt: customs value 5 000 × 41.30 = 206 500.00, no
/// duty, VAT 20 % = 41 300.00 (Дт 641 Кт 377, against the customs prepayment of the 14th). The
/// declaration supplies the tax base of line 11.1 of the VAT return (column А = 206 500, column Б =
/// 41 300; Порядок № 21, розд. V п. 4 пп. 1: «включаються обсяги … ввезених на митну територію
/// України товарів (рядки 11.1 …)») and fills the register of customs declarations; a manual entry
/// Дт 641 Кт 377 would leave column А empty.
fn import_receipt(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !demo.once(4) {
        return Ok(());
    }
    let (cleared, year) = (demo.day(15)?, demo.year);
    let supplier_date = demo.date(4, 1)?;
    let f = PurchaseReceiptHeader::F;
    let header = Body::new()
        .set(f.counterparty, Ref::new(demo.r("cp.vietnam")?))
        .set(f.contract, Ref::new(demo.r("contract.vietnam")?))
        .set(f.warehouse, Ref::new(demo.r("wh.main")?))
        .set(f.supplier_number, "INV-SCE-0415".into())
        .set(f.supplier_date, supplier_date);
    let row = goods_row(
        demo.r("item.coffee")?,
        Qty::from_int(1000),
        Price::from_int(5),
    );
    let receipt = demo.post(
        PurchaseReceipt::CODE,
        cleared,
        header.into(),
        Body::new()
            .table(PurchaseReceiptTables::F.goods, [row])
            .into(),
    )?;
    let mut declaration = demo.based_on(CustomsDeclaration::CODE, id_of(&receipt)?)?;
    declaration["date"] = json!(cleared);
    let f = CustomsDeclarationHeader::F;
    let h = header_of(&mut declaration)
        .set(
            f.declaration_number,
            format!("{:02}UA1001500004151A", year % 100),
        )
        .set(f.counterparty, Ref::new(demo.r("cp.customs")?))
        .set(f.contract, Ref::new(demo.r("contract.customs")?));
    declaration["header"] = h.into();
    demo.post_json(declaration)?;
    Ok(())
}

/// August: the landlord «Офіс-Центр» buys 20 kg of coffee for its office (contract П-4).
fn office_sale(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !demo.once(8) {
        return Ok(());
    }
    let date = demo.day(14)?;
    let header = sale_header(
        Ref::new(demo.r("cp.office")?),
        Ref::new(demo.r("contract.office_buyer")?),
        Ref::new(demo.r("wh.main")?),
    );
    let tables = sale_goods(demo.r("item.coffee")?, 20, 480);
    let sale = demo.post(SalesInvoice::CODE, date, header.into(), tables.into())?;
    demo.put("trade.office_sale", id_of(&sale)?)
}

/// May: 10 kg of coffee come back from «Альфа-Маркет» (the customer owes 4 800.00 less).
fn customer_return(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !demo.once(5) {
        return Ok(());
    }
    let sale = id_in(demo.need("alfa.sale")?)?;
    let coffee = demo.r("item.coffee")?;
    let date = demo.day(15)?;
    let mut ret = demo.based_on(CustomerReturn::CODE, sale)?;
    ret["date"] = json!(date);
    let h = header_of(&mut ret).set(
        CustomerReturnHeader::F.reason,
        "Пошкоджена упаковка (акт про розбіжності № 3)".into(),
    );
    ret["header"] = h.into();
    let goods = CustomerReturnTables::F.goods;
    let mut rows: Vec<Body> = Vec::new();
    for r in rows_of(&ret, goods) {
        if item_of(&r)? == Some(coffee) {
            rows.push(Body::from_row(r).set(LineFields::F.qty, Qty::from_int(10)));
        }
    }
    put_rows(&mut ret, goods, rows);
    demo.post_json(ret)?;
    let due = amount_in(demo.need("alfa.due")?)?;
    demo.put("alfa.due", due - Amount::from_int(COFFEE_RETURN))
}

/// From June, the 18th — «Бета-Опт» buys 100 kg of coffee and pays half at the end of the month,
/// half on the 8th of the next month (`beta.shipped` — the month of the last shipment).
fn beta_sale(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !demo.since(6) {
        return Ok(());
    }
    let date = demo.day(18)?;
    let header = sale_header(
        Ref::new(demo.r("cp.beta")?),
        Ref::new(demo.r("contract.beta")?),
        Ref::new(demo.r("wh.main")?),
    );
    let tables = sale_goods(demo.r("item.coffee")?, 100, 480);
    demo.post(SalesInvoice::CODE, date, header.into(), tables.into())?;
    // Stores the month and, for payments across the year boundary, the period.
    demo.put("beta.shipped", demo.month)?;
    demo.put("beta.shipped_period", demo.running_period()?)
}

/// The sole proprietor buys 100 kg of sugar on the 20th (in April from «Склад «Поділ»»).
fn fop_sale(demo: &mut Demo<'_, '_>) -> Result<()> {
    let warehouse = demo.r(if demo.once(4) { "wh.podil" } else { "wh.main" })?;
    let date = demo.day(20)?;
    let header = sale_header(
        Ref::new(demo.r("cp.fop")?),
        Ref::new(demo.r("contract.fop")?),
        Ref::new(warehouse),
    );
    let tables = sale_goods(demo.r("item.sugar")?, 100, 60);
    demo.post(SalesInvoice::CODE, date, header.into(), tables.into())?;
    Ok(())
}

/// The header of a sale of goods: the buyer, the contract and the warehouse (in this order).
fn sale_header(
    counterparty: Ref<Counterparty>,
    contract: Ref<Contract>,
    warehouse: Ref<Warehouse>,
) -> Body {
    let f = SalesInvoiceHeader::F;
    Body::new()
        .set(f.counterparty, counterparty)
        .set(f.contract, contract)
        .set(f.warehouse, warehouse)
}

/// The tables of a sale of one item of goods: `qty` × `price`.
fn sale_goods(item: Id, qty: i64, price: i64) -> Body {
    let row = goods_row(item, Qty::from_int(qty), Price::from_int(price));
    Body::new().table(SalesInvoiceTables::F.goods, [row])
}

/// August: the debt of «Офіс-Центр» for the coffee is offset against our rent (Дт 631 Кт 361);
/// the rent is paid less by the offset.
fn debt_offset(demo: &mut Demo<'_, '_>) -> Result<()> {
    let Some(sale) = demo.take("trade.office_sale") else {
        return Ok(());
    };
    let date = demo.day(26)?;
    let mut offset = demo.based_on(DebtOffset::CODE, id_in(&sale)?)?;
    offset["date"] = json!(date);
    let f = DebtOffsetHeader::F;
    let h = header_of(&mut offset)
        .set(f.supplier_contract, Ref::new(demo.r("contract.office")?))
        .set(f.amount, Amount::from_int(OFFICE_COFFEE));
    offset["header"] = h.into();
    offset["comment"] =
        json!("Акт взаємозаліку: кава за договором № П-4 проти орендної плати за договором № О-1");
    demo.post_json(offset)?;
    let mut rent = demo.need("payable.rent")?.clone();
    let due = amount_of(&rent, "amount")? - Amount::from_int(OFFICE_COFFEE);
    rent["amount"] = json!(due);
    demo.put("payable.rent", rent)
}
