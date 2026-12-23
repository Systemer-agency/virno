//! A composite field is a value object made of parts (an address, a person's full name). The form
//! shows it as one line and edits it in a dialog with its parts.
//!
//! **The contract.**
//! * Metadata: `kind: "COMPOSITE"`, `parts: [FieldMeta…]` (the fields of the dialog), `semantic`
//!   (`ADDRESS`, `PERSON_NAME`).
//! * Value: a JSON object of the parts plus a read-only `presentation` that the server computes
//!   ([`Composite::presentation`]) whenever it normalizes the value: on `doc.recalculate` and every
//!   recalculation of a document (so the text does not jump after saving) and on `catalog.save`.
//!   [`Composite::presentation`] of a value read with `read_draft` gives the same text. A blank
//!   part is `null` or missing.
//! * Input: the object of the parts (the client sends it without `presentation`; a key `<part>$`,
//!   the presentation of a reference part as the client keeps it, is accepted and dropped) or a
//!   plain string, the earlier form of the field. That string is the unparsed text of the value,
//!   printed as is until the accountant opens the dialog. A value from such a string is stored back
//!   as that string ([`Composite::stored_text`]); the API shows it as the object
//!   `{"text": …, "presentation": …}` (`kernel::values::Address::to_object`).
//! * Errors of a part are bound to `<field>.<part>` (`address.postalCode`): the client shows them
//!   under the field.
//!
//! Implementing [`Composite`] makes a type a composite, and
//! [`composite_value!`](crate::composite_value) makes it a field type. [`register_composite`]
//! (`AppBuilder::composite::<C>()`) tells the application how to normalize its values.
//!
//! The addresses of the core cards are composite fields (`engine::accounting::catalogs::address`:
//! the type, the responses, the readers).

use std::collections::HashMap;

use serde_json::Value;

use crate::app::{App, AppBuilder};
use crate::error::{Error, FieldError, Result};
use crate::fields::Row;
use crate::meta::{FieldKind, FieldMeta, FieldSemantic};

/// The key of the presentation inside the value of a composite field.
pub const PRESENTATION: &str = "presentation";

/// A value object with parts.
pub trait Composite: Sized + Clone + std::fmt::Debug + PartialEq + 'static {
    /// What the value is (`ADDRESS`, `PERSON_NAME`).
    const SEMANTIC: FieldSemantic;
    /// The fields of the parts, in the order of the dialog.
    fn parts() -> Vec<FieldMeta>;
    /// The value of the parts (the object without `presentation` and `…$` keys); the errors are
    /// bound to the keys of the parts (prefixed with the field by the caller).
    fn from_parts(parts: &Row) -> Result<Self>;
    /// The value built from an old string: unparsed text.
    fn from_text(text: &str) -> Self;
    /// The parts as an object (blank parts left out).
    fn to_parts(&self) -> Row;
    /// The value as one line: used on the card, in print forms, in the change log and in search.
    fn presentation(&self) -> String;
    /// The old string the value was read from ([`Composite::from_text`]), while no part is filled
    /// in. It is stored back as that string, so reading or saving the value does not update the
    /// database (`kernel::values::Address` keeps it in `text`).
    fn stored_text(&self) -> Option<String> {
        None
    }
}

/// The metadata of a composite field.
pub fn composite_meta<C: Composite>(name: &str, label: &str) -> FieldMeta {
    let mut f = FieldMeta::new(name, label, FieldKind::Composite);
    f.parts = C::parts();
    f.semantic = Some(C::SEMANTIC);
    f
}

/// The errors of the parts, bound to `<key>.<part>`.
fn prefixed(key: &str, e: Error) -> Error {
    // Only field messages are bound to the parts; any other error passes through unchanged.
    let Error::Validation { messages } = e else {
        return e;
    };
    Error::Validation {
        messages: messages
            .into_iter()
            .map(|m| FieldError {
                field: if m.field.is_empty() {
                    key.to_string()
                } else {
                    format!("{key}.{}", m.field)
                },
                ..m
            })
            .collect(),
    }
}

/// The parts of an object: without `presentation` and the `…$` keys of the client.
fn parts_of(obj: &Row) -> Row {
    obj.iter()
        .filter(|(k, _)| k.as_str() != PRESENTATION && !k.ends_with('$'))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// Reads a composite value: `None` for `null`, a blank string or an object of blank parts;
/// [`Composite::from_text`] for a string; the parts for an object.
pub fn read_composite<C: Composite>(key: &str, v: Option<&Value>) -> Result<Option<C>> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
        Some(Value::String(s)) => Ok(Some(C::from_text(s))),
        Some(Value::Object(obj)) => {
            let parts = parts_of(obj);
            if parts
                .values()
                .all(|v| crate::fields::value::is_blank(Some(v)))
            {
                return Ok(None);
            }
            C::from_parts(&parts)
                .map(Some)
                .map_err(|e| prefixed(key, e))
        }
        Some(_) => Err(Error::field(
            key,
            format!("Поле «{key}»: очікується текст або об'єкт частин"),
        )),
    }
}

/// The JSON of a composite value: the parts and `presentation`, or, for a value read from an old
/// string, that string ([`Composite::stored_text`]).
pub fn write_composite<C: Composite>(c: &C) -> Value {
    if let Some(text) = c.stored_text() {
        return Value::String(text);
    }
    let mut row = c.to_parts();
    row.insert(PRESENTATION.to_string(), Value::String(c.presentation()));
    Value::Object(row)
}

/// Implements [`FieldValue`](crate::typed::FieldValue) for a [`Composite`] type:
/// `engine::composite_value!(kernel::Address);`.
#[macro_export]
macro_rules! composite_value {
    ($ty:ty) => {
        impl $crate::typed::FieldValue for $ty {
            const KINDS: &'static [$crate::meta::FieldKind] = &[$crate::meta::FieldKind::Composite];
            fn field_meta(name: &str, label: &str) -> $crate::meta::FieldMeta {
                $crate::typed::composite_meta::<$ty>(name, label)
            }
            fn read_value(
                key: &str,
                v: ::core::option::Option<&$crate::typed::__private::serde_json::Value>,
            ) -> $crate::error::Result<::core::option::Option<Self>> {
                $crate::typed::read_composite::<$ty>(key, v)
            }
            fn write_value(&self) -> $crate::typed::__private::serde_json::Value {
                $crate::typed::write_composite(self)
            }
        }
    };
}

type Normalize = fn(&str, &Value) -> Result<Value>;

/// The application's composite types by semantic, and the document types that have a composite
/// field (found once, at the first normalization, since an application's metadata does not change
/// after `App::build`).
#[derive(Default)]
struct Composites {
    types: HashMap<FieldSemantic, Normalize>,
    documents: std::sync::OnceLock<std::collections::HashSet<String>>,
}

fn normalize<C: Composite>(key: &str, v: &Value) -> Result<Value> {
    Ok(match read_composite::<C>(key, Some(v))? {
        Some(c) => write_composite(&c),
        None => Value::Null,
    })
}

/// Registers the composite type `C`: values of fields with its semantic are normalized (parts and
/// `presentation`) on every document recalculation and on `catalog.save`.
pub(crate) fn register_composite<C: Composite>(app: &mut AppBuilder) {
    app.slot_mut::<Composites>()
        .types
        .insert(C::SEMANTIC, normalize::<C>);
}

/// Normalizes the composite fields of a row: each value's parts and `presentation` (a blank value
/// becomes `null`). Fields whose semantic has no registered type stay unchanged.
pub fn normalize_row(app: &App, fields: &[FieldMeta], row: &mut Row) -> Result<()> {
    let Some(types) = app.slot::<Composites>() else {
        return Ok(());
    };
    let mut errors = Vec::new();
    for f in fields.iter().filter(|f| f.kind == FieldKind::Composite) {
        let Some(norm) = f.semantic.and_then(|s| types.types.get(&s)) else {
            continue;
        };
        let Some(v) = row.get(&f.name) else { continue };
        match norm(&f.name, v) {
            Ok(v) => {
                row.insert(f.name.clone(), v);
            }
            Err(e) => super::__private::collect(&f.name, e, &mut errors),
        }
    }
    Error::check(errors)
}

/// [`normalize_row`] over the header and the table rows of a document.
pub fn normalize_document(app: &App, doc: &mut crate::document::Document) -> Result<()> {
    // No composite type is registered, so there is nothing to normalize (demo seeding and every
    // recalculation pass through here).
    let Some(composites) = app.slot::<Composites>() else {
        return Ok(());
    };
    let with_composites = composites.documents.get_or_init(|| {
        app.document_metas()
            .filter(|meta| {
                meta.fields
                    .iter()
                    .chain(meta.tables.iter().flat_map(|t| t.fields.iter()))
                    .any(|f| f.kind == FieldKind::Composite)
            })
            .map(|meta| meta.code.clone())
            .collect()
    });
    if !with_composites.contains(&doc.doc_type) {
        return Ok(());
    }
    let Some(meta) = app.document_meta(&doc.doc_type) else {
        return Ok(());
    };
    normalize_row(app, &meta.fields, &mut doc.header)?;
    for t in &meta.tables {
        if let Some(rows) = doc.tables.get_mut(&t.name) {
            for row in rows {
                normalize_row(app, &t.fields, row)?;
            }
        }
    }
    Ok(())
}
