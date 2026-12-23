//! Value types shared by every crate of the accounting engine.
//!
//! * [`Amount`] (scale 2), [`Qty`] (scale 3), [`Price`] (scale 4) and [`Rate`] (scale 4) are
//!   fixed-scale wrappers over [`rust_decimal::Decimal`]. Every constructor rounds with
//!   `MidpointAwayFromZero`, so a value always carries exactly its scale.
//! * [`Id`] is a UUIDv7 identifier (serialized as a lowercase hyphenated string).
//! * [`Period`] is a calendar month (`"YYYY-MM"`), [`Moment`] is the total order of documents
//!   (`date` + monotonically increasing `seq`), [`MomentBound`] is a bound for balance queries.
//!
//! JSON representation: all decimal values are serialized as **strings** with the fixed scale
//! (`"1234.50"`). Deserialization accepts strings (also with a comma as the decimal separator and
//! spaces as thousand separators) and JSON numbers.
//!
//! [`business_time`] provides the business date and time: Europe/Kyiv, regardless of the machine's
//! time zone.
//!
//! [`dates`] provides total operations on dates (the first and last day of a month, quarter or
//! year; steps by days and months) and [`date!`], a constant date checked by the compiler.
//!
//! [`count`] converts lengths, line numbers, page bounds and iterator counts without `as`.
//!
//! [`requisites`] holds the check-digit rules of ЄДРПОУ, РНОКПП and IBAN.
//!
//! [`values`] holds the value objects: identification and address codes ([`Edrpou`], [`Rnokpp`],
//! [`Iban`], [`Mfo`], [`Kved`], [`IpnVat`], [`PostalCode`], [`Katottg`], [`Country`]),
//! [`Currency`], arithmetic with explicit rounding ([`Percent`], [`Exact`], [`Rounding`]), money in
//! a currency ([`CurAmount`], [`FxRate`], [`Valued`]), amounts without and with VAT ([`NetAmount`],
//! [`GrossAmount`]), periods and time ([`Year`], [`Month`], [`TaxPeriod`], [`Days`],
//! [`WorkingDays`], [`Hours`], [`Months`], [`FractionalDays`]), staff numbers ([`StaffUnits`],
//! [`AvgHeadcount`]), form line codes and document numbers ([`FormLine`], [`DocNumber`]), and the
//! composite [`Address`] and [`PersonName`]. Each can only be created valid and implements
//! `Display`, `FromStr` and `serde`, which writes it in its stored form.
//!
//! [`search`] defines how all text searches compare: letter case and the kind of apostrophe do not
//! matter.
//!
//! [`trace`] is arithmetic that records how a number was obtained. The builder [`trace::Calc`] uses
//! the same `Decimal` operations and the same rounding, and produces a [`trace::Trace`]: the
//! formula tree with its operands, their sources and the reasons for each branch. Explanations of
//! calculations are stored in this form.
//!
//! With the `schema` feature the types implement `schemars::JsonSchema` (draft-07 schemas of their
//! canonical JSON form, named `Amount`, `Qty`, `Price`, `Rate`, `Id`, `Period`, `Moment`; `Trace`,
//! `TraceNode`, `TraceValue` … — [`trace::schema`]) for the OpenRPC document of the API.
//!
//! The crate performs no I/O; it only reads the system clock ([`business_time::now`], [`Id::new`]).
//! With the `sql` feature the types implement `rusqlite::ToSql` and `FromSql`: `Amount`, `Qty` and
//! `Rate` are stored as scaled `INTEGER`s (kopecks, ×1000, ×10000), `Price` as `TEXT`, `Id` and
//! `Period` as `TEXT`.
#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic)]
// Two bool parameters or more than three bool fields name a closed enum; an
// exception is `#[expect(clippy::…, reason = "…")]` on the item (xtask rule `clippy-bools`).
#![deny(clippy::fn_params_excessive_bools, clippy::struct_excessive_bools)]
#![cfg_attr(
    test,
    allow(
        clippy::as_conversions,
        clippy::wildcard_enum_match_arm,
        clippy::string_slice,
        clippy::let_underscore_must_use,
        reason = "the `#[cfg(test)]` modules: the rules guard the production code, which \
                  the build without `test` checks; clippy.toml exempts unwrap/expect/panic there"
    )
)]

pub mod business_time;
pub mod count;
pub mod dates;
mod error;
mod id;
mod moment;
mod number;
mod period;
pub mod requisites;
#[cfg(feature = "schema")]
mod schema;
pub mod search;
#[cfg(feature = "sql")]
mod sql;
pub mod thousands;
pub mod trace;
pub mod translit;
pub mod values;
/// Agreement of a noun with the number before it: the crate `uk-words`, shared with `rpc-kit`,
/// re-exported so that `kernel::words::…` calls work.
pub use uk_words as words;

pub use chrono::NaiveDate as Date;
pub use error::KernelError;
pub use id::Id;
pub use moment::{Moment, MomentBound};
pub use number::{Amount, Price, Qty, Rate, vat_from_gross, vat_on_net};
pub use period::Period;
pub use rust_decimal::Decimal;
pub use thousands::Thousands;
pub use values::{
    Address, AddressPart, AddressParts, AvgHeadcount, Bic, BookCost, ContractPrice, Country,
    CurAmount, Currency, DailyHours, DayOfMonth, Days, Discount, DocNumber, DuplicateVersion,
    Edrpou, EdrpouOrRnokpp, Entered, Exact, Form, FormLine, Fraction, FractionalDays, FxRate,
    GrossAmount, Hours, Iban, InvoicePrice, IpnVat, IsoNumeric, Katottg, Kspovo, Kved, Mfo, Month,
    Months, NetAmount, OnDate, PRICE_MAX_SCALE, PayPercent, Per, PerDay, PerHour, PerWorkingDay,
    Percent, PersonName, PostalCode, PremisesKind, PrescribedBlank, PriceSide, PriorYearSource,
    Rnokpp, RoundedValue, Rounding, Share, SignatoryName, Sourced, StaffUnits, SumOfRounded,
    TaxCost, TaxPeriod, TaxPeriodKind, TimeUnit, Timeline, TransferredTax, ValueError, ValueKind,
    Valued, VatCreditCoef, VatSplit, WithheldTax, WorkingDays, XmlCode, Year,
};

/// Rounding strategy used everywhere in the engine.
pub const ROUNDING: rust_decimal::RoundingStrategy =
    rust_decimal::RoundingStrategy::MidpointAwayFromZero;

/// Earliest year of a date accepted from users.
pub const MIN_YEAR: i32 = 1900;
/// Latest year of a date accepted from users.
pub const MAX_YEAR: i32 = 2200;

/// Whether a date is within the years [`MIN_YEAR`]..=[`MAX_YEAR`] that the engine accepts from
/// users (from there, the date arithmetic of reports and closings never leaves chrono's range).
#[must_use]
pub fn date_in_range(date: Date) -> bool {
    use chrono::Datelike;
    (MIN_YEAR..=MAX_YEAR).contains(&date.year())
}

/// Parses a `YYYY-MM-DD` date with a year in [`MIN_YEAR`]..=[`MAX_YEAR`].
pub fn parse_date(input: &str) -> Result<Date, KernelError> {
    let date =
        Date::parse_from_str(input.trim(), "%Y-%m-%d").map_err(|_| KernelError::InvalidDate {
            input: input.to_string(),
        })?;
    if !date_in_range(date) {
        return Err(KernelError::DateOutOfRange {
            input: input.trim().to_string(),
            min: MIN_YEAR,
            max: MAX_YEAR,
        });
    }
    Ok(date)
}

/// Formats a date as `DD.MM.YYYY` (the format Ukrainian users read in reports).
#[must_use]
pub fn format_date_ua(date: Date) -> String {
    date.format("%d.%m.%Y").to_string()
}

/// Formats an amount the way Ukrainian users read it in messages: thousands separated by
/// spaces and a decimal comma (`-1250.5` → `-1 250,50`).
#[must_use]
pub fn format_amount_ua(a: Amount) -> String {
    let s = a.to_string();
    let (sign, digits) = match s.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", s.as_str()),
    };
    // saturate: a number without a fraction has «00» kopecks
    let (int, frac) = digits.split_once('.').unwrap_or((digits, "00"));
    let mut grouped = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push(' ');
        }
        grouped.push(c);
    }
    format!("{sign}{grouped},{frac}")
}

/// Formats an amount that is not rounded to the kopeck, an intermediate value of a calculation (the
/// daily average earnings a payment is multiplied from, an hourly rate; `MONEY_EXACT` in a trace),
/// with enough digits that its product with the days or hours gives the rounded payment the
/// accountant sees next to it:
///
/// * a value that equals a whole number of kopecks up to the noise of a division (less than 10⁻¹²),
///   like [`format_amount_ua`]: `657.53` → `657,53`, `46000 / 43 × 43 / 2` → `23 000,00`;
/// * a value with at most six decimals: its own digits, `1000.125` → `1 000,125`;
/// * any other value: six decimals, cut (not rounded), and «…»: `240000 / 365` → `657,534246…`,
///   `44000 / 43` → `1 023,255813…`.
///
/// The error of the six digits is below 10⁻⁶ per unit, so the product by 366 days differs from the
/// exact one by less than 0,0004.
#[must_use]
pub fn format_amount_exact_ua(d: Decimal) -> String {
    use rust_decimal::RoundingStrategy;
    let kopecks = d.round_dp_with_strategy(2, crate::ROUNDING);
    if (d - kopecks).abs() < Decimal::new(1, 12) {
        return format_amount_ua(Amount::new(kopecks));
    }
    let cut = d.round_dp_with_strategy(6, RoundingStrategy::ToZero);
    let int = cut.trunc();
    let whole = format_amount_ua(Amount::new(int));
    // saturate: no «,00» at the end: the text as it is
    let whole = whole.strip_suffix(",00").unwrap_or(&whole);
    // The whole part loses the sign of `-0,5…`.
    let sign = if cut.is_sign_negative() && int.is_zero() {
        "-"
    } else {
        ""
    };
    let (frac, more) = if cut == d {
        ((cut - int).abs().normalize().to_string(), "")
    } else {
        (format!("{:.6}", (cut - int).abs()), "…")
    };
    // saturate: a whole number has no digits of a fraction
    let frac = frac.strip_prefix("0.").unwrap_or("");
    format!("{sign}{whole},{frac:0<2}{more}")
}

/// Converts a number formatted the Ukrainian way (`21 000,50`: groups split by spaces or no-break
/// spaces, a decimal comma) to the English way, `21,000.50`, for the English text of a form printed
/// in English (an English sentence must not contain «21 000,00»).
#[must_use]
pub fn number_en(ua: &str) -> String {
    ua.replace(',', ".").replace([' ', '\u{a0}'], ",")
}

/// An amount the English way: `1,234.50`, `-1,234.50` ([`format_amount_ua`], [`number_en`]).
#[must_use]
pub fn format_amount_en(a: Amount) -> String {
    number_en(&format_amount_ua(a))
}

/// Formats a quantity the way Ukrainian users read it in messages and printed forms: thousands
/// separated by spaces, a decimal comma, no trailing zeros of the scale (`-1250.500` →
/// `-1 250,5`, `8.000` → `8`).
#[must_use]
pub fn format_qty_ua(q: Qty) -> String {
    format_trimmed_ua(&q.to_string())
}

/// Formats a price the way Ukrainian users read it in messages: as [`format_qty_ua`]
/// (`33.3300` → `33,33`, `300.0000` → `300`, `1200.5` → `1 200,5`).
#[must_use]
pub fn format_price_ua(p: Price) -> String {
    format_trimmed_ua(&p.to_string())
}

/// A rate in basis points as people read it: a percent with no trailing zeros (`2000` → `20 %`,
/// `1850` → `18,5 %`, `0` → `0 %`).
#[must_use]
pub fn format_basis_points_ua(basis_points: i64) -> String {
    let percent = Decimal::new(basis_points, 2);
    format!("{} %", format_trimmed_ua(&percent.to_string()))
}

/// `-1250.500` → `-1 250,5`: thousands separated by spaces, a decimal comma, no trailing zeros.
pub(crate) fn format_trimmed_ua(s: &str) -> String {
    let (sign, digits) = match s.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", s),
    };
    let (int, frac) = match digits.split_once('.') {
        Some((i, f)) => (i, f.trim_end_matches('0')),
        None => (digits, ""),
    };
    let mut grouped = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push(' ');
        }
        grouped.push(c);
    }
    if frac.is_empty() {
        format!("{sign}{grouped}")
    } else {
        format!("{sign}{grouped},{frac}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantities_are_formatted_for_messages() {
        let q = |s: &str| s.parse::<Qty>().unwrap();
        assert_eq!(format_qty_ua(q("-8")), "-8");
        assert_eq!(format_qty_ua(q("1250.5")), "1 250,5");
        assert_eq!(format_qty_ua(q("-1234567.125")), "-1 234 567,125");
        assert_eq!(format_qty_ua(q("0.25")), "0,25");
        assert_eq!(format_qty_ua(q("0")), "0");
        assert_eq!(format_qty_ua(-Qty::ZERO), "0");
    }

    #[test]
    fn a_rate_in_basis_points_is_read_as_a_percent() {
        for (points, text) in [(2000, "20 %"), (1850, "18,5 %"), (700, "7 %"), (0, "0 %")] {
            assert_eq!(format_basis_points_ua(points), text);
        }
    }

    #[test]
    fn prices_are_formatted_for_messages() {
        let p = |s: &str| s.parse::<Price>().unwrap();
        assert_eq!(format_price_ua(p("33.33")), "33,33");
        assert_eq!(format_price_ua(p("300")), "300");
        assert_eq!(format_price_ua(p("1200.5")), "1 200,5");
        assert_eq!(format_price_ua(p("-0.1234")), "-0,1234");
    }

    #[test]
    fn amounts_are_formatted_for_messages() {
        let a = |s: &str| s.parse::<Amount>().unwrap();
        assert_eq!(format_amount_ua(a("1250")), "1 250,00");
        assert_eq!(format_amount_ua(a("-54300.5")), "-54 300,50");
        assert_eq!(format_amount_ua(a("207000")), "207 000,00");
        assert_eq!(format_amount_ua(a("0.07")), "0,07");
        assert_eq!(format_amount_ua(a("1234567.89")), "1 234 567,89");
        // The values are normalized (no negative zero), so a negated zero is a zero.
        assert_eq!(format_amount_ua(-Amount::ZERO), "0,00");
    }

    #[test]
    fn exact_amounts_show_six_decimals() {
        use rust_decimal_macros::dec;
        // 240 000 / 365 = 657,534246575…
        assert_eq!(
            format_amount_exact_ua(dec!(240000) / dec!(365)),
            "657,534246…"
        );
        // 44 000 / 43 = 1 023,255813953…
        assert_eq!(
            format_amount_exact_ua(dec!(44000) / dec!(43)),
            "1 023,255813…"
        );
        // 46 000 / 43 × 43 / 2 = 22 999,999…9 (the noise of the division) → 23 000,00
        assert_eq!(
            format_amount_exact_ua(dec!(46000) / dec!(43) * dec!(43) / dec!(2)),
            "23 000,00"
        );
        assert_eq!(format_amount_exact_ua(dec!(1000.125)), "1 000,125");
        assert_eq!(format_amount_exact_ua(dec!(0.5)), "0,50");
        // 264 139,78 / 365 = 723,670630136…; the sixth digit is a zero and stays
        assert_eq!(
            format_amount_exact_ua(dec!(264139.78) / dec!(365)),
            "723,670630…"
        );
        assert_eq!(format_amount_exact_ua(dec!(657.53)), "657,53");
        assert_eq!(format_amount_exact_ua(dec!(657.5300)), "657,53");
        // Negative values keep their sign, also below one hryvnia.
        assert_eq!(format_amount_exact_ua(dec!(-1) / dec!(3)), "-0,333333…");
        assert_eq!(
            format_amount_exact_ua(dec!(-4000) / dec!(3)),
            "-1 333,333333…"
        );
        // The product by the days agrees with the rounded payment.
        let daily = dec!(240000) / dec!(365);
        let shown: Decimal = "657.534246".parse().unwrap();
        assert_eq!(
            (shown * dec!(14)).round_dp_with_strategy(2, crate::ROUNDING),
            (daily * dec!(14)).round_dp_with_strategy(2, crate::ROUNDING)
        );
    }

    #[test]
    fn dates_are_parsed_within_the_supported_years() {
        assert_eq!(
            parse_date(" 2026-03-15 "),
            Ok(Date::from_ymd_opt(2026, 3, 15).unwrap())
        );
        assert!(parse_date("1900-01-01").is_ok());
        assert!(parse_date("2200-12-31").is_ok());
        let err = parse_date("1899-12-31").unwrap_err();
        assert_eq!(
            err.to_string(),
            "Дата «1899-12-31» поза допустимим діапазоном: рік має бути від 1900 до 2200"
        );
        assert!(matches!(
            parse_date("-262143-01-05"),
            Err(KernelError::DateOutOfRange { .. })
        ));
        assert!(matches!(
            parse_date("2201-01-01"),
            Err(KernelError::DateOutOfRange { .. })
        ));
        assert!(matches!(
            parse_date("2026-02-30"),
            Err(KernelError::InvalidDate { .. })
        ));
        assert!(!date_in_range(Date::MIN));
        assert!(date_in_range(Date::from_ymd_opt(2026, 1, 1).unwrap()));
    }
}
