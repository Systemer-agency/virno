//! The last day of the probation, counting the days the employee did not work (ч. 3 ст. 27 КЗпП:
//! «До строку випробування не зараховуються дні, коли працівник фактично не працював, незалежно від
//! причини»). This is the only place that computes it, for the control of the terms
//! (`hr.contract_control`), the card of the employee, the diagnostics of the closing and the
//! indicator of «Кадри». The order «Прийняття на роботу» keeps the date it states (start + N
//! months, the corresponding day, ч. 3 ст. 241-1); the absences after the order move the end.
//!
//! The rule (КЗпП ред. від 04.11.2026):
//!
//! * the end of the order plus the **calendar** days of the absences that fall within the
//!   probation, including the days off inside an absence: the term in months runs by the calendar,
//!   and the days of ст. 241-1 and of the vacations (ст. 5 Закону «Про відпустки») are calendar
//!   ones **(unverified)**. The norm says «дні», and no explanation by any body names calendar or
//!   working days (Держпраці, Південно-Східне управління, 11.01.2024, retold: «на кількість днів
//!   перебування на лікарняному», without «календарних»; the press says calendar ones);
//! * every absence the program knows from the posted documents extends it: the vacations of every
//!   kind, the temporary disability, the maternity and child care leaves, the suspension of the
//!   contract, the military service (with an open end, the probation waits for the return), the
//!   days paid by the average for the state or public duties, the medical examination, the donor
//!   days. A **business trip does not** (the employee works: «оплата праці за виконану роботу»,
//!   ч. 5 ст. 121 КЗпП), and neither does a training with leave from production (ст. 122 КЗпП)
//!   **(unverified)**: by the letter of ч. 3 ст. 27 a training should rather extend it, since the
//!   employee does not do the work that the probation checks (ч. 1 ст. 26); the earlier end is
//!   safer for a dismissal under ч. 2 ст. 28, so it stays for now;
//! * an absence within the extended tail extends it too (a fixed point): the absences are merged
//!   where they overlap or touch, and taken in order while one starts no later than the end
//!   reached;
//! * no move off a day off (as for the term of the order) and no cap of ст. 27: the days not
//!   counted are not part of the term.
//!
//! Truancy, idle time and the other codes of the timesheet are not read (a limitation stated in the
//! help).

use chrono::NaiveDate;
use engine::prelude::*;
use engine::typed::TypedRow;

use crate::hr::documents::business_trip::BUSINESS_TRIP;
use crate::hr::queries::employment::{Absence, AbsenceKind, Absences, doc_types};
use crate::payroll::{AveragePaymentHeader, AverageReason};

/// The absence is a day the employee «фактично не працював».
fn not_worked(ctx: &ReadCtx<'_>, a: &Absence) -> Result<bool> {
    if a.kind != AbsenceKind::AveragePaid {
        return Ok(true);
    }
    let d = ctx.document(&a.doc)?;
    Ok(match d.doc_type.as_str() {
        BUSINESS_TRIP => false,
        // A business trip is work (ч. 5 ст. 121 КЗпП), so it does not extend the probation. For now
        // a training does not extend it either (unverified: by the letter of ч. 3 ст. 27 it rather
        // extends the probation).
        doc_types::AVERAGE_PAYMENT => !matches!(
            d.header.read_req(AveragePaymentHeader::F.reason)?,
            AverageReason::BusinessTrip | AverageReason::Training
        ),
        _ => true,
    })
}

/// The end of the probation of `employee`, whose employment started on `start` and whose order ends
/// the probation on `order_end`, moved by the calendar days of the absences within it, and those
/// days. With no start (the employment has not begun on the day asked) there are no days to leave
/// out yet, so the result is the end of the order.
pub fn probation_end(
    ctx: &ReadCtx<'_>,
    absences: &Absences,
    employee: &Id,
    start: Option<NaiveDate>,
    order_end: NaiveDate,
) -> Result<(NaiveDate, i64)> {
    let Some(start) = start else {
        return Ok((order_end, 0));
    };
    let mut spans: Vec<(NaiveDate, NaiveDate)> = Vec::new();
    for a in absences.of(employee) {
        if a.to < start || !not_worked(ctx, a)? {
            continue;
        }
        spans.push((a.from.max(start), a.to));
    }
    Ok(extend(order_end, spans))
}

/// `order_end` moved by the calendar days of `spans` within the term: the spans are merged where
/// they overlap or touch (a day counts once) and taken in order while one starts no later than the
/// end reached (the fixed point: an absence in the extended tail extends it too).
fn extend(order_end: NaiveDate, mut spans: Vec<(NaiveDate, NaiveDate)>) -> (NaiveDate, i64) {
    spans.sort();
    let mut merged: Vec<(NaiveDate, NaiveDate)> = Vec::new();
    for (from, to) in spans {
        match merged.last_mut() {
            // saturate: the last representable date has no next day, and nothing comes after it
            Some(last) if from <= last.1.succ_opt().unwrap_or(last.1) => {
                last.1 = last.1.max(to);
            }
            _ => merged.push((from, to)),
        }
    }
    let mut end = order_end;
    let mut days = 0i64;
    for (from, to) in merged {
        // An absence after the end reached is after the probation (ч. 1 ст. 28 КЗпП).
        if from > end {
            break;
        }
        let n = (to - from).num_days() + 1;
        days += n;
        end = kernel::dates::add_days(end, n);
    }
    (end, days)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn shift(order_end: &str, spans: &[(&str, &str)]) -> NaiveDate {
        extend(
            d(order_end),
            spans.iter().map(|(f, t)| (d(f), d(t))).collect(),
        )
        .0
    }

    #[test]
    fn the_worked_example() {
        // 02.03.2026 + 3 months = 02.06.2026; sick leave 16–20.03 (5), unpaid 27–29.05 (3) →
        // 02.06 + 8 = 10.06.2026; a vacation 08–09.06 in the tail → 12.06.2026.
        assert_eq!(
            shift(
                "2026-06-02",
                &[("2026-03-16", "2026-03-20"), ("2026-05-27", "2026-05-29")]
            ),
            d("2026-06-10")
        );
        assert_eq!(
            shift(
                "2026-06-02",
                &[
                    ("2026-03-16", "2026-03-20"),
                    ("2026-05-27", "2026-05-29"),
                    ("2026-06-08", "2026-06-09")
                ]
            ),
            d("2026-06-12")
        );
        // An absence starting the day after the end is after the probation.
        assert_eq!(
            shift("2026-06-02", &[("2026-06-03", "2026-06-05")]),
            d("2026-06-02")
        );
        // A sick leave inside a vacation counts once: 10–19.03 and 15–22.03 → 13 days.
        assert_eq!(
            shift(
                "2026-06-02",
                &[("2026-03-15", "2026-03-22"), ("2026-03-10", "2026-03-19")]
            ),
            d("2026-06-15")
        );
        // Touching spans merge: 10–12.03 and 13–14.03 → 5 days.
        assert_eq!(
            shift(
                "2026-06-02",
                &[("2026-03-10", "2026-03-12"), ("2026-03-13", "2026-03-14")]
            ),
            d("2026-06-07")
        );
    }
}
