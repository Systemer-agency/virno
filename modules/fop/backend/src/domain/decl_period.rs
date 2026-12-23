//! The cumulative reporting periods of the single tax declaration (п. 294.1, п. 296.7 ПКУ; the
//! deadlines are in п. 296.3): І квартал, півріччя, три квартали, рік, with their codes, ends,
//! labels and previous period.

use engine::prelude::*;
use engine::typed::FieldEnum;
use kernel::{Month, TaxPeriod, Year};

/// Cumulative reporting period of the declaration (п. 294.1, п. 296.3 ПКУ): the field
/// `periodType` of the declaration.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DeclPeriod {
    #[value(code = "Q1", label = "I квартал")]
    Q1,
    #[value(code = "H1", label = "Півріччя")]
    H1,
    #[value(code = "M9", label = "Три квартали")]
    M9,
    #[value(code = "YEAR", label = "Рік")]
    Year,
}

/// The periods with their labels ([`DeclPeriod`]).
pub const DECL_PERIODS: &[(&str, &str)] = DeclPeriod::OPTIONS;

impl DeclPeriod {
    /// The reporting period of the declaration for `year`: І квартал is a quarter, півріччя and три
    /// квартали are cumulative from 1 January, рік is the year (п. 294.1 ПКУ).
    pub fn tax_period(self, y: Year) -> Option<TaxPeriod> {
        Some(match self {
            DeclPeriod::Q1 => TaxPeriod::quarter(y, 1).ok()?,
            DeclPeriod::H1 => TaxPeriod::half_year(y),
            DeclPeriod::M9 => TaxPeriod::nine_months(y),
            DeclPeriod::Year => TaxPeriod::year(y),
        })
    }

    /// The period of the declaration for a reporting period; `None` if it is not one of them (a
    /// month, or a quarter other than the first).
    pub fn of_tax_period(p: TaxPeriod) -> Option<Self> {
        match p.kind() {
            kernel::TaxPeriodKind::Quarter if p.quarter_number() == Some(1) => Some(DeclPeriod::Q1),
            kernel::TaxPeriodKind::HalfYear => Some(DeclPeriod::H1),
            kernel::TaxPeriodKind::NineMonths => Some(DeclPeriod::M9),
            kernel::TaxPeriodKind::Year => Some(DeclPeriod::Year),
            kernel::TaxPeriodKind::Month | kernel::TaxPeriodKind::Quarter => None,
        }
    }

    pub fn end_month(self) -> u32 {
        self.last_month().get()
    }

    /// The last month of the period: March, June, September, December.
    pub fn last_month(self) -> Month {
        match self {
            DeclPeriod::Q1 => Month::MARCH,
            DeclPeriod::H1 => Month::JUNE,
            DeclPeriod::M9 => Month::SEPTEMBER,
            DeclPeriod::Year => Month::DECEMBER,
        }
    }

    /// The period ending in a quarter-end month.
    pub fn of_month(month: u32) -> Option<Self> {
        Some(match month {
            3 => DeclPeriod::Q1,
            6 => DeclPeriod::H1,
            9 => DeclPeriod::M9,
            12 => DeclPeriod::Year,
            _ => return None,
        })
    }

    pub fn prev(self) -> Option<Self> {
        match self {
            DeclPeriod::Q1 => None,
            DeclPeriod::H1 => Some(DeclPeriod::Q1),
            DeclPeriod::M9 => Some(DeclPeriod::H1),
            DeclPeriod::Year => Some(DeclPeriod::M9),
        }
    }

    pub fn end(self, year: Year) -> Date {
        Period::from_parts(year, self.last_month()).last_day()
    }

    /// The months of the period of `year`, from January to [`DeclPeriod::end`].
    pub fn months(self, year: Year) -> impl Iterator<Item = Period> {
        year.first_period()
            .through(Period::from_parts(year, self.last_month()))
    }

    /// «І квартал 2026 року», «півріччя 2026 року», «три квартали 2026 року», «2026 рік».
    pub fn label_of(self, year: Year) -> String {
        match self {
            DeclPeriod::Q1 => format!("I квартал {year} року"),
            DeclPeriod::H1 => format!("півріччя {year} року"),
            DeclPeriod::M9 => format!("три квартали {year} року"),
            DeclPeriod::Year => format!("{year} рік"),
        }
    }

    /// The quarter for which the declaration of this cumulative period charges the tax: rows 14
    /// (14.1 = 12 − 13) and 25 (23 − 24) of the declaration are the tax of the last quarter, since
    /// the rows of the previous period are deducted (п. 296.7 ПКУ; наказ № 578 у ред. № 57). «ЄП 3
    /// групи за три квартали: 266 000,00» reads as the tax of nine months, so an obligation names
    /// the quarter and the declaration: «ІІІ квартал 2026 року (декларація за три квартали)».
    pub fn quarter_label(self, year: Year) -> String {
        match self {
            DeclPeriod::Q1 => self.label_of(year),
            DeclPeriod::H1 => format!("II квартал {year} року (декларація за півріччя)"),
            DeclPeriod::M9 => format!("III квартал {year} року (декларація за три квартали)"),
            DeclPeriod::Year => format!("IV квартал {year} року (декларація за {year} рік)"),
        }
    }

    pub fn report_period(self, year: Year) -> regforms::ReportPeriod {
        match self {
            DeclPeriod::Q1 => {
                regforms::ReportPeriod::quarter_of(kernel::Period::from_parts(year, Month::MARCH))
            }
            DeclPeriod::H1 => regforms::ReportPeriod::half_year(year),
            DeclPeriod::M9 => regforms::ReportPeriod::nine_months(year),
            DeclPeriod::Year => regforms::ReportPeriod::year(year),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn y2026() -> Year {
        Year::new(2026).unwrap()
    }

    #[test]
    fn periods_chain() {
        assert_eq!(DeclPeriod::of_month(6), Some(DeclPeriod::H1));
        assert_eq!(DeclPeriod::Year.prev(), Some(DeclPeriod::M9));
        assert_eq!(DeclPeriod::Q1.prev(), None);
        assert_eq!(
            DeclPeriod::M9.end(y2026()),
            Date::from_ymd_opt(2026, 9, 30).unwrap()
        );
        assert_eq!(DeclPeriod::parse("H1"), Some(DeclPeriod::H1));
    }

    /// An obligation from a cumulative declaration names its quarter.
    #[test]
    fn quarter_labels() {
        assert_eq!(DeclPeriod::Q1.quarter_label(y2026()), "I квартал 2026 року");
        assert_eq!(
            DeclPeriod::M9.quarter_label(y2026()),
            "III квартал 2026 року (декларація за три квартали)"
        );
        assert_eq!(
            DeclPeriod::Year.quarter_label(y2026()),
            "IV квартал 2026 року (декларація за 2026 рік)"
        );
    }
}
