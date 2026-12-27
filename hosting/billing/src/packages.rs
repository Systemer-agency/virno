//! The packages of the page «Ціни» with their monthly prices (`packages.json`; a test of the
//! website keeps the pages and this file the same).

use std::sync::LazyLock;

use serde::Deserialize;

/// Where the program of the client works.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// On our server: an unpaid database is closed.
    Ours,
    /// On the server of the client: we cannot close it.
    Own,
}

impl Place {
    pub fn code(self) -> &'static str {
        match self {
            Place::Ours => "ours",
            Place::Own => "own",
        }
    }

    pub fn of(code: &str) -> Option<Place> {
        [Place::Ours, Place::Own]
            .into_iter()
            .find(|p| p.code() == code)
    }

    pub fn text(self) -> &'static str {
        match self {
            Place::Ours => "на нашому сервері",
            Place::Own => "на вашому сервері",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Package {
    pub code: String,
    pub name: String,
    /// Hryvnias a month on our server.
    ours: i64,
    /// Hryvnias a month on the server of the client.
    own: i64,
}

impl Package {
    /// The price of a month in kopecks.
    pub fn price(&self, place: Place) -> i64 {
        100 * match place {
            Place::Ours => self.ours,
            Place::Own => self.own,
        }
    }
}

static PACKAGES: LazyLock<Vec<Package>> = LazyLock::new(|| {
    // saturate: a broken file sells nothing; the test below reads it before any build is released
    serde_json::from_str(include_str!("../packages.json")).unwrap_or_default()
});

pub fn all() -> &'static [Package] {
    &PACKAGES
}

pub fn of(code: &str) -> Option<&'static Package> {
    all().iter().find(|p| p.code == code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prices_are_in_kopecks() {
        assert_eq!(all().len(), 4);
        assert_eq!(of("one").unwrap().price(Place::Ours), 49_000);
        assert_eq!(of("group").unwrap().price(Place::Own), 249_000);
        assert!(of("nema").is_none());
        assert_eq!(Place::of("own"), Some(Place::Own));
        assert_eq!(Place::of("x"), None);
    }
}
