//! The address as a value object: its parts for print, XML and statistical forms, and one line for
//! the accountant.
//!
//! **The parts** are the ten requisites of an address of ч. 4 ст. 26-3 Закону № 3038-VI «Про
//! регулювання містобудівної діяльності» (state, oblast, district, settlement, a named object,
//! street, building, block, premises), plus what Держстат adds (postal code, territorial community,
//! district of a city) and the КАТОТТГ code of the DPS forms (`HKATOTTG`, `DGKATOTTG`). Every part
//! is optional in the type: the form that uses the address checks completeness (Держстат: postal
//! code, oblast, settlement; J05 / 4ДФ: postal code and КАТОТТГ …), so old databases load without
//! errors. The type fixes each part's format: a Ukrainian postal code is five digits, a КАТОТТГ
//! code is `UA` and 17 digits, a country is two Latin capitals.
//!
//! **Stored data.** Earlier versions stored the address as one line of text. Such a value is read
//! as [`Address::Text`] (not parsed, printed as is) and written back as the same string, so the
//! data in a database need no update. An address entered by parts is [`Address::Parts`] and is
//! written as an object of its non-empty parts plus `presentation`, the one line the server
//! computes on writing (read-only: ignored on input):
//!
//! ```json
//! {"postalCode": "04070", "locality": "м. Київ", "cityDistrict": "Подільський р-н",
//!  "street": "вул. Прикладна", "building": "1", "premisesKind": "OFFICE", "premises": "5",
//!  "presentation": "04070, м. Київ, Подільський р-н, вул. Прикладна, буд. 1, офіс 5"}
//! ```
//!
//! The object may carry `text`, the unparsed line ([`Address::to_object`] gives an
//! [`Address::Text`] this way). An object with only `text` is that line; if it also has parts, the
//! parts are the address (the accountant filled the dialog over the old line) and `text` is
//! dropped.

use std::convert::Infallible;
use std::fmt;
use std::str::FromStr;

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use super::{Country, Katottg, PostalCode, ValueError, ValueKind};

/// The JSON key of a composite value's one-line presentation.
pub const PRESENTATION_KEY: &str = "presentation";
/// The key of an unparsed one-line address in the object form.
pub const TEXT_KEY: &str = "text";

/// The kind of premises in a building (ч. 4 ст. 26-3 Закону № 3038-VI, п. 10: «номер квартири,
/// гаражного боксу, машиномісця, іншого житлового чи нежитлового приміщення»).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PremisesKind {
    /// Квартира.
    Apartment,
    /// Офіс.
    Office,
    /// Інше приміщення.
    Premises,
}

impl PremisesKind {
    pub const ALL: [PremisesKind; 3] = [
        PremisesKind::Apartment,
        PremisesKind::Office,
        PremisesKind::Premises,
    ];

    /// The code in JSON (`APARTMENT`).
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            PremisesKind::Apartment => "APARTMENT",
            PremisesKind::Office => "OFFICE",
            PremisesKind::Premises => "PREMISES",
        }
    }

    /// The name for the accountant («Квартира»).
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            PremisesKind::Apartment => "Квартира",
            PremisesKind::Office => "Офіс",
            PremisesKind::Premises => "Приміщення",
        }
    }

    /// The word before the number in the one-line address («кв.», «офіс», «прим.»).
    #[must_use]
    pub fn abbreviation(self) -> &'static str {
        match self {
            PremisesKind::Apartment => "кв.",
            PremisesKind::Office => "офіс",
            PremisesKind::Premises => "прим.",
        }
    }

    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.code() == code)
    }
}

/// A part of an address: its JSON key and its name for the accountant. The composite field's
/// metadata (`parts`) is built from these.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AddressPart {
    Country,
    PostalCode,
    Katottg,
    Region,
    District,
    Community,
    Locality,
    CityDistrict,
    Extra,
    Street,
    Building,
    Block,
    PremisesKind,
    Premises,
}

impl AddressPart {
    /// All parts, in dialog order.
    pub const ALL: [AddressPart; 14] = [
        AddressPart::Country,
        AddressPart::PostalCode,
        AddressPart::Katottg,
        AddressPart::Region,
        AddressPart::District,
        AddressPart::Community,
        AddressPart::Locality,
        AddressPart::CityDistrict,
        AddressPart::Extra,
        AddressPart::Street,
        AddressPart::Building,
        AddressPart::Block,
        AddressPart::PremisesKind,
        AddressPart::Premises,
    ];

    /// The key in JSON (camelCase).
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            AddressPart::Country => "country",
            AddressPart::PostalCode => "postalCode",
            AddressPart::Katottg => "katottg",
            AddressPart::Region => "region",
            AddressPart::District => "district",
            AddressPart::Community => "community",
            AddressPart::Locality => "locality",
            AddressPart::CityDistrict => "cityDistrict",
            AddressPart::Extra => "extra",
            AddressPart::Street => "street",
            AddressPart::Building => "building",
            AddressPart::Block => "block",
            AddressPart::PremisesKind => "premisesKind",
            AddressPart::Premises => "premises",
        }
    }

    /// The name for the accountant.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            AddressPart::Country => "Країна",
            AddressPart::PostalCode => "Поштовий індекс",
            AddressPart::Katottg => "Код за КАТОТТГ",
            AddressPart::Region => "Область",
            AddressPart::District => "Район",
            AddressPart::Community => "Територіальна громада",
            AddressPart::Locality => "Населений пункт",
            AddressPart::CityDistrict => "Район у місті",
            AddressPart::Extra => "Інше (об'єкт, абонентська скринька)",
            AddressPart::Street => "Вулиця",
            AddressPart::Building => "Будинок",
            AddressPart::Block => "Корпус",
            AddressPart::PremisesKind => "Вид приміщення",
            AddressPart::Premises => "Квартира / офіс",
        }
    }

    /// A hint for the dialog: how the part is written.
    #[must_use]
    pub fn hint(self) -> Option<&'static str> {
        match self {
            AddressPart::Country => Some("Код ISO 3166-1 з двох літер; порожньо — Україна"),
            AddressPart::Region => Some("Порожньо для м. Києва й м. Севастополя"),
            AddressPart::Locality => Some("Разом із типом: «м. Київ», «с. Петрівка»"),
            AddressPart::Street => Some("Разом із типом: «вул. Липова», «просп. Перемоги»"),
            AddressPart::Building => Some("Як у документах: «2», «12-А», «5/7»"),
            AddressPart::Premises => Some("Лише номер: «10»"),
            AddressPart::PostalCode
            | AddressPart::Katottg
            | AddressPart::District
            | AddressPart::Community
            | AddressPart::CityDistrict
            | AddressPart::Extra
            | AddressPart::Block
            | AddressPart::PremisesKind => None,
        }
    }

    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.key() == key)
    }
}

/// The parts of an address. Text parts are kept as written: the settlement and the street include
/// their type («м. Київ», «вул. Липова»), while the building, block and premises hold only their
/// numbers.
#[must_use]
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct AddressParts {
    /// The state; `None` is Україна.
    pub country: Option<Country>,
    /// The postal code: five digits ([`PostalCode`]) for a Ukrainian address, stored as written for
    /// a foreign one. [`Address::from_json`] checks it; [`AddressParts::postal_code`] returns the
    /// Ukrainian code as a typed value.
    pub postal_code: String,
    /// The КАТОТТГ code of the address's lowest level: the settlement, or for Київ and Севастополь
    /// the city district. Stored with `UA`; for Держстат only the 17 digits are written
    /// ([`Katottg::digits`]).
    pub katottg: Option<Katottg>,
    /// Область / Автономна Республіка Крим; empty for Київ and Севастополь.
    pub region: String,
    /// Район.
    pub district: String,
    /// Територіальна громада (the name; the code is in `katottg`).
    pub community: String,
    /// Населений пункт with its type.
    pub locality: String,
    /// Район у місті.
    pub city_district: String,
    /// A named object outside a settlement, a post-office box, a clarification (ч. 4 ст. 26-3,
    /// п. 6).
    pub extra: String,
    /// Вулиця with its type.
    pub street: String,
    /// Номер будинку (будівлі, споруди).
    pub building: String,
    /// Корпус.
    pub block: String,
    /// The kind of premises; if `None`, the owner of the address decides
    /// ([`AddressParts::presentation_with`]).
    pub premises_kind: Option<PremisesKind>,
    /// Номер квартири, офісу, приміщення.
    pub premises: String,
}

fn filled(s: &str) -> Option<&str> {
    let t = s.trim();
    (!t.is_empty()).then_some(t)
}

impl AddressParts {
    /// Whether no part is filled.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.country.is_none()
            && self.katottg.is_none()
            && self.premises_kind.is_none()
            && [
                &self.postal_code,
                &self.region,
                &self.district,
                &self.community,
                &self.locality,
                &self.city_district,
                &self.extra,
                &self.street,
                &self.building,
                &self.block,
                &self.premises,
            ]
            .iter()
            .all(|s| s.trim().is_empty())
    }

    /// Whether the address is in Ukraine (no country or `UA`).
    #[must_use]
    pub fn is_ukrainian(&self) -> bool {
        self.country.is_none_or(|c| c == Country::UA)
    }

    /// The Ukrainian postal code, typed; `None` when it is empty or the address is abroad.
    #[must_use]
    pub fn postal_code(&self) -> Option<PostalCode> {
        if self.is_ukrainian() {
            // saturate: a postal code that does not parse counts as no code (the card check rejects
            // it)
            PostalCode::parse(self.postal_code.trim()).ok()
        } else {
            None
        }
    }

    /// The formats the type checks: a Ukrainian postal code has five digits.
    pub fn check(&self) -> Result<(), ValueError> {
        match filled(&self.postal_code) {
            Some(code) if self.is_ukrainian() => PostalCode::parse(code).map(|_| ()),
            _ => Ok(()),
        }
    }

    /// The address as one line, from larger to smaller units in the order ч. 4 ст. 26-3 Закону
    /// № 3038-VI lists the requisites, with the postal code first: «01001, Київська обл.,
    /// Бучанський р-н, м. Буча, вул. Липова, буд. 2, корп. 1, кв. 10»; Київ has no oblast: «04070,
    /// м. Київ, Подільський р-н, вул. Прикладна, буд. 1, офіс 5». The community, the КАТОТТГ code
    /// and the country `UA` are not printed; a foreign country is printed last, by its code;
    /// `extra` comes before the street. No norm sets the order of a document's address
    /// **(unverified)**. A premises number without a kind is printed bare.
    #[must_use]
    pub fn presentation(&self) -> String {
        self.line(self.premises_kind)
    }

    /// [`AddressParts::presentation`], using the kind of premises implied by the owner of the
    /// address when none is chosen (an apartment for an individual, an office for an organization).
    #[must_use]
    pub fn presentation_with(&self, default_kind: PremisesKind) -> String {
        self.line(self.premises_kind.or(Some(default_kind)))
    }

    fn line(&self, kind: Option<PremisesKind>) -> String {
        let mut out: Vec<String> = Vec::new();
        let plain = [
            &self.postal_code,
            &self.region,
            &self.district,
            &self.locality,
            &self.city_district,
            &self.extra,
            &self.street,
        ];
        out.extend(plain.iter().filter_map(|s| filled(s)).map(str::to_string));
        if let Some(b) = filled(&self.building) {
            out.push(format!("буд. {b}"));
        }
        if let Some(b) = filled(&self.block) {
            out.push(format!("корп. {b}"));
        }
        if let Some(p) = filled(&self.premises) {
            out.push(match kind {
                Some(kind) => format!("{} {p}", kind.abbreviation()),
                None => p.to_string(),
            });
        }
        if let Some(c) = self.country.filter(|c| *c != Country::UA) {
            out.push(c.to_string());
        }
        out.join(", ")
    }

    /// The non-empty parts as a JSON object (without `presentation`).
    fn to_map(&self) -> Map<String, Value> {
        let mut m = Map::new();
        let mut put = |part: AddressPart, value: String| {
            if !value.is_empty() {
                m.insert(part.key().to_string(), Value::String(value));
            }
        };
        // saturate: a missing address part is blank
        let code = |c: Option<String>| c.unwrap_or_default();
        put(
            AddressPart::Country,
            code(self.country.map(|c| c.to_string())),
        );
        put(AddressPart::PostalCode, self.postal_code.clone());
        put(
            AddressPart::Katottg,
            code(self.katottg.map(|k| k.to_string())),
        );
        put(AddressPart::Region, self.region.clone());
        put(AddressPart::District, self.district.clone());
        put(AddressPart::Community, self.community.clone());
        put(AddressPart::Locality, self.locality.clone());
        put(AddressPart::CityDistrict, self.city_district.clone());
        put(AddressPart::Extra, self.extra.clone());
        put(AddressPart::Street, self.street.clone());
        put(AddressPart::Building, self.building.clone());
        put(AddressPart::Block, self.block.clone());
        put(
            AddressPart::PremisesKind,
            code(self.premises_kind.map(|k| k.code().to_string())),
        );
        put(AddressPart::Premises, self.premises.clone());
        m
    }
}

/// An address: either an unparsed line (as stored by earlier versions) or parts.
#[must_use]
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Address {
    /// One line, as stored by earlier versions or typed without the dialog: printed as is until the
    /// accountant fills in the parts.
    Text(String),
    /// Boxed: the parts are many, the old line is one string.
    Parts(Box<AddressParts>),
}

impl Default for Address {
    fn default() -> Self {
        Address::Text(String::new())
    }
}

impl Address {
    pub fn from_text(text: impl Into<String>) -> Self {
        Address::Text(text.into())
    }

    pub fn from_parts(parts: AddressParts) -> Self {
        Address::Parts(Box::new(parts))
    }

    /// Whether there is no address at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        match self {
            Address::Text(t) => t.trim().is_empty(),
            Address::Parts(p) => p.is_empty(),
        }
    }

    /// The parts, when the address was entered by parts.
    #[must_use]
    pub fn parts(&self) -> Option<&AddressParts> {
        match self {
            Address::Parts(p) => Some(p.as_ref()),
            Address::Text(_) => None,
        }
    }

    /// The unparsed line, when the address is one.
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        match self {
            Address::Text(t) => Some(t),
            Address::Parts(_) => None,
        }
    }

    /// The one-line form for the card, print and messages (`Display` gives the same).
    #[must_use]
    pub fn presentation(&self) -> String {
        match self {
            Address::Text(t) => t.trim().to_string(),
            Address::Parts(p) => p.presentation(),
        }
    }

    /// [`Address::presentation`] with the owner's default kind of premises
    /// ([`AddressParts::presentation_with`]).
    #[must_use]
    pub fn presentation_with(&self, default_kind: PremisesKind) -> String {
        match self {
            Address::Text(t) => t.trim().to_string(),
            Address::Parts(p) => p.presentation_with(default_kind),
        }
    }

    /// The КАТОТТГ code, when the parts have one.
    #[must_use]
    pub fn katottg(&self) -> Option<Katottg> {
        self.parts().and_then(|p| p.katottg)
    }

    /// The Ukrainian postal code, when the parts have one.
    pub fn postal_code(&self) -> Option<PostalCode> {
        self.parts().and_then(AddressParts::postal_code)
    }

    /// The object form for the API (рішення 11: the address in a response is an object): the
    /// parts and `presentation`; an unparsed line as `text` and `presentation`. Reading accepts
    /// this form back.
    #[must_use]
    pub fn to_object(&self) -> Value {
        let mut m = match self {
            Address::Text(t) => {
                let mut m = Map::new();
                if !t.is_empty() {
                    m.insert(TEXT_KEY.to_string(), Value::String(t.clone()));
                }
                m
            }
            Address::Parts(p) => p.to_map(),
        };
        m.insert(
            PRESENTATION_KEY.to_string(),
            Value::String(self.presentation()),
        );
        Value::Object(m)
    }

    /// The stored JSON: an unparsed line is the same string, parts are an object with
    /// `presentation`, and an empty address is `""`.
    #[must_use]
    pub fn to_json(&self) -> Value {
        match self {
            Address::Text(t) => Value::String(t.clone()),
            Address::Parts(p) if p.is_empty() => Value::String(String::new()),
            Address::Parts(_) => self.to_object(),
        }
    }

    /// Reads an address from JSON: a string is an unparsed line, an object holds the parts (or
    /// `text`), and `null` is an empty address.
    pub fn from_json(value: &Value) -> Result<Self, ValueError> {
        let err =
            |message: String| ValueError::new(ValueKind::Address, &value.to_string(), message);
        let object = match value {
            Value::Null => return Ok(Address::default()),
            Value::String(s) => return Ok(Address::Text(s.clone())),
            Value::Object(o) => o,
            Value::Bool(_) | Value::Number(_) | Value::Array(_) => {
                return Err(err(
                    "Адреса має бути рядком або об'єктом частин адреси".to_string()
                ));
            }
        };
        let mut p = AddressParts::default();
        let mut text = String::new();
        for (key, v) in object {
            let s = match v {
                Value::Null => String::new(),
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                Value::Bool(_) | Value::Array(_) | Value::Object(_) => {
                    return Err(err(format!("Частина адреси «{key}» має бути рядком")));
                }
            };
            if key == PRESENTATION_KEY {
                continue;
            }
            if key == TEXT_KEY {
                text = s;
                continue;
            }
            let Some(part) = AddressPart::from_key(key) else {
                return Err(err(format!("Невідома частина адреси «{key}»")));
            };
            let code = s.trim();
            match part {
                AddressPart::Country => {
                    p.country = super::parse_opt(&code.to_ascii_uppercase())?;
                }
                AddressPart::Katottg => p.katottg = super::parse_opt(code)?,
                AddressPart::PremisesKind => {
                    p.premises_kind = match filled(code) {
                        None => None,
                        Some(c) => Some(
                            PremisesKind::from_code(c)
                                .ok_or_else(|| err(format!("Невідомий вид приміщення «{c}»")))?,
                        ),
                    }
                }
                AddressPart::PostalCode => p.postal_code = s,
                AddressPart::Region => p.region = s,
                AddressPart::District => p.district = s,
                AddressPart::Community => p.community = s,
                AddressPart::Locality => p.locality = s,
                AddressPart::CityDistrict => p.city_district = s,
                AddressPart::Extra => p.extra = s,
                AddressPart::Street => p.street = s,
                AddressPart::Building => p.building = s,
                AddressPart::Block => p.block = s,
                AddressPart::Premises => p.premises = s,
            }
        }
        p.check()?;
        if p.is_empty() && !text.is_empty() {
            Ok(Address::Text(text))
        } else {
            Ok(Address::Parts(Box::new(p)))
        }
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.presentation())
    }
}

impl FromStr for Address {
    type Err = Infallible;
    /// A line of text is an unparsed address ([`Address::Text`]).
    fn from_str(s: &str) -> Result<Self, Infallible> {
        Ok(Address::Text(s.to_string()))
    }
}

impl From<AddressParts> for Address {
    fn from(p: AddressParts) -> Self {
        Address::Parts(Box::new(p))
    }
}

impl Serialize for Address {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.to_json().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Address {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let v = Value::deserialize(deserializer)?;
        Address::from_json(&v).map_err(D::Error::custom)
    }
}

#[cfg(feature = "schema")]
impl schemars::JsonSchema for Address {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Address".into()
    }

    fn schema_id() -> std::borrow::Cow<'static, str> {
        "kernel::Address".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        let mut properties = Map::new();
        for part in AddressPart::ALL {
            let mut p = serde_json::json!({"type": "string", "title": part.label()});
            if part == AddressPart::PremisesKind {
                p["enum"] = PremisesKind::ALL.iter().map(|k| k.code()).collect();
            }
            properties.insert(part.key().to_string(), p);
        }
        properties.insert(
            TEXT_KEY.to_string(),
            serde_json::json!({"type": "string", "title": "Адреса одним рядком (нерозібрана)"}),
        );
        properties.insert(
            PRESENTATION_KEY.to_string(),
            serde_json::json!({"type": "string", "title": "Адреса одним рядком", "readOnly": true}),
        );
        schemars::json_schema!({
            "title": "Адреса",
            "description": "Адреса: об'єкт частин і подання одним рядком (presentation обчислює сервер); на вході приймається й рядок",
            "oneOf": [
                {"type": "string"},
                {"type": "object", "properties": properties, "additionalProperties": false},
            ],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use serde_json::json;

    fn kyiv_office() -> AddressParts {
        AddressParts {
            postal_code: "04070".into(),
            locality: "м. Київ".into(),
            city_district: "Подільський р-н".into(),
            street: "вул. Прикладна".into(),
            building: "1".into(),
            premises_kind: Some(PremisesKind::Office),
            premises: "5".into(),
            katottg: Some("UA80000000000719633".parse().unwrap()),
            ..Default::default()
        }
    }

    /// Examples of the kinds of premises.
    #[test]
    fn the_line_of_m0() {
        let a = Address::from_parts(kyiv_office());
        assert_eq!(
            a.to_string(),
            "04070, м. Київ, Подільський р-н, вул. Прикладна, буд. 1, офіс 5"
        );
        let bucha = AddressParts {
            postal_code: "01001".into(),
            region: "Київська обл.".into(),
            district: "Бучанський р-н".into(),
            community: "Бучанська міська громада".into(),
            locality: "м. Буча".into(),
            street: "вул. Липова".into(),
            building: "2".into(),
            block: "1".into(),
            premises: "10".into(),
            ..Default::default()
        };
        // No kind: the number bare, or the kind of the owner.
        assert_eq!(
            bucha.presentation(),
            "01001, Київська обл., Бучанський р-н, м. Буча, вул. Липова, буд. 2, корп. 1, 10"
        );
        assert_eq!(
            bucha.presentation_with(PremisesKind::Apartment),
            "01001, Київська обл., Бучанський р-н, м. Буча, вул. Липова, буд. 2, корп. 1, кв. 10"
        );
        let abroad = AddressParts {
            country: Some("DE".parse().unwrap()),
            postal_code: "D-10115".into(),
            locality: "Berlin".into(),
            street: "Invalidenstraße".into(),
            building: "117".into(),
            ..Default::default()
        };
        assert!(!abroad.is_ukrainian());
        assert_eq!(abroad.postal_code(), None);
        assert_eq!(
            abroad.presentation(),
            "D-10115, Berlin, Invalidenstraße, буд. 117, DE"
        );
        let named = AddressParts {
            locality: "с. Петрівка".into(),
            extra: "урочище Лісове".into(),
            ..Default::default()
        };
        assert_eq!(named.presentation(), "с. Петрівка, урочище Лісове");
    }

    #[test]
    fn the_old_line_is_kept_as_is() {
        let line = "01001, м. Київ, вул. Прикладна, 21, оф. 5";
        let a: Address = serde_json::from_value(json!(line)).unwrap();
        assert_eq!(a, Address::Text(line.into()));
        assert_eq!(a.to_string(), line);
        assert_eq!(a.presentation_with(PremisesKind::Office), line);
        assert_eq!(serde_json::to_value(&a).unwrap(), json!(line));
        assert_eq!(a.to_object(), json!({"text": line, "presentation": line}));
        // The object form of an unparsed line reads back as the line.
        let back: Address = serde_json::from_value(a.to_object()).unwrap();
        assert_eq!(back, a);
        assert!(Address::from_json(&json!(null)).unwrap().is_empty());
        let empty: Address = serde_json::from_value(json!("")).unwrap();
        assert!(empty.is_empty());
        assert_eq!(serde_json::to_value(&empty).unwrap(), json!(""));
        assert_eq!(
            "вул. Тиха, 1".parse::<Address>().unwrap().text(),
            Some("вул. Тиха, 1")
        );
        // Parts over the old line: the parts are the address.
        let filled: Address =
            serde_json::from_value(json!({"text": line, "locality": "м. Київ"})).unwrap();
        assert_eq!(filled.to_string(), "м. Київ");
    }

    #[test]
    fn parts_are_an_object_with_the_presentation() {
        let a = Address::from_parts(kyiv_office());
        let v = serde_json::to_value(&a).unwrap();
        assert_eq!(
            v,
            json!({
                "postalCode": "04070", "katottg": "UA80000000000719633", "locality": "м. Київ",
                "cityDistrict": "Подільський р-н", "street": "вул. Прикладна", "building": "1",
                "premisesKind": "OFFICE", "premises": "5",
                "presentation": "04070, м. Київ, Подільський р-н, вул. Прикладна, буд. 1, офіс 5",
            })
        );
        let back: Address = serde_json::from_value(v).unwrap();
        assert_eq!(back, a);
        assert_eq!(
            back.katottg().map(|k| k.digits().to_string()).as_deref(),
            Some("80000000000719633")
        );
        // The presentation is read-only: a stale one is ignored and recomputed.
        let stale = json!({"postalCode": "02100", "locality": "м. Київ", "presentation": "інше"});
        let a: Address = serde_json::from_value(stale).unwrap();
        assert_eq!(a.to_string(), "02100, м. Київ");
        assert_eq!(
            a.postal_code().map(|z| z.to_string()).as_deref(),
            Some("02100")
        );
        assert_eq!(a.katottg(), None);
        assert_eq!(
            Address::from_parts(AddressParts::default()).to_json(),
            json!("")
        );
    }

    #[test]
    fn wrong_objects_are_rejected_with_texts() {
        let msg = |v: Value| Address::from_json(&v).unwrap_err().to_string();
        assert_eq!(
            msg(json!({"postalCode": "0210"})),
            "Поштовий індекс має містити 5 цифр"
        );
        assert_eq!(
            msg(json!({"postalCode": "0210", "country": "UA"})),
            "Поштовий індекс має містити 5 цифр"
        );
        assert_eq!(
            msg(json!({"katottg": "UA123"})),
            "Код за КАТОТТГ має містити «UA» і 17 цифр"
        );
        assert_eq!(
            msg(json!({"country": "Україна"})),
            "Код країни «Україна» має складатися з двох латинських літер (ISO 3166-1), наприклад UA"
        );
        assert_eq!(
            msg(json!({"stret": "вул. Тиха"})),
            "Невідома частина адреси «stret»"
        );
        assert_eq!(
            msg(json!({"premisesKind": "FLAT"})),
            "Невідомий вид приміщення «FLAT»"
        );
        assert_eq!(
            msg(json!(12)),
            "Адреса має бути рядком або об'єктом частин адреси"
        );
        assert_eq!(
            msg(json!({"street": ["вул."]})),
            "Частина адреси «street» має бути рядком"
        );
        // Blank codes are absent, codes are trimmed, a country in lower case is accepted.
        let a =
            Address::from_json(&json!({"postalCode": " 02100 ", "katottg": "", "country": "ua"}))
                .unwrap();
        assert_eq!(
            a.postal_code().map(|z| z.to_string()).as_deref(),
            Some("02100")
        );
        assert_eq!(a.parts().unwrap().country, Some(Country::UA));
        // A foreign postal code is free.
        assert!(Address::from_json(&json!({"country": "GB", "postalCode": "SW1A 1AA"})).is_ok());
    }

    #[test]
    fn parts_describe_the_dialog() {
        let keys: Vec<&str> = AddressPart::ALL.iter().map(|p| p.key()).collect();
        assert_eq!(
            keys,
            [
                "country",
                "postalCode",
                "katottg",
                "region",
                "district",
                "community",
                "locality",
                "cityDistrict",
                "extra",
                "street",
                "building",
                "block",
                "premisesKind",
                "premises"
            ]
        );
        for p in AddressPart::ALL {
            assert_eq!(AddressPart::from_key(p.key()), Some(p));
            assert!(!p.label().is_empty());
        }
        for k in PremisesKind::ALL {
            assert_eq!(PremisesKind::from_code(k.code()), Some(k));
        }
    }

    fn text_part() -> impl Strategy<Value = String> {
        prop_oneof![Just(String::new()), "[А-Яа-яіїєґІЇЄҐ'. 0-9-]{1,20}"]
    }

    prop_compose! {
        fn parts()(
            country in proptest::option::of(prop_oneof![Just("UA"), Just("PL")]),
            postal_code in prop_oneof![Just(String::new()), "[0-9]{5}"],
            katottg in proptest::option::of("[0-9]{17}"),
            region in text_part(), district in text_part(), community in text_part(),
            locality in text_part(), city_district in text_part(), extra in text_part(),
            street in text_part(), building in text_part(), block in text_part(),
            kind in proptest::option::of(0usize..3), premises in text_part(),
        ) -> AddressParts {
            AddressParts {
                country: country.map(|c| c.parse().unwrap()),
                postal_code,
                katottg: katottg.map(|k| format!("UA{k}").parse().unwrap()),
                region, district, community, locality, city_district, extra, street, building,
                block,
                premises_kind: kind.map(|i| PremisesKind::ALL[i]),
                premises,
            }
        }
    }

    proptest! {
        /// Parts survive a write and read back unchanged, and the `presentation` in the JSON equals
        /// the value's presentation.
        #[test]
        fn parts_round_trip(p in parts()) {
            prop_assume!(!p.is_empty());
            let a = Address::from_parts(p);
            let json = serde_json::to_value(&a).unwrap();
            prop_assert_eq!(&json[PRESENTATION_KEY], &json!(a.presentation()));
            let back: Address = serde_json::from_value(json).unwrap();
            prop_assert_eq!(&back, &a);
            let api: Address = serde_json::from_value(a.to_object()).unwrap();
            prop_assert_eq!(api, a);
        }

        /// Any old line is written back byte for byte.
        #[test]
        fn lines_round_trip(line in "\\PC{0,60}") {
            let a: Address = serde_json::from_value(json!(line)).unwrap();
            prop_assert_eq!(serde_json::to_value(&a).unwrap(), json!(line));
        }
    }
}
