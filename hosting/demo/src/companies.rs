//! The sample companies a visitor can open, and the months they are filled with.

use engine::kernel::Period;
use server::templates::TemplatePeriod;

/// A sample company: a template of the demo module and the name the visitor sees.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Company {
    /// A wholesale company, a payer of VAT.
    Trade,
    /// A sole proprietor of the third group.
    Fop,
    /// A software company, a resident of Diia City.
    It,
}

impl Company {
    pub const ALL: [Company; 3] = [Company::Trade, Company::Fop, Company::It];

    /// The code of `guest.enter {company}` and of the address of the entry page.
    pub const fn code(self) -> &'static str {
        match self {
            Company::Trade => "trade",
            Company::Fop => "fop",
            Company::It => "it",
        }
    }

    pub fn of(code: &str) -> Option<Company> {
        Company::ALL.into_iter().find(|c| c.code() == code)
    }

    /// The template of the demo module.
    pub const fn template(self) -> &'static str {
        match self {
            Company::Trade => "demo_trade",
            Company::Fop => "demo_fop3",
            Company::It => "demo_it_diia",
        }
    }

    /// The name of the sample; a copy adds its number.
    pub const fn name(self) -> &'static str {
        match self {
            Company::Trade => "Демо: торгівля",
            Company::Fop => "Демо: ФОП",
            Company::It => "Демо: IT-компанія",
        }
    }
}

/// The months of a sample: a year of its template up to `through`.
///
/// The program counts the terms of taxes, reports and wages from today, so a company whose books
/// stopped long ago greets a visitor with a year of overdue tasks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Story {
    pub year: i32,
    /// The last filled month.
    pub through: Period,
}

impl Story {
    /// How many months of the current year must have ended before a sample shows it: after one
    /// month a company has too few documents, and the last whole year is only a month old.
    const ENOUGH_MONTHS: i32 = 2;

    /// The newest of the years a template offers (`infobase.template.list` → `periods`).
    pub fn newest(periods: &[TemplatePeriod]) -> Option<Story> {
        periods
            .iter()
            .filter_map(|p| {
                let from: Period = p.from.parse().ok()?;
                let through: Period = p.to.parse().ok()?;
                let enough = !p.partial || from.months_until(through) + 1 >= Self::ENOUGH_MONTHS;
                enough.then_some(Story {
                    year: p.year,
                    through,
                })
            })
            .max_by_key(|s| s.through)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn period(from: &str, to: &str, partial: bool) -> TemplatePeriod {
        TemplatePeriod {
            year: from.parse::<Period>().unwrap().year(),
            from: from.into(),
            to: to.into(),
            partial,
            working_period_hint: None,
            label: String::new(),
        }
    }

    fn newest(periods: &[TemplatePeriod]) -> Option<String> {
        Story::newest(periods).map(|s| format!("{} {}", s.year, s.through))
    }

    #[test]
    fn a_sample_shows_the_newest_year_that_is_not_almost_empty() {
        let last = period("2026-01", "2026-12", false);
        // January: the year has just begun, only whole years are offered.
        let january = [period("2025-01", "2025-12", false), last.clone()];
        assert_eq!(newest(&january).as_deref(), Some("2026 2026-12"));
        // February: one month of the new year has ended.
        let february = [last.clone(), period("2027-01", "2027-01", true)];
        assert_eq!(newest(&february).as_deref(), Some("2026 2026-12"));
        // From March the new year is shown, and every month moves it on.
        let march = [last.clone(), period("2027-01", "2027-02", true)];
        assert_eq!(newest(&march).as_deref(), Some("2027 2027-02"));
        let december = [last, period("2027-01", "2027-11", true)];
        assert_eq!(newest(&december).as_deref(), Some("2027 2027-11"));
        assert_eq!(newest(&[]), None);
    }

    #[test]
    fn a_company_is_found_by_its_code() {
        for c in Company::ALL {
            assert_eq!(Company::of(c.code()), Some(c));
        }
        assert_eq!(Company::of("demo_trade"), None);
    }
}
