//! `demo_fop3`: the salary of the sole proprietor's one employee (the timeline is in
//! `mod-demo/src/templates/fop3.rs`).

use engine::acc;
use engine::demo::{Demo, DemoPart, TaxDue};
use engine::kinds::Tax;
use engine::prelude::*;
use engine::typed::{AnyDocRef, Ref};

use super::{opening_cr, push_opening, tax};

const T: &str = "demo_fop3";

pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.demo(DemoPart::setup(
        T,
        30,
        "Зарплата грудня і податки з неї на початок року",
        opening,
    ))
    .demo(
        DemoPart::month(
            T,
            10,
            "Зарплата попереднього місяця, ПДФО, ВЗ і ЄСВ до сплати",
            wages,
        )
        .on_day(super::WAGES_DAY)
        .multi_year(),
    )
    .demo(
        DemoPart::month(
            T,
            130,
            "Нарахування зарплати за місяць",
            super::calculate_part,
        )
        .multi_year(),
    );
}

/// The employee and the net December salary of the previous year: 12 000 × (1 − 18 % − 5 %)
/// = 9 240.00.
fn employee(demo: &Demo<'_, '_>) -> Result<(Id, Amount)> {
    let staff = super::staff(demo)?;
    let s = staff
        .first()
        .ok_or_else(|| Error::internal("у шаблоні немає працівника"))?;
    Ok((s.employee, super::net(s.salary()?, 77)))
}

/// The December salary with its taxes on 31.12 of the previous year: 12 000 × 18 % = 2 160.00;
/// × 5 % = 600.00; × 22 % = 2 640.00.
fn opening(demo: &mut Demo<'_, '_>) -> Result<()> {
    let (employee, net) = employee(demo)?;
    push_opening(demo, &[opening_cr(acc::WAGES, employee, net)])?;
    super::opening_taxes(
        demo,
        Amount::from_int(2_160),
        Amount::from_int(600),
        Amount::from_int(2_640),
    )
}

/// The previous month's salary with ПДФО and ВЗ (пп. 168.1.2 ПКУ) on the 5th; the employee's ЄСВ,
/// due by the 20th (Закон № 2464-VI ч. 8 ст. 9), is paid on the 15th. The taxes are those of the
/// month's payroll document (from June 2026 the salary includes indexation, Закон № 1282-XII); for
/// the December of the opening balances they are 12 000 × 18 % / 5 % / 22 %.
fn wages(demo: &mut Demo<'_, '_>) -> Result<()> {
    let bank = demo.r("bank.current")?;
    // The 5th, or the working day before it (ч. 2 ст. 115 КЗпП).
    let (d5, d15) = (demo.day_of(super::WAGES_DAY)?, demo.day(15)?);
    let (employee, net) = employee(demo)?;
    // The story's January takes the December of the opening balances; later months take the
    // previous month's payroll, across the year boundary.
    let (pdfo, levy, esv) = if demo.after_opening()? {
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
            &[(employee, net)],
        )?;
        (
            Amount::from_int(2_160),
            Amount::from_int(600),
            Amount::from_int(2_640),
        )
    } else {
        let prev = demo.prev_period()?;
        let accrual = super::posted_accrual(demo, prev)?;
        super::pay_month(demo, AnyDocRef(accrual), prev, d5, Ref::new(bank))?;
        let doc = super::get_doc(demo, accrual)?;
        let (pdfo, levy) = super::withheld_all(&doc)?;
        (pdfo, levy, super::esv_of(&doc)?)
    };
    let (slack_pdfo, slack_levy) = super::take_slack(demo, d5)?;
    super::owe_withheld(demo, d5, bank, pdfo - slack_pdfo, levy - slack_levy)?;
    if demo.after_opening()? {
        // The ЄСВ of the opening balances (2 640,00) is paid on the 15th, unless a payout of the
        // volume layer pays it earlier.
        return super::owe_esv(demo, d15, bank, None, Amount::ZERO);
    }
    // The ЄСВ on the wages is paid with them (абз. 2 ч. 8 ст. 9 Закону № 2464-VI). With the volume
    // on, only what 651 still holds is paid, because the payouts of the volume layer before the 5th
    // have already paid their share of it (in the studio's full database 651 would otherwise be in
    // debit at most month ends since May 2025).
    if demo.volume().is_on() {
        return super::owe_esv(demo, d5, bank, None, Amount::ZERO);
    }
    let esv_tax = tax(demo, Tax::ESV)?;
    demo.owe(TaxDue::new(d5, bank, esv_tax, esv)?);
    Ok(())
}
