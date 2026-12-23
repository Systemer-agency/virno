//! `demo_production`: the payments of the bakery (the timeline is in
//! `mod-demo/src/templates/production.rs`).

use engine::demo::{Demo, DemoPart, amount_of};
use engine::prelude::*;
use engine::typed::{Body, Kind, Ref};
use engine::vat::PaymentVatRate;
use kernel::CurAmount;

use super::{bank_payment, bank_receipt, customer_purpose, header_of, pay_dues, pay_payable, uah};
use crate::documents::bank_payment::model::{BankPaymentHeader as Bp, BankPaymentOpKind as BpKind};
use crate::documents::bank_receipt::model::{
    BankReceipt, BankReceiptHeader as Br, BankReceiptOp as BrOp, BankReceiptOpKind as BrKind,
};
use crate::documents::money_common::model::BankRequisites;

const T: &str = "demo_production";

const BANK_FEE: i64 = 400;

/// The parts of the bakery. Each part handles the later years itself: it pays what the other parts
/// left this month (taken, so nothing is paid twice) and the taxes due.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    let parts = [
        DemoPart::month(T, 40, "Сплата податків", dues),
        DemoPart::month(T, 50, "Оплата «Смак-Маркету»", smak_pays),
        DemoPart::month(T, 90, "Сплата податків", dues),
        DemoPart::month(T, 130, "ПДВ, оплата борошна", vat_and_flour),
        DemoPart::month(T, 150, "Оплата «Хлібного дому»", hlib_pays),
        DemoPart::month(T, 170, "Оплата енергії, комісія банку", energy_and_fee),
        DemoPart::month(T, 200, "Поповнення СЕА", |d| {
            let date = d.day(28)?;
            super::vat_topup(d, date)
        }),
    ];
    for part in parts {
        m.demo(part.multi_year());
    }
}

fn dues(demo: &mut Demo<'_, '_>) -> Result<()> {
    pay_dues(demo, None)
}

/// 10th — «Смак-Маркет» pays for the previous month (in January the debt of the opening date).
fn smak_pays(demo: &mut Demo<'_, '_>) -> Result<()> {
    let Some(due) = demo.take("receivable.smak") else {
        return Ok(());
    };
    let (cp, contract) = (demo.r("cp.smak")?, demo.r("contract.smak")?);
    let (date, bank) = (demo.day(10)?, demo.r("bank.current")?);
    let amount = CurAmount::uah(amount_of(&due, "amount")?);
    let purpose = customer_purpose(demo, date, contract, amount)?;
    bank_receipt(
        demo,
        date,
        bank,
        Body::new()
            .set(Br::F.operation, BrKind::CustomerPayment)
            .set(BrOp::F.counterparty, Ref::new(cp))
            .set(BrOp::F.contract, Ref::new(contract))
            .cur(Br::F.amount, amount)
            .set(BrOp::F.vat_rate, PaymentVatRate::Twenty)
            .set(BankRequisites::F.purpose, purpose),
    )?;
    Ok(())
}

/// 20th — the VAT of the previous month from СЕА, the flour paid.
fn vat_and_flour(demo: &mut Demo<'_, '_>) -> Result<()> {
    pay_dues(demo, None)?;
    let Some(flour) = demo.take("payable.flour") else {
        return Ok(());
    };
    let (date, bank) = (demo.day(20)?, demo.r("bank.current")?);
    pay_payable(demo, &flour, date, bank)
}

/// 25th — «Хлібний дім» pays for the sale of the 15th, «на підставі» it.
fn hlib_pays(demo: &mut Demo<'_, '_>) -> Result<()> {
    let Some(due) = demo.take("receivable.hlib") else {
        return Ok(());
    };
    let (date, bank) = (demo.day(25)?, demo.r("bank.current")?);
    let mut pay = demo.based_on(BankReceipt::CODE, engine::demo::id_in(&due["doc"])?)?;
    pay["date"] = json!(date);
    let h = header_of(&mut pay)
        .set(Br::F.bank_account, Ref::new(bank))
        .cur(Br::F.amount, CurAmount::uah(amount_of(&due, "amount")?))
        .set(BrOp::F.vat_rate, PaymentVatRate::Twenty);
    pay["header"] = h.into();
    demo.post_json(pay)?;
    Ok(())
}

/// 27th — the energy paid, the bank fee.
fn energy_and_fee(demo: &mut Demo<'_, '_>) -> Result<()> {
    let (date, bank) = (demo.day(27)?, demo.r("bank.current")?);
    if let Some(energy) = demo.take("payable.energy") {
        pay_payable(demo, &energy, date, bank)?;
    }
    let label = demo.period(demo.month)?.label_ua();
    bank_payment(
        demo,
        date,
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
