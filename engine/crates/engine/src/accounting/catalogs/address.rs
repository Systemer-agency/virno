//! The address on the core cards as a composite field (the parts are in [`kernel::Address`]):
//! [`kernel::Address`] is the value, and this file makes it a platform [`Composite`].
//!
//! * **The metadata** of a field `address: Option<Address>` is `kind: COMPOSITE`,
//!   `semantic: ADDRESS` and the parts of the dialog ([`Composite::parts`]).
//! * **Stored data is not updated.** An old single line reads as [`Address::Text`] and is written
//!   back as the same string; an address entered by parts is stored as an object of its parts plus
//!   `presentation` (`kernel::values::address`).
//! * **Input** takes both the old string and the object of parts (рішення 11).
//! * **The responses** for a card (`catalog.get`, `catalog.list`, the result of `catalog.save`)
//!   give the address as an object: the parts and `presentation`, or `{"text", "presentation"}` for
//!   an old line ([`Address::to_object`], [`address_in_responses`]). A card version
//!   (`catalog.version.get`) is returned as stored.
//! * **Readers** of a card's address (print, XML, statistical forms) take the single line
//!   [`address_text`] or the parts [`address_of`], never `get_str`: an object is not a string.

use kernel::{Address, AddressPart, PremisesKind};
use serde_json::Value;

use crate::app::CoreBuilder;
use crate::catalog::CatalogItem;
use crate::ctx::ReadCtx;
use crate::error::{Error, FieldError, Result};
use crate::fields::Row;
use crate::meta::{FieldKind, FieldMeta, FieldSemantic};
use crate::typed::Composite;

/// The metadata of one part of the dialog: the label and hint of the part, the format that the type
/// checks (a Ukrainian postal code is five digits, КАТОТТГ is `UA` and 17 digits, a country code
/// comes from the `country` catalog), and the premises kinds as an enumeration.
fn part_meta(part: AddressPart) -> FieldMeta {
    let key = part.key();
    let f = match part {
        AddressPart::PremisesKind => {
            let options: Vec<(&str, &str)> = PremisesKind::ALL
                .iter()
                .map(|k| (k.code(), k.label()))
                .collect();
            FieldMeta::enumeration(key, part.label(), &options)
        }
        // The code of the catalog `country` (ПК КС, наказ Держстату від 08.01.2020 № 32), as the
        // country of a nonresident counterparty.
        AddressPart::Country => FieldMeta::string(key, part.label())
            .max_length(3)
            .code_of(super::country::COUNTRY_CATALOG),
        // `UA` and 17 digits (Кодифікатор, наказ Мінрегіону № 290)
        AddressPart::Katottg => FieldMeta::string(key, part.label())
            .semantic(FieldSemantic::Code)
            .pattern(r"^UA\d{17}$"),
        AddressPart::PostalCode => {
            FieldMeta::string(key, part.label()).semantic(FieldSemantic::Code)
        }
        AddressPart::Region
        | AddressPart::District
        | AddressPart::Community
        | AddressPart::Locality
        | AddressPart::CityDistrict
        | AddressPart::Extra
        | AddressPart::Street
        | AddressPart::Building
        | AddressPart::Block
        | AddressPart::Premises => FieldMeta::string(key, part.label()),
    };
    match part.hint() {
        Some(h) => f.hint(h),
        None => f,
    }
}

/// The text of a part as the address reads it (a number becomes its text).
fn part_text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Null => Some(String::new()),
        Value::Bool(_) | Value::Array(_) | Value::Object(_) => None,
    }
}

impl Composite for Address {
    const SEMANTIC: FieldSemantic = FieldSemantic::Address;

    fn parts() -> Vec<FieldMeta> {
        AddressPart::ALL.into_iter().map(part_meta).collect()
    }

    /// Builds the address from its parts, each checked by the rules of its type; all errors are
    /// reported together, each bound to its part (`postalCode`, `katottg`, `country`,
    /// `premisesKind`, an unknown key). The postal code is checked together with the country: a
    /// foreign one is not restricted.
    fn from_parts(parts: &Row) -> Result<Self> {
        let mut errors = Vec::new();
        for (key, v) in parts {
            let mut one = serde_json::Map::new();
            one.insert(key.clone(), v.clone());
            if key == AddressPart::PostalCode.key()
                && let Some(c) = parts.get(AddressPart::Country.key())
            {
                one.insert(AddressPart::Country.key().to_string(), c.clone());
            }
            let problem = match part_text(v) {
                None => Some(format!("Частина адреси «{key}» має бути рядком")),
                Some(_) => Address::from_json(&Value::Object(one))
                    .err()
                    .map(|e| e.message().to_string()),
            };
            if let Some(message) = problem {
                errors.push(FieldError::new(key.clone(), message));
            }
        }
        Error::check(errors)?;
        Address::from_json(&Value::Object(parts.clone()))
            .map_err(|e| Error::field("", e.message().to_string()))
    }

    fn from_text(text: &str) -> Self {
        Address::from_text(text)
    }

    fn to_parts(&self) -> Row {
        match self.to_json() {
            Value::Object(mut m) => {
                m.remove(kernel::values::address::PRESENTATION_KEY);
                m
            }
            Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::String(_)
            | Value::Array(_) => Row::new(),
        }
    }

    fn presentation(&self) -> String {
        Address::presentation(self)
    }

    fn stored_text(&self) -> Option<String> {
        self.text().map(str::to_string)
    }
}

crate::composite_value!(Address);

/// The address in the field `key` of a card: an old line, the parts, or `None` if blank (or not an
/// address: a stored value that the type does not read is left to the card's check).
pub fn address_of(data: &Row, key: &str) -> Option<Address> {
    let v = data.get(key)?;
    if crate::fields::value::is_blank(Some(v)) {
        return None;
    }
    // saturate: a value that is not an address counts as no address on the card (blank)
    Address::from_json(v).ok().filter(|a| !a.is_empty())
}

/// The single-line form of the address in the field `key` of a card (print, XML `HLOC`, messages):
/// an old line as is, the parts by their presentation; `""` if blank.
pub fn address_text(data: &Row, key: &str) -> String {
    address_of(data, key)
        .map(|a| a.presentation())
        // saturate: a card without an address prints it blank
        .unwrap_or_default()
}

/// Puts the address fields of a card in its responses as the object of [`Address::to_object`]
/// (рішення 11). A blank value stays as stored.
pub(super) fn address_objects(ctx: &ReadCtx<'_>, item: &CatalogItem, data: &mut Row) -> Result<()> {
    let Some(meta) = ctx.app().catalog_meta(&item.catalog_type) else {
        return Ok(());
    };
    for f in meta
        .fields
        .iter()
        .filter(|f| f.kind == FieldKind::Composite && f.semantic == Some(FieldSemantic::Address))
    {
        if let Some(a) = address_of(data, &f.name) {
            data.insert(f.name.clone(), a.to_object());
        }
    }
    Ok(())
}

/// Makes the address fields of the module's catalog cards objects in the API responses (рішення
/// 11). It is a method on the handle of the module's **own** catalog, so the hook applies to that
/// catalog only, and other modules' catalogs keep their responses.
///
/// ```ignore
/// m.catalog(LandPlotCatalog).address_in_responses().typed::<LandPlot>().invariants();
/// ```
pub trait AddressInResponses {
    /// The address fields of this catalog's cards are objects in the responses.
    fn address_in_responses(self) -> Self;
}

impl AddressInResponses for crate::app::CatDecl<'_> {
    fn address_in_responses(self) -> Self {
        self.computed(std::sync::Arc::new(address_objects))
    }
}

/// Registers the address composite type: its values are normalized on `catalog.save` and on every
/// recalculation of a document.
pub(super) fn register(app: &mut CoreBuilder<'_>) {
    app.composite::<Address>();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::typed::FieldValue;

    /// An object of parts, shaped as the client sends it.
    fn object(parts: &[(AddressPart, &str)]) -> Value {
        Value::Object(
            parts
                .iter()
                .map(|(p, v)| (p.key().to_string(), Value::String((*v).to_string())))
                .collect(),
        )
    }

    fn line(s: &str) -> Value {
        Value::String(s.to_string())
    }

    #[test]
    fn an_old_line_is_read_and_stored_as_it_is() {
        let old = "м. Київ, вул. Прикладна, 1";
        let a = Address::read_value("address", Some(&line(old)))
            .unwrap()
            .unwrap();
        assert_eq!(a.write_value(), line(old));
        assert_eq!(a.to_object()["text"], line(old));
        assert_eq!(a.to_object()["presentation"], line(old));
        assert_eq!(
            Address::read_value("address", Some(&line(""))).unwrap(),
            None
        );
    }

    #[test]
    fn the_parts_are_stored_with_the_presentation() {
        let mut input = object(&[
            (AddressPart::PostalCode, "04070"),
            (AddressPart::Locality, "м. Київ"),
            (AddressPart::Street, "вул. Прикладна"),
            (AddressPart::Building, "1"),
            (AddressPart::PremisesKind, "OFFICE"),
            (AddressPart::Premises, "5"),
        ]);
        // The presentation and the `…$` keys of the client are dropped on input.
        input["presentation"] = line("ignored");
        input["locality$"] = line("м. Київ");
        let a = Address::read_value("address", Some(&input))
            .unwrap()
            .unwrap();
        let stored = a.write_value();
        let expected = "04070, м. Київ, вул. Прикладна, буд. 1, офіс 5";
        assert_eq!(stored["presentation"], line(expected));
        assert_eq!(stored.get("text"), None);
        let mut data = Row::new();
        data.insert("address".to_string(), stored);
        assert_eq!(address_text(&data, "address"), expected);
    }

    #[test]
    fn the_errors_are_bound_to_the_parts() {
        let mut input = object(&[
            (AddressPart::PostalCode, "0407"),
            (AddressPart::Katottg, "UA1"),
        ]);
        input["nope"] = line("x");
        let e = Address::read_value("address", Some(&input)).unwrap_err();
        let fields: Vec<String> = match e {
            Error::Validation { messages } => messages.into_iter().map(|m| m.field).collect(),
            other => panic!("{other:?}"),
        };
        assert_eq!(
            fields,
            ["address.postalCode", "address.katottg", "address.nope"]
        );
        // A foreign postal code is free.
        let foreign = object(&[
            (AddressPart::Country, "PL"),
            (AddressPart::PostalCode, "00-950"),
        ]);
        assert!(Address::read_value("address", Some(&foreign)).is_ok());
    }

    #[test]
    fn the_metadata_is_a_composite_of_the_parts() {
        let f = Address::field_meta("address", "Адреса");
        assert_eq!(f.kind, FieldKind::Composite);
        assert_eq!(f.semantic, Some(FieldSemantic::Address));
        let keys: Vec<&str> = f.parts.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(keys.len(), AddressPart::ALL.len());
        assert_eq!(keys[1], AddressPart::PostalCode.key());
    }
}
