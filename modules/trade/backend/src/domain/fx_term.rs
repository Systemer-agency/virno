//! The limit term of settlements for an export or an import of goods (Закон № 2473-VIII «Про валюту
//! і валютні операції» ст. 13; Постанова Правління НБУ № 18 від 24.02.2022 п. 14-2), without `ctx`:
//! the last day of the term, the days left or overdue and the estimate of the penalty (ст. 13
//! ч. 5). The numbers of the law (the term in days, the penalty per day) are norms of the module
//! (`crate::model::norms`); the day the term is counted from is the variant of the norm
//! `trade.fx_settlement_term_count` ([`TermCount`]).

use chrono::Days;
use engine::calendar::NormCalendar;
use engine::prelude::*;
use kernel::{Exact, Percent, Rounding};

/// How the days of the term are counted from the day of the operation (the customs declaration
/// of an export, the payment of an import advance).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TermCount {
    /// (а) The day of the operation is the first day of the term (ст. 13 ч. 2 «обчислюється з дня
    /// митного оформлення»; Інструкція НБУ № 7 розд. II п. 7 «відлік … з дати оформлення МД»); a
    /// last day that falls on a day off is not moved.
    FromOperationDay,
    /// (б) ЦКУ ст. 253: the term begins on the next day; the last day is not moved.
    FromNextDay,
    /// (в) as (б), the last day that falls on a day off moves to the next working day (ЦКУ
    /// ст. 254 ч. 5).
    FromNextDayWorkday,
}

/// The last day of a term of `days` calendar days for an operation on `start`; `None` if it is
/// beyond the calendar. For (в), days off come from the core's production calendar `cal`.
pub fn deadline(cal: &NormCalendar, start: Date, days: u32, count: TermCount) -> Option<Date> {
    match count {
        TermCount::FromOperationDay => {
            // The day of the operation is the first of the `days`, so this adds (days − 1).
            start.checked_add_days(Days::new(u64::from(days.saturating_sub(1))))
        }
        TermCount::FromNextDay => start.checked_add_days(Days::new(u64::from(days))),
        TermCount::FromNextDayWorkday => start
            .checked_add_days(Days::new(u64::from(days)))
            .map(|d| cal.next_working_day(d)),
    }
}

/// The day of the violation: the first day after the last day of the term (Інструкція НБУ № 7
/// розд. I п. 3 пп. 4). The penalty takes the rate of this day.
pub fn violation_day(deadline: Date) -> Date {
    // saturate: the last day of the calendar has no next day; a term never ends there
    deadline.succ_opt().unwrap_or(deadline)
}

/// The days left on `at` until the last day of the term (0 on the last day and after it).
pub fn days_left(deadline: Date, at: Date) -> i64 {
    (deadline - at).num_days().max(0)
}

/// The days overdue on `at`: from the day after the last day of the term (the day of the violation,
/// Інструкція НБУ № 7 розд. I п. 3 пп. 4) to `at` inclusive; 0 through the last day.
pub fn days_overdue(deadline: Date, at: Date) -> i64 {
    (at - deadline).num_days().max(0)
}

/// Estimates the penalty (ст. 13 ч. 5 Закону № 2473-VIII): `rate` (0,3 %) of the unpaid amount, in
/// hryvnias at the violation day's rate, for each day overdue, with one day's amount rounded to the
/// kopeck; never more than the unpaid amount itself.
pub fn penalty(unpaid_uah: Amount, rate: Percent, days: i64) -> Amount {
    if days <= 0 || !unpaid_uah.is_positive() {
        return Amount::ZERO;
    }
    let per_day = (Exact::from(unpaid_uah) * Exact::new(rate.fraction())).round(Rounding::Kopeck);
    let total = (Exact::from(per_day) * Exact::from(Qty::from_int(days))).round(Rounding::Kopeck);
    total.min(unpaid_uah)
}

/// The term for a good with the code `code` (digits, «1001990000») by the special rows of its
/// direction, `rows` (a row's code as the act writes it, and its days). It takes the row with the
/// longest code that begins the good's code (Постанова НБУ № 67 п. 1-2 – 1-5 name headings of 4
/// digits and subheadings of 6); `None` if there is no row, so the general term applies. A good
/// whose code is shorter than the row's code belongs to the row only when the row adds zeros to it:
/// «1206» is «1206 00» (the subheading «00» is the whole heading), «8504» is not «8504 21».
pub fn special_days<'a>(rows: impl IntoIterator<Item = (&'a str, u32)>, code: &str) -> Option<u32> {
    let digits: String = code.chars().filter(char::is_ascii_digit).collect();
    rows.into_iter()
        .filter_map(|(row, days)| {
            let row: String = row.chars().filter(char::is_ascii_digit).collect();
            let of_row = digits.starts_with(&row)
                || row
                    .strip_prefix(digits.as_str())
                    .is_some_and(|rest| rest.chars().all(|c| c == '0'));
            (!row.is_empty() && !digits.is_empty() && of_row).then_some((row.len(), days))
        })
        .max_by_key(|(len, _)| *len)
        .map(|(_, days)| days)
}

/// The term of an operation with goods of different terms is provisionally the shortest of them
/// (the warning comes no later than the earliest term of its goods); `general` is the term of a
/// good with no special row and of an operation with no known goods.
pub fn operation_days(terms: impl IntoIterator<Item = Option<u32>>, general: u32) -> u32 {
    let shortest = terms
        .into_iter()
        .map(|t| match t {
            Some(days) => days,
            // A good with no special row has the general term.
            None => general,
        })
        .min();
    match shortest {
        Some(days) => days,
        // No goods known (an advance without a code): the general term.
        None => general,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> Date {
        Date::from_ymd_opt(y, m, day).unwrap()
    }

    /// МД 31.03.2026, 180 days — (а) 26.09.2026, (б) 27.09.2026, (в) 28.09.2026.
    #[test]
    fn the_last_day_of_the_term_by_each_count() {
        let cal = NormCalendar::builtin();
        let deadline = |start, days, count| deadline(&cal, start, days, count);
        let start = d(2026, 3, 31);
        assert_eq!(
            deadline(start, 180, TermCount::FromOperationDay),
            Some(d(2026, 9, 26))
        );
        assert_eq!(
            deadline(start, 180, TermCount::FromNextDay),
            Some(d(2026, 9, 27))
        );
        assert_eq!(
            deadline(start, 180, TermCount::FromNextDayWorkday),
            Some(d(2026, 9, 28))
        );
        // МД 04.04.2022 by 365 days — 03.04.2023; 05.04.2022 by 180 — 01.10.2022
        assert_eq!(
            deadline(d(2022, 4, 4), 365, TermCount::FromOperationDay),
            Some(d(2023, 4, 3))
        );
        assert_eq!(
            deadline(d(2022, 4, 5), 180, TermCount::FromOperationDay),
            Some(d(2022, 10, 1))
        );
    }

    /// 10 000 USD × 41,50 = 415 000,00; 0,3 % — 1 245,00 a day; 4 days — 4 980,00,
    /// 11 days — 13 695,00; the cap is the unpaid amount.
    #[test]
    fn the_penalty_and_its_cap() {
        let rate = Percent::new("0.3".parse().unwrap());
        let base = Amount::from_int(415_000);
        assert_eq!(days_overdue(d(2026, 9, 26), d(2026, 9, 30)), 4);
        assert_eq!(days_overdue(d(2026, 9, 26), d(2026, 9, 26)), 0);
        assert_eq!(days_left(d(2026, 9, 26), d(2026, 9, 26)), 0);
        assert_eq!(penalty(base, rate, 4), Amount::from_int(4_980));
        assert_eq!(penalty(base, rate, 11), Amount::from_int(13_695));
        assert_eq!(penalty(base, rate, 0), Amount::ZERO);
        // 300 000,00 × 0,3 % = 900,00 a day; the 334th day reaches the cap
        let b2 = Amount::from_int(300_000);
        assert_eq!(penalty(b2, rate, 334), b2);
    }

    /// Постанова НБУ № 67 п. 1-2: «1206 00» matches 1206 00 99 00 and a card of «1206» (zeros
    /// only), but «8504» does not match «8504 21»; the longest code wins; a good with no row gets
    /// the general term.
    #[test]
    fn the_special_term_of_a_code() {
        let rows = [("1001", 150), ("1206 00", 150), ("84", 1), ("8458", 270)];
        assert_eq!(special_days(rows, "1001990000"), Some(150));
        assert_eq!(special_days(rows, "1206009900"), Some(150));
        assert_eq!(special_days(rows, "1206"), Some(150));
        assert_eq!(special_days([("8504 21", 270)], "8504"), None);
        assert_eq!(special_days([("8504 21", 270)], "850421"), Some(270));
        assert_eq!(special_days(rows, "845811"), Some(270));
        assert_eq!(special_days(rows, "8401"), Some(1));
        assert_eq!(special_days(rows, "0901"), None);
        assert_eq!(operation_days([Some(150), None], 180), 150);
        assert_eq!(operation_days([Some(270), None], 180), 180);
        assert_eq!(operation_days([], 180), 180);
    }
}
