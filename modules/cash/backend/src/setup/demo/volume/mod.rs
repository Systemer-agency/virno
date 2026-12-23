//! The volume layer of the bank and the cash desk: the Day parts that pay what the other modules'
//! volume parts leave in the session contract (`engine::demo::vol`), and the cash routine of a
//! company of the template's size.
//!
//! | Order | Part | What it does |
//! |---:|---|---|
//! | day 700 | [`customers`] | `vol.receivables` scheduled by the customer's profile (prompt, late, instalments, prepayment, never) and received on working days: into the current or the second account, small payments of sole proprietors and non-payers at the cash desk, a nonresident in the currency of the contract |
//! | day 710 | [`suppliers`] | `vol.payables` paid on the due date (some a few days early) if the money is there, otherwise postponed; the currency for a nonresident is bought first |
//! | day 720 | [`currency`] | the currency received from nonresidents is sold (the IT company, the sole proprietor) |
//! | day 730 | [`desk`] | advances for business trips and their advance reports, small cash purchases, cash from the bank when the desk is short, the excess handed in |
//! | day 740 | [`retail`] | `demo_trade_retail`: the cash of the shops is collected, the acquirer reimburses the card sales less its fee |
//! | day 750 | [`taxes_of_the_day`] | the open month of a day cutoff: the taxes due by the running day are paid on it (the ПДФО and ВЗ on the day's payments, пп. 168.1.2 ПКУ), because the month has no end where the story pays them |
//! | month 560, the last day | [`fees`] | the fee of the second bank account |
//!
//! Every part works alone: with no rows of the contract it does nothing (the story's documents of a
//! smoke database are then the same as with the volume off). Money never goes negative: before any
//! outflow a part checks [`Demo::money_on`] and keeps a reserve on the current account for the
//! story's payments that the driver posts at the end of the month ([`free_money`]). A part itself
//! tracks the money the volume layer received in a currency or at the cash desk, so it never spends
//! the story's dollars or the story's cash.
//!
//! Determinism: the parts draw from the streams `cash.customers`, `cash.suppliers`, `cash.fx`,
//! `cash.desk` and `cash.retail` of [`Demo::rng`]; their plans live in the session under
//! `cash.vol.*`.

mod currency;
mod customers;
mod desk;
mod fees;
mod retail;
mod suppliers;

use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::cash::CashRecord;
use engine::core_catalogs::ContractData;
use engine::demo::{Demo, DemoDay, DemoPart, vol};
use engine::kinds::{Contract, Currency};
use engine::prelude::*;
use engine::typed::Body;
use engine::typed::{Kind, TypedRow};

use crate::documents::cash_expense::model::{CashExpense, CashExpenseHeader};
use crate::documents::cash_receipt::model::{CashReceipt, CashReceiptHeader};

/// The five templates.
const ALL: [&str; 5] = [
    "demo_trade",
    "demo_trade_retail",
    "demo_production",
    "demo_fop3",
    "demo_it_diia",
];

/// The cash routine of a template at the full scale (per month)
struct Profile {
    template: &'static str,
    /// The minimum in hryvnias kept on the current account for the payments that the driver posts
    /// at the end of the month with their own dates (the story's wages of the 5th, goods of the
    /// 26th). It is above the worst dip of the story's money within a month, measured on the story
    /// databases: trade 565 760.00, production 136 000.00, the sole proprietor 36 705.74, the IT
    /// company 1 115 065.00. The reserve itself follows the previous month ([`free_money`]).
    reserve: i64,
    /// Advances for business trips (with their advance reports).
    advances: u32,
    /// Small purchases for cash.
    petty: u32,
    /// Sales of the currency received from nonresidents.
    fx_sales: u32,
    /// The monthly fee of the second bank account.
    second_fee: i64,
}

const PROFILES: [Profile; 5] = [
    Profile {
        template: "demo_trade",
        reserve: 800_000,
        advances: 2,
        petty: 5,
        fx_sales: 0,
        second_fee: 250,
    },
    Profile {
        template: "demo_trade_retail",
        reserve: 800_000,
        advances: 1,
        petty: 3,
        fx_sales: 0,
        second_fee: 250,
    },
    Profile {
        template: "demo_production",
        reserve: 250_000,
        advances: 1,
        petty: 4,
        fx_sales: 0,
        second_fee: 250,
    },
    Profile {
        template: "demo_fop3",
        reserve: 60_000,
        advances: 0,
        petty: 0,
        fx_sales: 2,
        second_fee: 100,
    },
    Profile {
        template: "demo_it_diia",
        reserve: 1_500_000,
        advances: 5,
        petty: 2,
        fx_sales: 8,
        second_fee: 400,
    },
];

fn profile(demo: &Demo<'_, '_>) -> &'static Profile {
    PROFILES
        .iter()
        .find(|p| p.template == demo.template)
        // saturate: demo database: the generator's own value, not an accounting fact
        .unwrap_or(&PROFILES[0])
}

pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    use super::demo_of;
    demo_of(
        m,
        &ALL,
        DemoPart::day("", 700, "Обсяг: оплати покупців", customers::receive),
    );
    demo_of(
        m,
        &ALL,
        DemoPart::day("", 710, "Обсяг: оплати постачальникам", suppliers::pay),
    );
    demo_of(
        m,
        &["demo_fop3", "demo_it_diia"],
        DemoPart::day("", 720, "Обсяг: продаж валюти", currency::sell),
    );
    demo_of(
        m,
        &ALL,
        DemoPart::day("", 730, "Обсяг: каса, підзвітні суми", desk::run),
    );
    m.demo(DemoPart::day(
        "demo_trade_retail",
        740,
        "Обсяг: інкасація, еквайринг",
        retail::run,
    ));
    demo_of(
        m,
        &ALL,
        DemoPart::day(
            "",
            750,
            "Обсяг: податки, сплачені в день виплати",
            taxes_of_the_day,
        ),
    );
    demo_of(
        m,
        &ALL,
        DemoPart::month("", 560, "Обсяг: комісія другого рахунку", fees::second)
            .on_day(DemoDay::Last)
            .volume(),
    );
    // The open month: the taxes left due by the story's payroll parts anchored to a day (the wages
    // of the previous month on the 5th, the ЄСВ on the 15th, the ЄСВ and the ПДФО of Дія Сіті on
    // the 20th, `mod-payroll` `setup/demo`) are paid on that day, after those parts. Day part 750
    // of the day runs before the anchored parts, so a database cut off on that day would owe these
    // taxes.
    for (order, day, label) in TAX_DAYS {
        demo_of(
            m,
            &ALL,
            DemoPart::month("", order, label, taxes_of_the_day)
                .on_day(day)
                .volume(),
        );
    }
    demo_of(
        m,
        &ALL,
        DemoPart::month(
            "",
            990,
            "Обсяг: податки виплат місяця, донараховані відомістю",
            taxes_of_the_month,
        )
        .volume(),
    );
}

/// Month 990 of a whole month (volume): pays, with their own dates, the taxes left due on the days
/// of the month by the parts that run after the story's last «Сплата податків» of the month: the
/// ПДФО and ВЗ that the payroll of the month adds to the share of the advance payouts
/// (`mod-payroll` volume `hr::advance_taxes`, after the payroll). The story pays the taxes of a
/// whole month the same way. The dues of later days stay.
fn taxes_of_the_month(demo: &mut Demo<'_, '_>) -> Result<()> {
    let last = demo.running_period()?.last_day();
    let (now, later): (Vec<_>, Vec<_>) = demo.take_dues().into_iter().partition(|d| d.date <= last);
    for due in later {
        demo.owe(due);
    }
    if now.is_empty() {
        return Ok(());
    }
    super::pay_these(demo, now, None)
}

/// The anchored Month parts of the open month that pay the taxes of the story's payroll parts of
/// the day ([`taxes_of_the_day`]), as `(order, day, label)`. If the 5th is a day off, its wages are
/// paid on the working day before it (`mod-payroll` `setup/demo::WAGES_DAY`, ч. 2 ст. 115 КЗпП),
/// and their taxes the same day.
const TAX_DAYS: [(u32, DemoDay, &str); 3] = [
    (
        905,
        DemoDay::PayDay(5),
        "Обсяг: податки із зарплати 5-го числа, сплачені того ж дня",
    ),
    (
        915,
        DemoDay::Of(15),
        "Обсяг: ЄСВ 15-го числа, сплачений того ж дня",
    ),
    (
        920,
        DemoDay::Of(20),
        "Обсяг: ЄСВ і ПДФО 20-го числа, сплачені того ж дня",
    ),
];

/// Day 750 (and the anchored Month parts of [`TAX_DAYS`]), only in the open month of a day cutoff:
/// pays on the running day the taxes left due by then (`TaxDue` of the payroll's payments of the
/// day, of a dismissal, of the acts, and the story's dues of the month that were left at the end of
/// the previous month), one payment per `(date, account, tax)`. In a whole month the story's
/// «Сплата податків» pays them at the end of the month with their dates, after the story's receipts
/// of those days; the open month has no end, and without this part it would owe the ПДФО of its
/// payouts (`payroll.payout_taxes_paid`).
fn taxes_of_the_day(demo: &mut Demo<'_, '_>) -> Result<()> {
    if demo.plan().through.completes(demo.running_period()?) {
        return Ok(());
    }
    let today = demo.today_of_run();
    let (now, later): (Vec<_>, Vec<_>) =
        demo.take_dues().into_iter().partition(|d| d.date <= today);
    for due in later {
        demo.owe(due);
    }
    if now.is_empty() {
        return Ok(());
    }
    // Pays to the payees of the tax cards, as the story does.
    super::pay_these(demo, now, None)
}

// ---- shared helpers --------------------------------------------------------------------------

/// Bank documents are dated on working days of the core's calendar.
fn working(date: NaiveDate) -> bool {
    kernel::dates::is_weekday(date)
}

/// The money of `account` that a volume payment may spend: the balance at the end of the running
/// day, less the reserve on the current account (the second account and the others belong to the
/// volume layer). The reserve is what the others (the story, the payroll) paid from the account in
/// the previous month, most of it posted at the end of the month with earlier dates, and at least
/// the template's minimum ([`Profile::reserve`]).
fn free_money(demo: &Demo<'_, '_>, account: Id) -> Result<Amount> {
    let balance = demo.money_on(account)?;
    if Some(account) != demo.find_ref("bank.current") {
        return Ok(balance);
    }
    let floor = Amount::from_int(profile(demo).reserve);
    let prev = demo.prev_period()?;
    let rows = demo.ctx.read().turnovers(
        "cash",
        &demo.org,
        prev.first_day(),
        prev.last_day(),
        &DimFilter::new().eq("account", account),
        &[],
        Periodicity::None,
    )?;
    let paid: Amount = rows
        .iter()
        .map(|r| r.expense.amount(CashRecord::F.cur_amount.name()))
        .sum::<Result<Amount>>()?;
    let own = spent(demo, &prev.to_string())?;
    Ok(balance - floor.max_of(paid - own))
}

/// What the volume layer paid from the current account in each month (`cash.vol.spent`:
/// `YYYY-MM` → amount): the part of the turnover that is not the others'.
const SPENT: &str = "cash.vol.spent";

fn spent(demo: &Demo<'_, '_>, period: &str) -> Result<Amount> {
    match demo.get(SPENT).and_then(|v| v.get(period)) {
        None => Ok(Amount::ZERO),
        Some(v) => super::amount_in(v),
    }
}

/// Records an outflow of the volume layer from `account` (only the current account counts).
fn spend(demo: &mut Demo<'_, '_>, account: Id, amount: Amount) -> Result<()> {
    if Some(account) != demo.find_ref("bank.current") {
        return Ok(());
    }
    let period = demo.running_period()?.to_string();
    let total = spent(demo, &period)? + amount;
    let mut map = demo
        .get(SPENT)
        .cloned()
        .unwrap_or_else(|| Value::Object(serde_json::Map::new()));
    map[period.as_str()] = json!(total);
    demo.put(SPENT, map)
}

/// `amount × per_mille / 1000`, to the kopeck.
fn share(amount: Amount, per_mille: i64) -> Amount {
    Amount::from_scaled(amount.to_scaled() * per_mille / 1000)
}

/// `amount` rounded down to whole `step` hryvnias (units of the currency).
fn floor_to(amount: Amount, step: i64) -> Amount {
    let step = step * 100;
    Amount::from_scaled(amount.to_scaled() / step * step)
}

/// `amount` rounded up to whole `step` units.
fn ceil_to(amount: Amount, step: i64) -> Amount {
    let step = step * 100;
    Amount::from_scaled((amount.to_scaled() + step - 1) / step * step)
}

/// The ISO code of a contract's currency (`None` for hryvnias).
fn contract_currency(demo: &Demo<'_, '_>, contract: Id) -> Result<Option<String>> {
    let read = demo.ctx.read();
    let item = read.catalog_item_of(Contract::CODE, &contract)?;
    let Some(currency) = item.data.read(ContractData::F.currency)? else {
        return Ok(None);
    };
    let code = read.catalog_item_of(Currency::CODE, &currency.id())?.code;
    Ok((code != kernel::Currency::UAH.as_str()).then_some(code))
}

/// The organization's bank account in a currency: the role `bank.<code>` (`bank.usd`).
fn currency_account(demo: &Demo<'_, '_>, code: &str) -> Option<Id> {
    demo.find_ref(&format!("bank.{}", code.to_lowercase()))
}

/// The NBU rate of a currency on the running day (`None` before the template's rates begin).
fn nbu_rate(demo: &Demo<'_, '_>, code: &str) -> Result<Option<Rate>> {
    demo.ctx.read().rate_opt(code, demo.today_of_run())
}

/// A commercial rate `per_mille` ‰ away from the NBU rate (`+` when the bank sells, `−` when it
/// buys): the NBU rate times the ratio (1000 + ‰) / 1000.
fn commercial_rate(nbu: Rate, per_mille: i64) -> Result<Rate> {
    // In the units of a rate (10^-8): the product rounded once, half away from zero
    // (`kernel::ROUNDING`), as `Rate::mul_dec` rounded it.
    let product = i128::from(nbu.to_scaled()) * i128::from(1000 + per_mille);
    let (q, r) = (product / 1000, product % 1000);
    let q = if r.abs() * 2 >= 1000 {
        q + product.signum()
    } else {
        q
    };
    i64::try_from(q)
        .map(Rate::from_scaled)
        .map_err(|e| Error::internal(format!("демо: націнка курсу {per_mille} ‰: {e}")))
}

/// The currency the volume layer received and has not spent (`cash.vol.fx`: code → amount):
/// the parts sell and pay only this, never the story's currency.
const FX_FREE: &str = "cash.vol.fx";

fn fx_free(demo: &Demo<'_, '_>) -> Result<BTreeMap<String, Amount>> {
    match demo.get(FX_FREE) {
        None => Ok(BTreeMap::new()),
        Some(v) => serde_json::from_value(v.clone())
            .map_err(|e| Error::internal(format!("{FX_FREE}: {e}"))),
    }
}

fn fx_add(demo: &mut Demo<'_, '_>, code: &str, delta: Amount) -> Result<()> {
    let mut free = fx_free(demo)?;
    let e = free.entry(code.to_string()).or_insert(Amount::ZERO);
    *e += delta;
    demo.put(FX_FREE, free)
}

/// The cash the volume layer brought to the main cash desk and has not spent
/// (`cash.vol.desk`): the desk part hands in and spends only this, never the story's cash.
const DESK_FREE: &str = "cash.vol.desk";

fn desk_free(demo: &Demo<'_, '_>) -> Result<Amount> {
    match demo.get(DESK_FREE) {
        None => Ok(Amount::ZERO),
        Some(v) => super::amount_in(v),
    }
}

fn desk_add(demo: &mut Demo<'_, '_>, delta: Amount) -> Result<()> {
    let free = desk_free(demo)? + delta;
    demo.put(DESK_FREE, free)
}

/// The name of a catalog item (a counterparty, an employee).
fn name_of(demo: &Demo<'_, '_>, catalog: &str, id: Id) -> Result<String> {
    Ok(demo.ctx.read().catalog_item_of(catalog, &id)?.name)
}

/// The people on the volume layer's payroll who are under a labour contract on `date`.
fn staff_on(demo: &Demo<'_, '_>, date: NaiveDate) -> Result<Vec<vol::VolStaff>> {
    Ok(demo
        .vol::<vol::VolStaff>()?
        .into_iter()
        .filter(|s| {
            s.kind == vol::StaffKind::Staff
                && s.hired < date
                && s.dismissed
                    .is_none_or(|d| d > date + chrono::Duration::days(30))
        })
        .collect())
}

/// «Списання з банківського рахунку» of the volume layer on the running day.
fn bank_payment(demo: &mut Demo<'_, '_>, account: Id, header: Body) -> Result<Value> {
    let date = demo.today_of_run();
    super::bank_payment(demo, date, account, header)
}

/// «Надходження на банківський рахунок» of the volume layer on the running day.
fn bank_receipt(demo: &mut Demo<'_, '_>, account: Id, header: Body) -> Result<Value> {
    let date = demo.today_of_run();
    super::bank_receipt(demo, date, account, header)
}

/// «Видатковий касовий ордер» of the volume layer on the running day: `header` and the desk
/// after it.
fn cash_expense(demo: &mut Demo<'_, '_>, desk: Id, header: Body) -> Result<Value> {
    let date = demo.today_of_run();
    super::cash_doc::<CashExpense>(demo, date, CashExpenseHeader::F.cash_desk, desk, header)
}

/// «Прибутковий касовий ордер» of the volume layer on the running day: `header` and the desk
/// after it.
fn cash_receipt(demo: &mut Demo<'_, '_>, desk: Id, header: Body) -> Result<Value> {
    let date = demo.today_of_run();
    super::cash_doc::<CashReceipt>(demo, date, CashReceiptHeader::F.cash_desk, desk, header)
}

/// The currency of a code of the volume layer (`"USD"`).
fn currency_of(code: &str) -> Result<kernel::Currency> {
    kernel::Currency::parse(code).map_err(|e| Error::validation(e.to_string()))
}

/// The hryvnias of `amount` in the currency `code` at the commercial `rate` of the bank
/// (`FxRate::convert`, to the kopeck).
fn in_uah(code: &str, amount: Amount, rate: Rate) -> Result<Amount> {
    let invalid = |e: kernel::ValueError| Error::validation(e.to_string());
    let currency = kernel::Currency::parse(code).map_err(invalid)?;
    let fx = kernel::FxRate::entered(currency, rate).map_err(invalid)?;
    Ok(kernel::FxRate::convert(
        fx,
        kernel::CurAmount::new(amount, currency),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_amounts_are_rounded_in_kopecks() {
        let a: Amount = "12345.67".parse().unwrap();
        assert_eq!(share(a, 150), "1851.85".parse().unwrap());
        assert_eq!(floor_to(a, 100), Amount::from_int(12_300));
        assert_eq!(ceil_to(a, 100), Amount::from_int(12_400));
        assert_eq!(
            ceil_to(Amount::from_int(12_300), 100),
            Amount::from_int(12_300)
        );
        let nbu: Rate = "41.2500".parse().unwrap();
        assert_eq!(commercial_rate(nbu, 6).unwrap(), "41.4975".parse().unwrap());
        assert_eq!(
            commercial_rate(nbu, -4).unwrap(),
            "41.0850".parse().unwrap()
        );
    }

    #[test]
    fn every_template_has_a_profile() {
        for t in ALL {
            assert!(PROFILES.iter().any(|p| p.template == t), "{t}");
        }
    }
}
