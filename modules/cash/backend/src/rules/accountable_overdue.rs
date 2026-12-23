//! `cash.accountable_overdue_is_income` (template Т6 `CoverageByDeadline`): an advance to an
//! accountable person that no advance report or return covers by its deadline is the person's
//! income (пп. 164.2.11 ПКУ), which payroll taxes with ПДФО and the military levy.
//!
//! **Basis.**
//! * ПКУ пп. 170.9.3, 170.9.4 (ред. Закону № 2888-IX від 12.01.2023, in force from 01.04.2023): the
//!   expenses are confirmed, the report is filed and the money spent in excess is returned «до
//!   закінчення місяця, наступного за місяцем, у якому платник податку: а) завершує таке
//!   відрядження; б) завершує виконання окремої цивільно-правової дії» (parameter
//!   [`REPORT_MONTHS`]). Before 01.04.2023 it was пп. 170.9.2 in the redaction of Закон № 71-VIII:
//!   «до закінчення п'ятого банківського дня, що настає за днем, у якому платник податку завершує
//!   таке відрядження або звітує за виконання окремої цивільно-правової дії» (parameter
//!   [`REPORT_BANKING_DAYS`], ended on 31.03.2023). In the same redaction, пп. 170.9.3 «а» covered
//!   cash received with a payment card on a trip («до закінчення третього банківського дня після
//!   завершення відрядження»), and «б» a trip paid with a card without cash, where the employer
//!   «може його продовжити до 20 банківських днів» (the report fields `cashFromCard`,
//!   `deadlineExtendedDays`; norms `cash.accountable_report_card_*`). The term in force on the day
//!   the trip or the action ends applies. The program does not know the longer term that applies
//!   when the bank debits a payment card later (пп. 170.9.3 абз. 2);
//! * ПКУ пп. 164.2.11: «сума надміру витрачених коштів … не повернутих у встановлені законодавством
//!   строки» is part of the taxable income (not an additional benefit of пп. 164.2.17); the
//!   military levy is п. 16¹ підрозд. 10 розд. XX; the month of the income is unverified;
//! * Положення НБУ № 148 розд. II п. 19: cash is advanced for the economic needs for at most 2
//!   working days (parameter [`ISSUE_DAYS`]); this gives the day the action ends when the advance
//!   is not for a trip (unverified).
//!
//! **What is judged.** What reduces a person's debt (advance reports, returns) covers that person's
//! advances, the oldest first. The advances are the `+` movements of the register `accountable`,
//! except the opening balances, whose date of issue is unknown. The action ends at the end of the
//! trip (`tripTo`) if the first document that covers the advance is a trip report, otherwise on the
//! 2nd working day counting the day of the advance. The deadline is the last day of the month after
//! the month of that end (before 01.04.2023, the 5th banking day after it; banking days are the
//! working days of the core's calendar, unverified). An advance is reported when the day after its
//! deadline is in the area of the check (the closing of the month of that day, so the income is
//! reported once); payroll has to tax the uncovered part. This is a warning (`Cl·Warn`) of the
//! closing step `cash.control`; whether payroll accrued the income is not checked (there is no
//! payroll port yet).
//!
//! The advances, their deadlines and covers come from [`crate::queries::advance_deadlines`], the
//! same for the rule, the port of the deadlines and the indicator. The rule reads the deadline
//! norms through the check: a day without a term is the finding «норму … на … не задано» about the
//! document of the advance, and the other advances are still judged.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use chrono::{Days, NaiveDate};
use engine::invariants::{
    Area, CheckCtx, CoverageByDeadline, Deadline, Event, ReportFrom, Uncovered,
};
use engine::norms::NormOn;
use engine::prelude::*;
use engine::{Basis, Cost, Gate, Level, Outcome, RuleMeta};

use super::{NBU148, SINCE};
use crate::documents::{BANK_PAYMENT, BANK_RECEIPT, CASH_EXPENSE, CASH_RECEIPT};
use crate::queries::advance_deadlines::{self, Advance};

/// Code of the rule.
pub const CODE: &str = "cash.accountable_overdue_is_income";

/// The register of the accountable persons (the core, `engine::accountable`).
const ACCOUNTABLE: &str = engine::accountable::REGISTER;

/// An organization's advances with their coverage, computed once per check; a database error is
/// kept as it was, not turned into an internal error with its text.
type Found = Result<Vec<Advance>>;

fn advances(ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<Rc<Found>> {
    let key = format!("{CODE}:{org}:{:?}", area.to);
    let found = ctx.shared_typed(&key, || {
        advance_deadlines::compute(&ctx.read, ctx, org, area.to)
    });
    if let Err(e) = found.as_ref() {
        return Err(e.clone());
    }
    Ok(found)
}

/// What covered each event of the check by its deadline, keyed by the event's key. [`events`] fills
/// it and [`covered`] reads it, because the template calls [`covered`] with the event only.
type Coverage = RefCell<HashMap<String, Decimal>>;

fn coverage(ctx: &CheckCtx<'_>, org: &Id) -> Rc<Coverage> {
    ctx.shared_typed(&format!("{CODE}:{org}:covered"), Coverage::default)
}

/// Returns the advances whose day after the deadline falls in the area; if the area has no start,
/// all of them up to its end.
fn events(ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<Vec<Event>> {
    let found = advances(ctx, org, area)?;
    let Ok(list) = found.as_ref() else {
        return Ok(Vec::new());
    };
    let cover = coverage(ctx, org);
    let mut out = Vec::new();
    for a in list {
        // A day without a term is not judged: the check has recorded the gap about the advance.
        let NormOn::InForce(deadline) = &a.deadline else {
            continue;
        };
        let deadline = *deadline.value();
        // saturate: the last representable day has no next one
        let next = deadline.checked_add_days(Days::new(1)).unwrap_or(deadline);
        if area.from.is_some_and(|f| next < f) || area.to.is_some_and(|t| next > t) {
            continue;
        }
        cover
            .borrow_mut()
            .insert(a.event.key.to_string(), a.covered.decimal());
        out.push(a.event.clone());
    }
    Ok(out)
}

/// What covered the advance by its deadline (computed with the events).
fn covered(ctx: &CheckCtx<'_>, org: &Id, e: &Event, _deadline: NaiveDate) -> Result<Decimal> {
    Ok(coverage(ctx, org)
        .borrow()
        .get(&e.key.to_string())
        .copied()
        // saturate: an organisation without its coverage has none
        .unwrap_or_default())
}

fn message(u: &Uncovered<'_>) -> String {
    format!(
        "{}: не покрито авансовим звітом чи поверненням {} до граничного строку {} — дохід особи (пп. 164.2.11 ПКУ), що оподатковується ПДФО і військовим збором",
        u.event.label,
        engine::format::money(Amount::new(u.missing.decimal())),
        kernel::format_date_ua(u.deadline)
    )
}

fn meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::new(
        "Податковий кодекс України",
        "пп. 170.9.3, 170.9.4, 164.2.11",
    ))
    .also(Basis::verified(
        "Положення НБУ № 148",
        "розд. II п. 19",
        NBU148.0,
        NBU148.1,
        NBU148.2,
    ))
    .area("cash")
    .level(Level::L3)
    .gate(Gate::Close)
    .outcome(Outcome::Warn)
    .since(SINCE)
    .cost(Cost::PerOrgPeriod)
    .registers(&[ACCOUNTABLE])
    .reads_norms(&advance_deadlines::NORMS)
    .legal_paths(&[
        CASH_EXPENSE.code,
        CASH_RECEIPT.code,
        BANK_PAYMENT.code,
        BANK_RECEIPT.code,
        "cash.advance_report",
    ])
}

/// The rule declaration (see the module documentation).
pub const ACCOUNTABLE_OVERDUE_IS_INCOME: CoverageByDeadline = CoverageByDeadline::new(
    CODE,
    "Аванс підзвітній особі покрито звітом чи поверненням у граничний строк, інакше — дохід особи (пп. 164.2.11 ПКУ)",
    "ПКУ пп. 170.9.3, 170.9.4 (ред. Закону № 2888-IX, з 01.04.2023: звіт і повернення надміру витрачених коштів — до закінчення місяця, наступного за місяцем завершення відрядження чи дії під звіт; до 01.04.2023 — до кінця п'ятого банківського дня, пп. 170.9.2; готівка, отримана з платіжної картки, — третього, безготівкові оплати карткою — строк, продовжений роботодавцем до 20 банківських днів, пп. 170.9.3 «а», «б»), пп. 164.2.11 (неповернена в строк сума — дохід платника; місяць доходу — перевірити); Положення НБУ № 148 розд. II п. 19 (готівка під звіт на господарські потреби — до 2 робочих днів)",
    events,
    covered,
    Deadline::Own,
)
.report(ReportFrom::AfterDeadline)
.message(message)
.cause("Підзвітна особа не подала звіт і не повернула залишок авансу до кінця місяця, наступного за місяцем завершення відрядження чи дії під звіт (пп. 170.9.3 ПКУ): неповернена сума — дохід особи (пп. 164.2.11 ПКУ), який оподатковується ПДФО і військовим збором")
.fix("Оформіть авансовий звіт або повернення залишку; неповернену в строк суму нарахуйте в зарплаті як дохід особи (пп. 164.2.11 ПКУ) і утримайте ПДФО та військовий збір")
.meta(meta);
