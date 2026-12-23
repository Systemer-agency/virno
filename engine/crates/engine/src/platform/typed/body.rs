//! [`Body`] writes the JSON of `doc.save` / `catalog.save` from a structure (a header, a table row,
//! the tables, the `data` of a card) **field by field, in the order of the calls**.
//!
//! The demo database seeding and the print samples drive the program through RPC, as an accountant
//! does, and the demo database snapshots hold the bodies they save byte for byte: the order of the
//! keys, the form of a number (`"600"`, `100`, `"600.00"`), an explicit `false`, `null` or `""`.
//! [`FieldSet::write`] follows the rules of a stored body instead (keys in the order of the
//! structure, numbers in canonical form, no blank value over a missing key), which gives a
//! different JSON. `Body` keeps the names typed ([`FieldId`], [`TableId`]: a typo does not compile,
//! and a value has the type of its field) while keeping that JSON:
//!
//! * keys go in the order of the calls (a key set twice keeps its first place, as with `json!` +
//!   `h["k"] = …`);
//! * [`Body::set`] always writes the value, including a blank one (`false`, a zero, `""`), like a
//!   `json!` literal; [`Body::opt`] writes nothing for `None`; [`Body::null`] writes `null`;
//! * a number is canonical by default (`Amount` → `"600.00"`, the JSON of `json!(amount)`);
//!   [`Body::text`] writes the shortest text (`"600"`, `"41.25"`) and [`Body::number`] a JSON
//!   number (`100`, `1.5`): the number forms found in the demo snapshots;
//! * [`Body::of`] writes a whole structure in its own order ([`FieldSet::write`]) when that is the
//!   order of the old JSON; [`Body::table`] writes the rows of a table part.
//!
//! ```
//! use engine::typed::*;
//! use kernel::Amount;
//!
//! #[derive(DocFields, Debug, Clone, PartialEq)]
//! pub struct Header {
//!     #[field(label = "Сума")]
//!     pub amount: Amount,
//!     #[field(label = "Без ПДВ")]
//!     pub exempt: bool,
//!     #[field(label = "Коментар")]
//!     pub note: Option<String>,
//! }
//!
//! let f = Header::F;
//! let body = Body::new()
//!     .set(f.exempt, false)
//!     .text(f.amount, Amount::from_int(600))
//!     .set(f.note, String::new());
//! assert_eq!(
//!     serde_json::to_string(&body.into_value()).unwrap(),
//!     r#"{"exempt":false,"amount":"600","note":""}"#
//! );
//! ```

use kernel::{Amount, CurAmount, Decimal, Id, Price, Qty, Rate};
use serde_json::{Map, Number, Value};

use crate::fields::Row;

use super::set::{FieldId, FieldSet, TableId};
use super::value::FieldValue;

/// The key of the organization in a card of a per-organization catalog.
const ORG: &str = "org";

/// The JSON of a body for `doc.save` / `catalog.save` written field by field (the module
/// documentation).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Body(Row);

/// A decimal value a field may have, with the plain forms of its JSON ([`Body::text`],
/// [`Body::number`]).
pub trait Decimals: FieldValue {
    /// The value.
    fn decimal(&self) -> Decimal;
}

macro_rules! decimals {
    ($($ty:ty),*) => {$(
        impl Decimals for $ty {
            fn decimal(&self) -> Decimal {
                <$ty>::decimal(*self)
            }
        }
    )*};
}
decimals!(Amount, Qty, Price, Rate);

impl Decimals for Decimal {
    fn decimal(&self) -> Decimal {
        *self
    }
}

/// The JSON form of a decimal value ([`Body::form`]). A value passed between parts of the seeding
/// as JSON (`TaxDue::amount`, «the amount exactly as the document gets it») keeps this form in the
/// document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumForm {
    /// The JSON of the type: `"600.00"` for an `Amount` ([`Body::set`]).
    Canonical,
    /// The shortest text: `"600"` ([`Body::text`]).
    Text,
    /// A JSON number: `600` ([`Body::number`]).
    Number,
    /// The text with this many decimals: `NumForm::Fixed(2)` of a `Price` is `"600.00"` (a price
    /// the old seeding wrote as an amount).
    Fixed(u32),
}

impl NumForm {
    /// The form of a stored value: [`NumForm::Number`] for a JSON number, [`NumForm::Text`] for a
    /// string that is the shortest text of its number, [`NumForm::Canonical`] for anything else.
    pub fn of(v: &Value) -> NumForm {
        match v {
            Value::Number(_) => NumForm::Number,
            Value::String(s) => match s.parse::<Decimal>() {
                Ok(d) if plain(d) == *s => NumForm::Text,
                _ => NumForm::Canonical,
            },
            Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => NumForm::Canonical,
        }
    }
}

/// The shortest text of a decimal: `600.00` → `600`, `41.2500` → `41.25`.
fn plain(d: Decimal) -> String {
    d.normalize().to_string()
}

/// The text of a decimal with `scale` decimals: `600` → `600.00` for 2.
fn fixed(d: Decimal, scale: u32) -> String {
    let mut d = d.round_dp_with_strategy(scale, kernel::ROUNDING);
    d.rescale(scale);
    d.to_string()
}

/// A decimal as a JSON number: an integer as an integer, a fraction as its shortest float (the
/// JSON of a literal `1.5` of `json!`).
fn number(d: Decimal) -> Value {
    let d = d.normalize();
    if d.scale() == 0
        && let Ok(i) = i64::try_from(d.mantissa())
    {
        return Value::Number(Number::from(i));
    }
    d.to_string()
        .parse::<f64>()
        // saturate: a text that is not a finite number is written as null (the field rule reports it)
        .ok()
        .and_then(Number::from_f64)
        // saturate: a text that is not a finite number is written as null (the field rule reports it)
        .map_or(Value::Null, Value::Number)
}

impl Body {
    /// An empty body (`{}`).
    pub fn new() -> Self {
        Body(Row::new())
    }

    /// A whole structure, with keys in the order of the structure ([`FieldSet::write`]: a blank
    /// value gets no key).
    pub fn of<S: FieldSet>(value: &S) -> Self {
        let mut row = Row::new();
        value.write(&mut row);
        Body(row)
    }

    /// The body of a stored row (a header of a draft from `doc.new`, a row of a response) to set
    /// fields of: the keys set keep their place.
    pub fn from_row(row: Row) -> Self {
        Body(row)
    }

    fn put(mut self, key: &str, value: Value) -> Self {
        self.0.insert(key.to_string(), value);
        self
    }

    /// Writes the field in every case, including a blank value (`false`, a zero, `""`), like a
    /// `json!` literal.
    pub fn set<T: FieldValue>(self, field: FieldId<T, impl Sized>, value: T) -> Self {
        let v = value.write_value();
        self.put(field.name(), v)
    }

    /// The field when it is `Some`; `None` writes no key.
    pub fn opt<T: FieldValue>(self, field: FieldId<T, impl Sized>, value: Option<T>) -> Self {
        match value {
            Some(v) => self.set(field, v),
            None => self,
        }
    }

    /// The field when it is `Some`, an explicit `null` for `None` (`json!({"k": option})`).
    pub fn set_or_null<T: FieldValue>(
        self,
        field: FieldId<T, impl Sized>,
        value: Option<T>,
    ) -> Self {
        match value {
            Some(v) => self.set(field, v),
            None => self.null(field),
        }
    }

    /// Writes the organization of a card of a per-organization catalog (`org_scoped`:
    /// `catalog.save` takes the item's organization from the key `org` of `data`), at this point in
    /// the order of the calls.
    pub fn org(self, org: Id) -> Self {
        self.put(ORG, Value::String(org.to_string()))
    }

    /// An explicit `null` under the field.
    pub fn null<T: ?Sized>(self, field: FieldId<T, impl Sized>) -> Self {
        self.put(field.name(), Value::Null)
    }

    /// An amount in a currency (`#[field(currency_of = …)]`): the number only, canonical (the
    /// currency is another field).
    pub fn cur(self, field: FieldId<CurAmount, impl Sized>, value: CurAmount) -> Self {
        let v = value.amount().write_value();
        self.put(field.name(), v)
    }

    /// A decimal field as its shortest text: `"600"`, `"41.25"`.
    pub fn text<T: Decimals>(self, field: FieldId<T, impl Sized>, value: T) -> Self {
        let v = Value::String(plain(value.decimal()));
        self.put(field.name(), v)
    }

    /// An amount in a currency as its shortest text.
    pub fn cur_text(self, field: FieldId<CurAmount, impl Sized>, value: CurAmount) -> Self {
        let v = Value::String(plain(value.amount().decimal()));
        self.put(field.name(), v)
    }

    /// A decimal field as a JSON number: `100`, `1.5`.
    pub fn number<T: Decimals>(self, field: FieldId<T, impl Sized>, value: T) -> Self {
        let v = number(value.decimal());
        self.put(field.name(), v)
    }

    /// An amount in a currency as a JSON number.
    pub fn cur_number(self, field: FieldId<CurAmount, impl Sized>, value: CurAmount) -> Self {
        let v = number(value.amount().decimal());
        self.put(field.name(), v)
    }

    /// A decimal field in the form `form`.
    pub fn form<T: Decimals>(self, field: FieldId<T, impl Sized>, value: T, form: NumForm) -> Self {
        match form {
            NumForm::Canonical => self.set(field, value),
            NumForm::Text => self.text(field, value),
            NumForm::Number => self.number(field, value),
            NumForm::Fixed(scale) => {
                let v = Value::String(fixed(value.decimal(), scale));
                self.put(field.name(), v)
            }
        }
    }

    /// An amount in a currency in the form `form`.
    pub fn cur_form(
        self,
        field: FieldId<CurAmount, impl Sized>,
        value: CurAmount,
        form: NumForm,
    ) -> Self {
        match form {
            NumForm::Canonical => self.cur(field, value),
            NumForm::Text => self.cur_text(field, value),
            NumForm::Number => self.cur_number(field, value),
            NumForm::Fixed(scale) => {
                let v = Value::String(fixed(value.amount().decimal(), scale));
                self.put(field.name(), v)
            }
        }
    }

    /// The rows of a table part (the tables of a document: `{"goods": [ … ]}`).
    pub fn table<T: ?Sized>(
        self,
        table: TableId<T, impl Sized>,
        rows: impl IntoIterator<Item = Body>,
    ) -> Self {
        let rows = rows.into_iter().map(Body::into_value).collect();
        self.put(table.name(), Value::Array(rows))
    }

    /// The rows of a table part from their structures, each in the order of the structure.
    pub fn rows<T: FieldSet>(self, table: TableId<T, impl Sized>, rows: &[T]) -> Self {
        self.table(table, rows.iter().map(Body::of))
    }

    /// The row.
    pub fn into_row(self) -> Row {
        self.0
    }

    /// The JSON object.
    pub fn into_value(self) -> Value {
        Value::Object(self.0)
    }
}

impl From<Body> for Value {
    fn from(body: Body) -> Self {
        body.into_value()
    }
}

impl From<Body> for Map<String, Value> {
    fn from(body: Body) -> Self {
        body.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_forms_of_a_number() {
        let d = |s: &str| s.parse::<Decimal>().expect("decimal");
        assert_eq!(plain(d("600.00")), "600");
        assert_eq!(plain(d("41.2500")), "41.25");
        assert_eq!(number(d("100.000")), serde_json::json!(100));
        assert_eq!(number(d("1.50")), serde_json::json!(1.5));
        assert_eq!(number(d("-3")), serde_json::json!(-3));
        assert_eq!(NumForm::of(&serde_json::json!("600")), NumForm::Text);
        assert_eq!(
            NumForm::of(&serde_json::json!("600.00")),
            NumForm::Canonical
        );
        assert_eq!(NumForm::of(&serde_json::json!(600)), NumForm::Number);
        assert_eq!(fixed(d("600"), 2), "600.00");
        assert_eq!(fixed(d("41.2500"), 2), "41.25");
    }
}
