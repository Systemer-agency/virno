//! The editions of form № 9-ЗЕЗ (квартальна) «Звіт про експорт-імпорт послуг» as data, with the
//! reporting periods they apply to. The edition is chosen by the **reporting quarter**, not by the
//! date of submission: наказ № 132 is repealed from 12.01.2027, the day after the deadline of the
//! report for the IV quarter of 2026, so that report is still on № 132.

use chrono::{Datelike, NaiveDate};
use engine::prelude::*;
use kernel::{Period, period};

use crate::model::norms::STAT_9ZEZ_DUE_DAY;

/// One edition of the form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edition {
    pub code: &'static str,
    /// «наказом Держстату від 23.04.2024 № 132» (as the subtitle reads it: «бланк за …»).
    pub order: &'static str,
    /// The first reporting quarter, given as its last month (`2025-03` is the I quarter of 2025),
    /// like the first period of the form package (`FormPackage::valid_from`).
    pub from: Period,
    /// The last reporting quarter, given as its last month; `None` if the edition has not been
    /// replaced yet.
    pub to: Option<Period>,
    /// Decimal places of the value in thousands (гр. 1): № 132 — «із двома знаками після
    /// коми», № 203 — «з одним десятковим знаком».
    pub decimals: u32,
    /// № 203: гр. А1 (the quarter, only in the report for the IV quarter), гр. 2 (the code of
    /// the main mode of supply), гр. 3 (its share, %), row 1000.
    pub supply_mode: bool,
    /// The numbering of the sections: «1.»–«4.» (№ 132) or «I.»–«IV.» (№ 203).
    pub roman: bool,
}

/// Наказ Держстату від 23.04.2024 № 132: «починаючи зі звіту за І квартал 2025 року» (п. 1);
/// cancelled by наказ № 203 «із 12 січня 2027 року» (п. 7).
pub const EDITION_132: Edition = Edition {
    code: "9ZEZ_132",
    order: "наказом Держстату від 23.04.2024 № 132",
    from: period!(2025, 3),
    to: Some(period!(2026, 12)),
    decimals: 2,
    supply_mode: false,
    roman: false,
};

/// Наказ Держстату від 13.08.2026 № 203: «починаючи зі звіту за І квартал 2027 року» (п. 1).
pub const EDITION_203: Edition = Edition {
    code: "9ZEZ_203",
    order: "наказом Держстату від 13.08.2026 № 203",
    from: period!(2027, 3),
    to: None,
    decimals: 1,
    supply_mode: true,
    roman: true,
};

/// The editions in the order they apply.
pub const EDITIONS: &[Edition] = &[EDITION_132, EDITION_203];

/// The report edition for a quarter; `None` before the I quarter of 2025 (the form of наказ № 106
/// is not built) and for a quarter outside 1–4 (the report checks this earlier).
pub fn edition_for(year: i32, quarter: u32) -> Option<&'static Edition> {
    let last = Period::new(year, quarter.checked_mul(3)?).ok()?;
    EDITIONS
        .iter()
        .find(|e| last >= e.from && e.to.is_none_or(|to| last <= to))
}

/// The first and the last day of a quarter.
pub fn quarter_range(year: i32, quarter: u32) -> Option<(NaiveDate, NaiveDate)> {
    let first = NaiveDate::from_ymd_opt(year, (quarter - 1) * 3 + 1, 1)?;
    let next = if quarter == 4 {
        NaiveDate::from_ymd_opt(year + 1, 1, 1)?
    } else {
        NaiveDate::from_ymd_opt(year, quarter * 3 + 1, 1)?
    };
    Some((first, next.pred_opt()?))
}

/// The deadline «не пізніше 10-го числа місяця, наступного за звітним періодом» (бланк, обидві
/// редакції): the norm [`STAT_9ZEZ_DUE_DAY`] in force on the last day of the quarter. A Saturday or
/// a Sunday moves it to Monday ([`due_on`]).
pub fn deadline<C: PostingReads + ?Sized>(
    ctx: &C,
    year: i32,
    quarter: u32,
) -> Result<Option<NaiveDate>> {
    let Some((_, last)) = quarter_range(year, quarter) else {
        return Ok(None);
    };
    // Before the I quarter of 2025 the form chekchek builds was not in force
    // (`STAT_9ZEZ_BEFORE_2025`), so there is no deadline.
    let Some(day) = STAT_9ZEZ_DUE_DAY.on(ctx, last)? else {
        return Ok(None);
    };
    Ok(due_on(
        &engine::calendar::NormCalendar::load(ctx)?,
        year,
        quarter,
        day,
    ))
}

/// The day `day` of the month after the quarter, moved off a day off to the next working day of the
/// core calendar `cal`. Under martial law a Saturday or a Sunday moves to Monday, as the Держстат
/// calendars do it (2026: 12.01, 10.04, 10.07, 12.10; the draft for 2027: 11.01, 12.04, 12.07,
/// 11.10). This is the core rule for Держстат forms, also used in the submission journal
/// ([`engine::calendar::NormCalendar::stat_form_due`]).
pub fn due_on(
    cal: &engine::calendar::NormCalendar,
    year: i32,
    quarter: u32,
    day: u32,
) -> Option<NaiveDate> {
    let (_, last) = quarter_range(year, quarter)?;
    let next = last.succ_opt()?;
    let nominal = NaiveDate::from_ymd_opt(next.year(), next.month(), day)?;
    Some(cal.stat_form_due(nominal, "", None).0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn the_edition_by_the_reporting_quarter() {
        assert_eq!(edition_for(2024, 4), None);
        assert_eq!(edition_for(2025, 1), Some(&EDITION_132));
        // The report for the IV quarter of 2026 is submitted by 11.01.2027, so it is still on
        // № 132.
        assert_eq!(edition_for(2026, 4), Some(&EDITION_132));
        assert_eq!(edition_for(2027, 1), Some(&EDITION_203));
        assert_eq!(edition_for(2030, 3), Some(&EDITION_203));
    }

    // Checks against the Держстат calendar for 2026 and the draft for 2027; the day from the form
    // is the version of `trade.stat_9zez_due_day`.
    #[test]
    fn the_deadlines_match_the_calendars() {
        assert_eq!(
            due_on(&engine::calendar::NormCalendar::builtin(), 2025, 4, 10),
            Some(d(2026, 1, 12))
        );
        assert_eq!(
            due_on(&engine::calendar::NormCalendar::builtin(), 2026, 1, 10),
            Some(d(2026, 4, 10))
        );
        assert_eq!(
            due_on(&engine::calendar::NormCalendar::builtin(), 2026, 2, 10),
            Some(d(2026, 7, 10))
        );
        assert_eq!(
            due_on(&engine::calendar::NormCalendar::builtin(), 2026, 3, 10),
            Some(d(2026, 10, 12))
        );
        assert_eq!(
            due_on(&engine::calendar::NormCalendar::builtin(), 2026, 4, 10),
            Some(d(2027, 1, 11))
        );
        assert_eq!(
            due_on(&engine::calendar::NormCalendar::builtin(), 2027, 1, 10),
            Some(d(2027, 4, 12))
        );
        assert_eq!(
            due_on(&engine::calendar::NormCalendar::builtin(), 2027, 2, 10),
            Some(d(2027, 7, 12))
        );
        assert_eq!(
            due_on(&engine::calendar::NormCalendar::builtin(), 2027, 3, 10),
            Some(d(2027, 10, 11))
        );
    }

    #[test]
    fn quarter_ranges() {
        assert_eq!(
            quarter_range(2026, 4),
            Some((d(2026, 10, 1), d(2026, 12, 31)))
        );
        assert_eq!(
            quarter_range(2027, 1),
            Some((d(2027, 1, 1), d(2027, 3, 31)))
        );
    }
}
