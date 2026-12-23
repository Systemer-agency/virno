//! `demo_trade`, `demo_trade_retail`: the bank and cash documents of the trading year (the
//! timeline is in `mod-demo/src/templates/trade.rs`).

use chrono::{Datelike, NaiveDate};
use engine::acc;
use engine::demo::{Demo, DemoPart, DemoStage, id_in};
use engine::prelude::*;
use engine::typed::{Body, Kind, Ref, SubcontoValue};
use engine::vat::PaymentVatRate;
use kernel::{CurAmount, Currency, Days};

use super::statement::statement_for_year;
use super::{bank_payment, bank_receipt, customer_purpose, header_of, pay_dues, pay_payable, uah};
use crate::documents::advance_report::model::{
    AdvanceReportHeader, AdvanceReportKind, AdvanceReportTables, ExpenseLine,
};
use crate::documents::bank_payment::model::{
    BankPaymentHeader as Bp, BankPaymentOp as BpOp, BankPaymentOpKind as BpKind,
};
use crate::documents::bank_receipt::model::{
    BankReceipt, BankReceiptHeader as Br, BankReceiptOp as BrOp, BankReceiptOpKind as BrKind,
};
use crate::documents::cash_expense::model::{
    CashExpense, CashExpenseHeader as Ce, CashExpenseOp as CeOp, CashExpenseOpKind as CeKind,
    CashExpenseRequisites as CeReq,
};
use crate::documents::cash_receipt::model::{
    CashReceipt, CashReceiptHeader as Cr, CashReceiptOp as CrOp, CashReceiptOpKind as CrKind,
    CashReceiptRequisites as CrReq,
};
use crate::documents::currency_purchase::model::{CurrencyPurchase, CurrencyPurchaseHeader};
use crate::documents::money_common::model::BankRequisites;

const TRADE: &str = "demo_trade";
const RETAIL: &str = "demo_trade_retail";
const BOTH: [&str; 2] = [TRADE, RETAIL];

/// Month whose current-account operations come from the bank statement file.
pub const STATEMENT_MONTH: u32 = 2;

const BANK_FEE: i64 = 300;
/// March: the prepayment of «Альфа-Маркет» «на підставі» the invoice.
const ALFA_PREPAYMENT: i64 = 100_000;
/// August: the first part of the payment of «Альфа-Маркет»; the rest follows on 4 September.
const ALFA_AUGUST_PART: i64 = 200_000;
/// «Бета-Опт» pays half of a shipment of 48 000.00 at the end of the month, half on the 8th of
/// the next month.
const BETA_HALF: i64 = 24_000;
/// December: cleaning and disinfection of the warehouse (93), paid in cash.
const STORAGE_UPKEEP: i64 = 1200;
/// The month (`YYYY-MM`) of the shipment to «Бета-Опт» whose first half is paid: the second half
/// follows on the 8th of the next month.
const BETA_REST: &str = "cash.beta_rest";

pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    // Every Month part handles the later years itself: one-off events use `once`, and the routine
    // pays what the other parts have newly left this month.
    let part = |m: &mut ModuleBuilder<'_>, part: DemoPart| {
        let part = if part.stage == DemoStage::Month {
            part.multi_year()
        } else {
            part
        };
        super::demo_of(m, &BOTH, part);
    };
    part(
        m,
        DemoPart::setup("", 15, "Місяць банківської виписки", statement_setup),
    );
    for order in [30, 120, 220, 300, 520, 540] {
        part(m, DemoPart::month("", order, "Сплата податків", dues));
    }
    part(
        m,
        DemoPart::month("", 40, "Вересень: аванс на відрядження", accountable_issue),
    );
    part(
        m,
        DemoPart::month("", 60, "Березень: купівля валюти", currency_purchase),
    );
    part(
        m,
        DemoPart::month("", 80, "Березень: передоплати", prepayments),
    );
    part(
        m,
        DemoPart::month("", 100, "Решта оплати «Альфа-Маркету»", alfa_rest),
    );
    m.demo(DemoPart::month(RETAIL, 160, "Еквайринг, інкасація", shop_settlements).multi_year());
    part(
        m,
        DemoPart::month("", 170, "Вересень: авансовий звіт", business_trip),
    );
    part(
        m,
        DemoPart::month("", 180, "Оплати 8–9 числа", early_payments),
    );
    part(
        m,
        DemoPart::month("", 250, "Квітень: митні платежі", customs),
    );
    part(
        m,
        DemoPart::month("", 330, "Березень: готівка з рахунку", cash_withdrawal),
    );
    part(
        m,
        DemoPart::month("", 355, "Листопад: кошти ПФУ на лікарняні", pfu_financing),
    );
    part(
        m,
        DemoPart::month("", 370, "ПДВ; січень: оплата «Техноцентру»", vat_and_techno),
    );
    part(
        m,
        DemoPart::month(
            "",
            400,
            "Канцтовари, імпорт, утримання складу",
            other_payments,
        ),
    );
    part(
        m,
        DemoPart::month("", 420, "Жовтень: оплата за автомобіль", car_payment),
    );
    part(
        m,
        DemoPart::month(
            "",
            430,
            "Оплати покупців і постачальника товарів",
            month_payments,
        ),
    );
    part(
        m,
        DemoPart::month("", 450, "Оплата оренди, комісія банку", rent_and_fee),
    );
    m.demo(DemoPart::month(RETAIL, 460, "Оплата товарів магазину", shop_payment).multi_year());
    part(
        m,
        DemoPart::month("", 480, "Поповнення СЕА", |d| {
            let date = d.day(28)?;
            super::vat_topup(d, date)
        }),
    );
}

/// February: the current account statement is imported from the client-bank file.
fn statement_setup(demo: &mut Demo<'_, '_>) -> Result<()> {
    demo.leave(&engine::demo::StatementMonth(STATEMENT_MONTH))
}

fn dues(demo: &mut Demo<'_, '_>) -> Result<()> {
    pay_dues(demo, None)
}

fn name(demo: &Demo<'_, '_>, role: &str) -> Result<String> {
    demo.need(&format!("name.{role}"))?
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| Error::internal(format!("name.{role}: очікується рядок")))
}

fn customer_payment(
    demo: &mut Demo<'_, '_>,
    date: NaiveDate,
    party: &str,
    amount: Amount,
) -> Result<()> {
    let bank = demo.r("bank.current")?;
    let (cp, contract) = (
        demo.r(&format!("cp.{party}"))?,
        demo.r(&format!("contract.{party}"))?,
    );
    let purpose = customer_purpose(demo, date, contract, CurAmount::uah(amount))?;
    bank_receipt(
        demo,
        date,
        bank,
        Body::new()
            .set(Br::F.operation, BrKind::CustomerPayment)
            .set(BrOp::F.counterparty, Ref::new(cp))
            .set(BrOp::F.contract, Ref::new(contract))
            .cur(Br::F.amount, CurAmount::uah(amount))
            .set(BrOp::F.vat_rate, PaymentVatRate::Twenty)
            .set(BankRequisites::F.purpose, purpose),
    )?;
    Ok(())
}

/// A payment of a customer «на підставі» the invoice: counterparty, contract and the invoice
/// are taken from it.
fn pay_invoice(
    demo: &mut Demo<'_, '_>,
    date: NaiveDate,
    invoice: Id,
    amount: Amount,
) -> Result<()> {
    let bank = demo.r("bank.current")?;
    let mut pay = demo.based_on(BankReceipt::CODE, invoice)?;
    pay["date"] = json!(date);
    let h = header_of(&mut pay)
        .set(Br::F.bank_account, Ref::new(bank))
        .cur(Br::F.amount, CurAmount::uah(amount))
        .set(BrOp::F.vat_rate, PaymentVatRate::Twenty);
    pay["header"] = h.into();
    demo.post_json(pay)?;
    Ok(())
}

fn supplier_payment(
    demo: &mut Demo<'_, '_>,
    date: NaiveDate,
    party: &str,
    amount: i64,
) -> Result<()> {
    let bank = demo.r("bank.current")?;
    let (cp, contract) = (
        demo.r(&format!("cp.{party}"))?,
        demo.r(&format!("contract.{party}"))?,
    );
    bank_payment(
        demo,
        date,
        bank,
        Body::new()
            .set(Bp::F.operation, BpKind::SupplierPayment)
            .set(BpOp::F.counterparty, Ref::new(cp))
            .set(BpOp::F.contract, Ref::new(contract))
            .cur(Bp::F.amount, uah(amount)),
    )?;
    Ok(())
}

/// September: 6 000.00 issued to the sales manager for a business trip to Lviv.
fn accountable_issue(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !demo.once(9) {
        return Ok(());
    }
    let date = demo.day(1)?;
    let h = Body::new()
        .set(Ce::F.cash_desk, Ref::new(demo.r("desk.main")?))
        .set(Ce::F.operation, CeKind::AccountableIssue)
        .set(CeOp::F.employee, Ref::new(demo.r("employee.manager")?))
        .cur(Ce::F.amount, uah(6000))
        .set(
            CeReq::F.basis,
            "Наказ про відрядження № 14-В від 31.08".into(),
        );
    demo.post(CashExpense::CODE, date, h.into(), Body::new().into())?;
    Ok(())
}

/// March: 6 000 USD bought at 41.45 (НБУ 41.20), commission 300.00.
fn currency_purchase(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !demo.once(3) {
        return Ok(());
    }
    let date = demo.day(2)?;
    let year = demo.year;
    let f = CurrencyPurchaseHeader::F;
    let h = Body::new()
        .set(f.bank_account, Ref::new(demo.r("bank.current")?))
        .set(f.currency_account, Ref::new(demo.r("bank.usd")?))
        .cur(
            f.currency_amount,
            CurAmount::new(Amount::from_int(6000), Currency::USD),
        )
        .set(f.commercial_rate, Rate::from_scaled(4_145_000_000)) // 41.45 (8 decimals)
        .set(f.commission, Amount::from_int(300))
        .set(
            f.purpose,
            format!("Купівля 6 000 USD для оплати за контрактом № IMP-{year}/01"),
        );
    demo.post(CurrencyPurchase::CODE, date, h.into(), Body::new().into())?;
    Ok(())
}

/// March, the 3rd: 50 % prepayment of the import contract, 2 500 USD; the prepayment of
/// «Альфа-Маркет» «на підставі» the invoice of the month.
fn prepayments(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !demo.once(3) {
        return Ok(());
    }
    let (date, year) = (demo.day(3)?, demo.year);
    let usd = demo.r("bank.usd")?;
    let (cp, contract) = (demo.r("cp.vietnam")?, demo.r("contract.vietnam")?);
    bank_payment(
        demo,
        date,
        usd,
        Body::new()
            .set(Bp::F.operation, BpKind::SupplierPayment)
            .set(BpOp::F.counterparty, Ref::new(cp))
            .set(BpOp::F.contract, Ref::new(contract))
            .cur(Bp::F.amount, usd_amount(2500))
            .set(
                BankRequisites::F.purpose,
                format!("50% prepayment under contract No. IMP-{year}/01"),
            ),
    )?;
    if let Some(invoice) = demo.get("alfa.invoice").cloned() {
        pay_invoice(
            demo,
            date,
            id_in(&invoice)?,
            Amount::from_int(ALFA_PREPAYMENT),
        )?;
    }
    Ok(())
}

/// 4th — what «Альфа-Маркет» still owes for the previous month's shipment (`cash.alfa_rest`:
/// `{doc, amount}`, the invoice and the rest).
fn alfa_rest(demo: &mut Demo<'_, '_>) -> Result<()> {
    let Some(rest) = demo.take_handover::<AlfaRest>()? else {
        return Ok(());
    };
    if let Some(invoice) = rest.doc
        && rest.amount.is_positive()
    {
        let date = demo.day(4)?;
        pay_invoice(demo, date, invoice, rest.amount)?;
    }
    Ok(())
}

/// 11–12 December: the acquiring settlement (1.5 % fee), the cash collection from the shop's cash
/// desk and its crediting to the current account.
fn shop_settlements(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !demo.once(12) {
        return Ok(());
    }
    let (d11, d12) = (demo.day(11)?, demo.day(12)?);
    let bank = demo.r("bank.current")?;
    bank_receipt(
        demo,
        d11,
        bank,
        Body::new()
            .set(Br::F.operation, BrKind::AcquiringSettlement)
            .set(BrOp::F.gross_amount, Amount::from_int(4800))
            .set(BrOp::F.fee, Amount::from_int(72))
            .set(
                BankRequisites::F.purpose,
                "Відшкодування за операціями з платіжними картками за 10.12, комісія 1,5 %".into(),
            ),
    )?;
    let h = Body::new()
        .set(Ce::F.cash_desk, Ref::new(demo.r("shop.desk")?))
        .set(Ce::F.operation, CeKind::BankDeposit)
        .cur(Ce::F.amount, uah(7000))
        .set(CeReq::F.basis, "Здача виручки інкасатору".into());
    demo.post(CashExpense::CODE, d11, h.into(), Body::new().into())?;
    bank_receipt(
        demo,
        d12,
        bank,
        Body::new()
            .set(Br::F.operation, BrKind::CashDeposit)
            .cur(Br::F.amount, uah(7000))
            .set(
                BankRequisites::F.purpose,
                "Зарахування інкасованої виручки магазину «Кава і чай»".into(),
            ),
    )?;
    Ok(())
}

/// September: the advance report of the trip of 2–4 September (per diem 3 × 1 000.00, above
/// the tax-free norm of 0.1 × the minimum wage; hotel 2 400.00 without a tax invoice) and the
/// return of the unspent 600.00.
fn business_trip(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !demo.once(9) {
        return Ok(());
    }
    let date = demo.day(7)?;
    let manager = demo.r("employee.manager")?;
    let trip = demo.r("expense.business_trip")?;
    // The per diem goes to a separate item «Добові» (№ 1-підприємництво ряд. 491, not гр. 6).
    let per_diem = demo.by_code(
        engine::kinds::ExpenseItem::CODE,
        engine::kinds::ExpenseItem::PER_DIEM.code(),
    )?;
    let (from, to) = (demo.date(9, 2)?, demo.date(9, 4)?);
    let (f, line) = (AdvanceReportHeader::F, ExpenseLine::F);
    let header = Body::new()
        .set(f.employee, Ref::new(manager))
        .set(
            f.purpose,
            "Відрядження до м. Львова: переговори з торговими мережами".into(),
        )
        .set(f.trip_from, from)
        .set(f.trip_to, to)
        .set(f.per_diem_days, Days::new(3))
        .set(f.per_diem_rate, Amount::from_int(1000))
        .set(
            f.per_diem_expense,
            engine::analytics::CostAddress::by_kind(
                acc::SELLING_EXPENSES.account(),
                [(engine::kinds::ExpenseItem::CODE, per_diem)],
            )?,
        );
    let hotel = Body::new()
        .set(line.description, "Проживання в готелі (2 ночі)".into())
        .set(line.doc_number, "Р-118".into())
        .set(line.doc_date, to)
        .set(
            line.expense,
            engine::analytics::CostAddress::by_kind(
                acc::SELLING_EXPENSES.account(),
                [(engine::kinds::ExpenseItem::CODE, trip)],
            )?,
        )
        .set(line.amount, Amount::from_int(2400));
    let tables = Body::new().table(AdvanceReportTables::F.expenses, [hotel]);
    demo.post(AdvanceReportKind::CODE, date, header.into(), tables.into())?;
    let h = Body::new()
        .set(Cr::F.cash_desk, Ref::new(demo.r("desk.main")?))
        .set(Cr::F.operation, CrKind::AccountableReturn)
        .set(CrOp::F.employee, Ref::new(manager))
        .cur(Cr::F.amount, uah(600))
        .set(CrReq::F.basis, "Повернення залишку підзвітної суми".into());
    demo.post(CashReceipt::CODE, date, h.into(), Body::new().into())?;
    Ok(())
}

/// 8th: «Бета-Опт» pays the second half of the previous month's shipment (`cash.beta_rest` holds
/// the month of the shipment whose first half was paid, also across the year boundary). In January
/// of the story, the debts of the opening date are paid on the 8th and 9th.
fn early_payments(demo: &mut Demo<'_, '_>) -> Result<()> {
    let d8 = demo.day(8)?;
    let prev = demo.prev_period()?.to_string();
    if demo.get(BETA_REST).and_then(Value::as_str) == Some(prev.as_str()) {
        demo.take(BETA_REST);
        customer_payment(demo, d8, "beta", Amount::from_int(BETA_HALF))?;
    }
    // The month after the opening balances (January of the story, or July for a database that
    // starts on 1 July).
    if demo.after_opening()? && demo.year == demo.story_year() {
        customer_payment(demo, d8, "alfa", Amount::from_int(120_000))?;
        let d9 = demo.day(9)?;
        supplier_payment(demo, d9, "sweets", 60_000)?;
    }
    Ok(())
}

/// April: customs VAT paid on the 14th: VAT 20 % of 5 000 × 41.30 = 41 300.00 (the import VAT
/// itself is the VAT part).
fn customs(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !demo.once(4) {
        return Ok(());
    }
    let (date, bank) = (demo.day(14)?, demo.r("bank.current")?);
    let (cp, contract) = (demo.r("cp.customs")?, demo.r("contract.customs")?);
    bank_payment(
        demo,
        date,
        bank,
        Body::new()
            .set(Bp::F.operation, BpKind::OtherExpense)
            .cur(Bp::F.amount, uah(41_300))
            .set(BpOp::F.corr_account, acc::OTHER_DEBTORS.account())
            .set(BpOp::F.corr_sub1, SubcontoValue::Ref(cp))
            .set(BpOp::F.corr_sub2, SubcontoValue::Ref(contract))
            .set(BpOp::F.counterparty, Ref::new(cp))
            .set(
                BankRequisites::F.purpose,
                "Авансовий платіж митних платежів (ПДВ при ввезенні товарів)".into(),
            ),
    )?;
    Ok(())
}

/// The Pension Fund's financing of the sick pay ([`engine::demo::PfuClaim`] of the payroll part:
/// the date of the заява-розрахунок and the sum): the Fund pays within 3 working days after the
/// application (ч. 1 ст. 26 Закону № 1105-XIV), Дт 311 Кт 378 (ПФУ). The law requires a separate
/// current account for these funds (ч. 2 ст. 26); the demo keeps one current account.
fn pfu_financing(demo: &mut Demo<'_, '_>) -> Result<()> {
    let Some(engine::demo::PfuClaim {
        date: filed,
        amount,
    }) = demo.take_handover()?
    else {
        return Ok(());
    };
    // 3 working days: a claim of Thursday is financed on the Tuesday after it
    let mut date = filed;
    let mut left = 3;
    while left > 0 {
        // saturate: demo database: the generator's own value, not an accounting fact
        date = date.succ_opt().unwrap_or(date);
        if date.weekday().number_from_monday() <= 5 {
            left -= 1;
        }
    }
    let (bank, pfu) = (
        demo.r("bank.current")?,
        demo.by_code(engine::kinds::Counterparty::CODE, "pfu")?,
    );
    bank_receipt(
        demo,
        date,
        bank,
        Body::new()
            .set(Br::F.operation, BrKind::OtherIncome)
            .cur(Br::F.amount, CurAmount::uah(amount))
            .set(BrOp::F.corr_account, acc::STATE_FUNDS_RECEIVABLE.account())
            .set(BrOp::F.corr_sub1, SubcontoValue::Ref(pfu))
            .set(BrOp::F.counterparty, Ref::new(pfu))
            .set(
                BankRequisites::F.purpose,
                "Страхові кошти на виплату допомоги по тимчасовій непрацездатності згідно із заявою-розрахунком".into(),
            ),
    )?;
    Ok(())
}

/// March: 10 000.00 withdrawn from the bank to the cash desk.
fn cash_withdrawal(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !demo.once(3) {
        return Ok(());
    }
    let (date, bank) = (demo.day(16)?, demo.r("bank.current")?);
    bank_payment(
        demo,
        date,
        bank,
        Body::new()
            .set(Bp::F.operation, BpKind::CashWithdrawal)
            .cur(Bp::F.amount, uah(10_000))
            .set(
                BankRequisites::F.purpose,
                "Отримання готівки для господарських потреб".into(),
            ),
    )?;
    let h = Body::new()
        .set(Cr::F.cash_desk, Ref::new(demo.r("desk.main")?))
        .set(Cr::F.operation, CrKind::BankWithdrawal)
        .cur(Cr::F.amount, uah(10_000))
        .set(CrReq::F.received_from, name(demo, "accountant")?)
        .set(
            CrReq::F.basis,
            "Отримання готівки з поточного рахунку".into(),
        );
    demo.post(CashReceipt::CODE, date, h.into(), Body::new().into())?;
    Ok(())
}

/// 20th — the VAT due paid from СЕА; January of the story: the fixed assets of «Техноцентр»
/// paid.
fn vat_and_techno(demo: &mut Demo<'_, '_>) -> Result<()> {
    pay_dues(demo, None)?;
    if demo.once(1) {
        let d20 = demo.day(20)?;
        supplier_payment(demo, d20, "techno", 518_400)?;
    }
    Ok(())
}

/// March: stationery is bought for cash from a sole proprietor (no VAT), 1 800.00 (Дт 92). May: the
/// remaining 2 500 USD of the import contract. December: a sole proprietor cleans and disinfects
/// the warehouse, 1 200.00 in cash without VAT. A wholesale trader without production keeps goods
/// for sale, so the upkeep of the warehouse is a selling expense, Дт 93 (П(С)БО 16 п. 19;
/// Інструкція № 291, рахунок 93), not production overhead (91, written off to 901 of finished
/// products).
fn other_payments(demo: &mut Demo<'_, '_>) -> Result<()> {
    if demo.year != demo.story_year() {
        return Ok(());
    }
    match demo.month {
        3 => {
            let item = demo.by_code(engine::kinds::ExpenseItem::CODE, "materials")?;
            let date = demo.day(20)?;
            let h = Body::new()
                .set(Ce::F.cash_desk, Ref::new(demo.r("desk.main")?))
                .set(Ce::F.operation, CeKind::OtherExpense)
                .cur(Ce::F.amount, uah(1800))
                .set(CeOp::F.corr_account, acc::ADMINISTRATIVE_EXPENSES.account())
                .set(CeOp::F.corr_sub1, SubcontoValue::Ref(item))
                .set(CeOp::F.vat_rate, PaymentVatRate::Exempt)
                .set(CeReq::F.issued_to, name(demo, "accountant")?)
                .set(
                    CeReq::F.basis,
                    "Чек № 4471 ФОП Іваненко П. П. (канцтовари)".into(),
                );
            demo.post_commented(
                CashExpense::CODE,
                date,
                "Канцелярські товари для офісу",
                h.into(),
                Body::new().into(),
            )?;
        }
        5 => {
            let (date, year) = (demo.day(20)?, demo.year);
            let usd = demo.r("bank.usd")?;
            let (cp, contract) = (demo.r("cp.vietnam")?, demo.r("contract.vietnam")?);
            bank_payment(
                demo,
                date,
                usd,
                Body::new()
                    .set(Bp::F.operation, BpKind::SupplierPayment)
                    .set(BpOp::F.counterparty, Ref::new(cp))
                    .set(BpOp::F.contract, Ref::new(contract))
                    .cur(Bp::F.amount, usd_amount(2500))
                    .set(
                        BankRequisites::F.purpose,
                        format!(
                            "Final payment under contract No. IMP-{year}/01, invoice INV-SCE-0415"
                        ),
                    ),
            )?;
        }
        12 => {
            let date = demo.day(22)?;
            let h = Body::new()
                .set(Ce::F.cash_desk, Ref::new(demo.r("desk.main")?))
                .set(Ce::F.operation, CeKind::OtherExpense)
                .cur(Ce::F.amount, uah(STORAGE_UPKEEP))
                .set(CeOp::F.corr_account, acc::SELLING_EXPENSES.account())
                .set(
                    CeOp::F.corr_sub1,
                    SubcontoValue::Ref(demo.r("expense.storage")?),
                )
                .set(CeOp::F.vat_rate, PaymentVatRate::Exempt)
                .set(CeReq::F.issued_to, name(demo, "accountant")?)
                .set(
                    CeReq::F.basis,
                    "Акт № 12 ФОП Савчук Т. М. (прибирання й дезінфекція приміщення складу)".into(),
                );
            demo.post_commented(
                CashExpense::CODE,
                date,
                "Прибирання й дезінфекція складу",
                h.into(),
                Body::new().into(),
            )?;
        }
        _ => {}
    }
    Ok(())
}

/// October 22: «Авто-Лайн» pays for the car. It is an «Оплата від покупця» under the sale contract:
/// it closes the debt on 377 (Дт 311 Кт 377) and is the payment of the contract for VAT (a
/// `PAYMENT` event; a buyer's payment is entered as such, not as «Інше надходження»).
fn car_payment(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !demo.once(10) {
        return Ok(());
    }
    let (date, bank) = (demo.day(22)?, demo.r("bank.current")?);
    let (cp, contract) = (demo.r("cp.autoline")?, demo.r("contract.autoline")?);
    bank_receipt(
        demo,
        date,
        bank,
        Body::new()
            .set(Br::F.operation, BrKind::CustomerPayment)
            .cur(Br::F.amount, uah(240_000))
            .set(BrOp::F.vat_rate, PaymentVatRate::Twenty)
            .set(BrOp::F.counterparty, Ref::new(cp))
            .set(BrOp::F.contract, Ref::new(contract))
            .set(
                BankRequisites::F.purpose,
                "Оплата за автомобіль згідно з договором № КП-7, у т. ч. ПДВ 20% 40000.00".into(),
            ),
    )?;
    Ok(())
}

/// February: the current account statement is imported from the client-bank file and the
/// recognized documents are posted.
fn import_statement(demo: &mut Demo<'_, '_>) -> Result<()> {
    let content = statement_for_year(demo.year);
    let bank = demo.r("bank.current")?;
    let params = StatementImport {
        org: demo.org,
        bank_account: bank,
        content,
        format: "1c",
        create_drafts: true,
        post: true,
    };
    let params = serde_json::to_value(params).map_err(|e| Error::internal(e.to_string()))?;
    let r = demo.call("cash.bankStatement.import", params)?;
    // saturate: demo database: the generator's own value, not an accounting fact
    let errors = r["errors"].as_array().map(Vec::len).unwrap_or(0);
    if errors > 0 {
        return Err(Error::business(format!(
            "Демо-дані не створено: виписку за лютий імпортовано з помилками: {}",
            r["errors"]
        )));
    }
    Ok(())
}

/// 25th–26th — «Альфа-Маркет» pays for the month's shipment (March of the story: less the
/// prepayment; August: a part, the rest on 4 September), the sole proprietor pays, «Бета-Опт» pays
/// half of the month's shipment, the goods of «Солодкий світ» are paid for; February of the story:
/// the bank statement. What the trade part left this month is taken (`alfa.due`, `beta.shipped`,
/// `payable.goods`), so a later year pays only for what was shipped in it.
fn month_payments(demo: &mut Demo<'_, '_>) -> Result<()> {
    let m = demo.month;
    if demo.once(STATEMENT_MONTH) {
        return import_statement(demo);
    }
    let (d25, d26) = (demo.day(25)?, demo.day(26)?);
    if let Some(total) = demo.take("alfa.due") {
        let total = super::amount_in(&total)?;
        let due = if demo.once(3) {
            total - Amount::from_int(ALFA_PREPAYMENT)
        } else {
            total
        };
        let paid_now = if demo.once(8) {
            Amount::from_int(ALFA_AUGUST_PART)
        } else {
            due
        };
        let invoice = demo.get("alfa.invoice").cloned();
        demo.leave(&AlfaRest {
            doc: invoice.as_ref().map(id_in).transpose()?,
            amount: due - paid_now,
        })?;
        match invoice {
            Some(invoice) => pay_invoice(demo, d25, id_in(&invoice)?, paid_now)?,
            None => customer_payment(demo, d25, "alfa", paid_now)?,
        }
    }
    customer_payment(demo, d25, "fop", Amount::from_int(6_000))?;
    if demo.get("beta.shipped").and_then(Value::as_u64) == Some(u64::from(m)) {
        demo.take("beta.shipped");
        let shipped = demo.running_period()?.to_string();
        demo.put(BETA_REST, shipped)?;
        customer_payment(demo, d26, "beta", Amount::from_int(BETA_HALF))?;
    }
    let Some(goods) = demo.take("payable.goods") else {
        return Ok(());
    };
    let bank = demo.r("bank.current")?;
    pay_payable(demo, &goods, d26, bank)
}

/// 26th — the rent paid (August: less the offset), 27th — the bank fee (February of the story:
/// both come from the bank statement).
fn rent_and_fee(demo: &mut Demo<'_, '_>) -> Result<()> {
    let m = demo.month;
    if demo.once(STATEMENT_MONTH) {
        return Ok(());
    }
    let bank = demo.r("bank.current")?;
    let (d26, d27) = (demo.day(26)?, demo.day(27)?);
    if let Some(rent) = demo.take("payable.rent") {
        pay_payable(demo, &rent, d26, bank)?;
    }
    let label = demo.period(m)?.label_ua();
    bank_payment(
        demo,
        d27,
        bank,
        Body::new()
            .set(Bp::F.operation, BpKind::BankFee)
            .cur(Bp::F.amount, uah(BANK_FEE))
            .set(
                BankRequisites::F.purpose,
                format!("Комісія за розрахунково-касове обслуговування за {label}"),
            ),
    )?;
    Ok(())
}

/// Pays for the goods of the shop on the 26th, «на підставі» their receipt.
fn shop_payment(demo: &mut Demo<'_, '_>) -> Result<()> {
    let Some(payable) = demo.take("payable.shop") else {
        return Ok(());
    };
    let (d26, bank) = (demo.day(26)?, demo.r("bank.current")?);
    pay_payable(demo, &payable, d26, bank)
}

/// Dollars of the currency account.
fn usd_amount(units: i64) -> CurAmount {
    CurAmount::new(Amount::from_int(units), Currency::USD)
}

/// The parameters of `cash.bankStatement.import`.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct StatementImport {
    org: Id,
    bank_account: Id,
    content: String,
    format: &'static str,
    create_drafts: bool,
    post: bool,
}

/// What «Альфа-Маркет» still owes for the month's shipment (`cash.alfa_rest`): the invoice and
/// the rest.
#[derive(serde::Serialize, serde::Deserialize)]
struct AlfaRest {
    doc: Option<Id>,
    amount: Amount,
}

/// The value that the month's part leaves for the 4th of the next month. It belongs to this module
/// only and keeps its previous key.
impl engine::demo::Handover for AlfaRest {
    const KEY: &'static str = "cash.alfa_rest";
}
