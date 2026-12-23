//! The deadlines of a single tax payer: the norms of the core applied through the production
//! calendar ([`engine::calendar::NormCalendar`]): the days of filing and payment (пп. 49.18.2,
//! 49.18.3, п. 57.1 ПКУ), the advance day of groups 1–2 (п. 295.1) and the day of the ЄСВ for
//! himself (ч. 8 ст. 9 Закону № 2464-VI). The advance day of the general system's ПДФО (п. 177.5.1)
//! is the module's norm `fop.general_advance_day`.

use chrono::Datelike;
use engine::calendar::{FilingPeriod, NormCalendar};
use engine::prelude::*;
use kernel::Year;

/// A year of a book from an integer in the input, a report or a document (the `year` of a
/// declaration): 1–9999 ([`Year`]). Anything else is the error `message` of the field, never a date
/// beyond the calendar (which would panic: an accounting scenario).
pub fn year_field(value: i64, field: &str, message: &str) -> Result<Year> {
    let year = i32::try_from(value).map_err(|_| Error::field(field, message))?;
    Year::new(year).map_err(|_| Error::field(field, message))
}

/// [`year_field`] for a field that may be blank; a blank one is the same error of the field.
pub fn year_of_field(value: Option<i64>, field: &str, message: &str) -> Result<Year> {
    year_field(
        value.ok_or_else(|| Error::field(field, message))?,
        field,
        message,
    )
}

/// 1 January of a year: the start of the cumulative periods of the single tax.
pub fn jan1(year: Year) -> Date {
    year.first_day()
}

/// The deadlines of a declaration and of the payment of its tax, by the single rule of the core
/// ([`NormCalendar::filing_deadlines`]): the 40th (60th) day (пп. 49.18.2, 49.18.3 ПКУ); a filing
/// day that falls on a day off is moved (п. 49.20); payment is within the days of п. 57.1 (п. 295.3
/// ПКУ), and that day is itself moved off a day off while абз. 13 п. 57.1 is in force. The policy
/// option `tax.paymentDueFromMovedDeadline` sets the day from which the days of payment count: (а)
/// from the unmoved day, as the DPS calendar counts (the default); (б) from the moved one.
pub type DeclarationDeadlines = engine::calendar::FilingDeadlines;
pub use engine::calendar::PaymentCount;

/// A quarterly declaration (40 days, пп. 49.18.2 ПКУ): F0103309 and the declaration of a legal
/// entity.
pub fn quarterly(
    cal: &NormCalendar,
    period_end: Date,
    count: PaymentCount,
) -> Result<DeclarationDeadlines> {
    cal.declaration_deadlines(FilingPeriod::Quarter, period_end, count)
}

/// The annual declaration of groups 1–2 (60 days, пп. 49.18.3 ПКУ), F0103407. These groups pay the
/// tax monthly in advance, so `pay` is the deadline of the tax of 15 % only.
pub fn annual(cal: &NormCalendar, year: Year, count: PaymentCount) -> Result<DeclarationDeadlines> {
    cal.declaration_deadlines(FilingPeriod::Year, year.last_day(), count)
}

/// Single tax and military levy of groups 1–2: in advance not later than the day of the norm
/// `single_tax_advance_day` of the current month (п. 295.1 ПКУ), not moved off days off.
pub fn monthly_advance(cal: &NormCalendar, period: Period) -> Result<Date> {
    cal.single_tax_advance(period)
}

/// The ЄСВ за себе for a quarter is due «до 20 числа» of the month following the quarter, that is,
/// no later than the 19th (ч. 8 ст. 9 Закону № 2464-VI, the norm `esv_self_quarter_day`); a day off
/// moves it to the next working day. Before 13.10.2012 the law had no quarterly term (the norm is
/// not in force): the error is [`engine::norms::keys::ESV_SELF_QUARTER_BEFORE`].
pub fn esv_quarter(cal: &NormCalendar, quarter_end: Period) -> Result<Date> {
    esv_due(cal, quarter_end.next())
}

/// The last day of the ЄСВ for himself due in `month` ([`NormCalendar::esv_self_due`]); if the law
/// of that date had no quarterly term, the error of [`esv_quarter`].
pub fn esv_due(cal: &NormCalendar, month: Period) -> Result<Date> {
    cal.esv_self_due(month)?
        .ok_or_else(|| Error::business(engine::norms::keys::ESV_SELF_QUARTER_BEFORE))
}

/// The advance of ПДФО and ВЗ of a FOP on the general system for quarters I–III: «до 20 числа
/// місяця, наступного за кожним календарним кварталом» (п. 177.5.1 ПКУ, the norm
/// `fop.general_advance_day` read on the first day of that month), so no later than the day before;
/// a day off moves it to the next working day.
pub fn general_advance(cal: &NormCalendar, advance_day: u32, quarter_end: Period) -> Result<Date> {
    let month = quarter_end.next();
    let first = month.first_day();
    let until = Date::from_ymd_opt(first.year(), first.month(), advance_day).ok_or_else(|| {
        Error::internal(format!(
            "норма «Авансові внески ПДФО ФОП на загальній системі»: числа {advance_day} немає в місяці {}",
            month.label_ua()
        ))
    })?;
    Ok(cal.next_working_day(kernel::dates::prev_day(until)))
}

/// The annual declaration of property status and income is due until 1 May (пп. 49.18.4 ПКУ), that
/// is, no later than 30 April; payment is within the days of п. 57.1 after the deadline (п. 179.7,
/// п. 177.5.3 ПКУ).
pub fn general_annual(
    cal: &NormCalendar,
    year: Year,
    count: PaymentCount,
) -> Result<DeclarationDeadlines> {
    // 30 April of the next year: the last day of the 16th month from January of `year`
    let deadline = year.first_period().add_months(12 + 3).last_day();
    cal.filing_deadlines(deadline, count)
}

/// The first day of the quarter after a date: transition after the limit was exceeded
/// (п. 298.2.3 ПКУ: from the first day of the month after the quarter of the excess).
pub fn next_quarter_start(d: Date) -> Date {
    Period::of(d).next_quarter_start().first_day()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Date {
        Date::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn esv_deadlines_of_fop_md_9_4() {
        let cal = NormCalendar::builtin();
        let p = |y, m| Period::new(y, m).unwrap();
        assert_eq!(esv_quarter(&cal, p(2026, 3)).unwrap(), d("2026-04-20")); // 19.04 — неділя
        assert_eq!(esv_quarter(&cal, p(2026, 6)).unwrap(), d("2026-07-20")); // 19.07 — неділя
        assert_eq!(esv_quarter(&cal, p(2026, 9)).unwrap(), d("2026-10-19"));
        assert_eq!(esv_quarter(&cal, p(2026, 12)).unwrap(), d("2027-01-19"));
        assert_eq!(monthly_advance(&cal, p(2026, 1)).unwrap(), d("2026-01-20"));
        assert_eq!(
            general_advance(&cal, 20, p(2026, 3)).unwrap(),
            d("2026-04-20")
        );
        assert_eq!(next_quarter_start(d("2026-11-15")), d("2027-01-01"));
        assert_eq!(next_quarter_start(d("2026-02-01")), d("2026-04-01"));
    }
}
