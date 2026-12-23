//! Day 730: the main cash desk of the volume layer, on working days:
//!
//! * the advance reports of the business trips that ended (per diem within the tax-free norm, the
//!   hotel, the tickets) and the return of the unspent money;
//! * new advances for business trips to the staff of the volume layer (`vol.staff`): only to a
//!   person who has reported for the previous one (Положення НБУ № 148 розд. II п. 19 абз. 6,
//!   `cash.accountable_report_before_next`), reported 1–3 working days after the trip, well within
//!   the term of пп. 170.9.3 ПКУ;
//! * small cash purchases (stationery, household goods, courier delivery);
//! * cash for them withdrawn from the current account when the desk is short;
//! * the cash the volume layer brought in, handed in to the bank the same day once the desk nears
//!   its limit (Положення НБУ № 148 розд. II п. 14–15; `cash.desk_limit`).
//!
//! The part spends and hands in only the cash that the volume layer brought to the desk
//! (`cash.vol.desk`), so the story's cash orders, posted at the end of the month with their own
//! dates, always find their cash.

use chrono::{Duration, NaiveDate};
use engine::cash::CashDeskData;
use engine::demo::Demo;
use engine::demo::generators::calendar;
use engine::prelude::*;
use serde::{Deserialize, Serialize};

use engine::acc;
use engine::kinds::{CashDesk, Employee, ExpenseItem};
use engine::typed::{Body, Kind, Ref, SubcontoValue, TypedRow};
use engine::vat::PaymentVatRate;
use kernel::{CurAmount, Days};

use super::{
    bank_payment, bank_receipt, cash_expense, cash_receipt, desk_add, desk_free, free_money,
    staff_on, working,
};
use crate::documents::advance_report::model::{
    AdvanceReportHeader, AdvanceReportKind, AdvanceReportTables, ExpenseLine,
};
use crate::documents::bank_payment::model::{BankPaymentHeader as Bp, BankPaymentOpKind as BpKind};
use crate::documents::bank_receipt::model::{BankReceiptHeader as Br, BankReceiptOpKind as BrKind};
use crate::documents::cash_expense::model::{
    CashExpense, CashExpenseHeader as Ce, CashExpenseOp as CeOp, CashExpenseOpKind as CeKind,
    CashExpenseRequisites as CeReq,
};
use crate::documents::cash_receipt::model::{
    CashReceiptHeader as Cr, CashReceiptOp as CrOp, CashReceiptOpKind as CrKind,
    CashReceiptRequisites as CrReq,
};
use crate::documents::money_common::model::BankRequisites;

/// The advances not reported yet.
const ADVANCES: &str = "cash.vol.advances";
/// The number of the next business trip order.
const TRIP_NO: &str = "cash.vol.trip_no";

/// The per diem of a domestic trip: within the tax-free norm of 0.1 of the minimum wage on 1
/// January (пп. 170.9.1 ПКУ: 800.00 in 2025, 864.70 in 2026), so no excess per diem counts as
/// income of the person.
const PER_DIEM: i64 = 500;

/// The cities of the domestic trips and their purposes.
const TRIPS: [(&str, &str); 6] = [
    ("Львів", "переговори з покупцями"),
    ("Одеса", "участь у галузевій виставці"),
    ("Дніпро", "зустріч із постачальником"),
    ("Харків", "звірка розрахунків з контрагентом"),
    ("Вінниця", "навчання персоналу"),
    ("Житомир", "огляд складського приміщення"),
];

/// An advance for a business trip.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Advance {
    employee: Id,
    amount: Amount,
    from: NaiveDate,
    to: NaiveDate,
    /// The day of the advance report.
    report: NaiveDate,
    city: String,
    aim: String,
    order: String,
}

pub(super) fn run(demo: &mut Demo<'_, '_>) -> Result<()> {
    let today = demo.today_of_run();
    let Some(desk) = demo.find_ref("desk.main") else {
        return Ok(());
    };
    if !working(today) {
        return Ok(());
    }
    reports(demo, desk)?;
    advances(demo, desk)?;
    purchases(demo, desk)?;
    hand_in(demo, desk)
}

/// The advance reports due today and the returns of the rest.
fn reports(demo: &mut Demo<'_, '_>, desk: Id) -> Result<()> {
    let open: Vec<Advance> = demo.list_of(ADVANCES)?;
    if open.is_empty() {
        return Ok(());
    }
    let today = demo.today_of_run();
    let trip = demo.by_code(ExpenseItem::CODE, "business_trip")?;
    let line = ExpenseLine::F;
    let mut rng = demo.rng("cash.desk");
    let mut rest = Vec::new();
    for a in open {
        if a.report > today {
            rest.push(a);
            continue;
        }
        let days = (a.to - a.from).num_days() + 1;
        let per_diem = Amount::from_int(PER_DIEM * days);
        let mut left = a.amount - per_diem;
        let mut expenses = Vec::new();
        let tickets = Amount::from_int(rng.range(30, 120) * 10 * 2).min_of(left);
        if tickets.is_positive() {
            expenses.push(
                Body::new()
                    .set(
                        line.description,
                        format!("Квитки на проїзд до м. {} і назад", a.city),
                    )
                    .set(line.doc_number, format!("{}", rng.range(100_000, 999_999)))
                    .set(line.doc_date, a.from)
                    .set(
                        line.expense,
                        engine::analytics::CostAddress::by_kind(
                            acc::ADMINISTRATIVE_EXPENSES.account(),
                            [(ExpenseItem::CODE, trip)],
                        )?,
                    )
                    .set(line.amount, tickets),
            );
            left -= tickets;
        }
        if days > 1 {
            let hotel = Amount::from_int(rng.range(70, 160) * 10 * (days - 1)).min_of(left);
            if hotel.is_positive() {
                expenses.push(
                    Body::new()
                        .set(
                            line.description,
                            format!("Проживання в готелі ({} ноч.)", days - 1),
                        )
                        .set(line.doc_number, format!("Р-{}", rng.range(100, 999)))
                        .set(line.doc_date, a.to)
                        .set(
                            line.expense,
                            engine::analytics::CostAddress::by_kind(
                                acc::ADMINISTRATIVE_EXPENSES.account(),
                                [(ExpenseItem::CODE, trip)],
                            )?,
                        )
                        .set(line.amount, hotel),
                );
                left -= hotel;
            }
        }
        let f = AdvanceReportHeader::F;
        let header = Body::new()
            .set(f.employee, Ref::new(a.employee))
            .set(
                f.purpose,
                format!("Відрядження до м. {}: {}", a.city, a.aim),
            )
            .set(f.trip_from, a.from)
            .set(f.trip_to, a.to)
            .set(f.per_diem_days, Days::new(days))
            .text(f.per_diem_rate, Amount::from_int(PER_DIEM))
            .set(
                f.per_diem_expense,
                engine::analytics::CostAddress::by_kind(
                    acc::ADMINISTRATIVE_EXPENSES.account(),
                    [(ExpenseItem::CODE, trip)],
                )?,
            );
        let tables = Body::new().table(AdvanceReportTables::F.expenses, expenses);
        demo.post(AdvanceReportKind::CODE, today, header.into(), tables.into())?;
        if left.is_positive() {
            let h = Body::new()
                .set(Cr::F.operation, CrKind::AccountableReturn)
                .set(CrOp::F.employee, Ref::new(a.employee))
                .cur(Cr::F.amount, CurAmount::uah(left))
                .set(CrReq::F.basis, "Повернення залишку підзвітної суми".into());
            cash_receipt(demo, desk, h)?;
            desk_add(demo, left)?;
        }
    }
    demo.put(ADVANCES, rest)
}

/// New advances for business trips.
fn advances(demo: &mut Demo<'_, '_>, desk: Id) -> Result<()> {
    let today = demo.today_of_run();
    let n = calendar::spread(demo.scaled(super::profile(demo).advances), today, |d| {
        u32::from(working(d)) * 1000
    });
    if n == 0 {
        return Ok(());
    }
    let mut open: Vec<Advance> = demo.list_of(ADVANCES)?;
    let staff: Vec<_> = staff_on(demo, today)?
        .into_iter()
        .filter(|s| open.iter().all(|a| a.employee != s.employee))
        .collect();
    if staff.is_empty() {
        return Ok(());
    }
    let mut rng = demo.rng("cash.desk").fork("advances");
    for _ in 0..n {
        let Some(person) = rng.pick(&staff).cloned() else {
            break;
        };
        if open.iter().any(|a| a.employee == person.employee) {
            continue;
        }
        let amount = Amount::from_int(rng.range(20, 60) * 100);
        if !ensure_cash(demo, desk, amount)? {
            break;
        }
        let days = rng.range(1, 3);
        let from = today + Duration::days(1);
        let to = from + Duration::days(days - 1);
        let mut report = to + Duration::days(1);
        for _ in 0..rng.range(0, 2) {
            report += Duration::days(1);
        }
        while !working(report) {
            report += Duration::days(1);
        }
        // No trip runs past the cutoff of the database: its report would be overdue in a database
        // that is not extended.
        if report > demo.last_date() {
            break;
        }
        // saturate: demo database: the generator's own value, not an accounting fact
        let no = demo.get(TRIP_NO).and_then(Value::as_u64).unwrap_or(1);
        demo.put(TRIP_NO, no + 1)?;
        let order = format!("{no}-В від {}", kernel::format_date_ua(today));
        let (city, aim) = TRIPS[rng.index(TRIPS.len())];
        let h = Body::new()
            .set(Ce::F.operation, CeKind::AccountableIssue)
            .set(CeOp::F.employee, Ref::new(person.employee))
            .cur(Ce::F.amount, CurAmount::uah(amount))
            .set(CeReq::F.basis, format!("Наказ про відрядження № {order}"));
        cash_expense(demo, desk, h)?;
        desk_add(demo, -amount)?;
        open.push(Advance {
            employee: person.employee,
            amount,
            from,
            to,
            report,
            city: city.into(),
            aim: aim.into(),
            order,
        });
    }
    demo.put(ADVANCES, open)
}

/// Small purchases for cash.
fn purchases(demo: &mut Demo<'_, '_>, desk: Id) -> Result<()> {
    let today = demo.today_of_run();
    let n = calendar::spread(demo.scaled(super::profile(demo).petty), today, |d| {
        u32::from(working(d)) * 1000
    });
    if n == 0 {
        return Ok(());
    }
    let staff = staff_on(demo, today)?;
    if staff.is_empty() {
        return Ok(());
    }
    let selling = matches!(
        demo.template,
        "demo_trade" | "demo_trade_retail" | "demo_production"
    );
    let mut rng = demo.rng("cash.desk").fork("purchases");
    for _ in 0..n {
        let amount = Amount::from_int(rng.range(15, 250) * 10);
        let (code, what) = if selling && rng.chance(300) {
            ("delivery", "Кур'єрська доставка документів покупцям")
        } else {
            let goods = [
                "Канцелярські товари",
                "Папір для принтера",
                "Господарські товари",
                "Витратні матеріали для оргтехніки",
            ];
            ("materials", goods[rng.index(goods.len())])
        };
        let Some(item) = demo.ctx.read().catalog_by_code(ExpenseItem::CODE, code)? else {
            continue;
        };
        let account = item
            .data
            .read(engine::accounting::catalogs::ExpenseItemData::F.account)?
            .unwrap_or_else(|| acc::ADMINISTRATIVE_EXPENSES.account());
        if !ensure_cash(demo, desk, amount)? {
            break;
        }
        let Some(person) = rng.pick(&staff) else {
            break;
        };
        let issued_to = super::name_of(demo, Employee::CODE, person.employee)?;
        let h = Body::new()
            .set(Ce::F.cash_desk, Ref::new(desk))
            .set(Ce::F.operation, CeKind::OtherExpense)
            .cur(Ce::F.amount, CurAmount::uah(amount))
            .set(CeOp::F.corr_account, account)
            .set(CeOp::F.corr_sub1, SubcontoValue::Ref(item.id))
            .set(CeOp::F.vat_rate, PaymentVatRate::Exempt)
            .set(CeReq::F.issued_to, issued_to)
            .set(
                CeReq::F.basis,
                format!("Касовий чек № {}", rng.range(1000, 9999)),
            );
        demo.post_commented(CashExpense::CODE, today, what, h.into(), Body::new().into())?;
        desk_add(demo, -amount)?;
    }
    Ok(())
}

/// The limit of the desk from its card (0.00 when none).
fn limit_of(demo: &Demo<'_, '_>, desk: Id) -> Result<Amount> {
    let item = demo.ctx.read().catalog_item_of(CashDesk::CODE, &desk)?;
    Ok(item
        .data
        .read(CashDeskData::F.limit)?
        // saturate: demo database: the generator's own value, not an accounting fact
        .unwrap_or(Amount::ZERO))
}

/// Makes the volume layer's cash at the desk cover `need`: if it does not, the missing part (whole
/// hundreds, plus a little change below the limit) is withdrawn from the current account. Returns
/// `false` if the account lacks the money too.
fn ensure_cash(demo: &mut Demo<'_, '_>, desk: Id, need: Amount) -> Result<bool> {
    let free = desk_free(demo)?;
    if free >= need {
        return Ok(true);
    }
    let limit = limit_of(demo, desk)?;
    let change = super::floor_to(super::share(limit, 300), 100).min_of(Amount::from_int(5_000));
    let take = super::ceil_to(need - free, 100) + change;
    let bank = demo.r("bank.current")?;
    if free_money(demo, bank)? < take {
        return Ok(false);
    }
    let h = Body::new()
        .set(Bp::F.operation, BpKind::CashWithdrawal)
        .cur(Bp::F.amount, CurAmount::uah(take))
        .set(
            BankRequisites::F.purpose,
            "Отримання готівки для господарських потреб і видачі під звіт".into(),
        );
    bank_payment(demo, bank, h)?;
    super::spend(demo, bank, take)?;
    // The desk's cashier (an individual), named as in the person card.
    let on = demo.today_of_run();
    let cashier = {
        let read = demo.ctx.read();
        let card = read.catalog_item_of(CashDesk::CODE, &desk)?;
        engine::cash::desk_cashier(&read, &card, on)?
            .map(|s| s.full())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "Касир".into())
    };
    let h = Body::new()
        .set(Cr::F.operation, CrKind::BankWithdrawal)
        .cur(Cr::F.amount, CurAmount::uah(take))
        .set(CrReq::F.received_from, cashier)
        .set(
            CrReq::F.basis,
            "Отримання готівки з поточного рахунку".into(),
        );
    cash_receipt(demo, desk, h)?;
    desk_add(demo, take)?;
    Ok(true)
}

/// Hands the volume layer's cash in to the bank the same day: down to three tenths of the limit
/// once the desk holds half of it, and all of it at a desk without a limit. The other half is left
/// as room for the story's cash, posted at the end of the month with its own dates (if the volume
/// kept four fifths of the limit, the 10 000.00 taken from the bank on the 16th of a retail month
/// on top of the volume's 21 000.00 would break the limit of 30 000.00).
fn hand_in(demo: &mut Demo<'_, '_>, desk: Id) -> Result<()> {
    let limit = limit_of(demo, desk)?;
    let balance = demo.money_on(desk)?;
    // A desk with a limit hands money in only once it holds more than half of the limit.
    if limit.is_positive() && balance <= super::share(limit, 500) {
        return Ok(());
    }
    let excess = desk_free(demo)?.min_of(balance - super::share(limit, 300));
    if excess < Amount::from_int(100) {
        return Ok(());
    }
    let h = Body::new()
        .set(Ce::F.operation, CeKind::BankDeposit)
        .cur(Ce::F.amount, CurAmount::uah(excess))
        .set(
            CeReq::F.basis,
            "Здача готівки понад ліміт каси в банк".into(),
        );
    cash_expense(demo, desk, h)?;
    let bank = demo.r("bank.current")?;
    let h = Body::new()
        .set(Br::F.operation, BrKind::CashDeposit)
        .cur(Br::F.amount, CurAmount::uah(excess))
        .set(
            BankRequisites::F.purpose,
            "Зарахування готівки, зданої з каси".into(),
        );
    bank_receipt(demo, bank, h)?;
    desk_add(demo, -excess)
}
