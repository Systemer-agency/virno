//! Typed access to JSON objects (document headers, table rows, catalog data, RPC params).
//!
//! ```
//! use engine::fields::{Fields, Row};
//! use kernel::Amount;
//! let mut row: Row = serde_json::from_value(serde_json::json!({"qty": "2", "price": "10.50"})).unwrap();
//! let amount = row.get_price("price").unwrap() * row.get_qty("qty").unwrap();
//! row.put("amount", amount);
//! assert_eq!(row.get_amount("amount").unwrap(), "21.00".parse::<Amount>().unwrap());
//! ```

use chrono::NaiveDate;
use kernel::{Amount, Decimal, Id, Period, Price, Qty, Rate};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::error::{Error, Result};

/// A JSON object: a document header, a table row, catalog `data`, report/RPC params.
pub type Row = Map<String, Value>;

fn is_empty(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::String(s) => s.trim().is_empty(),
        Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_) => false,
    }
}

fn number_text(key: &str, v: &Value) -> Result<Option<String>> {
    match v {
        Value::Null => Ok(None),
        Value::String(s) if s.trim().is_empty() => Ok(None),
        Value::String(s) => Ok(Some(s.clone())),
        Value::Number(n) => Ok(Some(n.to_string())),
        Value::Bool(_) | Value::Array(_) | Value::Object(_) => {
            Err(Error::field(key, format!("Поле «{key}»: очікується число")))
        }
    }
}

macro_rules! typed_number {
    ($get:ident, $opt:ident, $ty:ty) => {
        /// Value of a numeric field; missing or empty → zero.
        fn $get(&self, key: &str) -> Result<$ty> {
            // saturate: the accessor get_*: an absent field of a body is zero (opt_* tells the absence)
            Ok(self.$opt(key)?.unwrap_or(<$ty>::ZERO))
        }

        /// Value of a numeric field; missing or empty → `None`.
        fn $opt(&self, key: &str) -> Result<Option<$ty>> {
            value::$opt(key, self.field_value(key))
        }
    };
}

/// The rules of [`Fields`] for one value: `v` is the value of `key` (`None`: the key is missing),
/// and `key` names the field in the errors. The typed structures of the domain model
/// (`engine::typed`) read through these functions, so a structure reads a header exactly as the
/// getters of [`Fields`] do: the same blanks, the same lenient numbers, the same texts and paths of
/// the errors.
pub mod value {
    use super::*;

    /// Missing, `null` or a string of spaces.
    pub fn is_blank(v: Option<&Value>) -> bool {
        v.is_none_or(is_empty)
    }

    macro_rules! number {
        ($opt:ident, $ty:ty) => {
            /// A numeric value: a number or a numeric string; blank → `None`.
            pub fn $opt(key: &str, v: Option<&Value>) -> Result<Option<$ty>> {
                match v {
                    None => Ok(None),
                    Some(v) => match number_text(key, v)? {
                        None => Ok(None),
                        Some(s) => s
                            .parse::<$ty>()
                            .map(Some)
                            .map_err(|e| Error::field(key, e.to_string())),
                    },
                }
            }
        };
    }
    number!(opt_amount, Amount);
    number!(opt_qty, Qty);
    number!(opt_price, Price);
    number!(opt_rate, Rate);

    /// A text ([`Fields::opt_text_of`], `FieldValue for String`, the codes, an account): blank is
    /// `None`; a number or a boolean is read as its text; an object or a list is an error that
    /// names the field by its `label`, not a blank text, because a stored value of that shape means
    /// a damaged database (a text of a card or a row read as «немає» builds a tax document without
    /// it). There is no reader without a label: the accountant reads «Поле «Код за ЄДРПОУ»», not
    /// the code of the field; a `FieldValue::read_value` passes the key, which
    /// `FieldValue::read_labeled` names by the label of the field.
    pub fn text(key: &str, label: &str, v: Option<&Value>) -> Result<Option<String>> {
        match v {
            Some(Value::Array(_)) => Err(Error::field(
                key,
                format!("Поле «{label}»: очікується текст, а не список"),
            )),
            Some(Value::Object(_)) => Err(Error::field(
                key,
                format!("Поле «{label}»: очікується текст, а не об'єкт"),
            )),
            Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.clone())),
            Some(Value::Number(n)) => Ok(Some(n.to_string())),
            Some(Value::Bool(b)) => Ok(Some(b.to_string())),
            None | Some(Value::Null) => Ok(None),
        }
    }

    /// The texts of «так» and «ні» a boolean is read from, besides `true` and `false` (case and
    /// the spaces around are ignored).
    const YES: [&str; 3] = ["true", "1", "так"];
    const NO: [&str; 3] = ["false", "0", "ні"];

    /// A boolean ([`Fields::opt_flag_of`], `FieldValue for bool`): blank is `None`; accepts
    /// `true`/`false`, the texts `"true"`/`"false"`, `"1"`/`"0"`, `"так"`/`"ні"` and the numbers
    /// 1/0. Any other value is an error that names the field by its `label`, not `false`: a damaged
    /// mark («ризиковий платник») read as «ні» registers a tax invoice that must be stopped.
    pub fn boolean(key: &str, label: &str, v: Option<&Value>) -> Result<Option<bool>> {
        let wrong = |shown: String| {
            Error::field(
                key,
                format!("Поле «{label}»: очікується «так» або «ні», а не {shown}"),
            )
        };
        match v {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
            Some(Value::Bool(b)) => Ok(Some(*b)),
            Some(Value::String(s)) => {
                let t = s.trim().to_lowercase();
                if YES.contains(&t.as_str()) {
                    Ok(Some(true))
                } else if NO.contains(&t.as_str()) {
                    Ok(Some(false))
                } else {
                    Err(wrong(format!("«{}»", s.trim())))
                }
            }
            Some(Value::Number(n)) => match n.as_i64() {
                Some(1) => Ok(Some(true)),
                Some(0) => Ok(Some(false)),
                _ => Err(wrong(format!("«{n}»"))),
            },
            Some(Value::Array(_)) => Err(wrong("список".to_string())),
            Some(Value::Object(_)) => Err(wrong("об'єкт".to_string())),
        }
    }

    /// An identifier ([`Fields::get_id`]).
    pub fn get_id(key: &str, v: Option<&Value>) -> Result<Option<Id>> {
        match v {
            None => Ok(None),
            Some(v) if is_empty(v) => Ok(None),
            Some(Value::String(s)) => Id::parse(s)
                .map(Some)
                .map_err(|e| Error::field(key, e.to_string())),
            Some(_) => Err(Error::field(
                key,
                format!("Поле «{key}»: очікується ідентифікатор"),
            )),
        }
    }

    /// An arbitrary decimal ([`Fields::opt_decimal`]).
    pub fn opt_decimal(key: &str, v: Option<&Value>) -> Result<Option<Decimal>> {
        match v {
            None => Ok(None),
            Some(v) => match number_text(key, v)? {
                None => Ok(None),
                Some(s) => {
                    let normalized: String = s
                        .trim()
                        .chars()
                        .filter(|c| !c.is_whitespace())
                        .map(|c| if c == ',' { '.' } else { c })
                        .collect();
                    normalized
                        .parse::<Decimal>()
                        .or_else(|_| Decimal::from_scientific(&normalized))
                        .map(Some)
                        .map_err(|_| {
                            Error::field(key, format!("Поле «{key}»: некоректне число «{s}»"))
                        })
                }
            },
        }
    }

    /// An integer ([`Fields::opt_i64`]).
    pub fn opt_i64(key: &str, v: Option<&Value>) -> Result<Option<i64>> {
        match v {
            None => Ok(None),
            Some(v) if is_empty(v) => Ok(None),
            Some(Value::Number(n)) => n
                .as_i64()
                .map(Some)
                .ok_or_else(|| Error::field(key, format!("Поле «{key}»: очікується ціле число"))),
            Some(Value::String(s)) => s
                .trim()
                .parse()
                .map(Some)
                .map_err(|_| Error::field(key, format!("Поле «{key}»: очікується ціле число"))),
            Some(_) => Err(Error::field(
                key,
                format!("Поле «{key}»: очікується ціле число"),
            )),
        }
    }

    /// A date `YYYY-MM-DD` ([`Fields::get_date`]).
    pub fn get_date(key: &str, v: Option<&Value>) -> Result<Option<NaiveDate>> {
        match v {
            None => Ok(None),
            Some(v) if is_empty(v) => Ok(None),
            Some(Value::String(s)) => kernel::parse_date(s)
                .map(Some)
                .map_err(|e| Error::field(key, e.to_string())),
            Some(_) => Err(Error::field(key, format!("Поле «{key}»: очікується дата"))),
        }
    }

    /// A month `YYYY-MM` ([`Fields::get_period`]).
    pub fn get_period(key: &str, v: Option<&Value>) -> Result<Option<Period>> {
        match text(key, key, v)? {
            None => Ok(None),
            Some(s) => s
                .parse()
                .map(Some)
                .map_err(|e: kernel::KernelError| Error::field(key, e.to_string())),
        }
    }
}

/// Typed getters and setters over a JSON object. Getters treat a missing key, `null` and an empty
/// string the same way; malformed values produce a validation error bound to the key.
pub trait Fields {
    fn field_value(&self, key: &str) -> Option<&Value>;
    fn field_insert(&mut self, key: &str, value: Value);

    /// Whether the field is missing, `null` or an empty string.
    fn is_blank(&self, key: &str) -> bool {
        value::is_blank(self.field_value(key))
    }

    /// The text of a field of a card, a document or a row that has no structure; blank → `""`.
    /// Numbers and booleans are rendered as text; an object or a list is an error that names the
    /// field by its `label` ([`value::text`]), not an empty text. A field of a structure is read by
    /// its identifier (`row.read(X::F.field)`, with the label of the structure). There is no reader
    /// without a label: an error shows the accountant the label of the field, not its code.
    fn text_of(&self, key: &str, label: &str) -> Result<String> {
        // saturate: the accessor returns a blank text as empty (opt_text_of reports the absence)
        Ok(self.opt_text_of(key, label)?.unwrap_or_default())
    }

    /// [`Fields::text_of`]; blank → `None`.
    fn opt_text_of(&self, key: &str, label: &str) -> Result<Option<String>> {
        value::text(key, label, self.field_value(key))
    }

    /// The mark of a field that has no structure; blank → `false` (the mark is not set). Any value
    /// other than those of [`value::boolean`] (`true`/`false`, `"так"`/`"ні"`, 1/0) is an error
    /// that names the field by its `label`, not «ні»: a damaged mark read as «ні» changes the
    /// accounting silently.
    fn flag_of(&self, key: &str, label: &str) -> Result<bool> {
        // saturate: the accessor treats a blank mark as not set (opt_flag_of reports the absence)
        Ok(self.opt_flag_of(key, label)?.unwrap_or(false))
    }

    /// [`Fields::flag_of`]; blank → `None`.
    fn opt_flag_of(&self, key: &str, label: &str) -> Result<Option<bool>> {
        value::boolean(key, label, self.field_value(key))
    }

    /// Identifier value; missing or empty → `None`.
    fn get_id(&self, key: &str) -> Result<Option<Id>> {
        value::get_id(key, self.field_value(key))
    }

    /// [`Fields::get_id`] of a field that a declaration names by its key (the reference fields of a
    /// rule of the metadata). The error names the field by its `label`: «Поле «Реалізація»:
    /// некоректний ідентифікатор «…»», not just the text from the parser, so the accountant sees
    /// which field of which document to fix.
    fn opt_id_of(&self, key: &str, label: &str) -> Result<Option<Id>> {
        value::get_id(key, self.field_value(key)).map_err(|e| crate::typed::labeled(e, key, label))
    }

    /// Required identifier; `label` is used in the error message.
    fn req_id(&self, key: &str, label: &str) -> Result<Id> {
        self.get_id(key)?
            .ok_or_else(|| Error::field(key, format!("Не заповнено поле «{label}»")))
    }

    /// Required non-empty string.
    fn req_str(&self, key: &str, label: &str) -> Result<String> {
        self.opt_text_of(key, label)?
            .ok_or_else(|| Error::field(key, format!("Не заповнено поле «{label}»")))
    }

    typed_number!(get_amount, opt_amount, Amount);
    typed_number!(get_qty, opt_qty, Qty);
    typed_number!(get_price, opt_price, Price);
    typed_number!(get_rate, opt_rate, Rate);

    /// Arbitrary decimal; missing → zero.
    fn get_decimal(&self, key: &str) -> Result<Decimal> {
        // saturate: the accessor get_*: an absent field of a body is zero (opt_* tells the absence)
        Ok(self.opt_decimal(key)?.unwrap_or(Decimal::ZERO))
    }

    fn opt_decimal(&self, key: &str) -> Result<Option<Decimal>> {
        value::opt_decimal(key, self.field_value(key))
    }

    /// Integer value; missing → 0. Accepts numbers and numeric strings.
    fn get_i64(&self, key: &str) -> Result<i64> {
        // saturate: the accessor get_*: an absent field of a body is zero (opt_* tells the absence)
        Ok(self.opt_i64(key)?.unwrap_or(0))
    }

    fn opt_i64(&self, key: &str) -> Result<Option<i64>> {
        value::opt_i64(key, self.field_value(key))
    }

    /// Date value (`YYYY-MM-DD`); missing or empty → `None`.
    fn get_date(&self, key: &str) -> Result<Option<NaiveDate>> {
        value::get_date(key, self.field_value(key))
    }

    /// Required date.
    fn req_date(&self, key: &str, label: &str) -> Result<NaiveDate> {
        self.get_date(key)?
            .ok_or_else(|| Error::field(key, format!("Не заповнено поле «{label}»")))
    }

    /// Period value (`YYYY-MM`).
    fn get_period(&self, key: &str) -> Result<Option<Period>> {
        value::get_period(key, self.field_value(key))
    }

    /// Deserializes a field into any type.
    fn get_as<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        match self.field_value(key) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => serde_json::from_value(v.clone())
                .map(Some)
                .map_err(|e| Error::field(key, format!("Поле «{key}»: {e}"))),
        }
    }

    /// Sets a field to any serializable value (decimals become strings).
    fn put(&mut self, key: &str, value: impl Serialize) {
        // saturate: put serializes its own values (numbers, strings, ids), so serialization always
        // succeeds
        let v = serde_json::to_value(value).unwrap_or(Value::Null);
        self.field_insert(key, v);
    }
}

impl Fields for Map<String, Value> {
    fn field_value(&self, key: &str) -> Option<&Value> {
        self.get(key)
    }
    fn field_insert(&mut self, key: &str, value: Value) {
        self.insert(key.to_string(), value);
    }
}

/// Converts arbitrary JSON params into an object (`null` → empty object).
pub fn as_object(params: Value) -> Result<Row> {
    match params {
        Value::Object(m) => Ok(m),
        Value::Null => Ok(Map::new()),
        Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            Err(Error::InvalidParams("очікується об'єкт параметрів".into()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(v: Value) -> Row {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn numbers() {
        let r = row(json!({"a": "12,5", "b": 3, "c": "", "d": null, "e": "x", "f": true}));
        assert_eq!(r.get_amount("a").unwrap().to_string(), "12.50");
        assert_eq!(r.get_qty("b").unwrap().to_string(), "3.000");
        assert_eq!(r.get_amount("c").unwrap(), Amount::ZERO);
        assert_eq!(r.opt_amount("d").unwrap(), None);
        assert_eq!(r.opt_amount("missing").unwrap(), None);
        assert!(r.get_amount("e").is_err());
        let err = r.get_amount("f").unwrap_err();
        assert_eq!(err.to_string(), "Поле «f»: очікується число");
        assert_eq!(r.get_decimal("a").unwrap().to_string(), "12.5");
        assert_eq!(r.get_i64("b").unwrap(), 3);
        assert!(r.get_i64("a").is_err());
    }

    #[test]
    fn ids_dates_strings_bools() {
        let id = Id::new();
        let r = row(
            json!({"id": id.to_string(), "bad": "zz", "d": "2026-03-01", "p": "2026-03",
                           "s": " text ", "n": 5, "b": "true", "b2": 1}),
        );
        assert_eq!(r.get_id("id").unwrap(), Some(id));
        assert!(r.get_id("bad").is_err());
        assert_eq!(r.get_id("none").unwrap(), None);
        assert!(
            r.req_id("none", "Контрагент")
                .unwrap_err()
                .to_string()
                .contains("Контрагент")
        );
        assert_eq!(
            r.get_date("d").unwrap(),
            NaiveDate::from_ymd_opt(2026, 3, 1)
        );
        assert_eq!(r.get_period("p").unwrap().unwrap().to_string(), "2026-03");
        assert_eq!(r.text_of("s", "Назва").unwrap(), " text ");
        assert_eq!(r.text_of("n", "Номер").unwrap(), "5");
        assert_eq!(r.opt_text_of("none", "Назва").unwrap(), None);
        assert!(r.flag_of("b", "Позначка").unwrap() && r.flag_of("b2", "Позначка").unwrap());
        assert!(!r.flag_of("none", "Позначка").unwrap());
        assert!(r.is_blank("none") && !r.is_blank("s"));
    }

    /// The untyped layer: blank means «немає» (`""`, `None`, `false`); a value of another shape is
    /// an error that names the field, not «порожньо» and not «ні».
    #[test]
    fn a_damaged_text_or_mark_is_an_error_not_a_blank() {
        let r = row(
            json!({"blank": "  ", "null": null, "no": "ні", "yes": " ТАК ", "one": 1,
                           "obj": {"a": 1}, "list": [1], "word": "зламано", "two": 2}),
        );
        for key in ["blank", "null", "missing"] {
            assert_eq!(r.text_of(key, "Назва").unwrap(), "", "{key}");
            assert_eq!(r.opt_text_of(key, "Назва").unwrap(), None, "{key}");
            assert!(!r.flag_of(key, "Позначка").unwrap(), "{key}");
            assert_eq!(r.opt_flag_of(key, "Позначка").unwrap(), None, "{key}");
        }
        assert!(
            !r.flag_of("no", "Позначка").unwrap()
                && r.flag_of("yes", "Позначка").unwrap()
                && r.flag_of("one", "Позначка").unwrap()
        );
        assert_eq!(
            r.opt_text_of("list", "Назва").unwrap_err().to_string(),
            "Поле «Назва»: очікується текст, а не список"
        );
        assert_eq!(
            r.req_str("obj", "Назва").unwrap_err().to_string(),
            "Поле «Назва»: очікується текст, а не об'єкт"
        );
        assert_eq!(
            r.text_of("obj", "Назва").unwrap_err().to_string(),
            "Поле «Назва»: очікується текст, а не об'єкт"
        );
        assert_eq!(
            r.flag_of("word", "Кінцевий рівень")
                .unwrap_err()
                .to_string(),
            "Поле «Кінцевий рівень»: очікується «так» або «ні», а не «зламано»"
        );
        assert_eq!(r.text_of("blank", "Назва").unwrap(), "");
        assert!(!r.flag_of("missing", "Кінцевий рівень").unwrap());
        for (key, shown) in [
            ("word", "«зламано»"),
            ("two", "«2»"),
            ("obj", "об'єкт"),
            ("list", "список"),
        ] {
            assert_eq!(
                r.opt_flag_of(key, "Позначка").unwrap_err().to_string(),
                format!("Поле «Позначка»: очікується «так» або «ні», а не {shown}")
            );
        }
    }

    #[test]
    fn put_serializes_decimals_as_strings() {
        let mut r = Row::new();
        r.put("amount", Amount::from_scaled(1050));
        r.put("flag", true);
        assert_eq!(Value::Object(r), json!({"amount": "10.50", "flag": true}));
    }
}
