//! A reference from a row of one document to a row of another: the row number in the target's
//! numbering, typed by that numbering's marker. A row of an adjustment calculation names the tax
//! invoice row it changes as `LineRef<TaxInvoiceLine>`, never as a bare integer that another row
//! number could be passed as.

use std::marker::PhantomData;

use serde_json::Value;

use super::FieldValue;
use crate::error::{Error, Result};
use crate::meta::{FieldKind, FieldMeta};

/// The row numbering a [`LineRef`] points into: a marker type of the module that owns the
/// numbering. It defines what «row 3» means (a position in a table, a document's current numbering
/// after its adjustments …).
pub trait LineSpace: 'static {
    /// What a row of the numbering is called in a message («рядок податкової накладної»).
    const ROW: &'static str;
}

/// The number (from 1) of a row of the numbering `T`.
#[repr(transparent)]
pub struct LineRef<T: LineSpace> {
    no: u32,
    _space: PhantomData<fn() -> T>,
}

impl<T: LineSpace> LineRef<T> {
    /// The row `no`, or `None` if it is not a row number (0 or less, or above `u32`).
    pub fn new(no: i64) -> Option<Self> {
        match u32::try_from(no) {
            Ok(no) if no >= 1 => Some(LineRef {
                no,
                _space: PhantomData,
            }),
            _ => None,
        }
    }

    /// The number of the row (from 1).
    pub fn no(self) -> u32 {
        self.no
    }

    /// The number as the integer the rows of the numbering carry.
    pub fn as_i64(self) -> i64 {
        i64::from(self.no)
    }
}

impl<T: LineSpace> Clone for LineRef<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T: LineSpace> Copy for LineRef<T> {}
impl<T: LineSpace> PartialEq for LineRef<T> {
    fn eq(&self, other: &Self) -> bool {
        self.no == other.no
    }
}
impl<T: LineSpace> Eq for LineRef<T> {}
impl<T: LineSpace> std::fmt::Debug for LineRef<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "LineRef({})", self.no)
    }
}

impl<T: LineSpace> FieldValue for LineRef<T> {
    const KINDS: &'static [FieldKind] = &[FieldKind::Int];
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::int(name, label)
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        match crate::fields::value::opt_i64(key, v)? {
            None => Ok(None),
            Some(n) => LineRef::new(n).map(Some).ok_or_else(|| {
                Error::field(
                    key,
                    format!("{} № {n} не існує: номери рядків — від 1", T::ROW),
                )
            }),
        }
    }
    fn write_value(&self) -> Value {
        Value::from(self.no)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rows;
    impl LineSpace for Rows {
        const ROW: &'static str = "рядок";
    }

    #[test]
    fn a_row_number_is_from_one() {
        assert_eq!(LineRef::<Rows>::new(3).map(LineRef::no), Some(3));
        assert!(LineRef::<Rows>::new(0).is_none());
        assert!(LineRef::<Rows>::new(-1).is_none());
        let v = serde_json::json!(2);
        assert_eq!(
            LineRef::<Rows>::read_value("line", Some(&v))
                .unwrap()
                .map(LineRef::no),
            Some(2)
        );
        assert!(LineRef::<Rows>::read_value("line", Some(&serde_json::json!(0))).is_err());
    }
}
