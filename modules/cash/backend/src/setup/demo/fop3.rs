//! `demo_fop3`: the bank and cash documents of the sole proprietor (the timeline is in
//! `mod-demo/src/templates/fop3.rs`).

use chrono::Datelike;
use engine::acc;
use engine::core_catalogs::IncomeItem;
use engine::demo::{Demo, DemoPart};
use engine::prelude::*;
use engine::typed::{Body, Kind, Ref, SubcontoValue};
use kernel::{CurAmount, Currency};

use super::{bank_payment, bank_receipt, customer_purpose, pay_dues, pay_payable, uah, uah_text};
use crate::documents::bank_payment::model::{
    BankPaymentHeader as Bp, BankPaymentOp as BpOp, BankPaymentOpKind as BpKind,
};
use crate::documents::bank_receipt::model::{
    BankReceiptHeader as Br, BankReceiptOp as BrOp, BankReceiptOpKind as BrKind,
};
use crate::documents::cash_expense::model::{
    CashExpense, CashExpenseHeader as Ce, CashExpenseOpKind as CeKind,
    CashExpenseRequisites as CeReq,
};
use crate::documents::cash_receipt::model::{
    CashReceipt, CashReceiptHeader as Cr, CashReceiptOp as CrOp, CashReceiptOpKind as CrKind,
    CashReceiptRequisites as CrReq,
};
use crate::documents::money_common::model::BankRequisites;

const T: &str = "demo_fop3";

/// Monthly fee of the bank.
const BANK_FEE: i64 = 150;

/// The parts of the sole proprietor. Each part handles the later years itself (the one-off events
/// of the story happen once, the routine repeats).
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    let parts = [
        DemoPart::month(T, 20, "Сплата податків до бюджету", dues),
        DemoPart::month(T, 40, "Оплата коворкінгу", coworking),
        DemoPart::month(T, 50, "Надходження, що не є доходом", not_income),
        DemoPart::month(T, 70, "Оплати покупців", receipts),
        DemoPart::month(
            T,
            80,
            "Здача готівки, повернення авансу, повернення позики",
            other,
        ),
        DemoPart::month(T, 100, "Сплата податків до бюджету", dues),
        DemoPart::month(T, 120, "Комісія банку", bank_fee),
    ];
    for part in parts {
        m.demo(part.multi_year());
    }
    m.demo(DemoPart::day(
        T,
        705,
        "Обсяг: оплати нерезидента в євро",
        eur_receipts,
    ));
}

/// The payments of the client in euros of the volume layer (Haievolan GmbH, contract
/// EX-<year>/12 — `mod-demo/src/templates/volume/fop3.rs`): (day of December, EUR).
const EUR_RECEIPTS: [(u32, &str); 3] = [(15, "1850"), (17, "2400"), (18, "960")];

/// The euro client pays to the euro account on 15, 17 and 18 December of the year after the story.
/// Each payment is income of the day it is received, in hryvnias at the НБУ rate of that day
/// (п. 292.5, 292.6 ПКУ): 1 850 × 49.15 = 90 927.50, 2 400 × 49.15 = 117 960.00, 960 × 49.15 =
/// 47 184.00. The euros stay on the account: they are not the volume layer's currency that Day part
/// 720 sells. A database begun by a build without the euro client has no such account, so nothing
/// is received.
fn eur_receipts(demo: &mut Demo<'_, '_>) -> Result<()> {
    let today = demo.today_of_run();
    if today.year() != demo.story_year() + 1 || today.month() != 12 {
        return Ok(());
    }
    let Some((_, amount)) = EUR_RECEIPTS.iter().find(|(day, _)| *day == today.day()) else {
        return Ok(());
    };
    let (Some(account), Some(cp), Some(contract)) = (
        demo.find_ref("bank.eur"),
        demo.find_ref("cp.eur_client"),
        demo.find_ref("contract.eur_client"),
    ) else {
        return Ok(());
    };
    let amount = CurAmount::new(uah_text(amount)?.amount(), Currency::EUR);
    let purpose = customer_purpose(demo, today, contract, amount)?;
    let header = Body::new()
        .set(Br::F.operation, BrKind::CustomerPayment)
        .set(BrOp::F.counterparty, Ref::new(cp))
        .set(BrOp::F.contract, Ref::new(contract))
        .cur(Br::F.amount, amount)
        .set(BankRequisites::F.purpose, purpose);
    bank_receipt(demo, today, account, header)?;
    Ok(())
}

/// The taxes are paid to the payees of their cards: each tax to its own account (the single tax
/// and the PDFO to the accounts of the district, the ЄСВ to the accounts of ГУ ДПС у м. Києві,
/// the military levy to the account of the city — `super::payees`).
fn dues(demo: &mut Demo<'_, '_>) -> Result<()> {
    pay_dues(demo, None)
}

/// The coworking act of the 1st is paid on the 3rd.
fn coworking(demo: &mut Demo<'_, '_>) -> Result<()> {
    let Some(payable) = demo.take("payable.cowork") else {
        return Ok(());
    };
    let (date, bank) = (demo.day(3)?, demo.r("bank.current")?);
    pay_payable(demo, &payable, date, bank)
}

/// FOP-1 № 3, 4, 6 — receipts that are not income (п. 292.11 ПКУ; passive income of a ФОП).
fn not_income(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !demo.once(3) {
        return Ok(());
    }
    let bank = demo.r("bank.current")?;
    let (lender, loan) = (demo.r("cp.lender")?, demo.r("contract.lender")?);
    let date = demo.day(15)?;
    bank_receipt(
        demo,
        date,
        bank,
        Body::new()
            .set(Br::F.operation, BrKind::OtherIncome)
            .set(BrOp::F.corr_account, acc::SHARE_CAPITAL.account())
            .cur(Br::F.amount, uah(10_000))
            .set(
                BankRequisites::F.purpose,
                "Поповнення рахунку власними коштами ФОП".into(),
            ),
    )?;
    let date = demo.day(20)?;
    bank_receipt(
        demo,
        date,
        bank,
        Body::new()
            .set(Br::F.operation, BrKind::Loan)
            .set(BrOp::F.counterparty, Ref::new(lender))
            .set(BrOp::F.contract, Ref::new(loan))
            .cur(Br::F.amount, uah(20_000))
            .set(
                BankRequisites::F.purpose,
                "Поворотна безвідсоткова фінансова допомога".into(),
            ),
    )?;
    let other = demo.by_code(IncomeItem::CODE, "other")?;
    let date = demo.day(31)?;
    bank_receipt(
        demo,
        date,
        bank,
        Body::new()
            .set(Br::F.operation, BrKind::OtherIncome)
            .set(
                BrOp::F.corr_account,
                acc::OTHER_FINANCIAL_OPERATIONS_INCOME.account(),
            )
            .set(BrOp::F.corr_sub1, SubcontoValue::Ref(other))
            .cur(Br::F.amount, uah_text("15.30")?)
            .set(
                BankRequisites::F.purpose,
                "Проценти банку на залишок коштів за березень".into(),
            ),
    )?;
    Ok(())
}

/// A payment of a customer (bank or cash) — income of the day it is received (п. 292.6 ПКУ).
struct Receipt {
    month: u32,
    day: u32,
    /// The role of the customer (`cp.<party>`, `contract.<party>`).
    party: &'static str,
    amount: &'static str,
    /// Paid into the cash desk instead of the current account.
    cash: bool,
    /// Paid in US dollars to the currency account.
    usd: bool,
    /// The customer's routine: it repeats in the later years (the one-off events of the story, the
    /// advance of «Альфа-Софт» and the cash of February, happen once).
    yearly: bool,
}

const fn receipt(month: u32, day: u32, party: &'static str, amount: &'static str) -> Receipt {
    Receipt {
        month,
        day,
        party,
        amount,
        cash: false,
        usd: false,
        yearly: true,
    }
}

/// The customers' payments of the year: FOP-1 № 1, 2, 5, 7, 9 and the second half-year.
const RECEIPTS: &[Receipt] = &[
    // FOP-1 № 1: the advance of «Альфа-Софт» 45 000.00
    Receipt {
        yearly: false,
        ..receipt(1, 12, "alfa", "45000")
    },
    // FOP-1 № 2: «Бета-Сервіс» pays 12 345.67 in cash
    Receipt {
        cash: true,
        yearly: false,
        ..receipt(2, 3, "beta", "12345.67")
    },
    // FOP-1 № 5: 1 000.00 USD × 41.2500 = 41 250.00
    Receipt {
        usd: true,
        ..receipt(3, 27, "client", "1000")
    },
    // FOP-1 № 7
    receipt(4, 10, "beta", "150000"),
    // FOP-1 № 9
    receipt(6, 30, "beta", "7654.33"),
    receipt(8, 14, "beta", "60000"),
    // 2 000.00 USD × 41.2500 = 82 500.00
    Receipt {
        usd: true,
        ..receipt(9, 15, "client", "2000")
    },
    receipt(10, 15, "beta", "90000"),
    receipt(12, 10, "beta", "120000"),
];

fn receipts(demo: &mut Demo<'_, '_>) -> Result<()> {
    let month = demo.month;
    let story = demo.year == demo.story_year();
    for r in RECEIPTS
        .iter()
        .filter(|r| r.month == month && (story || r.yearly))
    {
        let cp = demo.r(&format!("cp.{}", r.party))?;
        let contract = demo.r(&format!("contract.{}", r.party))?;
        if r.cash {
            let h = Body::new()
                .set(Cr::F.operation, CrKind::CustomerPayment)
                .set(CrOp::F.counterparty, Ref::new(cp))
                .set(CrOp::F.contract, Ref::new(contract))
                .cur(Cr::F.amount, uah_text(r.amount)?)
                .set(Cr::F.cash_desk, Ref::new(demo.r("desk.main")?))
                .set(
                    CrReq::F.received_from,
                    "Бондар Ігор Васильович, менеджер ТОВ «Бета-Сервіс»".into(),
                );
            demo.post(
                CashReceipt::CODE,
                demo.day(r.day)?,
                h.into(),
                Body::new().into(),
            )?;
        } else {
            let account = demo.r(if r.usd { "bank.usd" } else { "bank.current" })?;
            let amount = uah_text(r.amount)?.amount();
            let currency = if r.usd { Currency::USD } else { Currency::UAH };
            let date = demo.day(r.day)?;
            let amount = CurAmount::new(amount, currency);
            let purpose = customer_purpose(demo, date, contract, amount)?;
            let header = Body::new()
                .set(Br::F.operation, BrKind::CustomerPayment)
                .set(BrOp::F.counterparty, Ref::new(cp))
                .set(BrOp::F.contract, Ref::new(contract))
                .cur(Br::F.amount, amount)
                .set(BankRequisites::F.purpose, purpose);
            bank_receipt(demo, date, account, header)?;
        }
    }
    Ok(())
}

/// February: the cash of 3 February is deposited the next day. May: FOP-1 № 8, «Альфа-Софт» gets
/// back the rest of its advance (45 000 − 33 000); the refund reduces the income of the quarter it
/// is made in (ЗІР 107.01). December: the loan is repaid.
fn other(demo: &mut Demo<'_, '_>) -> Result<()> {
    if demo.year != demo.story_year() {
        return Ok(());
    }
    let bank = demo.r("bank.current")?;
    match demo.month {
        2 => {
            let h = Body::new()
                .set(Ce::F.cash_desk, Ref::new(demo.r("desk.main")?))
                .set(Ce::F.operation, CeKind::BankDeposit)
                .cur(Ce::F.amount, uah_text("12345.67")?)
                .set(CeReq::F.basis, "Здача готівки в банк".into());
            demo.post(
                CashExpense::CODE,
                demo.day(4)?,
                h.into(),
                Body::new().into(),
            )?;
            let date = demo.day(4)?;
            bank_receipt(
                demo,
                date,
                bank,
                Body::new()
                    .set(Br::F.operation, BrKind::CashDeposit)
                    .cur(Br::F.amount, uah_text("12345.67")?)
                    .set(
                        BankRequisites::F.purpose,
                        "Зарахування власної готівкової виручки".into(),
                    ),
            )?;
        }
        5 => {
            let date = demo.day(5)?;
            let h = Body::new()
                .set(Bp::F.operation, BpKind::CustomerRefund)
                .set(BpOp::F.counterparty, Ref::new(demo.r("cp.alfa")?))
                .set(BpOp::F.contract, Ref::new(demo.r("contract.alfa")?))
                .cur(Bp::F.amount, uah(12_000))
                .set(
                    BankRequisites::F.purpose,
                    "Повернення залишку авансу за договором № ІТ-01".into(),
                );
            bank_payment(demo, date, bank, h)?;
        }
        // The loan of March (`not_income`), if that month is in the database.
        12 if demo.told(3) => {
            let date = demo.day(18)?;
            let h = Body::new()
                .set(Bp::F.operation, BpKind::LoanRepayment)
                .set(BpOp::F.counterparty, Ref::new(demo.r("cp.lender")?))
                .set(BpOp::F.contract, Ref::new(demo.r("contract.lender")?))
                .cur(Bp::F.amount, uah(20_000))
                .set(
                    BankRequisites::F.purpose,
                    "Повернення фінансової допомоги за договором № П-1".into(),
                );
            bank_payment(demo, date, bank, h)?;
        }
        _ => {}
    }
    Ok(())
}

/// The fee of the bank on the last day of the month.
fn bank_fee(demo: &mut Demo<'_, '_>) -> Result<()> {
    let bank = demo.r("bank.current")?;
    let label = demo.period(demo.month)?.label_ua();
    let date = demo.last_day(demo.month)?;
    bank_payment(
        demo,
        date,
        bank,
        Body::new()
            .set(Bp::F.operation, BpKind::BankFee)
            .cur(Bp::F.amount, uah(BANK_FEE))
            .set(
                BankRequisites::F.purpose,
                format!("Комісія за обслуговування рахунку за {label}"),
            ),
    )?;
    Ok(())
}
