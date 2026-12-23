//! `demo_trade`, `demo_trade_retail`: the personnel and payroll of the trading year: the December
//! payroll and the previous year's history, the hire, the vacation, the retroactive raise, the sick
//! leave, the dismissal, and the wages paid in the next month with ПДФО and ВЗ (left due for the
//! cash module, `TaxDue`). The timeline is in `mod-demo/src/templates/trade.rs`.

use engine::acc;
use engine::demo::{Demo, DemoPart, TaxDue};
use engine::kinds::Tax;
use engine::prelude::*;
use engine::typed::{Body, Kind, Ref, TypedRow};
use kernel::{Days, Percent, Rounding};

use super::{in_story_year, opening_cr, push_opening, stored, tax};
use crate::hr::documents::dismissal::Dismissal;
use crate::hr::documents::hire::Hire;
use crate::hr::documents::hr_transfer::HrTransfer;
use crate::hr::documents::vacation::Vacation;
use crate::hr::documents::vacation_opening::{
    VacationOpening, VacationOpeningRow, VacationOpeningTables,
};
use crate::hr::model::catalogs::position::POSITION;
use crate::payroll::documents::payroll_history::{
    HistoryLine, PayrollHistory, PayrollHistoryTables,
};
use crate::payroll::documents::salary_payment::{PaymentLine, SalaryPayment, SalaryPaymentTables};
use crate::payroll::documents::sick_leave::{SickCause, SickLeave, SickLeaveHeader};
use crate::payroll::model::catalogs::accrual_kind::{AccrualKindItem, SickPercent, kind_codes};
use engine::people::EmployeeData;

const BOTH: [&str; 2] = ["demo_trade", "demo_trade_retail"];

pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    let part = |m: &mut ModuleBuilder<'_>, part: DemoPart| {
        for template in BOTH {
            m.demo(DemoPart { template, ..part });
        }
    };
    // The Month parts handle the later years themselves: `once` for the events of the story, the
    // routine every month.
    let routine = |m: &mut ModuleBuilder<'_>, part: DemoPart| {
        let part = part.multi_year();
        for template in BOTH {
            m.demo(DemoPart { template, ..part });
        }
    };
    part(
        m,
        DemoPart::setup(
            "",
            50,
            "Зарплата грудня і податки з неї на початок року",
            opening,
        ),
    );
    part(
        m,
        DemoPart::setup(
            "",
            62,
            "Залишки відпусток на початок обліку",
            vacation_opening,
        ),
    );
    part(
        m,
        DemoPart::setup(
            "",
            100,
            "Нарахування попереднього року для середнього заробітку",
            history,
        ),
    );
    routine(m, DemoPart::month("", 20, "Липень: відпустка", vacation));
    routine(
        m,
        DemoPart::month(
            "",
            50,
            "Жовтень: підвищення окладу заднім числом",
            retro_raise,
        ),
    );
    routine(
        m,
        DemoPart::month("", 110, "Зарплата попереднього місяця", wages).on_day(super::WAGES_DAY),
    );
    routine(
        m,
        DemoPart::month("", 190, "Лютий: прийняття водія", hire_driver),
    );
    routine(
        m,
        DemoPart::month("", 290, "ЄСВ до сплати", esv).on_day(super::ESV_DAY),
    );
    routine(
        m,
        DemoPart::month("", 350, "Листопад: лікарняний", sick_leave),
    );
    routine(
        m,
        DemoPart::month(
            "",
            510,
            "Звільнення, нарахування за місяць, остаточний розрахунок",
            month_end,
        ),
    );
    routine(
        m,
        DemoPart::month(
            "",
            530,
            "Листопад: компенсація при звільненні",
            dismissal_pay,
        ),
    );
}

/// Net wages of December of the previous year payable on 1 January: salary × 77 %.
fn december_net(s: &super::Staff) -> Result<Amount> {
    Ok(super::net(s.salary()?, 77))
}

/// The taxes on the wages of the month before the start of accounting, for the employees hired
/// before it ([`opening`]): ПДФО 18 %, ВЗ 5 %, ЄСВ 22 % of their salaries. For the four of a story
/// from January, 30 000 + 22 000 + 20 000 + 16 000 = 88 000: 15 840.00, 4 400.00, 19 360.00. A
/// database from 1 July has the driver hired in February too: 100 000, giving 18 000.00, 5 000.00,
/// 22 000.00.
fn opening_tax_amounts(demo: &Demo<'_, '_>) -> Result<(Amount, Amount, Amount)> {
    let mut total = Amount::ZERO;
    for s in super::staff(demo)?.into_iter().filter(|s| s.hired) {
        total += s.salary()?;
    }
    let part = |p: i64| total.percent(Percent::from_int(p), Rounding::Kopeck);
    Ok((part(18), part(5), part(22)))
}

/// The wages of the month before the start of accounting for the employees hired before it (the
/// previous December, paid on 5 January; June for a database from 1 July, paid on 5 July), with
/// their taxes ([`opening_tax_amounts`]).
fn opening(demo: &mut Demo<'_, '_>) -> Result<()> {
    for s in super::staff(demo)?.into_iter().filter(|s| s.hired) {
        push_opening(
            demo,
            &[opening_cr(acc::WAGES, s.employee, december_net(&s)?)],
        )?;
    }
    let (pdfo, levy, esv) = opening_tax_amounts(demo)?;
    super::opening_taxes(demo, pdfo, levy, esv)
}

/// For each employee hired before the demo year, the annual main vacation days used, before the
/// start of accounting, from the working year running on the day of the opening balances
/// ([`vacation_opening`]): the storekeeper 18 of 24 (so on her dismissal on 30 November she has 6
/// days of that year and 12 of the next, the 18 days of the dismissal order).
const USED_IN_CURRENT_YEAR: [(&str, i64); 4] = [
    ("director", 10),
    ("accountant", 0),
    ("manager", 14),
    ("storekeeper", 18),
];

/// The annual main vacation of a working year (ст. 6 ч. 1 Закону «Про відпустки»): the demo
/// employees have no other right.
const ANNUAL_DAYS: i64 = 24;

/// «Введення залишків відпусток» on the day of the opening balances: the employees hired before the
/// demo year used in full every working year that ended before the start of accounting (ст. 6, 10
/// Закону «Про відпустки»: −24 days of the year), and, of the year running on that day, the days in
/// [`USED_IN_CURRENT_YEAR`]. Without these rows the program's entitlement counts every working year
/// since hiring as unused: the storekeeper's compensation would take its 18 days from the working
/// year 01.06.2023–31.05.2024, 14 of them earned by 31.12.2023 and paid from the earnings of 2023,
/// which the demo does not have (абз. 2 п. 2 Порядку № 100).
fn vacation_opening(demo: &mut Demo<'_, '_>) -> Result<()> {
    let on = demo.today_of_run();
    let mut rows = Vec::new();
    for (role, used_now) in USED_IN_CURRENT_YEAR {
        let employee = employee(demo, role)?;
        let card = demo
            .ctx
            .catalog_item_of(engine::people::EMPLOYEE, &employee)?;
        let Some(hired) = card.data.read(EmployeeData::F.hire_date)? else {
            continue;
        };
        let mut from = hired;
        while from <= on {
            let next = kernel::dates::checked_add_years(from, 1)
                .ok_or_else(|| Error::internal("робочий рік поза календарем"))?;
            let (days, note) = if next <= on {
                (ANNUAL_DAYS, "Використано до початку обліку в програмі")
            } else {
                (
                    used_now,
                    "Використано в поточному робочому році до початку обліку",
                )
            };
            if days > 0 {
                rows.push(VacationOpeningRow {
                    employee: Ref::new(employee),
                    kind: "ANNUAL".to_string(),
                    work_year: from,
                    days: kernel::FractionalDays::from(Days::new(-days)),
                    note: Some(note.to_string()),
                });
            }
            from = next;
        }
    }
    if rows.is_empty() {
        return Ok(());
    }
    demo.post_commented(
        VacationOpening::CODE,
        on,
        "Залишки відпусток на початок обліку за даними попередньої облікової системи",
        Value::Object(Row::new()),
        super::table(VacationOpeningTables::F.rows, &rows),
    )?;
    Ok(())
}

/// Salaries of the twelve months before the start of accounting, for the averages (Порядок №100 and
/// №1266): the previous year for a story from January, July to June for a database from 1 July. The
/// document is dated the first day of accounting, and its rows are the months before it.
fn history(demo: &mut Demo<'_, '_>) -> Result<()> {
    let salary_kind = demo.by_code(AccrualKindItem::CODE, kind_codes::SALARY)?;
    let last = demo.opening_period()?;
    let mut rows = Vec::new();
    for s in super::staff(demo)?.into_iter().filter(|s| s.hired) {
        // Takes only the months after the hire (the driver of a database from 1 July is hired in
        // February).
        let hired = demo
            .ctx
            .catalog_item_of(engine::people::EMPLOYEE, &s.employee)?
            .data
            .read(EmployeeData::F.hire_date)?
            .map(Period::of);
        let mut period = last;
        for _ in 0..11 {
            period = period.prev();
        }
        for _ in 0..12 {
            if hired.is_some_and(|h| period <= h) {
                period = period.next();
                continue;
            }
            rows.push(HistoryLine {
                employee: Ref::new(s.employee),
                period,
                kind: Ref::new(salary_kind),
                amount: s.salary()?,
                excluded_days: Default::default(),
                unpaid_days: Default::default(),
                bonus_from: None,
                bonus_to: None,
            });
            period = period.next();
        }
    }
    let on = demo
        .opening_day()?
        .succ_opt()
        .ok_or_else(|| Error::internal("день після вступних залишків"))?;
    let comment = if last.month() == 12 {
        "Нарахування попереднього року для розрахунку середнього заробітку"
    } else {
        "Нарахування дванадцяти місяців до початку обліку для розрахунку середнього заробітку"
    };
    demo.post_commented(
        PayrollHistory::CODE,
        on,
        comment,
        Value::Object(Row::new()),
        super::table(PayrollHistoryTables::F.rows, &rows),
    )?;
    Ok(())
}

/// Pays the wages of a payroll document (the monthly payroll, or an order that accrues its own
/// income: vacation, dismissal) to the employees chosen by `paid`, leaving their ПДФО and ВЗ due
/// (paid on the day of the payment of the income, ПКУ пп. 168.1.2).
fn pay_payroll(
    demo: &mut Demo<'_, '_>,
    accrual: &Document,
    date: chrono::NaiveDate,
    paid: impl Fn(Id) -> bool,
) -> Result<()> {
    if pay_wages(demo, accrual, date, &paid)? {
        owe_taxes(demo, accrual, date, paid)?;
        // Pays the ЄСВ with the payout (абз. 2 ч. 8 ст. 9 Закону № 2464-VI): what 651 holds, plus
        // the ЄСВ of an order paid before the payroll of its month.
        let (bank, ahead) = (
            demo.r("bank.current")?,
            super::esv_ahead(demo, accrual, &|_| true)?
                .map(|(period, esv, minimum)| (period, esv + minimum)),
        );
        super::owe_esv(demo, date, bank, ahead, Amount::ZERO)?;
    }
    Ok(())
}

/// The salary payment «на підставі» a payroll document for the employees chosen by `paid`
/// (without its taxes).
fn pay_wages(
    demo: &mut Demo<'_, '_>,
    accrual: &Document,
    date: chrono::NaiveDate,
    paid: impl Fn(Id) -> bool,
) -> Result<bool> {
    let bank = demo.r("bank.current")?;
    let mut pay = demo.based_on(SalaryPayment::CODE, accrual.id)?;
    pay["date"] = serde_json::to_value(date)?;
    super::by_bank(&mut pay, Ref::new(bank));
    let payments = SalaryPaymentTables::F.payments.name();
    let mut rows: Vec<Value> = Vec::new();
    let all = pay["tables"][payments].as_array().cloned();
    // saturate: demo data: the generator of a fictional company fills in what its own data leave
    // empty
    for r in all.unwrap_or_default() {
        let employee = match r.as_object() {
            Some(row) => row.read(PaymentLine::F.employee)?,
            None => None,
        };
        if employee.is_some_and(|e| paid(e.id())) {
            rows.push(r);
        }
    }
    if rows.is_empty() {
        return Ok(false);
    }
    pay["tables"][payments] = Value::Array(rows);
    // The wages of a month: with the kopecks the final settlements of the volume layer kept back.
    if accrual.doc_type == crate::payroll::documents::payroll_accrual::PayrollAccrual::CODE
        && let Some(period) = crate::payroll::calc::doc_period(accrual)?
    {
        super::volume::pay_kept(demo, period, &mut pay)?;
    }
    demo.post_json(pay)?;
    Ok(true)
}

/// The ПДФО and ВЗ withheld from the wages of `paid` left due on the day of the payment.
fn owe_taxes(
    demo: &mut Demo<'_, '_>,
    accrual: &Document,
    date: chrono::NaiveDate,
    paid: impl Fn(Id) -> bool,
) -> Result<()> {
    owe_taxes_less(demo, accrual, date, paid, (Amount::ZERO, Amount::ZERO))
}

/// [`owe_taxes`] less the slack the volume parts already left due ([`super::take_slack`]).
fn owe_taxes_less(
    demo: &mut Demo<'_, '_>,
    accrual: &Document,
    date: chrono::NaiveDate,
    paid: impl Fn(Id) -> bool,
    (slack_pdfo, slack_levy): (Amount, Amount),
) -> Result<()> {
    let bank = demo.r("bank.current")?;
    let (pdfo, levy) = super::withheld(accrual, &paid)?;
    let (pdfo, levy) = (pdfo - slack_pdfo, levy - slack_levy);
    let pdfo_tax = tax(demo, Tax::PDFO)?;
    let levy_tax = tax(demo, Tax::MILITARY_LEVY)?;
    if pdfo.is_positive() {
        demo.owe(TaxDue::new(date, bank, pdfo_tax, pdfo)?);
    }
    if levy.is_positive() {
        demo.owe(TaxDue::new(date, bank, levy_tax, levy)?);
    }
    Ok(())
}

/// Whether this is the month of the bank statement: the wages and taxes of the previous month are
/// paid from the file (the cash module imports it; the payroll's salary payment is entered before
/// it).
fn statement_month(demo: &Demo<'_, '_>) -> bool {
    in_story_year(demo)
        && demo.get("bank.statement_month").and_then(Value::as_u64) == Some(u64::from(demo.month))
}

fn employee(demo: &Demo<'_, '_>, role: &str) -> Result<Id> {
    demo.r(&format!("employee.{role}"))
}

/// July: the chief accountant's annual vacation, 6–19 July (14 calendar days); the order accrues
/// the vacation pay, which is paid before the vacation (ст. 21 Закону «Про відпустки»: no later
/// than 3 days before it).
fn vacation(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !demo.once(7) {
        return Ok(());
    }
    let (d1, d2) = (demo.day(1)?, demo.day(2)?);
    let (from, to) = (demo.date(7, 6)?, demo.date(7, 19)?);
    let order = demo.post(
        Vacation::CODE,
        d1,
        super::vacation_header(employee(demo, "accountant")?, (from, to)).into(),
        Body::new().into(),
    )?;
    pay_payroll(demo, &stored(&order)?, d2, |_| true)
}

/// October: the driver's salary 12 000 → 14 000 from 1 September (order of 1 October).
fn retro_raise(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !demo.once(10) {
        return Ok(());
    }
    let position = demo.by_code(POSITION, "driver")?;
    let (d1, effective) = (demo.day(1)?, demo.date(9, 1)?);
    let driver = employee(demo, "driver")?;
    demo.post(
        HrTransfer::CODE,
        d1,
        super::transfer_header(
            Ref::new(driver),
            effective,
            Ref::new(position),
            Amount::from_int(14_000),
        )
        .into(),
        Body::new().into(),
    )?;
    Ok(())
}

/// 5th: the previous month's wages (January: the December of the opening balances; December: the
/// storekeeper was paid off on the day of dismissal). In the month of the bank statement, the
/// payment «на підставі» the payroll is entered as every month, and its taxes are paid by the file.
/// Without this payment January's salary would be paid only by the bank documents of the statement,
/// so 4ДФ графа 3 of January and the payroll settlements by document would not see it; the file's
/// transfers to the employees' cards are recognized as already entered.
fn wages(demo: &mut Demo<'_, '_>) -> Result<()> {
    // The 5th, or the working day before it (ч. 2 ст. 115 КЗпП). A database from 1 July pays the
    // June wages of the opening balances on the first day of accounting, before the vacation pay of
    // the story's July (the 2nd): a transfer of ПДФО pays the oldest liability first (п. 87.9 ПКУ),
    // so the opening taxes paid on the 5th would take the tax of the vacation pay.
    let d5 = if demo.after_opening()? && demo.once(7) {
        demo.day(1)?
    } else {
        demo.day_of(super::WAGES_DAY)?
    };
    if demo.after_opening()? {
        let bank = demo.r("bank.current")?;
        let mut rows = Vec::new();
        for s in super::staff(demo)?.into_iter().filter(|s| s.hired) {
            rows.push((s.employee, december_net(&s)?));
        }
        // The month of the salary: paid on time (ст. 115 КЗпП), it belongs to the 4ДФ of December,
        // filed by the previous program, so January's 4ДФ has no warning.
        super::post_opening_wages(
            demo,
            d5,
            &format!(
                "Заробітна плата за {} року",
                demo.opening_period()?.label_ua()
            ),
            bank,
            demo.opening_period()?,
            &rows,
        )?;
        let (pdfo, levy, _) = opening_tax_amounts(demo)?;
        return super::owe_withheld(demo, d5, bank, pdfo, levy);
    }
    let Some(accrual) = month_accrual(demo)? else {
        return Ok(());
    };
    let bank = demo.r("bank.current")?;
    if statement_month(demo) {
        pay_wages(demo, &accrual, d5, |_| true)?;
        // The file transfers only the taxes of the story's people (its ЄСВ the same day, абз. 2
        // ч. 8 ст. 9 Закону № 2464-VI), so those of the volume people are due.
        let volume = super::volume_people(demo)?;
        let slack = super::take_slack(demo, d5)?;
        owe_taxes_less(demo, &accrual, d5, |e| volume.contains(&e), slack)?;
        let mut file = Amount::ZERO;
        for t in super::tax_rows(&accrual)? {
            if t.employee.is_some_and(|e| !volume.contains(&e.id())) {
                file += t.esv;
            }
        }
        return super::owe_esv(demo, d5, bank, None, file);
    }
    let dismissed = if demo.once(12) {
        Some(employee(demo, "storekeeper")?)
    } else {
        None
    };
    let paid = |e| Some(e) != dismissed;
    if pay_wages(demo, &accrual, d5, paid)? {
        let slack = super::take_slack(demo, d5)?;
        owe_taxes_less(demo, &accrual, d5, paid, slack)?;
        // The ЄСВ of the month with its wages (абз. 2 ч. 8 ст. 9 Закону № 2464-VI).
        super::owe_esv(demo, d5, bank, None, Amount::ZERO)?;
    }
    Ok(())
}

/// February: the driver is hired on the 9th (15 of 20 working days of the month).
fn hire_driver(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !demo.once(2) {
        return Ok(());
    }
    let position = demo.by_code(POSITION, "driver")?;
    let date = demo.day(9)?;
    let driver = employee(demo, "driver")?;
    demo.post(
        Hire::CODE,
        date,
        super::hire_header(
            Ref::new(driver),
            date,
            Ref::new(position),
            Amount::from_int(12_000),
        )
        .into(),
        Body::new().into(),
    )?;
    // The driver is on the military registration: the notice of the hire to the ТЦК.
    super::military::notify_tck(demo, date)
}

/// 15th: the ЄСВ of the opening balances (January); in later months, what the payouts left unpaid
/// on 651 (nothing if the month's wages were paid on the 5th, since their ЄСВ is paid with them,
/// абз. 2 ч. 8 ст. 9 Закону № 2464-VI). In the month of the bank statement the file and the 5th
/// have paid it.
fn esv(demo: &mut Demo<'_, '_>) -> Result<()> {
    let (date, bank) = (demo.day(15)?, demo.r("bank.current")?);
    // In January this is the ЄСВ of the opening balances, 19 360,00 (88 000 × 22 %), unless a
    // payout of the volume layer paid it earlier.
    if statement_month(demo) {
        return Ok(());
    }
    super::owe_esv(demo, date, bank, None, Amount::ZERO)
}

/// November: the sales manager's sick leave, 9–18 November. At the main place of work the employer
/// assigns and pays the whole sick pay (ч. 1 і 3 ст. 22 Закону № 1105-XIV): the first 5 days at its
/// own expense (абз. 2 ч. 2 ст. 15), the days from the 6th at the expense of the Pension Fund (Дт
/// 378 Кт 663). The November payroll accrues both, and they are paid with the wages on 5 December
/// (п. 1 ч. 2 ст. 24). The заява-розрахунок is filed the same day; the Fund finances the insurer
/// within 3 working days (ст. 26), and the cash module posts the receipt Дт 311 Кт 378 from
/// `payroll.pfu_claim` (`{date, amount}`).
fn sick_leave(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !demo.once(11) {
        return Ok(());
    }
    let (date, from, to) = (demo.day(19)?, demo.date(11, 9)?, demo.date(11, 18)?);
    let f = SickLeaveHeader::F;
    let mut header = Row::new();
    header.write(f.employee, Ref::new(employee(demo, "manager")?));
    header.write(f.certificate, "ЕЛН № 2611090001".to_string());
    header.write(f.cause, SickCause::Illness);
    header.write(f.start_date, from);
    header.write(f.end_date, to);
    header.write(f.percent, SickPercent::Full);
    header.write(f.claim_date, date);
    let sick = stored(&demo.post(
        SickLeave::CODE,
        date,
        Value::Object(header),
        Value::Object(Row::new()),
    )?)?;
    // saturate: demo data: the generator of a fictional company fills in what its own data leave
    // empty
    let amount = sick.header.read(f.pfu_amount)?.unwrap_or(Amount::ZERO);
    if amount.is_positive() {
        demo.leave(&engine::demo::PfuClaim { date, amount })?;
    }
    Ok(())
}

/// The key of the monthly payroll of the month the wages of the next one pay.
const MONTH_ACCRUAL: &str = "payroll.accrual";

/// The monthly payroll of the previous month ([`month_end`]).
fn month_accrual(demo: &Demo<'_, '_>) -> Result<Option<Document>> {
    demo.get(MONTH_ACCRUAL).map(stored).transpose()
}

/// The last day of the month: in November the storekeeper resigns on the 30th with 18 days of
/// unused vacation (the order accrues the compensation, `payroll.dismissal`); the month's payroll
/// (`payroll.accrual`, paid on the 5th of the next month); in November the final settlement is paid
/// on the day of dismissal (КЗпП ст. 116).
fn month_end(demo: &mut Demo<'_, '_>) -> Result<()> {
    let last = demo.last_day(demo.month)?;
    let story_november = demo.once(11);
    if story_november {
        let storekeeper = employee(demo, "storekeeper")?;
        let order = demo.post(
            Dismissal::CODE,
            last,
            super::dismissal_header(storekeeper, last, Days::new(18)).into(),
            Body::new().into(),
        )?;
        demo.put(DISMISSAL, order)?;
        super::military::notify_tck(demo, last)?;
    }
    let accrual = super::calculate(demo)?;
    if story_november {
        let storekeeper = employee(demo, "storekeeper")?;
        pay_payroll(demo, &stored(&accrual)?, last, |e| e == storekeeper)?;
    }
    demo.put(MONTH_ACCRUAL, accrual)
}

/// November: the compensation of the dismissal order paid on the day of dismissal.
fn dismissal_pay(demo: &mut Demo<'_, '_>) -> Result<()> {
    let Some(order) = demo.take(DISMISSAL) else {
        return Ok(());
    };
    let last = demo.last_day(demo.month)?;
    let storekeeper = employee(demo, "storekeeper")?;
    pay_payroll(demo, &stored(&order)?, last, |e| e == storekeeper)
}

/// The key of the dismissal order whose compensation is paid on the day of dismissal.
const DISMISSAL: &str = "payroll.dismissal";
