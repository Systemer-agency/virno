//! Search keys: a field declared `#[field(key)]` in a document header, a row or a card is read
//! through an index. That is either a partial index of the database generated from the declaration
//! (`store::keys`, for a single value of a header or a card), or form B, key rows that a writer
//! maintains (for a value of a row or a list).
//!
//! [`Key`] exists only for such a field: the derive provides `Header::K.<field>`, and nothing else
//! creates one, so a filter on a field that is not a key does not compile. A list filter
//! ([`KeyFilter`]) is a field plus a condition on its stored value. The value is written by the
//! same [`FieldValue::write_value`] as the field itself, so the filter compares against what the
//! writer stored (canonical JSON: an id, an ISO date, an enum code).

use std::marker::PhantomData;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::set::FieldId;
use super::value::FieldValue;

/// The search key of a field of `O` holding a `T` (`Header::K.<field>`). Only the derives create
/// it, for `#[field(key)]` fields.
pub struct Key<T: ?Sized, O> {
    field: FieldId<T, O>,
    _t: PhantomData<fn() -> T>,
}

impl<T: ?Sized, O> Key<T, O> {
    /// Creates the key of a field, for the derives only: the xtask `module-api` forbids it in
    /// module source, as it does [`FieldId::of_derive`].
    #[doc(hidden)]
    pub const fn of_derive(field: FieldId<T, O>) -> Self {
        Key {
            field,
            _t: PhantomData,
        }
    }

    /// The field of the key.
    pub const fn field(self) -> FieldId<T, O> {
        self.field
    }

    /// The JSON key of the field.
    pub const fn name(self) -> &'static str {
        self.field.name()
    }
}

impl<T: FieldValue, O> Key<T, O> {
    /// The field equals `value`.
    pub fn eq(self, value: &T) -> KeyFilter {
        KeyFilter::new(self.name(), KeyCond::Eq(value.write_value()))
    }

    /// The field is one of `values` (with no values, nothing matches).
    pub fn one_of<'a>(self, values: impl IntoIterator<Item = &'a T>) -> KeyFilter
    where
        T: 'a,
    {
        KeyFilter::new(
            self.name(),
            KeyCond::In(values.into_iter().map(FieldValue::write_value).collect()),
        )
    }

    /// The field is none of `values` (a blank field matches).
    pub fn none_of<'a>(self, values: impl IntoIterator<Item = &'a T>) -> KeyFilter
    where
        T: 'a,
    {
        KeyFilter::new(
            self.name(),
            KeyCond::NotIn(values.into_iter().map(FieldValue::write_value).collect()),
        )
    }

    /// The field is blank (not filled).
    pub fn blank(self) -> KeyFilter {
        KeyFilter::new(self.name(), KeyCond::Blank)
    }

    /// The field is filled and not less than `value`: a range of the key's index. This works for a
    /// date, a month or a code, because the stored texts compare as the values do.
    pub fn at_least(self, value: &T) -> KeyFilter {
        KeyFilter::new(self.name(), KeyCond::AtLeast(value.write_value()))
    }

    /// The field is filled and not greater than `value`: a range of the key's index.
    pub fn at_most(self, value: &T) -> KeyFilter {
        KeyFilter::new(self.name(), KeyCond::AtMost(value.write_value()))
    }
}

impl<T: ?Sized, O> Key<super::refs::Ref<T>, O> {
    /// The reference equals the item or the document `id`.
    pub fn is(self, id: kernel::Id) -> KeyFilter {
        KeyFilter::new(self.name(), KeyCond::Eq(Value::String(id.to_string())))
    }

    /// The reference is one of `ids` (with no ids, nothing matches).
    pub fn is_one_of(self, ids: impl IntoIterator<Item = kernel::Id>) -> KeyFilter {
        KeyFilter::new(
            self.name(),
            KeyCond::In(
                ids.into_iter()
                    .map(|i| Value::String(i.to_string()))
                    .collect(),
            ),
        )
    }
}

impl<K, T, O> Key<super::refs::Link<K, T>, O> {
    /// The link names the document `id`.
    pub fn is(self, id: kernel::Id) -> KeyFilter {
        KeyFilter::new(self.name(), KeyCond::Eq(Value::String(id.to_string())))
    }
}

impl<T: ?Sized, O> Clone for Key<T, O> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T: ?Sized, O> Copy for Key<T, O> {}
impl<T: ?Sized, O> std::fmt::Debug for Key<T, O> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Key({})", self.name())
    }
}

/// A list condition on a search key: the field (its JSON key, or `<table>.<field>` for a field of a
/// row) and a condition on its stored value. Code makes it with [`Key`]; the API makes it from
/// `where: {"<field>": {"eq": …}}` and rejects a field that is not a key of the listed types.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeyFilter {
    pub field: String,
    pub cond: KeyCond,
}

impl KeyFilter {
    fn new(field: &str, cond: KeyCond) -> Self {
        KeyFilter {
            field: field.to_string(),
            cond,
        }
    }

    /// The condition on the key of a row of the table `table` (`<table>.<field>`, form B): `Key`
    /// of a row names its field alone.
    pub fn in_table(self, table: &str) -> Self {
        KeyFilter {
            field: format!("{table}.{}", self.field),
            cond: self.cond,
        }
    }

    /// A condition on a field named at run time (the API, `where`); the query checks the name
    /// against the keys of the listed types.
    pub fn named(field: impl Into<String>, cond: KeyCond) -> Self {
        KeyFilter {
            field: field.into(),
            cond,
        }
    }
}

/// The condition of a [`KeyFilter`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KeyCond {
    /// Equal to the stored value.
    Eq(Value),
    /// One of the values (with no values, nothing matches).
    In(Vec<Value>),
    /// None of the values (a blank field matches).
    NotIn(Vec<Value>),
    /// One of the values, or blank. For a choice whose list includes the field's default: a stored
    /// document that never wrote the field reads as the default.
    InOrBlank(Vec<Value>),
    /// None of the values, and filled. For a choice whose list of excluded values includes the
    /// field's default.
    NotInNorBlank(Vec<Value>),
    /// Not filled.
    Blank,
    /// Filled and not less than the value (a range of the key's index).
    AtLeast(Value),
    /// Filled and not greater than the value (a range of the key's index).
    AtMost(Value),
}

impl KeyCond {
    /// Whether the condition holds only for a filled value. Such rows are all in the key's partial
    /// index, so the read may name it (`INDEXED BY`).
    pub fn needs_value(&self) -> bool {
        match self {
            KeyCond::Eq(v) => !v.is_null(),
            KeyCond::In(vs) => !vs.is_empty(),
            KeyCond::AtLeast(v) | KeyCond::AtMost(v) => !v.is_null(),
            KeyCond::NotIn(_)
            | KeyCond::InOrBlank(_)
            | KeyCond::NotInNorBlank(_)
            | KeyCond::Blank => false,
        }
    }
}
