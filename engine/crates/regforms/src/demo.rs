//! The demo accountant files the reports (`engine::demo`): at the end of seeding, the reports of
//! the reporting calendar for seeded periods whose last day has passed get the mark «подано», dated
//! that last day ([`crate::filing::mark`]).
//!
//! Why. The program files nothing itself and gets no receipt, so without the mark the calendar
//! learns that a report is filed only from the receipt «прийнято» in the submissions journal. A
//! demo company keeps its books for months and its accountant has filed what was due, but with an
//! empty journal every report of the closed months would show as «прострочено».
//!
//! The rule: a report of a period that ended in a seeded month, whose last day is before today, is
//! filed on its last day (over the months the calendar can still show: [`LOOKBACK_MONTHS`]). A
//! report whose last day is today or later (of the last seeded month, due in the working month:
//! 1-ПВ, 3-борг by the 7th, the declarations by the 20th) is left to the accountant, and the
//! calendar and the panel show it as it is. A demo database created after a report's last day has
//! it filed.
//!
//! The mark is written directly, not through `regforms.filing.set`: the method dates it with the
//! business date of the call (today) unless told otherwise, and a report due on 20.10 filed «05.12»
//! would be late. A ФОП has its own tax calendar (`fop.calendar`), and the reporting calendar has
//! no line for it, so the sole proprietor template gets no such demo part.

use chrono::NaiveDate;
use engine::demo::{Demo, DemoPart};
use engine::prelude::*;

use crate::calendar::{LineKind, LineState, lines};

/// The templates of a legal entity (`mod-demo`, `templates::TEMPLATES`).
const TEMPLATES: [&str; 4] = [
    "demo_trade",
    "demo_trade_retail",
    "demo_production",
    "demo_it_diia",
];

/// The last part of the month: after its documents and the taxes paid (`cash`, 990).
const ORDER: u32 = 995;

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    for t in TEMPLATES {
        m.demo(DemoPart::month(t, ORDER, "Звіти подано в строк", file_month).multi_year());
    }
}

/// How many months before the current one this part looks: the calendar shows an unfiled report at
/// most 12 months after the month of its last day (`statements.calendar_overdue_months`), and a
/// last day is at most two months after the end of its period (for a year, 28 February or 1 March).
const LOOKBACK_MONTHS: i32 = 14;

/// Runs in the last seeded month (and the one before it, since a cutoff day inside a month leaves
/// that month without its month end). It marks as filed, on its last day, every calendar report
/// that is not yet filed, whose period ended within the last [`LOOKBACK_MONTHS`] months up to the
/// current one and whose last day is before today. This happens once at the end rather than every
/// month: reading the calendar switches the connection to read-only and makes every statement be
/// prepared again (the budgets of `demo_volume::invariants`).
fn file_month(d: &mut Demo<'_, '_>) -> Result<()> {
    let month = d.running_period()?;
    if month.last_day() < Period::of(d.last_date()).prev().first_day() {
        return Ok(());
    }
    let first = month.add_months(-LOOKBACK_MONTHS).first_day();
    let Some(yesterday) = d.ctx.today().pred_opt() else {
        return Ok(());
    };
    if yesterday < first {
        return Ok(());
    }
    let due = reports_due(d, first, month.last_day(), yesterday)?;
    // Reads the journal once for all the reports of the month (`demo_volume` budgets).
    let marks: Vec<crate::filing::Mark<'_>> = due
        .iter()
        .map(|(form, period, day)| crate::filing::Mark {
            org: d.org,
            form,
            period: *period,
            key: None,
            doc: None,
            state: crate::document::DocState::Original,
            filed_on: *day,
            receipt: None,
        })
        .collect();
    crate::filing::mark_all(d.ctx, &marks)?;
    Ok(())
}

/// The organization's unfiled calendar reports for periods ending in `from..=end` and due in
/// `from..=to`: form, period and last day.
fn reports_due(
    d: &Demo<'_, '_>,
    from: NaiveDate,
    end: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<(String, crate::period::ReportPeriod, NaiveDate)>> {
    let read = d.ctx.read();
    Ok(lines(&read, &d.org, from, to)?
        .into_iter()
        .filter(|l| l.kind == LineKind::File && (from..=to).contains(&l.due))
        .filter(|l| (from..=end).contains(&l.period.last_day()))
        .filter(|l| !matches!(l.state, LineState::Filed | LineState::NotFiled))
        .map(|l| (l.form, l.period, l.due))
        .collect())
}
