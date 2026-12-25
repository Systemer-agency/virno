//! `demo_production`: the salaries of the bakery (the timeline is in
//! `mod-demo/src/templates/production.rs`).

use engine::acc;
use engine::demo::{Demo, DemoPart, TaxDue};
use engine::kinds::Tax;
use engine::people::EmployeeData;
use engine::prelude::*;
use engine::typed::{AnyDocRef, Ref, TypedRow};

use super::{opening_cr, push_opening, tax};

const T: &str = "demo_production";

pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.demo(DemoPart::setup(
        T,
        60,
        "Зарплата грудня і податки з неї на початок року",
        opening,
    ))
    .demo(
        DemoPart::setup(
            T,
            61,
            "Обсяг: залишки відпусток на початок обліку",
            vacation_opening,
        )
        .volume(),
    )
    .demo(
        DemoPart::month(
            T,
            30,
            "Зарплата попереднього місяця, ПДФО і ВЗ до сплати",
            wages,
        )
        .on_day(super::WAGES_DAY)
        .multi_year(),
    )
    .demo(
        DemoPart::month(T, 70, "ЄСВ до сплати", esv)
            .on_day(super::ESV_DAY)
            .multi_year(),
    )
    .demo(
        DemoPart::month(
            T,
            220,
            "Нарахування зарплати за місяць",
            super::calculate_part,
        )
        .multi_year(),
    );
}

/// The December wages (net 77 % of the salaries, paid on 5 January) and their taxes: on salaries of
/// 136 000, ПДФО 18 % 24 480.00, ВЗ 5 % 6 800.00, ЄСВ 22 % 29 920.00.
fn opening(demo: &mut Demo<'_, '_>) -> Result<()> {
    for s in super::staff(demo)? {
        let net = super::net(s.salary()?, 77);
        push_opening(demo, &[opening_cr(acc::WAGES, s.employee, net)])?;
    }
    super::opening_taxes(
        demo,
        Amount::from_int(24_480),
        Amount::from_int(6_800),
        Amount::from_int(29_920),
    )
}

/// The days of the running working year (01.03.2024–28.02.2025) used by the start of the calendar.
const USED_IN_CURRENT_YEAR: i64 = 18;

/// «Введення залишків відпусток» of the people of the story on the day of the opening balances
/// ([`super::vacation_used_before`]): with the volume on the calendar is several years, and the
/// years of work before it would only add up.
fn vacation_opening(demo: &mut Demo<'_, '_>) -> Result<()> {
    let on = demo.today_of_run();
    let mut rows = Vec::new();
    for s in super::staff(demo)? {
        let card = demo
            .ctx
            .catalog_item_of(engine::people::EMPLOYEE, &s.employee)?;
        let Some(hired) = card.data.read(EmployeeData::F.hire_date)? else {
            continue;
        };
        rows.extend(super::vacation_used_before(
            Ref::new(s.employee),
            hired,
            on,
            0,
            USED_IN_CURRENT_YEAR,
        )?);
    }
    super::post_vacation_opening(demo, on, &rows)
}

/// 5th: the previous month's wages with ПДФО and ВЗ (пп. 168.1.2 ПКУ); ЄСВ is paid by the 20th (on
/// the 15th, [`esv`]). The story's January pays the December of the opening balances, every later
/// month the previous month's payroll (across the year boundary).
fn wages(demo: &mut Demo<'_, '_>) -> Result<()> {
    let bank = demo.r("bank.current")?;
    // The 5th, or the working day before it (ч. 2 ст. 115 КЗпП).
    let d5 = demo.day_of(super::WAGES_DAY)?;
    let (pdfo, levy, esv) = if demo.after_opening()? {
        let mut rows = Vec::new();
        for s in super::staff(demo)? {
            rows.push((s.employee, super::net(s.salary()?, 77)));
        }
        // The month of the salary: paid on time, it is in the 4ДФ of December.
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
        (
            Amount::from_int(24_480),
            Amount::from_int(6_800),
            Amount::from_int(29_920),
        )
    } else {
        let prev = demo.prev_period()?;
        let accrual_id = super::posted_accrual(demo, prev)?;
        let accrual = super::get_doc(demo, accrual_id)?;
        super::pay_month(demo, AnyDocRef(accrual_id), prev, d5, Ref::new(bank))?;
        let (pdfo, levy) = super::withheld_all(&accrual)?;
        (pdfo, levy, super::esv_of(&accrual)?)
    };
    let (slack_pdfo, slack_levy) = super::take_slack(demo, d5)?;
    super::owe_withheld(demo, d5, bank, pdfo - slack_pdfo, levy - slack_levy)?;
    if demo.after_opening()? {
        // The ЄСВ of the opening balances is paid on the 15th ([`esv`]).
        return Ok(());
    }
    // The ЄСВ on the wages is paid with them (абз. 2 ч. 8 ст. 9 Закону № 2464-VI). With the volume
    // on, only what 651 still holds is paid: the payouts of the volume layer before the 5th (a
    // vacation, the advance, a payout on the 1st–4th) have already paid their share, and paying the
    // payroll's whole ЄСВ again would leave 651 in debit by ≈ 290 000 for good (the bakery's full
    // database, from February 2025).
    if demo.volume().is_on() {
        return super::owe_esv(demo, d5, bank, None, Amount::ZERO);
    }
    let tax = tax(demo, Tax::ESV)?;
    demo.owe(TaxDue::new(d5, bank, tax, esv)?);
    Ok(())
}

/// 15th: the ЄСВ that the payouts left unpaid on 651: the opening balances in the first month
/// (29 920,00), unless a payout of the volume layer paid them earlier; later months pay the ЄСВ on
/// the wages with them on the 5th.
fn esv(demo: &mut Demo<'_, '_>) -> Result<()> {
    let (date, bank) = (demo.day(15)?, demo.r("bank.current")?);
    super::owe_esv(demo, date, bank, None, Amount::ZERO)
}
