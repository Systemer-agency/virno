//! The reporting period of a tax or statistical form: a kind ([`TaxPeriodKind`]: month, quarter,
//! half-year, nine months, year) and the months it covers. It is not a [`crate::Period`] (one
//! calendar month, the unit of closing): a return for a quarter cannot be given a month, and a
//! quarter that ends in May cannot be made.
//!
//! The text, the JSON, the parsing, the labels and the `DECLARHEAD` codes are those of
//! `regforms::ReportPeriod` (наказ ДПС № 729: `PERIOD_TYPE`, `PERIOD_MONTH`, `PERIOD_YEAR`), so
//! this type can replace it without a change of data: `2026-03` (month), `2026-Q1` (quarter),
//! `2026-H1` (half-year), `2026-9M` (nine months), `2026-Y` or `2026` (year). The half-year and the
//! nine months are cumulative, from 1 January.
//!
//! ```
//! use kernel::{Period, TaxPeriod, TaxPeriodKind};
//! let q: TaxPeriod = "2026-Q3".parse().unwrap();
//! assert_eq!(q.kind(), TaxPeriodKind::Quarter);
//! assert_eq!(q.label_ua(), "III квартал 2026");
//! assert!(q.contains_period("2026-08".parse::<Period>().unwrap()));
//! ```
//!
//! A month is not a reporting period, and vice versa:
//!
//! ```compile_fail,E0308
//! use kernel::{Period, TaxPeriod};
//! fn file(_: TaxPeriod) {}
//! file("2026-03".parse::<Period>().unwrap());
//! ```

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::calendar::{Month, Year};
use super::{ValueError, ValueKind};
use crate::{Date, Period};

/// The kind of reporting period (`PERIOD_TYPE` of `DECLARHEAD`). In JSON it is `MONTH`, `QUARTER`,
/// `HALF_YEAR`, `NINE_MONTHS` or `YEAR`; in the API schema it is `RegformPeriodKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaxPeriodKind {
    /// 1 — a month.
    Month,
    /// 2 — a quarter.
    Quarter,
    /// 3 — a half-year, cumulative: January–June.
    HalfYear,
    /// 4 — nine months, cumulative: January–September.
    NineMonths,
    /// 5 — a year.
    Year,
}

impl TaxPeriodKind {
    /// Every kind, in the order of the codes.
    pub const ALL: [TaxPeriodKind; 5] = [
        TaxPeriodKind::Month,
        TaxPeriodKind::Quarter,
        TaxPeriodKind::HalfYear,
        TaxPeriodKind::NineMonths,
        TaxPeriodKind::Year,
    ];

    /// `PERIOD_TYPE`: 1 — місяць, 2 — квартал, 3 — півріччя, 4 — 9 місяців, 5 — рік.
    #[must_use]
    pub fn code(self) -> u8 {
        match self {
            TaxPeriodKind::Month => 1,
            TaxPeriodKind::Quarter => 2,
            TaxPeriodKind::HalfYear => 3,
            TaxPeriodKind::NineMonths => 4,
            TaxPeriodKind::Year => 5,
        }
    }

    #[must_use]
    pub fn from_code(code: u8) -> Option<Self> {
        TaxPeriodKind::ALL.into_iter().find(|k| k.code() == code)
    }

    /// «місяць», «квартал», «півріччя», «9 місяців», «рік».
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            TaxPeriodKind::Month => "місяць",
            TaxPeriodKind::Quarter => "квартал",
            TaxPeriodKind::HalfYear => "півріччя",
            TaxPeriodKind::NineMonths => "9 місяців",
            TaxPeriodKind::Year => "рік",
        }
    }

    /// Whether a period of this kind starts on 1 January regardless of where it ends (the
    /// half-year, the nine months and the year).
    #[must_use]
    pub fn is_cumulative(self) -> bool {
        match self {
            TaxPeriodKind::Month | TaxPeriodKind::Quarter => false,
            TaxPeriodKind::HalfYear | TaxPeriodKind::NineMonths | TaxPeriodKind::Year => true,
        }
    }

    /// Whether a period of the kind can end in `month` (`1..=12`).
    fn ends_in(self, month: u32) -> bool {
        match self {
            TaxPeriodKind::Month => (1..=12).contains(&month),
            TaxPeriodKind::Quarter => matches!(month, 3 | 6 | 9 | 12),
            TaxPeriodKind::HalfYear => month == 6,
            TaxPeriodKind::NineMonths => month == 9,
            TaxPeriodKind::Year => month == 12,
        }
    }
}

pub use period::TaxPeriod;

/// [`TaxPeriod`] lives in its own module: only its constructors create it, and the rest of the file
/// must use them (the compiler checks this).
mod period {
    use super::*;

    /// A reporting period: its kind and its last month. Created only consistent: a quarter ends in
    /// March, June, September or December, a half-year in June, a year in December.
    #[must_use]
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    pub struct TaxPeriod {
        kind: TaxPeriodKind,
        end: Period,
    }

    impl TaxPeriod {
        /// The years [`TaxPeriod::parse`] accepts, as `regforms::ReportPeriod::parse`.
        pub const MIN_YEAR: i32 = 1981;
        pub const MAX_YEAR: i32 = 2099;

        fn error(input: &str) -> ValueError {
            // The text of `regforms::ReportPeriod` (its `Deserialize`).
            ValueError::new(
                ValueKind::TaxPeriod,
                input,
                format!("некоректний період «{input}»"),
            )
        }

        fn at(kind: TaxPeriodKind, year: Year, month: Month) -> Self {
            TaxPeriod {
                kind,
                end: Period::from_parts(year, month),
            }
        }

        /// A month.
        pub fn month(period: Period) -> Self {
            TaxPeriod {
                kind: TaxPeriodKind::Month,
                end: period,
            }
        }

        /// The quarter `1..=4` of a year.
        pub fn quarter(year: Year, quarter: u32) -> Result<Self, ValueError> {
            // The last month of the quarter: 3, 6, 9, 12 for the quarters 1..=4, none for another.
            match quarter.checked_mul(3).map(Month::new) {
                Some(Ok(end)) => Ok(Self::at(TaxPeriodKind::Quarter, year, end)),
                _ => Err(Self::error(&format!("{year}-Q{quarter}"))),
            }
        }

        /// The quarter a month is in.
        pub fn quarter_of(period: Period) -> Self {
            let end = period.quarter_start().add_months(2);
            TaxPeriod {
                kind: TaxPeriodKind::Quarter,
                end,
            }
        }

        /// January–June of a year.
        pub fn half_year(year: Year) -> Self {
            Self::at(TaxPeriodKind::HalfYear, year, Month::JUNE)
        }

        /// January–September of a year.
        pub fn nine_months(year: Year) -> Self {
            Self::at(TaxPeriodKind::NineMonths, year, Month::SEPTEMBER)
        }

        /// A year.
        pub fn year(year: Year) -> Self {
            Self::at(TaxPeriodKind::Year, year, Month::DECEMBER)
        }

        /// The period of a kind that ends with the month `end`; `None` when no period of the kind
        /// ends then (a quarter ending in May).
        #[must_use]
        pub fn ending(kind: TaxPeriodKind, end: Period) -> Option<Self> {
            kind.ends_in(end.month()).then_some(TaxPeriod { kind, end })
        }

        /// The period of a kind that contains a date; `None` for a cumulative kind when the date
        /// is after its end (the half-year of a date in July).
        #[must_use]
        pub fn containing(kind: TaxPeriodKind, date: Date) -> Option<Self> {
            let month = Period::of(date);
            let year = month.year_of();
            let p = match kind {
                TaxPeriodKind::Month => Self::month(month),
                TaxPeriodKind::Quarter => Self::quarter_of(month),
                TaxPeriodKind::HalfYear => Self::half_year(year),
                TaxPeriodKind::NineMonths => Self::nine_months(year),
                TaxPeriodKind::Year => Self::year(year),
            };
            p.contains(date).then_some(p)
        }

        /// The period from the `DECLARHEAD` fields `PERIOD_TYPE`, `PERIOD_MONTH` and `PERIOD_YEAR`.
        #[must_use]
        pub fn from_codes(period_type: u8, month: u32, year: i32) -> Option<Self> {
            let kind = TaxPeriodKind::from_code(period_type)?;
            let end = Period::new(year, month).ok()?;
            Self::ending(kind, end)
        }

        /// Parses `2026-10` (month), `2026-Q3` (quarter), `2026-H1` (half-year), `2026-9M` (nine
        /// months), `2026` or `2026-Y` (year), in any case and with surrounding spaces; the year
        /// must be in `1981..=2099`, as in `regforms::ReportPeriod::parse`.
        pub fn parse(input: &str) -> Result<Self, ValueError> {
            Self::parse_opt(input).ok_or_else(|| Self::error(input))
        }

        fn parse_opt(input: &str) -> Option<Self> {
            let s = input.trim();
            let (y, rest) = match s.split_once('-') {
                Some((y, r)) => (y, Some(r)),
                None => (s, None),
            };
            if y.len() != 4 || !y.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let year: i32 = y.parse().ok()?;
            if !(Self::MIN_YEAR..=Self::MAX_YEAR).contains(&year) {
                return None;
            }
            let year = Year::new(year).ok()?;
            Some(match rest.map(str::to_ascii_uppercase).as_deref() {
                None | Some("Y") => Self::year(year),
                Some("H1") => Self::half_year(year),
                Some("9M") => Self::nine_months(year),
                Some(q) if q.len() == 2 && q.starts_with('Q') => {
                    let n: u32 = q.strip_prefix('Q')?.parse().ok()?;
                    Self::quarter(year, n).ok()?
                }
                Some(m) if m.len() == 2 && m.bytes().all(|b| b.is_ascii_digit()) => {
                    let n: u32 = m.parse().ok()?;
                    Self::month(Period::new(year.get(), n).ok()?)
                }
                _ => return None,
            })
        }

        #[must_use]
        pub fn kind(self) -> TaxPeriodKind {
            self.kind
        }

        pub fn year_of(self) -> Year {
            self.end.year_of()
        }

        /// The last month of the period (`PERIOD_MONTH`: the month itself; 3, 6, 9 or 12 for a
        /// quarter; 6 for a half-year, 9 for nine months, 12 for a year).
        pub fn end(self) -> Period {
            self.end
        }

        /// The first month of the period (January for the cumulative kinds).
        pub fn start(self) -> Period {
            match self.kind {
                TaxPeriodKind::Month => self.end,
                TaxPeriodKind::Quarter => self.end.quarter_start(),
                TaxPeriodKind::HalfYear | TaxPeriodKind::NineMonths | TaxPeriodKind::Year => {
                    self.end.year_start()
                }
            }
        }

        /// The number of the quarter `1..=4` of a quarter, `None` for the other kinds.
        #[must_use]
        pub fn quarter_number(self) -> Option<u32> {
            (self.kind == TaxPeriodKind::Quarter).then(|| self.end.quarter())
        }

        /// The months of the period, starting with the first.
        pub fn months(self) -> impl Iterator<Item = Period> {
            self.start().through(self.end)
        }

        #[must_use]
        pub fn first_day(self) -> Date {
            self.start().first_day()
        }

        #[must_use]
        pub fn last_day(self) -> Date {
            self.end.last_day()
        }

        #[must_use]
        pub fn contains(self, date: Date) -> bool {
            self.first_day() <= date && date <= self.last_day()
        }

        #[must_use]
        pub fn contains_period(self, month: Period) -> bool {
            self.start() <= month && month <= self.end
        }

        /// The previous period of the same kind: the previous month or quarter, or the half-year,
        /// nine months or year of the previous year.
        pub fn prev(self) -> Self {
            let step = match self.kind {
                TaxPeriodKind::Month => 1,
                TaxPeriodKind::Quarter => 3,
                TaxPeriodKind::HalfYear | TaxPeriodKind::NineMonths | TaxPeriodKind::Year => 12,
            };
            TaxPeriod {
                kind: self.kind,
                end: self.end.add_months(-step),
            }
        }

        /// The next period of the same kind.
        pub fn next(self) -> Self {
            let step = match self.kind {
                TaxPeriodKind::Month => 1,
                TaxPeriodKind::Quarter => 3,
                TaxPeriodKind::HalfYear | TaxPeriodKind::NineMonths | TaxPeriodKind::Year => 12,
            };
            TaxPeriod {
                kind: self.kind,
                end: self.end.add_months(step),
            }
        }

        /// The Ukrainian label: «жовтень 2026», «III квартал 2026», «півріччя 2026», «9 місяців
        /// 2026», «2026 рік» (as `regforms::ReportPeriod::label`).
        #[must_use]
        pub fn label_ua(self) -> String {
            let year = self.end.year();
            match self.kind {
                TaxPeriodKind::Month => {
                    format!("{} {year}", self.end.month_of().label_ua())
                }
                TaxPeriodKind::Quarter => {
                    let q = ["I", "II", "III", "IV"][usize::from(self.end.month_of().index0() / 3)];
                    format!("{q} квартал {year}")
                }
                TaxPeriodKind::HalfYear => format!("півріччя {year}"),
                TaxPeriodKind::NineMonths => format!("9 місяців {year}"),
                TaxPeriodKind::Year => format!("{year} рік"),
            }
        }
    }

    impl PartialOrd for TaxPeriod {
        fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
            Some(self.cmp(other))
        }
    }

    impl Ord for TaxPeriod {
        /// By the last month, then by the kind (a month before the quarter it ends).
        fn cmp(&self, other: &Self) -> std::cmp::Ordering {
            (self.end, self.kind).cmp(&(other.end, other.kind))
        }
    }

    impl fmt::Display for TaxPeriod {
        /// The canonical text [`TaxPeriod::parse`] reads back: `2026-03`, `2026-Q1`, `2026-H1`,
        /// `2026-9M`, `2026-Y`.
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            let year = self.end.year();
            match self.kind {
                TaxPeriodKind::Month => write!(f, "{year}-{:02}", self.end.month()),
                TaxPeriodKind::Quarter => write!(f, "{year}-Q{}", self.end.quarter()),
                TaxPeriodKind::HalfYear => write!(f, "{year}-H1"),
                TaxPeriodKind::NineMonths => write!(f, "{year}-9M"),
                TaxPeriodKind::Year => write!(f, "{year}-Y"),
            }
        }
    }

    impl fmt::Debug for TaxPeriod {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "TaxPeriod({self})")
        }
    }

    impl FromStr for TaxPeriod {
        type Err = ValueError;
        fn from_str(input: &str) -> Result<Self, ValueError> {
            Self::parse(input)
        }
    }

    impl Serialize for TaxPeriod {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serializer.collect_str(self)
        }
    }

    impl<'de> Deserialize<'de> for TaxPeriod {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let s = String::deserialize(deserializer)?;
            Self::parse(&s).map_err(serde::de::Error::custom)
        }
    }

    #[cfg(feature = "schema")]
    impl schemars::JsonSchema for TaxPeriod {
        fn schema_name() -> std::borrow::Cow<'static, str> {
            "TaxPeriod".into()
        }

        fn schema_id() -> std::borrow::Cow<'static, str> {
            "kernel::TaxPeriod".into()
        }

        fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
            // The schema of `regforms::ReportPeriod` («RegformPeriod»).
            schemars::json_schema!({
                "type": "string",
                "description": "Звітний період: місяць «2026-03», квартал «2026-Q1», півріччя «2026-H1», 9 місяців «2026-9M», рік «2026-Y»",
                "pattern": "^\\d{4}-(0[1-9]|1[0-2]|Q[1-4]|H1|9M|Y)$",
                "examples": ["2026-03", "2026-Q1", "2026-Y"],
            })
        }
    }
}

/// The API schema of the kinds under the regforms name, `RegformPeriodKind`. regforms has no second
/// enum that duplicates this one, and the schema in `rpc.discover` is the one its derive gives.
#[cfg(feature = "schema")]
impl schemars::JsonSchema for TaxPeriodKind {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "RegformPeriodKind".into()
    }

    fn schema_id() -> std::borrow::Cow<'static, str> {
        "kernel::TaxPeriodKind".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "description": "Kind of a reporting period (`PERIOD_TYPE`).",
            "oneOf": [
                { "description": "1 — month.", "type": "string", "const": "MONTH" },
                { "description": "2 — quarter.", "type": "string", "const": "QUARTER" },
                {
                    "description": "3 — half-year (cumulative: January–June).",
                    "type": "string",
                    "const": "HALF_YEAR"
                },
                {
                    "description": "4 — nine months (cumulative: January–September).",
                    "type": "string",
                    "const": "NINE_MONTHS"
                },
                { "description": "5 — year.", "type": "string", "const": "YEAR" },
            ],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use serde_json::json;

    fn tp(s: &str) -> TaxPeriod {
        s.parse().unwrap()
    }

    fn d(y: i32, m: u32, day: u32) -> Date {
        Date::from_ymd_opt(y, m, day).unwrap()
    }

    fn y(n: i32) -> Year {
        Year::new(n).unwrap()
    }

    #[test]
    fn parse_and_text_of_regforms() {
        for (text, canonical, label) in [
            ("2026-10", "2026-10", "жовтень 2026"),
            ("2026-q3", "2026-Q3", "III квартал 2026"),
            ("2026-H1", "2026-H1", "півріччя 2026"),
            ("2026-9m", "2026-9M", "9 місяців 2026"),
            ("2026", "2026-Y", "2026 рік"),
            (" 2026-Y ", "2026-Y", "2026 рік"),
        ] {
            let p = tp(text);
            assert_eq!(p.to_string(), canonical, "{text}");
            assert_eq!(p.label_ua(), label, "{text}");
            assert_eq!(serde_json::to_value(p).unwrap(), json!(canonical));
            assert_eq!(serde_json::from_value::<TaxPeriod>(json!(text)).unwrap(), p);
        }
        for bad in [
            "2026-13", "2026-Q5", "2026-Q0", "2026-H2", "1980", "2100-Y", "26-03", "2026-3", "",
            "2026-X",
        ] {
            let err = bad.parse::<TaxPeriod>().unwrap_err();
            assert_eq!(err.kind(), ValueKind::TaxPeriod, "{bad}");
            assert_eq!(err.to_string(), format!("некоректний період «{bad}»"));
        }
        let err = serde_json::from_value::<TaxPeriod>(json!("2026-Q7")).unwrap_err();
        assert_eq!(err.to_string(), "некоректний період «2026-Q7»");
    }

    #[test]
    fn kinds_and_codes() {
        for k in TaxPeriodKind::ALL {
            assert_eq!(TaxPeriodKind::from_code(k.code()), Some(k));
        }
        assert_eq!(TaxPeriodKind::from_code(0), None);
        assert_eq!(TaxPeriodKind::NineMonths.label(), "9 місяців");
        assert_eq!(
            serde_json::to_value(TaxPeriodKind::HalfYear).unwrap(),
            json!("HALF_YEAR")
        );
        assert_eq!(TaxPeriod::from_codes(2, 9, 2026), Some(tp("2026-Q3")));
        assert_eq!(TaxPeriod::from_codes(2, 5, 2026), None);
        assert_eq!(TaxPeriod::from_codes(3, 6, 2026), Some(tp("2026-H1")));
        assert_eq!(TaxPeriod::from_codes(5, 6, 2026), None);
        assert_eq!(TaxPeriod::from_codes(1, 13, 2026), None);
        assert_eq!(TaxPeriod::from_codes(9, 12, 2026), None);
    }

    #[test]
    fn bounds_and_months() {
        let q = tp("2026-Q2");
        assert_eq!(q.first_day(), d(2026, 4, 1));
        assert_eq!(q.last_day(), d(2026, 6, 30));
        assert_eq!(q.quarter_number(), Some(2));
        assert_eq!(q.months().count(), 3);
        assert!(q.contains(d(2026, 5, 31)) && !q.contains(d(2026, 7, 1)));
        let h = tp("2026-H1");
        assert_eq!(h.first_day(), d(2026, 1, 1));
        assert_eq!(h.months().count(), 6);
        assert_eq!(tp("2026-9M").last_day(), d(2026, 9, 30));
        assert_eq!(tp("2028-02").last_day(), d(2028, 2, 29));
        assert_eq!(tp("2026").months().count(), 12);
        assert_eq!(h.quarter_number(), None);
        assert!(h.kind().is_cumulative() && !q.kind().is_cumulative());
    }

    #[test]
    fn constructors_and_navigation() {
        let p: Period = "2026-08".parse().unwrap();
        assert_eq!(TaxPeriod::quarter_of(p), tp("2026-Q3"));
        assert_eq!(TaxPeriod::month(p), tp("2026-08"));
        assert_eq!(TaxPeriod::quarter(y(2026), 4).unwrap(), tp("2026-Q4"));
        assert!(TaxPeriod::quarter(y(2026), 5).is_err());
        assert_eq!(TaxPeriod::half_year(y(2026)), tp("2026-H1"));
        assert_eq!(TaxPeriod::nine_months(y(2026)), tp("2026-9M"));
        assert_eq!(TaxPeriod::year(y(2026)), tp("2026-Y"));
        assert_eq!(
            TaxPeriod::ending(TaxPeriodKind::Quarter, "2026-05".parse().unwrap()),
            None
        );
        let at = d(2026, 7, 15);
        assert_eq!(
            TaxPeriod::containing(TaxPeriodKind::Quarter, at),
            Some(tp("2026-Q3"))
        );
        assert_eq!(TaxPeriod::containing(TaxPeriodKind::HalfYear, at), None);
        assert_eq!(
            TaxPeriod::containing(TaxPeriodKind::NineMonths, at),
            Some(tp("2026-9M"))
        );
        assert_eq!(tp("2026-Q1").prev(), tp("2025-Q4"));
        assert_eq!(tp("2026-Q4").next(), tp("2027-Q1"));
        assert_eq!(tp("2026-01").prev(), tp("2025-12"));
        assert_eq!(tp("2026-H1").prev(), tp("2025-H1"));
        assert_eq!(tp("2026-Y").next(), tp("2027-Y"));
        assert!(tp("2026-03") < tp("2026-Q1") && tp("2026-Q1") < tp("2026-04"));
        assert_eq!(tp("2026-Q3").year_of(), y(2026));
        assert_eq!(tp("2026-Q3").end(), "2026-09".parse().unwrap());
        assert_eq!(tp("2026-Q3").start(), "2026-07".parse().unwrap());
    }

    proptest! {
        /// Every period is written as text that reads back as the same period, its months lie
        /// within its bounds, and its end month matches its kind.
        #[test]
        fn round_trip(year in 1981i32..=2099, month in 1u32..=12, k in 0usize..5) {
            let kind = TaxPeriodKind::ALL[k];
            let date = Date::from_ymd_opt(year, month, 1).unwrap();
            let p = TaxPeriod::containing(kind, date)
                .unwrap_or_else(|| TaxPeriod::containing(TaxPeriodKind::Year, date).unwrap());
            let back: TaxPeriod = p.to_string().parse().unwrap();
            prop_assert_eq!(back, p);
            prop_assert!(p.kind().ends_in(p.end().month()));
            prop_assert_eq!(
                TaxPeriod::from_codes(p.kind().code(), p.end().month(), year),
                Some(p)
            );
            for m in p.months() {
                prop_assert!(p.contains(m.first_day()) && p.contains(m.last_day()));
            }
            prop_assert_eq!(p.next().prev(), p);
        }
    }
}
