//! Formatting of values for print forms: amounts `1 234,50`, quantities with up to 3 decimals and
//! no trailing zeros, dates `15.03.2026` or `15 березня 2026 р.`, months. The name under a
//! signature is [`kernel::SignatoryName`].
//!
//! Thousands are separated with a plain space. `lib.typ` keeps numbers on one line: numeric cells
//! of tables are boxed, and in running text `form` binds the groups of a number, the currency after
//! it («40 600,00 грн») and a long date with «р.» («31 грудня 2024 р.») with no-break spaces.

use chrono::{Datelike, NaiveDate};
use kernel::{Amount, CurAmount, Decimal, Month, Period, Price, Qty, Rate};

/// Months in the genitive case («15 березня»).
const MONTHS_GENITIVE: [&str; 12] = [
    "січня",
    "лютого",
    "березня",
    "квітня",
    "травня",
    "червня",
    "липня",
    "серпня",
    "вересня",
    "жовтня",
    "листопада",
    "грудня",
];

/// Months in the nominative case («березень 2026 р.»).
const MONTHS_NOMINATIVE: [&str; 12] = [
    "січень",
    "лютий",
    "березень",
    "квітень",
    "травень",
    "червень",
    "липень",
    "серпень",
    "вересень",
    "жовтень",
    "листопад",
    "грудень",
];

/// Groups the digits of an unsigned integer string by three with spaces: `1234567` → `1 234 567`.
fn group_thousands(digits: &str) -> String {
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (len - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// Formats a decimal with spaces between thousands, a decimal comma, and at least `min_scale` and
/// at most `max_scale` decimals: the value is rounded to `max_scale`, half away from zero, and
/// trailing zeros beyond `min_scale` are dropped.
pub fn decimal(value: Decimal, min_scale: u32, max_scale: u32) -> String {
    let mut v = value.round_dp_with_strategy(max_scale, kernel::ROUNDING);
    v = v.normalize();
    if v.scale() < min_scale {
        v.rescale(min_scale);
    }
    let negative = v.is_sign_negative() && !v.is_zero();
    let text = v.abs().to_string();
    let (int, frac) = match text.split_once('.') {
        Some((i, f)) => (i.to_string(), Some(f.to_string())),
        None => (text, None),
    };
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    out.push_str(&group_thousands(&int));
    if let Some(f) = frac {
        out.push(',');
        out.push_str(&f);
    }
    out
}

/// Adapts a label for use inside a sentence: lowercases the first letter and keeps the rest («В
/// межах України» → «в межах України», «Головний бухгалтер» → «головний бухгалтер»); an
/// abbreviation in capitals stays as it is («ПДВ»). `to_lowercase` of the whole label would also
/// lowercase the proper names in it (a business trip order would read «в межах україни»).
pub fn in_sentence(label: &str) -> String {
    let mut chars = label.chars();
    match (chars.next(), chars.next()) {
        (Some(first), Some(second)) if !second.is_uppercase() => first
            .to_lowercase()
            .chain(std::iter::once(second))
            .chain(chars)
            .collect(),
        (Some(first), None) => first.to_lowercase().collect(),
        _ => label.to_string(),
    }
}

/// Amount `1 234,50` (always two decimals; `-1 234,50` for negative amounts).
pub fn amount(value: Amount) -> String {
    decimal(value.decimal(), 2, 2)
}

/// An amount with its currency code: `1 250,50 USD`. Hryvnias get the code too (`1 250,50 UAH`),
/// for columns of amounts in several currencies; a total in hryvnias only uses [`amount`] under a
/// label with «грн».
pub fn cur_amount(value: CurAmount) -> String {
    format!("{} {}", amount(value.amount()), value.currency())
}

/// Amount the English way `1,234.50`, for the English text of a form ([`kernel::number_en`]).
pub fn amount_en(value: Amount) -> String {
    kernel::number_en(&amount(value))
}

/// Quantity the English way `1,200.125`.
pub fn qty_en(value: Qty) -> String {
    kernel::number_en(&qty(value))
}

/// Price the English way `1,200.5`.
pub fn price_en(value: Price) -> String {
    kernel::number_en(&price(value))
}

/// Amount, or an empty string for zero (blank cells of tables and reports).
pub fn amount_or_blank(value: Amount) -> String {
    if value.is_zero() {
        String::new()
    } else {
        amount(value)
    }
}

/// Quantity with up to 3 decimals and no trailing zeros: `2`, `1,5`, `1 200,125`.
pub fn qty(value: Qty) -> String {
    decimal(value.decimal(), 0, 3)
}

/// Quantity, or an empty string for zero.
pub fn qty_or_blank(value: Qty) -> String {
    if value.is_zero() {
        String::new()
    } else {
        qty(value)
    }
}

/// Price with 2 to 4 decimals: `10,25`, `10,1234`, `1 200,00`.
pub fn price(value: Price) -> String {
    decimal(value.decimal(), 2, 4)
}

/// Exchange rate with at least 4 decimals and all the significant ones: `41,2500`, `0,0017576`.
pub fn rate(value: Rate) -> String {
    decimal(value.decimal(), Rate::MIN_SHOWN, Rate::SCALE)
}

/// Integer with thousands separated: `12 345`.
pub fn int(value: i64) -> String {
    decimal(Decimal::from(value), 0, 0)
}

/// Date `15.03.2026`.
pub fn date(value: NaiveDate) -> String {
    kernel::format_date_ua(value)
}

/// Date for titles: `15 березня 2026 р.`.
pub fn date_long(value: NaiveDate) -> String {
    format!(
        "{} {} {} р.",
        value.day(),
        month_genitive(value.month()),
        value.year()
    )
}

/// The month `month`, a number below 1 taken as January and above 12 as December.
fn clamped_month(month: u32) -> Month {
    // The first month not before `month`; none after December.
    Month::all()
        .find(|m| m.get() >= month)
        // saturate: a month after December counts as December, as the function documents
        .unwrap_or(Month::DECEMBER)
}

/// Month name in the genitive case (1 → `січня`).
pub fn month_genitive(month: u32) -> &'static str {
    MONTHS_GENITIVE[usize::from(clamped_month(month).index0())]
}

/// Month name in the nominative case (1 → `січень`).
pub fn month_name(month: u32) -> &'static str {
    MONTHS_NOMINATIVE[usize::from(clamped_month(month).index0())]
}

/// Month `березень 2026 р.`.
pub fn period(value: Period) -> String {
    let first = value.first_day();
    format!("{} {} р.", month_name(first.month()), first.year())
}

/// Range of dates: `01.01.2026 – 31.03.2026`, a single date when both are equal.
pub fn date_range(from: NaiveDate, to: NaiveDate) -> String {
    if from == to {
        date(from)
    } else {
        format!("{} – {}", date(from), date(to))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    /// Amounts in messages (`engine::format`, over `kernel::format_amount_ua`) must read the same
    /// as on the print forms, because modules format their diagnostics with the core function, not
    /// with this one.
    #[test]
    fn messages_and_print_forms_format_amounts_alike() {
        for s in [
            "0",
            "0.01",
            "-0.01",
            "7",
            "-54300.5",
            "1234567.89",
            "-1000000",
        ] {
            assert_eq!(amount(a(s)), engine::format::amount(a(s)), "{s}");
            assert_eq!(format!("{} грн", amount(a(s))), engine::format::money(a(s)));
        }
        assert_eq!(amount(-Amount::ZERO), engine::format::amount(-Amount::ZERO));
    }

    #[test]
    fn amounts_have_spaces_between_thousands_and_a_comma() {
        assert_eq!(amount(a("1234.5")), "1 234,50");
        assert_eq!(amount(a("0")), "0,00");
        assert_eq!(amount(a("12")), "12,00");
        assert_eq!(amount(a("999")), "999,00");
        assert_eq!(amount(a("1000")), "1 000,00");
        assert_eq!(amount(a("1234567.89")), "1 234 567,89");
        assert_eq!(amount(a("-1234.5")), "-1 234,50");
        assert_eq!(amount(a("-0.01")), "-0,01");
        assert_eq!(amount_or_blank(Amount::ZERO), "");
        assert_eq!(amount_or_blank(a("5")), "5,00");
        let usd = CurAmount::new(a("1250.5"), kernel::Currency::USD);
        assert_eq!(cur_amount(usd), "1 250,50 USD");
        assert_eq!(cur_amount(usd), usd.format_ua());
        assert_eq!(cur_amount(CurAmount::uah(a("-3"))), "-3,00 UAH");
    }

    #[test]
    fn quantities_drop_trailing_zeros() {
        let q = |s: &str| -> Qty { s.parse().unwrap() };
        assert_eq!(qty(q("2")), "2");
        assert_eq!(qty(q("1.5")), "1,5");
        assert_eq!(qty(q("0.125")), "0,125");
        assert_eq!(qty(q("1200.100")), "1 200,1");
        assert_eq!(qty(q("-3")), "-3");
        assert_eq!(qty_or_blank(Qty::ZERO), "");
    }

    #[test]
    fn prices_rates_and_ints() {
        let p = |s: &str| -> Price { s.parse().unwrap() };
        assert_eq!(price(p("10.25")), "10,25");
        assert_eq!(price(p("10.1234")), "10,1234");
        assert_eq!(price(p("1200")), "1 200,00");
        assert_eq!(price(p("0.5")), "0,50");
        let r: Rate = "41.25".parse().unwrap();
        assert_eq!(rate(r), "41,2500");
        // A rate of the NBU with more decimals prints in full: the amount of the document was
        // computed with it.
        assert_eq!(rate("0.0017576".parse().unwrap()), "0,0017576");
        assert_eq!(rate("0.28855".parse().unwrap()), "0,28855");
        assert_eq!(int(12345), "12 345");
        assert_eq!(int(-7), "-7");
        // Rounding half away from zero at the maximum scale.
        assert_eq!(decimal(Decimal::new(12345, 3), 0, 2), "12,35");
        assert_eq!(decimal(Decimal::new(-12345, 3), 0, 2), "-12,35");
    }

    #[test]
    fn dates_and_months() {
        let d = NaiveDate::from_ymd_opt(2026, 3, 5).unwrap();
        assert_eq!(date(d), "05.03.2026");
        assert_eq!(date_long(d), "5 березня 2026 р.");
        assert_eq!(
            date_long(NaiveDate::from_ymd_opt(2025, 12, 31).unwrap()),
            "31 грудня 2025 р."
        );
        assert_eq!(month_genitive(1), "січня");
        assert_eq!(month_genitive(11), "листопада");
        assert_eq!(month_name(2), "лютий");
        // A number outside 1–12 counts as the nearest month.
        assert_eq!(month_genitive(0), "січня");
        assert_eq!(month_name(13), "грудень");
        assert_eq!(period("2026-03".parse().unwrap()), "березень 2026 р.");
        assert_eq!(
            date_range(d, NaiveDate::from_ymd_opt(2026, 3, 31).unwrap()),
            "05.03.2026 – 31.03.2026"
        );
        assert_eq!(date_range(d, d), "05.03.2026");
    }
}
