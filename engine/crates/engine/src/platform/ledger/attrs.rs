//! Typed attributes of a costing request and of a register movement: what the modules tell the VAT
//! of the core in `attrs` is a structure, not a set of loose keys read with a silent fallback.
//!
//! * an attribute under its own key ([`Attr`]: `conditionalSupply`, `tradeSale`, `writedown`,
//!   `firstEventVat` …) is read into its structure by [`attr_in`]
//!   ([`crate::document::CostingRequest::attr`], [`crate::registers::StoredMovement::attr`]), with
//!   `serde(deny_unknown_fields)` on that structure only: several writers build one `attrs` object
//!   (`tradeSale` beside `conditionalSupply`, `transferTo` beside `tradeSale` …), so the structure
//!   owns its key, not the object;
//! * the attributes of a register as a whole ([`RegisterAttrs`]: `vat_events`) are the union of the
//!   keys its writers put, one structure for the writers and the readers.
//!
//! A value that does not read is a defect of the program, not of the user's data: the error is 1008
//! ([`ATTRS_READ`], `Error::Integrity`) naming the key, never «no mark». A conditional supply
//! without its rate is not a supply without liabilities, and a movement whose write-down does not
//! read is not a movement without one.
//!
//! **The stored text of an attribute under its key does not change**: a structure serializes its
//! fields in the order the writers put the keys, keeps an explicit `null` where they wrote one and
//! skips what they skipped; the amounts are text (`kernel::Amount`), the codes of the rates are
//! their codes ([`crate::vat::VatRate`] by `code()`). A test in the module of each structure checks
//! its round trip over the forms the databases hold; the demo snapshots cover the rest. The
//! attributes of `vat_events` as a whole are written by their structure in its order of the fields,
//! without the keys that have no value (the format e9 is not frozen; the demo snapshots are
//! regenerated).

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use crate::error::{Error, Result};
use crate::platform::integrity::Violation;

/// The code of the rule «a typed attribute reads into its structure». It covers the attributes that
/// the posting or a calculator reads ([`attr_in`]) and the check over the database
/// (`engine::accounting::vat::attrs`).
pub const ATTRS_READ: &str = "engine.attrs_read";
/// The name of [`ATTRS_READ`].
pub const ATTRS_READ_LABEL: &str = "Позначки запитів собівартості й рухів регістрів, які читає облік ПДВ, розбираються своєю структурою";
/// The norm of [`ATTRS_READ`].
pub const ATTRS_READ_NORM: &str = "Положення № 88 п. 6.4 (зберігання даних обліку з можливістю перевірити їх цілісність); Закон № 996-XIV ст. 9 ч. 7";

/// An attribute under its own key of `attrs`, on a costing request or a movement of a valued or a
/// settlements register. The structure is the whole value of the key (with `deny_unknown_fields`);
/// a scalar value is a newtype `#[serde(transparent)]`.
pub trait Attr: Serialize + DeserializeOwned {
    /// The key of the attribute.
    const KEY: &'static str;
}

/// The attributes of a register as a whole: the union of the keys its writers put
/// (`deny_unknown_fields`), one structure for every writer and reader of the register. The writers
/// build it (the builder of the movement accepts only it) and the readers read it, so a key that
/// one side does not know is a compile error, not a finding of a check.
pub trait RegisterAttrs: Serialize + DeserializeOwned + Default {
    /// Register code.
    const REGISTER: &'static str;
}

/// The attribute `T` of `attrs`: `None` if there is no such key (or it is an explicit `null`, as a
/// request without a target of a transfer writes it); a value that does not read gives
/// [`unreadable`].
pub fn attr_in<T: Attr>(attrs: Option<&Value>) -> Result<Option<T>> {
    match attrs.and_then(|a| a.get(T::KEY)) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => T::deserialize(v)
            .map(Some)
            .map_err(|e| unreadable(T::KEY, v, &e)),
    }
}

/// Whether `attrs` has the key of `T` with a value other than `null`. A calculator uses it to
/// filter its requests before it reads them ([`attr_in`]).
pub fn has_attr<T: Attr>(attrs: Option<&Value>) -> bool {
    attrs
        .and_then(|a| a.get(T::KEY))
        .is_some_and(|v| !v.is_null())
}

/// `attrs` with the attribute `T` under its key. An object keeps its other keys, and the place of
/// the key if it already had it (the order of the stored text); without an object, a new one is
/// made.
pub fn with_attr<T: Attr>(attrs: Option<Value>, value: &T) -> Value {
    let value = to_value(value);
    match attrs {
        Some(Value::Object(mut map)) => {
            map.insert(T::KEY.to_string(), value);
            Value::Object(map)
        }
        // saturate: the attributes of a request or a movement are always an object (the
        // writers of the core make them); anything else is replaced by the attribute alone
        Some(_) | None => Value::Object(Map::from_iter([(T::KEY.to_string(), value)])),
    }
}

/// The attributes of the register of `T` as its structure; a movement without attributes gives the
/// default (no key).
pub fn register_attrs<T: RegisterAttrs>(attrs: Option<&Value>) -> Result<T> {
    match attrs {
        None | Some(Value::Null) => Ok(T::default()),
        Some(v) => T::deserialize(v).map_err(|e| unreadable(T::REGISTER, v, &e)),
    }
}

/// An attribute structure as JSON.
pub fn to_value<T: Serialize>(value: &T) -> Value {
    // saturate: the structures of the attributes hold strings, codes, ids, amounts, integers, and
    // lists and string-keyed maps of them, so they always serialize
    serde_json::to_value(value).unwrap_or_default()
}

/// The error 1008 of an attribute `what` (a key or a register) whose value `value` does not read
/// into its structure.
pub fn unreadable(what: &str, value: &Value, e: &dyn std::fmt::Display) -> Error {
    Error::Integrity {
        violations: vec![Violation {
            code: ATTRS_READ.to_string(),
            label: ATTRS_READ_LABEL.to_string(),
            norm: ATTRS_READ_NORM.to_string(),
            message: format!(
                "Позначка «{what}» у даних обліку не розбирається: {e}. Це помилка програми, а не ваших даних — повідомте розробникам"
            ),
            org: None,
            document: None,
            document_title: None,
            details: json!({"attr": what, "value": value, "error": e.to_string()}),
        }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Mark {
        rate: String,
    }

    impl Attr for Mark {
        const KEY: &'static str = "mark";
    }

    #[test]
    fn an_attribute_reads_into_its_structure_and_keeps_the_others_and_their_order() {
        let attrs = json!({"other": 1, "mark": {"rate": "20"}});
        assert_eq!(
            attr_in::<Mark>(Some(&attrs)).unwrap(),
            Some(Mark { rate: "20".into() })
        );
        assert_eq!(attr_in::<Mark>(Some(&json!({"mark": null}))).unwrap(), None);
        assert_eq!(attr_in::<Mark>(None).unwrap(), None);
        let put = with_attr(Some(attrs), &Mark { rate: "7".into() });
        assert_eq!(put.to_string(), r#"{"other":1,"mark":{"rate":"7"}}"#);
        let first = with_attr(
            Some(json!({"mark": {"rate": "20"}, "z": 2})),
            &Mark { rate: "7".into() },
        );
        assert_eq!(first.to_string(), r#"{"mark":{"rate":"7"},"z":2}"#);
    }

    /// A mark without its field, with an unknown one or of another type is the error
    /// 1008 naming the key — never «no mark».
    #[test]
    fn a_mark_that_does_not_read_is_the_error_1008() {
        for bad in [
            json!({"mark": {}}),
            json!({"mark": {"rate": "20", "extra": 1}}),
            json!({"mark": "20"}),
        ] {
            let e = attr_in::<Mark>(Some(&bad)).expect_err("a broken mark");
            assert_eq!(e.code(), 1008, "{bad}");
            assert!(e.to_string().contains("«mark»"), "{e}");
        }
    }
}
