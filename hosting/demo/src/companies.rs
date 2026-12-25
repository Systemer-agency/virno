//! The sample companies a visitor can open.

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_company_is_found_by_its_code() {
        for c in Company::ALL {
            assert_eq!(Company::of(c.code()), Some(c));
        }
        assert_eq!(Company::of("demo_trade"), None);
    }
}
