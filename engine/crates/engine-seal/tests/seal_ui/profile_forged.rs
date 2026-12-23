//! A condition of applicability is evaluated over an organization's profile on a date, which only
//! the core makes (`engine::tax_profile::profile_on`): a module can neither make its own profile
//! («the card today»), because `ProfileFacts` is sealed, nor name a profile flag that the closed
//! list does not have.
use engine::prelude::Date;
use engine::{ProfileFacts, ProfileFlag, Visibility};

struct Today;

impl ProfileFacts for Today {
    fn holds(&self, _flag: ProfileFlag) -> bool {
        true
    }
    fn on(&self) -> Date {
        Date::MIN
    }
}

fn typo() -> Visibility {
    Visibility::flag(ProfileFlag::VatPayr)
}

fn main() {}
