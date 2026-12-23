//! The bounded shapes of an answer: a page with its total ([`Page`], [`Total`]) and a reference
//! shown with its name ([`Shown`]).
//!
//! A read asks for what it needs: the first row (`Option`), whether there is one (`bool`), every
//! row (`Vec`, only for the reads of a computation) or a page with its total ([`Page`]). Only a
//! page counts rows. The count of a filtered list stops at [`TOTAL_BOUND`] («понад 10 000»), and an
//! unfiltered list is counted exactly.

use serde::{Deserialize, Serialize};

/// Where the count of a filtered list stops ([`Total::AtLeast`]).
pub const TOTAL_BOUND: u64 = 10_000;

/// How many rows the count of a filtered list reads: one past [`TOTAL_BOUND`] tells «more than»
/// from «exactly».
pub const TOTAL_PROBE: i64 = 10_001;

/// The total of a page ([`Page`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Total {
    /// Exactly this many rows.
    Exact(u64),
    /// More than the bound: «понад 10 000».
    AtLeast(u64),
}

impl Total {
    /// The number shown (the bound for [`Total::AtLeast`]).
    pub fn count(self) -> u64 {
        match self {
            Total::Exact(n) | Total::AtLeast(n) => n,
        }
    }

    /// Whether the number is exact.
    pub fn is_exact(self) -> bool {
        matches!(self, Total::Exact(_))
    }

    /// The total of a filtered list counted up to the bound: `counted` rows of at most
    /// `TOTAL_BOUND + 1` read.
    pub fn bounded(counted: u64) -> Total {
        if counted > TOTAL_BOUND {
            Total::AtLeast(TOTAL_BOUND)
        } else {
            Total::Exact(counted)
        }
    }
}

/// A page of a list and its total: `{items, total}` on the wire, with `totalExact: false` when the
/// total is the bound (`ListPage<T>`).
#[derive(Debug, Clone, PartialEq)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: Total,
}

impl<T> Page<T> {
    /// Maps the rows of the page with `f` and keeps the total.
    pub fn map<U>(self, f: impl FnMut(T) -> U) -> Page<U> {
        Page {
            items: self.items.into_iter().map(f).collect(),
            total: self.total,
        }
    }
}

impl<T: Serialize> Serialize for Page<T> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let exact = self.total.is_exact();
        let mut m = s.serialize_map(Some(if exact { 2 } else { 3 }))?;
        m.serialize_entry("items", &self.items)?;
        m.serialize_entry("total", &self.total.count())?;
        if !exact {
            m.serialize_entry("totalExact", &false)?;
        }
        m.end()
    }
}

/// A reference in an answer together with its name (`{id, name}`), so a client never has to list a
/// catalog to name an id. The names are read with one query per catalog type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Shown<T = kernel::Id> {
    pub id: T,
    pub name: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_probe_is_one_past_the_bound() {
        assert_eq!(u64::try_from(TOTAL_PROBE).ok(), Some(TOTAL_BOUND + 1));
        assert_eq!(Total::bounded(TOTAL_BOUND), Total::Exact(TOTAL_BOUND));
        assert_eq!(Total::bounded(TOTAL_BOUND + 1), Total::AtLeast(TOTAL_BOUND));
        let page = Page {
            items: vec![1],
            total: Total::AtLeast(TOTAL_BOUND),
        };
        assert_eq!(
            serde_json::to_value(page).ok(),
            Some(serde_json::json!({"items": [1], "total": 10_000, "totalExact": false}))
        );
    }
}
