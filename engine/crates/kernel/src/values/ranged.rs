//! Values with a range set by accounting rules or by law («Типи з діапазоном»): they are created
//! only within it, so a value outside it is a parsing error (a [`ValueError`] with the message for
//! the field), and a constant outside it does not compile.
//!
//! | Type | Range | What it is |
//! |---|---|---|
//! | [`Discount`] | 0–100 % | a discount off a price: above 100 % the price would be negative |
//! | [`PayPercent`] | 0–100 % | the part of earnings that is paid: sick pay by insurance tenure (50, 60, 70, 100 %), idle time, a part of the average; never above the full earnings |
//! | [`VatCreditCoef`] | 0–100 %, 2 decimals | the share of taxable supplies under ст. 199 ПКУ (п. 199.2, column 6 of table 1 of Д5) |
//! | [`DayOfMonth`] | 1–31 | a payment day or a payday in the settings |
//! | [`DailyHours`] | 0–24 | the hours of a working day in a schedule or of a shift in a timesheet |
//!
//! A share (0–100 %) is [`super::Share`]; an exchange rate (> 0) is [`super::FxRate`]. A plain
//! [`super::Percent`] has no range: a markup, an annual interest rate, a penalty and overtime pay
//! (200 %) are lawfully above 100 %. Limits set by legislation (a penalty, the cash limit, the
//! minimum wage) are parameters with an effective date, checked by a rule on the date, not by a
//! type.
//!
//! **JSON** is unchanged: a percent and hours are written like a decimal in a field (`"60"`,
//! `"7.5"`), a day as an integer (`15`); reading takes a string (also with a comma and a `%`) or a
//! number, like `Fields::opt_decimal` / `opt_i64`.
//!
//! ```
//! use kernel::{Amount, DailyHours, DayOfMonth, Discount, PayPercent, Price, Rounding};
//! const SICK_60: PayPercent = PayPercent::percent(60, 0);
//! let price: Price = "200".parse().unwrap();
//! assert_eq!(price.discounted(Discount::percent(15, 0)), "170".parse::<Price>().unwrap());
//! assert_eq!(SICK_60.of(Amount::from_int(1000), Rounding::Kopeck), Amount::from_int(600));
//! assert_eq!(DayOfMonth::new(31).unwrap().in_month("2026-02".parse().unwrap()).to_string(), "2026-02-28");
//! assert!("101".parse::<PayPercent>().is_err());
//! assert!("25".parse::<DailyHours>().is_err());
//! ```
//!
//! A constant outside the range does not compile:
//!
//! ```compile_fail,E0080
//! use kernel::Discount;
//! const D: Discount = Discount::percent(150, 0);
//! ```
//!
//! ```compile_fail,E0080
//! use kernel::DayOfMonth;
//! const D: DayOfMonth = DayOfMonth::of(32);
//! ```
//!
//! ```compile_fail,E0080
//! use kernel::DailyHours;
//! const H: DailyHours = DailyHours::hours(245, 1); // 24,5 h
//! ```
//!
//! and the kinds do not mix:
//!
//! ```compile_fail,E0308
//! use kernel::{Discount, PayPercent};
//! let _: PayPercent = Discount::percent(10, 0);
//! ```

use std::fmt;
use std::ops::Mul;
use std::str::FromStr;

use rust_decimal::Decimal;
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::arith::{Exact, Percent, Rounding};
use super::time::{Hours, WorkingDays};
use super::{ValueError, ValueKind};
use crate::{Amount, Date, Period, Price};

/// `n × 10^-scale` as a decimal, in a `const`.
pub(crate) const fn const_decimal(n: u64, scale: u32) -> Decimal {
    assert!(scale <= 16, "at most 16 decimals");
    // The low and the high 32 bits of `n` (`TryFrom` is not `const`: split by the bytes).
    let b = n.to_le_bytes();
    let lo = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let mid = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
    Decimal::from_parts(lo, mid, 0, false, scale)
}

/// `10^scale` in a `const`.
pub(crate) const fn pow10(scale: u32) -> u64 {
    let mut p = 1u64;
    let mut i = 0;
    while i < scale {
        p *= 10;
        i += 1;
    }
    p
}

/// The decimal of a text as the accountant types a number: spaces between thousands, a comma,
/// a `%` at the end (`Fields::opt_decimal` and [`Percent`]'s parsing).
fn decimal_of(text: &str) -> Option<Decimal> {
    let text = text.trim();
    // saturate: no «%» sign: the number as it is
    let text = text.strip_suffix('%').unwrap_or(text);
    let normalized = crate::number::normalize_input(text);
    if normalized.is_empty() {
        return None;
    }
    // saturate: a text that is not a number gives `None`, which is the caller's error
    Decimal::from_str_exact(&normalized).ok()
}

/// A visitor for a decimal given as a string or a number.
#[repr(transparent)]
struct DecimalText(&'static str);

impl Visitor<'_> for DecimalText {
    type Value = String;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
    fn visit_str<E: de::Error>(self, v: &str) -> Result<String, E> {
        Ok(v.to_string())
    }
    fn visit_i64<E: de::Error>(self, v: i64) -> Result<String, E> {
        Ok(v.to_string())
    }
    fn visit_u64<E: de::Error>(self, v: u64) -> Result<String, E> {
        Ok(v.to_string())
    }
    fn visit_f64<E: de::Error>(self, v: f64) -> Result<String, E> {
        Ok(v.to_string())
    }
}

/// A percent with a range in its own private module (`$module`): only its constructors create it,
/// and the rest of the file must use them too (the compiler checks this). `$extra` adds more
/// constructors for one type inside the module.
macro_rules! percent_in_range {
    (
        $(#[$doc:meta])* $name:ident in $module:ident, $kind:expr,
        invalid: $invalid:literal, range: $range:literal,
        max_scale: $max_scale:expr, precise: $precise:literal
        $(, extra: { $($extra:item)* })?
    ) => {
        pub use $module::$name;

        mod $module {
            use super::*;

            $(#[$doc])*
            #[must_use]
            #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
            #[repr(transparent)]
            pub struct $name(Decimal);

            impl $name {
                pub const ZERO: $name = $name(Decimal::ZERO);
                pub const HUNDRED: $name = $name(Decimal::ONE_HUNDRED);

                /// A constant of `value × 10^-scale` percent (`percent(60, 0)` is 60 %,
                /// `percent(525, 1)` is 52,5 %). Outside 0–100 % it does not compile in a `const`
                /// (and panics elsewhere, so use [`Self::new`] or parsing for values that come from
                /// data).
                pub const fn percent(value: u64, scale: u32) -> Self {
                    assert!(value <= 100 * pow10(scale), "a percent of 0–100");
                    assert!(scale <= $max_scale, "too many decimals for the value");
                    $name(const_decimal(value, scale))
                }

                fn out_of_range(input: &str) -> ValueError {
                    ValueError::new($kind, input, format!($range, input))
                }

                /// Builds the value from a decimal; `input` is the text quoted in the error.
                fn checked(d: Decimal, input: &str) -> Result<Self, ValueError> {
                    if d < Decimal::ZERO || d > Decimal::ONE_HUNDRED {
                        Err(Self::out_of_range(input))
                    } else if d.normalize().scale() > $max_scale {
                        Err(ValueError::new($kind, input, $precise))
                    } else {
                        Ok($name(d))
                    }
                }

                /// A value of `percent` percent, kept as given (`60`, `52.50`); an error outside
                /// 0–100 %.
                pub fn new(percent: Decimal) -> Result<Self, ValueError> {
                    Self::checked(percent, &percent.normalize().to_string())
                }

                /// The number of percent (`60` for 60 %).
                pub fn value(self) -> Decimal {
                    self.0
                }

                /// The value as a fraction (`0.6` for 60 %).
                pub fn fraction(self) -> Decimal {
                    self.0 / Decimal::ONE_HUNDRED
                }

                /// The value as a plain [`Percent`] (for the traces and the operations of
                /// [`Percent`]).
                pub fn as_percent(self) -> Percent {
                    Percent::new(self.0)
                }

                pub fn is_zero(self) -> bool {
                    self.0.is_zero()
                }

                /// `amount × self`, rounded by `rule`.
                pub fn of(self, amount: Amount, rule: Rounding) -> Amount {
                    amount.percent(self.as_percent(), rule)
                }

                /// The text for the accountant: «60 %», «52,94 %».
                pub fn format_ua(self) -> String {
                    self.as_percent().format_ua()
                }
            }

            impl fmt::Display for $name {
                fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    fmt::Display::fmt(&self.0, f)
                }
            }

            impl fmt::Debug for $name {
                fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    write!(f, concat!(stringify!($name), "({} %)"), self.0)
                }
            }

            impl FromStr for $name {
                type Err = ValueError;
                /// The percent as the accountant types it: `60`, `52,5`, `15 %`.
                fn from_str(input: &str) -> Result<Self, ValueError> {
                    match decimal_of(input) {
                        None => Err(ValueError::new($kind, input, format!($invalid, input))),
                        Some(d) => Self::checked(d, input),
                    }
                }
            }

            impl Serialize for $name {
                /// Serialized like a decimal in a field: a string of its digits (`"60"`).
                fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                    Serialize::serialize(&self.0, serializer)
                }
            }

            impl<'de> Deserialize<'de> for $name {
                fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                    let text = deserializer.deserialize_any(DecimalText("відсоток (рядок або число)"))?;
                    text.parse().map_err(de::Error::custom)
                }
            }

            impl From<$name> for Percent {
                fn from(v: $name) -> Percent {
                    v.as_percent()
                }
            }

            impl Mul<$name> for Exact {
                type Output = Exact;
                /// `self × percent / 100`, unrounded.
                fn mul(self, rhs: $name) -> Exact {
                    self * rhs.as_percent()
                }
            }

            #[cfg(feature = "schema")]
            impl schemars::JsonSchema for $name {
                fn schema_name() -> std::borrow::Cow<'static, str> {
                    stringify!($name).into()
                }

                fn schema_id() -> std::borrow::Cow<'static, str> {
                    concat!("kernel::", stringify!($name)).into()
                }

                fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
                    schemars::json_schema!({
                        "type": "string",
                        "description": "Кількість відсотків від 0 до 100 десятковим числом рядком із крапкою; сервер приймає й число та кому",
                        "pattern": "^\\d+(\\.\\d+)?$",
                        "examples": ["60", "52.5"],
                    })
                }
            }

            $($($extra)*)?
        }
    };
}

percent_in_range!(
    /// A discount off a price, 0–100 %: a discount above 100 % (a negative price) is not
    /// created.
    Discount in discount, ValueKind::Discount,
    invalid: "Знижка «{}» має бути числом від 0 до 100",
    range: "Знижка «{}» має бути від 0 до 100 %",
    max_scale: 28, precise: ""
);

percent_in_range!(
    /// The part of earnings that is paid, 0–100 %: sick pay by insurance tenure (50, 60, 70, 100 %,
    /// ст. 24 Закону № 1105-XIV), idle time not caused by the employee (не менше 2/3, ст. 113
    /// КЗпП), a part of the average. It is not extra pay above the earnings (night work ≥ 20 %,
    /// overtime 200 %), which is a [`Percent`].
    PayPercent in pay_percent, ValueKind::PayPercent,
    invalid: "Відсоток оплати «{}» має бути числом від 0 до 100",
    range: "Відсоток оплати «{}» має бути від 0 до 100 %",
    max_scale: 28, precise: ""
);

percent_in_range!(
    /// The share of taxable supplies under ст. 199 ПКУ in percent, 0–100 % with at most two
    /// decimals (more is a parsing error) (п. 199.2 ПКУ; column 6 of table 1 of Д5: «колонка 5 ×
    /// 100 % / колонка 4»; the messages of the `vat.previousYearShare` policy check).
    VatCreditCoef in vat_credit_coef, ValueKind::VatCreditCoef,
    invalid: "Частка оподатковуваних операцій «{}» має бути числом від 0 до 100",
    range: "Частка оподатковуваних операцій «{}» має бути від 0 до 100 %",
    max_scale: 2,
    precise: "Частку оподатковуваних операцій вводять з точністю до двох знаків після коми",
    extra: {
impl VatCreditCoef {
    /// The share of taxable supplies in a period: `taxed × 100 / (taxed + untaxed)`, rounded to 2
    /// decimals half away from zero (column 6 of table 1 of Д5), the rule of `mod-vat`
    /// `compensating::percent_of`; `None` if there are no supplies.
    #[must_use]
    pub fn of_supplies(taxed: Amount, untaxed: Amount) -> Option<Self> {
        let total = taxed + untaxed;
        if !total.is_positive() {
            return None;
        }
        let share = (taxed.decimal() * Decimal::ONE_HUNDRED / total.decimal())
            .round_dp_with_strategy(2, rust_decimal::RoundingStrategy::MidpointAwayFromZero);
        Some(VatCreditCoef(
            share.clamp(Decimal::ZERO, Decimal::ONE_HUNDRED),
        ))
    }
}
    }
);

impl Price {
    /// The price less a discount: `price × (100 − discount) / 100`, rounded to the 4 decimals of
    /// a price.
    pub fn discounted(self, discount: Discount) -> Price {
        Price::new(
            self.decimal() * (Decimal::ONE_HUNDRED - discount.value()) / Decimal::ONE_HUNDRED,
        )
    }
}

impl Amount {
    /// The amount less a discount, rounded by `rule`.
    pub fn discounted(self, discount: Discount, rule: Rounding) -> Amount {
        self - discount.of(self, rule)
    }
}

pub use day_of_month::DayOfMonth;

/// [`DayOfMonth`] lives in its own module: only its constructors create it.
mod day_of_month {
    use super::*;

    /// A day of the month, 1–31: a payment day of a schedule or a payday in the settings.
    /// [`DayOfMonth::in_month`] uses the last day of a shorter month.
    #[must_use]
    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[repr(transparent)]
    pub struct DayOfMonth(u8);

    impl DayOfMonth {
        /// A constant day: out of 1–31 it does not compile in a `const`.
        pub const fn of(day: u8) -> Self {
            assert!(day >= 1 && day <= 31, "a day of a month is 1–31");
            DayOfMonth(day)
        }

        fn error(input: &str) -> ValueError {
            ValueError::new(
                ValueKind::DayOfMonth,
                input,
                format!("День місяця «{input}» має бути числом від 1 до 31"),
            )
        }

        pub fn new(day: u32) -> Result<Self, ValueError> {
            match u8::try_from(day) {
                Ok(d @ 1..=31) => Ok(DayOfMonth(d)),
                _ => Err(Self::error(&day.to_string())),
            }
        }

        #[must_use]
        pub fn get(self) -> u32 {
            u32::from(self.0)
        }

        /// The date of this day in a month, or the last day of a shorter month (31 → 28 February),
        /// as in `mod-finance` `PayDay::in_month`.
        #[must_use]
        pub fn in_month(self, month: Period) -> Date {
            let last = month.last_day();
            Date::from_ymd_opt(month.year(), month.month(), self.get())
                .filter(|d| *d <= last)
                // saturate: a day the month has not (31 April) is its last day
                .unwrap_or(last)
        }
    }

    impl fmt::Display for DayOfMonth {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            fmt::Display::fmt(&self.0, f)
        }
    }

    impl fmt::Debug for DayOfMonth {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "DayOfMonth({})", self.0)
        }
    }

    impl FromStr for DayOfMonth {
        type Err = ValueError;
        /// An integer 1–31, spaces around allowed.
        fn from_str(input: &str) -> Result<Self, ValueError> {
            input
                .trim()
                .parse::<u32>()
                // saturate: a text that is not a number gives `None`
                .ok()
                // saturate: a number out of 1–31 is no day (`None` of the API)
                .and_then(|d| DayOfMonth::new(d).ok())
                .ok_or_else(|| Self::error(input))
        }
    }

    impl Serialize for DayOfMonth {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serializer.serialize_u8(self.0)
        }
    }

    impl<'de> Deserialize<'de> for DayOfMonth {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let text = crate::values::scalar_text(deserializer, "день місяця (число від 1 до 31)")?;
            text.parse().map_err(de::Error::custom)
        }
    }
}

pub use daily_hours::DailyHours;

/// [`DailyHours`] lives in its own module: only its constructors create it.
mod daily_hours {
    use super::*;

    /// The hours of one working day or shift, 0–24: the standard hours of a schedule (`dayHours`,
    /// `saturdayHours`) or the hours of a shift in a cycle. Kept as given (`7.5`, `8`).
    #[must_use]
    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
    #[repr(transparent)]
    pub struct DailyHours(Decimal);

    impl DailyHours {
        pub const ZERO: DailyHours = DailyHours(Decimal::ZERO);

        /// A constant of `value × 10^-scale` hours (`hours(8, 0)`, `hours(75, 1)` for 7,5 h);
        /// outside 0–24 it does not compile in a `const`.
        pub const fn hours(value: u64, scale: u32) -> Self {
            assert!(value <= 24 * pow10(scale), "the hours of a day are 0–24");
            DailyHours(const_decimal(value, scale))
        }

        fn error(input: &str) -> ValueError {
            ValueError::new(
                ValueKind::DailyHours,
                input,
                format!("Годин на день «{input}» має бути від 0 до 24"),
            )
        }

        pub fn new(hours: Decimal) -> Result<Self, ValueError> {
            if hours < Decimal::ZERO || hours > Decimal::from(24) {
                Err(Self::error(&hours.normalize().to_string()))
            } else {
                Ok(DailyHours(hours))
            }
        }

        #[must_use]
        pub fn value(self) -> Decimal {
            self.0
        }

        /// The hours as [`Hours`].
        pub fn as_hours(self) -> Hours {
            Hours::new(self.0)
        }

        #[must_use]
        pub fn is_zero(self) -> bool {
            self.0.is_zero()
        }

        /// The text for the accountant: «7,5 год».
        #[must_use]
        pub fn format_ua(self) -> String {
            self.as_hours().format_ua()
        }
    }

    impl fmt::Display for DailyHours {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            fmt::Display::fmt(&self.0, f)
        }
    }

    impl fmt::Debug for DailyHours {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "DailyHours({})", self.0)
        }
    }

    impl FromStr for DailyHours {
        type Err = ValueError;
        /// The hours as the accountant types them: `8`, `7,5`.
        fn from_str(input: &str) -> Result<Self, ValueError> {
            decimal_of(input)
                .filter(|d| *d >= Decimal::ZERO && *d <= Decimal::from(24))
                .map(DailyHours)
                .ok_or_else(|| Self::error(input))
        }
    }

    impl Serialize for DailyHours {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            Serialize::serialize(&self.0, serializer)
        }
    }

    impl<'de> Deserialize<'de> for DailyHours {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let text =
                deserializer.deserialize_any(DecimalText("годин на день (рядок або число)"))?;
            text.parse().map_err(de::Error::custom)
        }
    }
}

impl Mul<DailyHours> for WorkingDays {
    type Output = Hours;
    /// The total hours of the days at `per_day` hours a day: the norm hours of a month.
    fn mul(self, per_day: DailyHours) -> Hours {
        self * per_day.as_hours()
    }
}

#[cfg(feature = "schema")]
mod schema {
    use super::*;

    impl schemars::JsonSchema for DayOfMonth {
        fn schema_name() -> std::borrow::Cow<'static, str> {
            "DayOfMonth".into()
        }
        fn schema_id() -> std::borrow::Cow<'static, str> {
            "kernel::DayOfMonth".into()
        }
        fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
            schemars::json_schema!({ "type": "integer", "title": "День місяця", "minimum": 1, "maximum": 31 })
        }
    }

    impl schemars::JsonSchema for DailyHours {
        fn schema_name() -> std::borrow::Cow<'static, str> {
            "DailyHours".into()
        }
        fn schema_id() -> std::borrow::Cow<'static, str> {
            "kernel::DailyHours".into()
        }
        fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
            schemars::json_schema!({
                "type": "string",
                "title": "Годин на день",
                "description": "Від 0 до 24 десятковим числом рядком із крапкою; сервер приймає й число та кому",
                "examples": ["8", "7.5"],
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use rust_decimal_macros::dec;
    use serde_json::json;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn percents_in_range() {
        assert_eq!(
            "60".parse::<PayPercent>().unwrap(),
            PayPercent::percent(60, 0)
        );
        assert_eq!("52,5 %".parse::<PayPercent>().unwrap().value(), dec!(52.5));
        assert_eq!(PayPercent::percent(525, 1).value(), dec!(52.5));
        assert_eq!("0".parse::<Discount>().unwrap(), Discount::ZERO);
        assert_eq!("100".parse::<Discount>().unwrap(), Discount::HUNDRED);
        for (bad, text) in [
            ("101", "Знижка «101» має бути від 0 до 100 %"),
            ("-1", "Знижка «-1» має бути від 0 до 100 %"),
            ("x", "Знижка «x» має бути числом від 0 до 100"),
            ("", "Знижка «» має бути числом від 0 до 100"),
        ] {
            let err = bad.parse::<Discount>().unwrap_err();
            assert_eq!(err.kind(), ValueKind::Discount);
            assert_eq!(err.to_string(), text);
        }
        assert_eq!(
            "100.01".parse::<PayPercent>().unwrap_err().to_string(),
            "Відсоток оплати «100.01» має бути від 0 до 100 %"
        );
        assert!(PayPercent::new(dec!(100.5)).is_err());
        assert_eq!(PayPercent::new(dec!(70)).unwrap().fraction(), dec!(0.7));
        assert_eq!(PayPercent::percent(60, 0).format_ua(), "60 %");
        assert_eq!(format!("{:?}", Discount::percent(5, 0)), "Discount(5 %)");
    }

    #[test]
    fn operations() {
        // The sick pay at 60 % of 1 234,57: 740,742 → 740,74.
        assert_eq!(
            PayPercent::percent(60, 0).of(a("1234.57"), Rounding::Kopeck),
            a("740.74")
        );
        // Average × days × percent, rounded once (`average_pay_t`).
        let pay = Exact::new(dec!(657.534246)) * Exact::new(dec!(5)) * PayPercent::percent(70, 0);
        assert_eq!(pay.round(Rounding::Kopeck), a("2301.37"));
        let price: Price = "199.99".parse().unwrap();
        assert_eq!(
            price.discounted(Discount::percent(3, 0)),
            "193.9903".parse().unwrap()
        );
        assert_eq!(price.discounted(Discount::HUNDRED), Price::ZERO);
        assert_eq!(price.discounted(Discount::ZERO), price);
        assert_eq!(
            a("1000").discounted(Discount::percent(75, 1), Rounding::Kopeck),
            a("925")
        );
        let p: Percent = Discount::percent(15, 0).into();
        assert_eq!(p, Percent::from_int(15));
    }

    #[test]
    fn vat_credit_coef() {
        // The messages of the `vat.previousYearShare` check.
        assert_eq!(
            "52,94".parse::<VatCreditCoef>().unwrap().value(),
            dec!(52.94)
        );
        assert_eq!(
            "52,945".parse::<VatCreditCoef>().unwrap_err().to_string(),
            "Частку оподатковуваних операцій вводять з точністю до двох знаків після коми"
        );
        assert_eq!(
            "101".parse::<VatCreditCoef>().unwrap_err().to_string(),
            "Частка оподатковуваних операцій «101» має бути від 0 до 100 %"
        );
        assert!("52.9400".parse::<VatCreditCoef>().is_ok());
        // `compensating::percent_of`
        assert_eq!(
            VatCreditCoef::of_supplies(a("900"), a("100"))
                .unwrap()
                .value(),
            dec!(90.00)
        );
        assert_eq!(
            VatCreditCoef::of_supplies(a("1"), a("2")).unwrap().value(),
            dec!(33.33)
        );
        assert_eq!(
            VatCreditCoef::of_supplies(a("2"), a("1")).unwrap().value(),
            dec!(66.67)
        );
        assert_eq!(VatCreditCoef::of_supplies(Amount::ZERO, Amount::ZERO), None);
        assert_eq!(
            VatCreditCoef::of_supplies(a("-1"), a("2")).unwrap(),
            VatCreditCoef::ZERO
        );
        // A credit of 200,00 at 52,94 % is 105,88.
        assert_eq!(
            "52.94"
                .parse::<VatCreditCoef>()
                .unwrap()
                .of(a("200"), Rounding::Kopeck),
            a("105.88")
        );
    }

    #[test]
    fn days_of_month() {
        let d: DayOfMonth = " 15 ".parse().unwrap();
        assert_eq!(d, DayOfMonth::of(15));
        assert_eq!(
            d.in_month("2026-03".parse().unwrap()).to_string(),
            "2026-03-15"
        );
        assert_eq!(
            DayOfMonth::of(31)
                .in_month("2028-02".parse().unwrap())
                .to_string(),
            "2028-02-29"
        );
        assert_eq!(
            DayOfMonth::of(31)
                .in_month("2026-04".parse().unwrap())
                .to_string(),
            "2026-04-30"
        );
        for bad in ["0", "32", "x", "", "1.5", "-1"] {
            let err = bad.parse::<DayOfMonth>().unwrap_err();
            assert_eq!(err.kind(), ValueKind::DayOfMonth, "{bad}");
        }
        assert_eq!(
            "32".parse::<DayOfMonth>().unwrap_err().to_string(),
            "День місяця «32» має бути числом від 1 до 31"
        );
        assert!(DayOfMonth::new(256 + 5).is_err());
        assert_eq!(serde_json::to_value(d).unwrap(), json!(15));
        assert_eq!(
            serde_json::from_value::<DayOfMonth>(json!("15")).unwrap(),
            d
        );
        assert_eq!(serde_json::from_value::<DayOfMonth>(json!(15)).unwrap(), d);
        assert!(serde_json::from_value::<DayOfMonth>(json!("LAST")).is_err());
    }

    #[test]
    fn daily_hours() {
        let h: DailyHours = "7,5".parse().unwrap();
        assert_eq!(h, DailyHours::hours(75, 1));
        assert_eq!(h.format_ua(), "7,5 год");
        assert_eq!(
            "24".parse::<DailyHours>().unwrap(),
            DailyHours::hours(24, 0)
        );
        assert_eq!("0".parse::<DailyHours>().unwrap(), DailyHours::ZERO);
        assert_eq!(
            "24.5".parse::<DailyHours>().unwrap_err().to_string(),
            "Годин на день «24.5» має бути від 0 до 24"
        );
        assert!("-1".parse::<DailyHours>().is_err() && DailyHours::new(dec!(25)).is_err());
        // The hours norm of a month: 22 working days × 8 hours.
        assert_eq!(
            WorkingDays::new(22) * DailyHours::hours(8, 0),
            Hours::from_int(176)
        );
        assert_eq!(
            serde_json::to_value(h).unwrap(),
            serde_json::to_value(dec!(7.5)).unwrap()
        );
        for v in [json!("7.5"), json!("7,5"), json!(7.5)] {
            assert_eq!(serde_json::from_value::<DailyHours>(v).unwrap(), h);
        }
        assert_eq!(
            serde_json::from_value::<DailyHours>(json!(8)).unwrap(),
            DailyHours::hours(8, 0)
        );
    }

    #[test]
    fn json_of_percents() {
        // Written as `Fields::put(Decimal)` writes: a string.
        assert_eq!(
            serde_json::to_value(PayPercent::percent(60, 0)).unwrap(),
            json!("60")
        );
        assert_eq!(
            serde_json::to_value(PayPercent::new(dec!(52.50)).unwrap()).unwrap(),
            json!("52.50")
        );
        for v in [json!("60"), json!(60), json!("60,0"), json!(60.0)] {
            assert_eq!(
                serde_json::from_value::<PayPercent>(v).unwrap(),
                PayPercent::percent(60, 0)
            );
        }
        let err = serde_json::from_value::<PayPercent>(json!(150)).unwrap_err();
        assert!(err.to_string().contains("від 0 до 100 %"), "{err}");
        assert!(serde_json::from_value::<PayPercent>(json!(true)).is_err());
    }

    proptest! {
        /// Everything within the range parses, writes and reads back; nothing outside it does.
        #[test]
        fn range_round_trip(n in -20_000i64..20_000, scale in 0u32..3) {
            let d = Decimal::new(n, scale);
            let text = d.to_string();
            let inside = d >= Decimal::ZERO && d <= Decimal::ONE_HUNDRED;
            prop_assert_eq!(text.parse::<Discount>().is_ok(), inside);
            prop_assert_eq!(PayPercent::new(d).is_ok(), inside);
            if let Ok(p) = text.parse::<PayPercent>() {
                let json = serde_json::to_value(p).unwrap();
                prop_assert_eq!(serde_json::from_value::<PayPercent>(json).unwrap(), p);
            }
            prop_assert_eq!(text.parse::<DailyHours>().is_ok(), d >= Decimal::ZERO && d <= Decimal::from(24));
        }

        /// `VatCreditCoef::of_supplies` is `compensating::percent_of` of `mod-vat`.
        #[test]
        fn the_share_of_the_supplies(taxed in -1_000_000i64..100_000_000, untaxed in -1_000_000i64..100_000_000) {
            let (t, u) = (Amount::from_scaled(taxed), Amount::from_scaled(untaxed));
            let total = t + u;
            let expected = total.is_positive().then(|| {
                (t.decimal() * Decimal::from(100) / total.decimal())
                    .round_dp_with_strategy(2, rust_decimal::RoundingStrategy::MidpointAwayFromZero)
                    .clamp(Decimal::ZERO, Decimal::from(100))
            });
            prop_assert_eq!(VatCreditCoef::of_supplies(t, u).map(VatCreditCoef::value), expected);
        }

        /// A discounted price is never negative nor above the price.
        #[test]
        fn discounted_prices(price in 0i64..10_000_000_000, d in 0u64..=10_000) {
            let p = Price::from_scaled(price);
            let q = p.discounted(Discount::percent(d, 2));
            prop_assert!(q >= Price::ZERO && q <= p);
        }
    }
}
