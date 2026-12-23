//! Advances to accountable persons that have no report on a date. The indicator «Підзвітні суми без
//! звіту» of the «Банк і каса» workplace ([`crate::review`]) and its report
//! `cash.accountable_unreported` ([`crate::reports::accountable_unreported`]) read the same rows
//! through [`unreported`], so the number on the tile is what the report shows on the same day.
//!
//! **Basis**: every advance has the deadline of the closing rule
//! `cash.accountable_overdue_is_income` ([`crate::queries::advance_deadlines::advance_states`]).
//! The report and the return of the money spent in excess are due «до закінчення місяця, наступного
//! за місяцем, у якому платник податку: а) завершує таке відрядження; б) завершує виконання окремої
//! цивільно-правової дії» (ПКУ пп. 170.9.3, 170.9.4). For an advance not for a trip, the action
//! ends when the term of the cash for the economic needs runs out: the last day of that term, the
//! 2nd working day counting the day of the issue (Положення НБУ № 148 розд. II п. 19 пп. 3). What
//! is not covered by the deadline is the person's income (пп. 164.2.11 ПКУ).
//!
//! **Which rows.** An advance with a part not covered by an advance report or a return:
//! * before its deadline: the part not covered yet;
//! * after its deadline, while the month of the first day after the deadline is not closed: the
//!   part not covered by the deadline (the person's income that the closing rule
//!   `cash.accountable_overdue_is_income` reports);
//! * after its deadline, with that month closed: the closing has recorded the rule's finding once
//!   (`ReportFrom::AfterDeadline`), but the advance stays while it is not covered on the date (the
//!   part still owed, the debt on 372), because an uncovered advance is a lasting state, not a past
//!   event like a day over the cash limit. The employer deducts it from the salary by an order «не
//!   пізніше одного місяця з дня закінчення строку, встановленого для повернення авансу» (КЗпП
//!   ст. 127 ч. 2 п. 1), and the person gets no new cash on account until the earlier sums are
//!   reported (Положення НБУ № 148 розд. II п. 19). The row names the month whose closing recorded
//!   it ([`Unreported::recorded`]).
//!
//! The program does not know whether payroll accrued the income.

use engine::prelude::*;

use crate::queries::advance_deadlines::advance_states;

/// An advance without a report on a date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreported {
    pub employee: Id,
    pub document: Option<Id>,
    pub issued: Date,
    pub amount: Amount,
    /// Not covered by an advance report or a return: by the deadline, when it has passed; what is
    /// still owed on the date, once the closing recorded the finding ([`Self::recorded`]).
    pub uncovered: Amount,
    pub deadline: Date,
    /// The deadline has passed, so the uncovered part is the person's income.
    pub overdue: bool,
    /// The month whose closing recorded the rule's finding (the closed month of the first day after
    /// the deadline); `uncovered` is then what is still owed on the date.
    pub recorded: Option<Period>,
}

/// Returns the advances of `org` that have no report on `date` (see the module documentation),
/// sorted by deadline, then by the day of issue. The walk over a person's movements starts at their
/// last zero balance within the closed months ([`advance_states`]).
pub fn unreported(read: &ReadCtx<'_>, org: &Id, date: Date) -> Result<Vec<Unreported>> {
    unreported_with(read, org, date, false)
}

/// [`unreported`] with a walk over every movement from the first one. It serves the check «the walk
/// from the last zero balance = the walk from the start» on a database with volume.
pub fn unreported_from_start(read: &ReadCtx<'_>, org: &Id, date: Date) -> Result<Vec<Unreported>> {
    unreported_with(read, org, date, true)
}

fn unreported_with(
    read: &ReadCtx<'_>,
    org: &Id,
    date: Date,
    from_start: bool,
) -> Result<Vec<Unreported>> {
    let closed: std::collections::BTreeSet<Period> =
        engine::closing::recorded_closed_months(read, org)?
            .into_iter()
            .collect();
    let mut out = Vec::new();
    for a in advance_states(read, org, date, (!from_start).then_some(&closed))? {
        if !a.uncovered.is_positive() {
            continue;
        }
        let overdue = a.deadline < date;
        // The month closing for the first day after the deadline records the rule's finding; the
        // advance stays while it is owed (КЗпП ст. 127, п. 19 Положення № 148).
        let month = Period::of(kernel::dates::next_day(a.deadline));
        let recorded = (overdue && closed.contains(&month)).then_some(month);
        // Once recorded, the amount is what is still owed, never more than the part uncovered by
        // the deadline, because later covers only reduce it.
        let uncovered = match recorded {
            Some(_) => a.outstanding,
            None => a.uncovered,
        };
        if !uncovered.is_positive() {
            continue;
        }
        out.push(Unreported {
            employee: a.employee,
            document: a.document,
            issued: a.issued,
            amount: a.amount,
            uncovered,
            deadline: a.deadline,
            overdue,
            recorded,
        });
    }
    out.sort_by_key(|a| (a.deadline, a.issued));
    Ok(out)
}
