//! The source of a row of the books (the `source` of an entry and of a movement): not a document
//! but the code of the writer that owns the row of its recorder: `primary` (the document's own
//! posting), the code of a calculator (`inventory.costing`) or of a closing step. A plain string
//! would read as «the source document» (`string-ref-fields`); the type names what it is, while
//! staying the same `TEXT` in the database (the column `source` of `led_core_gl_entries` and
//! `led_core_reg_movements`) and the same string in JSON.

use std::borrow::{Borrow, Cow};
use std::fmt;
use std::ops::Deref;

use rusqlite::types::{FromSql, FromSqlResult, ToSql, ToSqlOutput, ValueRef};
use serde::{Deserialize, Serialize};

/// The code of the source of a row of the books: `primary`, a calculator code or a closing step
/// code. Serialized and stored as its text; a code known at compile time is a `const`
/// ([`MovementSource::of_static`], [`MovementSource::PRIMARY`]).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
#[repr(transparent)]
pub struct MovementSource(Cow<'static, str>);

impl MovementSource {
    /// The source of a deserialized declaration that does not carry one (a skipped metadata field,
    /// `CostColumn::source`): the document's own entries.
    pub fn primary_default() -> Self {
        Self::PRIMARY
    }

    /// The source of a document's own entries and movements: its posting.
    pub const PRIMARY: MovementSource = MovementSource::of_static("primary");

    /// The source with a code known at compile time (no allocation).
    pub const fn of_static(code: &'static str) -> Self {
        MovementSource(Cow::Borrowed(code))
    }

    /// The code as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether this is the document's own posting ([`MovementSource::PRIMARY`]).
    pub fn is_primary(&self) -> bool {
        self.as_str() == Self::PRIMARY.as_str()
    }
}

impl Deref for MovementSource {
    type Target = str;
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl AsRef<str> for MovementSource {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

// `Hash`, `Eq` and `Ord` of the type are those of the text: a map keyed by sources is searched
// by `&str`.
impl Borrow<str> for MovementSource {
    fn borrow(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for MovementSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl From<&str> for MovementSource {
    fn from(code: &str) -> Self {
        MovementSource(Cow::Owned(code.to_string()))
    }
}

impl From<&String> for MovementSource {
    fn from(code: &String) -> Self {
        MovementSource::from(code.as_str())
    }
}

impl From<String> for MovementSource {
    fn from(code: String) -> Self {
        MovementSource(Cow::Owned(code))
    }
}

impl From<&MovementSource> for MovementSource {
    fn from(source: &MovementSource) -> Self {
        source.clone()
    }
}

impl From<MovementSource> for String {
    fn from(source: MovementSource) -> Self {
        source.0.into_owned()
    }
}

impl PartialEq<str> for MovementSource {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<&str> for MovementSource {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl PartialEq<String> for MovementSource {
    fn eq(&self, other: &String) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<MovementSource> for str {
    fn eq(&self, other: &MovementSource) -> bool {
        self == other.as_str()
    }
}

impl PartialEq<MovementSource> for &str {
    fn eq(&self, other: &MovementSource) -> bool {
        *self == other.as_str()
    }
}

impl PartialEq<MovementSource> for String {
    fn eq(&self, other: &MovementSource) -> bool {
        self == other.as_str()
    }
}

impl ToSql for MovementSource {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        self.as_str().to_sql()
    }
}

impl FromSql for MovementSource {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        String::column_result(value).map(MovementSource::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_source_is_its_text_in_json_and_in_comparisons() {
        let s = MovementSource::from("inventory.costing");
        assert_eq!(serde_json::to_value(&s).unwrap(), "inventory.costing");
        let back: MovementSource = serde_json::from_str("\"primary\"").unwrap();
        assert_eq!(back, MovementSource::PRIMARY);
        assert!(back.is_primary());
        assert!(s == "inventory.costing");
        assert_eq!(s.to_string(), "inventory.costing");
        let set: std::collections::BTreeSet<MovementSource> = [s].into();
        assert!(set.contains("inventory.costing"));
    }
}
