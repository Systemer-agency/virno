//! `demo_it_diia`: the payments of the IT company (the timeline is in
//! `mod-demo/src/templates/it_diia.rs`).

use engine::demo::{Demo, DemoPart, amount_of, id_in, id_of};
use engine::prelude::*;
use engine::typed::{Body, Kind, Ref};
use engine::vat::PaymentVatRate;
use kernel::{CurAmount, Currency};

use super::{
    bank_payment, bank_receipt, customer_purpose, pay_dues, pay_payable, pay_payable_in, uah,
};
use crate::documents::bank_payment::model::{
    BankPaymentHeader as Bp, BankPaymentOp as BpOp, BankPaymentOpKind as BpKind,
};
use crate::documents::bank_receipt::model::{
    BankReceiptHeader as Br, BankReceiptOp as BrOp, BankReceiptOpKind as BrKind,
};
use crate::documents::currency_sale::model::{CurrencySale, CurrencySaleHeader};
use crate::documents::money_common::model::BankRequisites;

const T: &str = "demo_it_diia";

const BANK_FEE: i64 = 500;
/// The sale of currency in the second month: USD, the bank's rate and the commission.
const SOLD_USD: i64 = 15_000;
/// 41.75 UAH for a dollar (a rate keeps 8 decimal places).
const SALE_RATE: i64 = 4_175_000_000;
const SALE_COMMISSION: i64 = 300;

/// The parts of the IT company. The taxes due, the dividends, the top-up of СЕА and the bank fee
/// run in every month of the calendar (the volume layer leaves taxes before and after the
/// story); the payments of the story's own counterparties run in the months of the story only.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    let parts = [
        DemoPart::month(
            T,
            60,
            "Податки, оплата підписки й оренди",
            taxes_subscription_rent,
        ),
        DemoPart::month(T, 70, "Оплати покупців", customers_pay),
        DemoPart::month(T, 85, "Сплата податків", dues),
        DemoPart::month(T, 100, "Сплата податків", dues),
        DemoPart::month(T, 110, "Продаж валюти", currency_sale),
        DemoPart::month(T, 130, "Сплата податків", dues),
        DemoPart::month(T, 150, "Виплата дивідендів", dividends),
        DemoPart::month(
            T,
            200,
            "Оплата субпідрядника, комісія банку",
            subcontractor_and_fee,
        ),
        DemoPart::month(T, 220, "Поповнення СЕА", |d| {
            let date = d.day(28)?;
            super::vat_topup(d, date)
        }),
        DemoPart::month(T, 260, "Сплата податків", dues),
        DemoPart::month(T, 280, "Сплата податків", dues),
    ];
    for part in parts {
        m.demo(part.multi_year());
    }
}

/// The running month is a month of the story (always with the volume off).
fn in_story(demo: &Demo<'_, '_>) -> bool {
    demo.running_period()
        .is_ok_and(|p| demo.story().contains(p))
}

fn dues(demo: &mut Demo<'_, '_>) -> Result<()> {
    pay_dues(demo, None)
}

/// 5th — ПДФО and ВЗ of the salaries, the subscription paid in USD, the rent paid.
fn taxes_subscription_rent(demo: &mut Demo<'_, '_>) -> Result<()> {
    pay_dues(demo, None)?;
    if !in_story(demo) {
        return Ok(());
    }
    let d5 = demo.day(5)?;
    let saas = demo.need("payable.saas")?.clone();
    let usd = demo.r("bank.usd")?;
    pay_payable_in(demo, &saas, d5, usd, Currency::USD)?;
    let rent = demo.need("payable.rent")?.clone();
    let bank = demo.r("bank.current")?;
    pay_payable(demo, &rent, d5, bank)
}

/// 10th, 15th — the customers pay the acts of the previous month (the first month: the debts of
/// the opening date).
fn customers_pay(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !in_story(demo) {
        return Ok(());
    }
    let (bank, usd) = (demo.r("bank.current")?, demo.r("bank.usd")?);
    let domestic = demo.need("receivable.domestic")?.clone();
    let (cp, contract) = (demo.r("cp.domestic")?, demo.r("contract.domestic")?);
    let d10 = demo.day(10)?;
    let amount = CurAmount::uah(amount_of(&domestic, "amount")?);
    let purpose = customer_purpose(demo, d10, contract, amount)?;
    bank_receipt(
        demo,
        d10,
        bank,
        Body::new()
            .set(Br::F.operation, BrKind::CustomerPayment)
            .set(BrOp::F.counterparty, Ref::new(cp))
            .set(BrOp::F.contract, Ref::new(contract))
            .cur(Br::F.amount, amount)
            .set(BrOp::F.vat_rate, PaymentVatRate::Twenty)
            .set(BankRequisites::F.purpose, purpose),
    )?;
    let export = demo.need("receivable.export")?.clone();
    let (cp, contract) = (demo.r("cp.export")?, demo.r("contract.export")?);
    let d15 = demo.day(15)?;
    let amount = CurAmount::new(amount_of(&export, "amount")?, Currency::USD);
    bank_receipt(
        demo,
        d15,
        usd,
        Body::new()
            .set(Br::F.operation, BrKind::CustomerPayment)
            .set(BrOp::F.counterparty, Ref::new(cp))
            .set(BrOp::F.contract, Ref::new(contract))
            .cur(Br::F.amount, amount)
            .set(
                BankRequisites::F.purpose,
                "Payment for software development services, contract No. FD-2026/01".into(),
            ),
    )?;
    Ok(())
}

/// The second month: a sale of 15 000 USD.
fn currency_sale(demo: &mut Demo<'_, '_>) -> Result<()> {
    if demo.index() != 1 || !in_story(demo) {
        return Ok(());
    }
    let (usd, bank) = (demo.r("bank.usd")?, demo.r("bank.current")?);
    let d20 = demo.day(20)?;
    let f = CurrencySaleHeader::F;
    let h = Body::new()
        .set(f.currency_account, Ref::new(usd))
        .set(f.bank_account, Ref::new(bank))
        .cur(
            f.currency_amount,
            CurAmount::new(Amount::from_int(SOLD_USD), Currency::USD),
        )
        .set(f.commercial_rate, Rate::from_scaled(SALE_RATE))
        .set(f.commission, Amount::from_int(SALE_COMMISSION))
        .set(
            f.purpose,
            "Продаж 15 000 USD на міжбанківському валютному ринку".into(),
        );
    demo.post(CurrencySale::CODE, d20, h.into(), Body::new().into())?;
    Ok(())
}

/// In the third month, the dividends accrued by the finance part are paid on the 23rd
/// (`payable.dividends` is the amount to pay to each participant after the taxes withheld at
/// accrual; the operation «Виплата дивідендів», Дт 671 Кт 311; `payment.dividends` holds the bases
/// of the capital withdrawal tax).
fn dividends(demo: &mut Demo<'_, '_>) -> Result<()> {
    let Some(due) = demo.take("payable.dividends") else {
        return Ok(());
    };
    let bank = demo.r("bank.current")?;
    let d23 = demo.day(23)?;
    for p in due.as_array().into_iter().flatten() {
        let h = Body::new()
            .set(Bp::F.operation, BpKind::DividendPayment)
            .set(BpOp::F.counterparty, Ref::new(id_in(&p["counterparty"])?))
            .cur(Bp::F.amount, CurAmount::uah(amount_of(p, "amount")?))
            .set(
                BankRequisites::F.purpose,
                "Виплата дивідендів за рішенням загальних зборів (протокол № 3)".into(),
            );
        let payment = bank_payment(demo, d23, bank, h)?;
        demo.push("payment.dividends", id_of(&payment)?)?;
    }
    // The ПДФО and the military levy withheld from the dividends are paid when the dividends are
    // (ПКУ пп. 168.1.2).
    for t in demo
        .take("payable.dividend_taxes")
        .as_ref()
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let h = Body::new()
            .set(Bp::F.operation, BpKind::TaxPayment)
            .set(BpOp::F.tax, Ref::new(id_in(&t["tax"])?))
            .cur(Bp::F.amount, CurAmount::uah(amount_of(t, "amount")?));
        bank_payment(demo, d23, bank, h)?;
    }
    Ok(())
}

/// 27th — the subcontractor paid (no withholdings: a sole proprietor, пп. 177.8 ПКУ), the fee.
fn subcontractor_and_fee(demo: &mut Demo<'_, '_>) -> Result<()> {
    let (d27, bank) = (demo.day(27)?, demo.r("bank.current")?);
    if in_story(demo) {
        let sub = demo.need("payable.subcontractor")?.clone();
        pay_payable(demo, &sub, d27, bank)?;
    }
    let label = demo.period(demo.month)?.label_ua();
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
