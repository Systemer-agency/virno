//! Reporting periods of DPS forms and their `DECLARHEAD` codes (наказ № 729).
//!
//! [`ReportPeriod`] is a [`kernel::TaxPeriod`] under the names of the regforms API (the JSON schema
//! `RegformPeriod`). Its parts are private, so an impossible period (a quarter ending in May, the
//! month 13) cannot be constructed, and its first and last days always exist.

use std::fmt;

use kernel::{Period, TaxPeriod, TaxPeriodKind, ValueError, Year};
use serde::{Deserialize, Serialize};

/// A reporting period: its kind and its **last** month (`PERIOD_MONTH`). Made only consistent
/// (see [`kernel::TaxPeriod`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ReportPeriod(TaxPeriod);

impl From<TaxPeriod> for ReportPeriod {
    fn from(p: TaxPeriod) -> Self {
        ReportPeriod(p)
    }
}

impl From<ReportPeriod> for TaxPeriod {
    fn from(p: ReportPeriod) -> Self {
        p.0
    }
}

impl ReportPeriod {
    /// A month.
    pub fn month(month: Period) -> Self {
        ReportPeriod(TaxPeriod::month(month))
    }

    /// The quarter `1..=4` of a year.
    pub fn quarter(year: Year, quarter: u32) -> Result<Self, ValueError> {
        TaxPeriod::quarter(year, quarter).map(ReportPeriod)
    }

    /// The quarter a month is in.
    pub fn quarter_of(month: Period) -> Self {
        ReportPeriod(TaxPeriod::quarter_of(month))
    }

    pub fn half_year(year: Year) -> Self {
        ReportPeriod(TaxPeriod::half_year(year))
    }

    pub fn nine_months(year: Year) -> Self {
        ReportPeriod(TaxPeriod::nine_months(year))
    }

    pub fn year(year: Year) -> Self {
        ReportPeriod(TaxPeriod::year(year))
    }

    /// The period of a kind that ends with the month `end`; `None` when no period of the kind
    /// ends then (a quarter ending in May).
    pub fn ending(kind: TaxPeriodKind, end: Period) -> Option<Self> {
        TaxPeriod::ending(kind, end).map(ReportPeriod)
    }

    /// Parses `2026-10` (month), `2026-Q3` (quarter), `2026-H1` (half-year), `2026-9M` (nine
    /// months), `2026` or `2026-Y` (year); the error says «некоректний період «…»».
    pub fn parse(s: &str) -> Result<Self, ValueError> {
        TaxPeriod::parse(s).map(ReportPeriod)
    }

    /// The period from the `DECLARHEAD` codes `PERIOD_TYPE`, `PERIOD_MONTH` and `PERIOD_YEAR`.
    pub fn from_codes(period_type: u8, month: u32, year: i32) -> Option<Self> {
        TaxPeriod::from_codes(period_type, month, year).map(ReportPeriod)
    }

    /// The same period as a kernel type.
    pub fn tax(self) -> TaxPeriod {
        self.0
    }

    pub fn kind(self) -> TaxPeriodKind {
        self.0.kind()
    }

    pub fn year_of(self) -> Year {
        self.0.year_of()
    }

    /// The last month of the period (`PERIOD_MONTH`: the month itself; 3/6/9/12 for quarters;
    /// 6, 9, 12).
    pub fn end(self) -> Period {
        self.0.end()
    }

    /// The first month of the period (January for the cumulative kinds).
    pub fn start(self) -> Period {
        self.0.start()
    }

    /// The number of the quarter `1..=4` of a quarter, `None` for the other kinds.
    pub fn quarter_number(self) -> Option<u32> {
        self.0.quarter_number()
    }

    /// First day of the period (cumulative periods start on 1 January).
    pub fn first_day(self) -> chrono::NaiveDate {
        self.0.first_day()
    }

    /// Last day of the period.
    pub fn last_day(self) -> chrono::NaiveDate {
        self.0.last_day()
    }

    /// Ukrainian label: «жовтень 2026», «III квартал 2026», «2026 рік».
    pub fn label(self) -> String {
        self.0.label_ua()
    }
}

impl fmt::Display for ReportPeriod {
    /// The canonical string accepted by [`ReportPeriod::parse`]: `2026-03`, `2026-Q1`,
    /// `2026-H1`, `2026-9M`, `2026-Y`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

impl schemars::JsonSchema for ReportPeriod {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "RegformPeriod".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "description": "Звітний період: місяць «2026-03», квартал «2026-Q1», півріччя «2026-H1», 9 місяців «2026-9M», рік «2026-Y»",
            "pattern": "^\\d{4}-(0[1-9]|1[0-2]|Q[1-4]|H1|9M|Y)$",
            "examples": ["2026-03", "2026-Q1", "2026-Y"],
        })
    }
}

impl Serialize for ReportPeriod {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for ReportPeriod {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        ReportPeriod::parse(&s)
            .map_err(|_| serde::de::Error::custom(format!("некоректний період «{s}»")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn y(n: i32) -> Year {
        Year::new(n).unwrap()
    }

    fn m(year: i32, month: u32) -> Period {
        Period::new(year, month).unwrap()
    }

    #[test]
    fn parse_and_codes() {
        let p = ReportPeriod::parse("2026-10").unwrap();
        assert_eq!(
            (p.kind().code(), p.end().month(), p.year_of().get()),
            (1, 10, 2026)
        );
        let q = ReportPeriod::parse("2026-Q3").unwrap();
        assert_eq!((q.kind().code(), q.end().month()), (2, 9));
        assert_eq!(ReportPeriod::parse("2026-H1").unwrap().kind().code(), 3);
        assert_eq!(ReportPeriod::parse("2026-9M").unwrap().end().month(), 9);
        let yp = ReportPeriod::parse("2026").unwrap();
        assert_eq!((yp.kind().code(), yp.end().month()), (5, 12));
        assert_eq!(ReportPeriod::parse("2026-y").unwrap(), yp);
        for bad in ["2026-13", "2026-Q5", "26-10", "2026-1", "abcd", "2100"] {
            let err = ReportPeriod::parse(bad).unwrap_err();
            assert_eq!(err.to_string(), format!("некоректний період «{bad}»"));
        }
        for s in ["2026-01", "2026-Q4", "2026-H1", "2026-9M", "2026-Y"] {
            assert_eq!(ReportPeriod::parse(s).unwrap().to_string(), s);
        }
        for k in [
            TaxPeriodKind::Month,
            TaxPeriodKind::Quarter,
            TaxPeriodKind::HalfYear,
            TaxPeriodKind::NineMonths,
            TaxPeriodKind::Year,
        ] {
            assert_eq!(TaxPeriodKind::from_code(k.code()), Some(k));
        }
        assert_eq!(TaxPeriodKind::from_code(0), None);
    }

    #[test]
    fn json_is_the_text() {
        let q = ReportPeriod::quarter(y(2026), 3).unwrap();
        assert_eq!(serde_json::to_value(q).unwrap(), json!("2026-Q3"));
        assert_eq!(
            serde_json::from_value::<ReportPeriod>(json!("2026-q3")).unwrap(),
            q
        );
        let err = serde_json::from_value::<ReportPeriod>(json!("2026-Q7")).unwrap_err();
        assert_eq!(err.to_string(), "некоректний період «2026-Q7»");
        assert_eq!(
            serde_json::to_value(TaxPeriodKind::NineMonths).unwrap(),
            json!("NINE_MONTHS")
        );
    }

    #[test]
    fn days_and_labels() {
        let q = ReportPeriod::quarter(y(2026), 3).unwrap();
        assert_eq!(q.first_day().to_string(), "2026-07-01");
        assert_eq!(q.last_day().to_string(), "2026-09-30");
        assert_eq!(
            ReportPeriod::year(y(2026)).last_day().to_string(),
            "2026-12-31"
        );
        assert_eq!(
            ReportPeriod::nine_months(y(2026)).first_day().to_string(),
            "2026-01-01"
        );
        assert_eq!(
            ReportPeriod::month(m(2026, 2)).last_day().to_string(),
            "2026-02-28"
        );
        assert_eq!(ReportPeriod::month(m(2026, 10)).label(), "жовтень 2026");
        assert_eq!(q.label(), "III квартал 2026");
        assert_eq!(ReportPeriod::from_codes(2, 7, 2026), None);
        assert!(ReportPeriod::quarter(y(2026), 5).is_err());
        assert_eq!(
            ReportPeriod::ending(TaxPeriodKind::Quarter, m(2026, 5)),
            None
        );
        assert_eq!(ReportPeriod::quarter_of(m(2026, 8)), q);
    }
}
