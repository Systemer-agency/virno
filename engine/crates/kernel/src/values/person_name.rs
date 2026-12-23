//! A person's name: surname, own name, patronymic. It holds the single rule for the name under a
//! signature, «Власне ім'я ПРІЗВИЩЕ» ([`SignatoryName`]), and for the full name on cards, in
//! reports and in XML.
//!
//! **JSON.** As a composite value the name is an object of its non-empty parts (the keys of an
//! individual's card: `lastName`, `firstName`, `middleName`) plus `presentation`, the full name
//! (read-only, ignored on input). Reading also accepts the one-line name that earlier versions
//! stored (`directorName`, signatories): «Прізвище Ім'я По батькові», or «Власне ім'я ПРІЗВИЩЕ»
//! (the surname is the last word, in capitals). A field that remains one line in storage uses
//! [`as_text`], which writes the full name back as a string.

use std::convert::Infallible;
use std::fmt;
use std::str::FromStr;

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use super::address::PRESENTATION_KEY;
use super::{ValueError, ValueKind};

/// The JSON keys of the parts (as in the card of an individual).
pub const LAST_NAME_KEY: &str = "lastName";
pub const FIRST_NAME_KEY: &str = "firstName";
pub const MIDDLE_NAME_KEY: &str = "middleName";

/// The parts and their names for the accountant (the labels on an individual's card).
pub const PARTS: [(&str, &str); 3] = [
    (LAST_NAME_KEY, "Прізвище"),
    (FIRST_NAME_KEY, "Власне ім'я"),
    (MIDDLE_NAME_KEY, "По батькові"),
];

/// A person's name. Each part is one or more words separated by single spaces (a double surname
/// «Д'яченко-Коваль», a two-word own name).
#[must_use]
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct PersonName {
    /// Прізвище.
    pub last: String,
    /// Власне ім'я.
    pub first: String,
    /// По батькові.
    pub middle: String,
}

fn words(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether a word is written in capitals (at least two letters, so that an initial «Т.» is not
/// taken for a surname).
fn capitals(w: &str) -> bool {
    let letters: Vec<char> = w.chars().filter(|c| c.is_alphabetic()).collect();
    letters.len() >= 2 && letters.iter().all(|c| c.is_uppercase())
}

/// «БОНДАРЕНКО» → «Бондаренко», «Д'ЯЧЕНКО-КОВАЛЬ» → «Д'яченко-Коваль».
fn title_case(w: &str) -> String {
    w.split('-')
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(c) => c
                    .to_uppercase()
                    .chain(chars.flat_map(char::to_lowercase))
                    .collect(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join("-")
}

impl PersonName {
    pub fn new(last: &str, first: &str, middle: &str) -> Self {
        PersonName {
            last: words(last),
            first: words(first),
            middle: words(middle),
        }
    }

    /// Parses a one-line name:
    /// * «Власне ім'я ПРІЗВИЩЕ» (two or more words, the last one in capitals and the first one
    ///   not): the surname is the last word, written back in the usual case, and there is no
    ///   patronymic;
    /// * otherwise «Прізвище Ім'я По батькові»
    ///   (`engine::accounting::catalogs::names::split_full_name`): the first word, the second, the
    ///   rest.
    pub fn parse_text(text: &str) -> Self {
        let w: Vec<&str> = text.split_whitespace().collect();
        match w.as_slice() {
            [] => PersonName::default(),
            [first, .., last] if capitals(last) && !capitals(first) => PersonName {
                last: title_case(last),
                first: w[..w.len() - 1].join(" "),
                middle: String::new(),
            },
            _ => PersonName {
                // saturate: a name with fewer words leaves this part blank
                last: w.first().map(|s| s.to_string()).unwrap_or_default(),
                // saturate: a name with fewer words leaves this part blank
                first: w.get(1).map(|s| s.to_string()).unwrap_or_default(),
                // saturate: a name with fewer words leaves this part blank
                middle: w.get(2..).map(|r| r.join(" ")).unwrap_or_default(),
            },
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.last.trim().is_empty() && self.first.trim().is_empty() && self.middle.trim().is_empty()
    }

    /// «Прізвище Ім'я По батькові», the name used on cards, in reports and XML (also `Display`).
    #[must_use]
    pub fn full(&self) -> String {
        [&self.last, &self.first, &self.middle]
            .iter()
            .map(|s| words(s))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The name under a signature, «Власне ім'я ПРІЗВИЩЕ» ([`SignatoryName`]).
    pub fn signatory(&self) -> SignatoryName {
        let last = words(&self.last).to_uppercase();
        // An own name in capitals (an extract of ЄДР may print the whole name that way, «КЕЙСЕНКО
        // ІРИНА СЕРГІЇВНА») is written «Ірина», because «ІРИНА КЕЙСЕНКО» would read back with the
        // surname «Ірина»; a signature must read back as itself ([`SignatoryName`] is re-composed
        // when it is read).
        let first = words(&self.first)
            .split(' ')
            .map(|w| {
                if capitals(w) {
                    title_case(w)
                } else {
                    w.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        SignatoryName(match (first.is_empty(), last.is_empty()) {
            (_, true) => String::new(),
            (true, false) => last,
            (false, false) => format!("{first} {last}"),
        })
    }

    /// Whether two one-line names denote the same person: the names are equal (ignoring case and
    /// spacing), or one of them is written with initials and the surname and initials match
    /// («Шевченко Марія Петрівна» and «Шевченко М. П.»). Two different full names never match, even
    /// with the same initials. Used to find the card of a person named by a document or a card.
    #[must_use]
    pub fn same_person(a: &str, b: &str) -> bool {
        let norm = |s: &str| words(s).to_lowercase();
        let (na, nb) = (norm(a), norm(b));
        if na.is_empty() || nb.is_empty() {
            return false;
        }
        let key = |s: &str| {
            let n = PersonName::parse_text(s);
            let initial = |p: &str| {
                p.chars()
                    .next()
                    .map(|c| c.to_lowercase().collect::<String>())
            };
            (n.last.to_lowercase(), initial(&n.first), initial(&n.middle))
        };
        na == nb || ((na.contains('.') || nb.contains('.')) && key(a) == key(b))
    }

    /// The object form: the non-empty parts and `presentation` (the full name).
    #[must_use]
    pub fn to_object(&self) -> Value {
        let mut m = Map::new();
        for (key, value) in [
            (LAST_NAME_KEY, &self.last),
            (FIRST_NAME_KEY, &self.first),
            (MIDDLE_NAME_KEY, &self.middle),
        ] {
            if !value.is_empty() {
                m.insert(key.to_string(), Value::String(value.clone()));
            }
        }
        m.insert(PRESENTATION_KEY.to_string(), Value::String(self.full()));
        Value::Object(m)
    }

    /// Reads a name from JSON: an object of parts, a one-line name ([`PersonName::parse_text`]),
    /// `null` (an empty name).
    pub fn from_json(value: &Value) -> Result<Self, ValueError> {
        let err =
            |message: String| ValueError::new(ValueKind::PersonName, &value.to_string(), message);
        let object = match value {
            Value::Null => return Ok(PersonName::default()),
            Value::String(s) => return Ok(PersonName::parse_text(s)),
            Value::Object(o) => o,
            Value::Bool(_) | Value::Number(_) | Value::Array(_) => {
                return Err(err(
                    "Прізвище, ім'я, по батькові мають бути рядком або об'єктом частин".to_string(),
                ));
            }
        };
        let mut name = PersonName::default();
        for (key, v) in object {
            let s = match v {
                Value::Null => String::new(),
                Value::String(s) => words(s),
                Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_) => {
                    return Err(err(format!("Частина імені «{key}» має бути рядком")));
                }
            };
            match key.as_str() {
                LAST_NAME_KEY => name.last = s,
                FIRST_NAME_KEY => name.first = s,
                MIDDLE_NAME_KEY => name.middle = s,
                PRESENTATION_KEY => {}
                _ => return Err(err(format!("Невідома частина імені «{key}»"))),
            }
        }
        Ok(name)
    }
}

impl fmt::Display for PersonName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.full())
    }
}

impl FromStr for PersonName {
    type Err = Infallible;
    fn from_str(s: &str) -> Result<Self, Infallible> {
        Ok(PersonName::parse_text(s))
    }
}

impl Serialize for PersonName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.to_object().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for PersonName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let v = Value::deserialize(deserializer)?;
        PersonName::from_json(&v).map_err(D::Error::custom)
    }
}

/// A person's name under a signature in a print form and in the XML for the ДПС: «Власне ім'я
/// ПРІЗВИЩЕ» («Головний бухгалтер ____________ Олена ТЕСТОВА»; «в усіх нових друкованих формах і
/// XML», the signature format of ДСТУ 4163:2020 **(unverified:** номер пункту**)**). Закон
/// № 996-XIV ч. 2 ст. 9 requires the surname of the persons responsible for the operation, and this
/// format includes it.
///
/// The only ways to make one are [`SignatoryName::of`] (or [`PersonName::signatory`]) and, for an
/// official form whose norm names the person otherwise, [`SignatoryName::on_blank`]: the name is
/// entered as in ЄДР («Кейсенко Ірина Сергіївна») or already in signature form («Ірина КЕЙСЕНКО»),
/// and chekchek composes the signature itself. Every name under a signature in a print form and
/// every signatory of an XML file (`HBOS`, `HBUH`, `RUK`) is of this type, so a `String` built any
/// other way cannot get there.
#[must_use]
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
#[repr(transparent)]
pub struct SignatoryName(String);

impl SignatoryName {
    /// No name: the line under the signature stays blank, to be filled in by hand.
    pub const BLANK: SignatoryName = SignatoryName(String::new());

    /// The signature name from a one-line name, either «Прізвище Ім'я По батькові» or already
    /// «Власне ім'я ПРІЗВИЩЕ» ([`PersonName::parse_text`]): «Кейсенко Ірина Сергіївна» → «Ірина
    /// КЕЙСЕНКО», «Ірина КЕЙСЕНКО» stays; a single word is put in capitals; a blank name gives a
    /// blank one.
    pub fn of(text: &str) -> Self {
        PersonName::parse_text(text).signatory()
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The signature name of a program user, from the user's «Ім'я» field (not a card with a full
    /// name; usually «Анна Коваль»). A name already in signature form is kept; three or more words
    /// are a full name «Прізвище Ім'я По батькові» ([`SignatoryName::of`]); two words are «Ім'я
    /// Прізвище» → «Анна КОВАЛЬ»; one word («Бухгалтер») stays as written.
    pub fn of_user(text: &str) -> Self {
        let w: Vec<&str> = text.split_whitespace().collect();
        match w.as_slice() {
            [first, last] if !(capitals(last) && !capitals(first)) => {
                SignatoryName(format!("{first} {}", last.to_uppercase()))
            }
            [one] => SignatoryName((*one).to_string()),
            _ => SignatoryName::of(text),
        }
    }

    /// The signature name on an official form whose norm prescribes another format
    /// ([`PrescribedBlank`]).
    pub fn on_blank(text: &str, blank: PrescribedBlank) -> Self {
        let n = PersonName::parse_text(text);
        SignatoryName(match blank {
            PrescribedBlank::NbuCash => {
                let initial = |s: &str| {
                    s.chars()
                        .next()
                        .map(|c| format!(" {}.", c.to_uppercase()))
                        // saturate: an empty part of a name has no initial
                        .unwrap_or_default()
                };
                format!(
                    "{}{}{}",
                    words(&n.last),
                    initial(&n.first),
                    initial(&n.middle)
                )
                .trim()
                .to_string()
            }
            PrescribedBlank::AdvanceReport => n.full(),
            PrescribedBlank::MilitaryJournal => {
                let initial = words(&n.first)
                    .chars()
                    .next()
                    .map(|c| format!("{}. ", c.to_uppercase()))
                    // saturate: without an own name, the surname alone is used
                    .unwrap_or_default();
                format!("{initial}{}", words(&n.last)).trim().to_string()
            }
        })
    }

    /// The name on a form printed in two languages: this one, then its Latin form on the next line
    /// («Ірина КЕЙСЕНКО» / «Iryna KEISENKO»). It is one line if the two are the same or the Latin
    /// one is blank.
    pub fn with_latin(&self, latin: &SignatoryName) -> SignatoryName {
        if latin.is_empty() || latin == self {
            self.clone()
        } else if self.is_empty() {
            latin.clone()
        } else {
            SignatoryName(format!("{}\n{}", self.0, latin.0))
        }
    }
}

impl fmt::Display for SignatoryName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// An official form prescribed by a norm that names the person under its signatures differently
/// from «Власне ім'я ПРІЗВИЩЕ»: the norm of the form decides, not the program. Every other form,
/// prescribed or not, signs with [`SignatoryName::of`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrescribedBlank {
    /// The cash orders КО-1, КО-2 and the sheet of the cash book КО-4: «(підпис, прізвище,
    /// ініціали)» under the signatures of the head, the chief accountant and the cashier, for
    /// example «Кейсенко І. С.» (Положення про ведення касових операцій у національній валюті,
    /// постанова НБУ від 29.12.2017 № 148, додатки 2, 3, п. 25, 32: «Інші реквізити в касових
    /// ордерах … є обов'язковими до заповнення»; Закон № 996-XIV ч. 2 ст. 9 leaves the details of
    /// НБУ documents to the НБУ). The form КО-4 (додаток 5) has only «(підпис)», with no name:
    /// naming its cashier as on the orders is the program's choice, not the norm.
    NbuCash,
    /// The front side of «Звіт про використання коштів, наданих на відрядження або під звіт»:
    /// «(прізвище, ім'я, по батькові (за наявності))», which is the full name «Кейсенко Ірина
    /// Сергіївна» (наказ Мінфіну від 28.09.2015 № 841, форма; ПКУ пп. 170.9.4).
    AdvanceReport,
    /// The journal of military registration checks (додаток 9 до Порядку організації та ведення
    /// військового обліку, постанова КМУ від 30.12.2022 № 1487, графа 2): «Найменування посади,
    /// ініціали (ініціал власного імені) та прізвище особи, яка провела перевірку», that is, the
    /// initial of the own name and the surname, «О. Коваль» (the journal writes the position before
    /// it; the wording of the column is **(unverified)**).
    MilitaryJournal,
}

/// Read back from its line (a stored print party), composed again by [`SignatoryName::of`].
impl<'de> Deserialize<'de> for SignatoryName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Ok(SignatoryName::of(&s))
    }
}

/// `#[serde(with = "kernel::values::person_name::as_text")]`: for a name stored as one line. It is
/// written as the full name «Прізвище Ім'я По батькові» and read from a line or an object.
pub mod as_text {
    use serde::{Deserialize, Deserializer, Serializer};

    use super::PersonName;

    pub fn serialize<S: Serializer>(name: &PersonName, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&name.full())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<PersonName, D::Error> {
        PersonName::deserialize(deserializer)
    }
}

#[cfg(feature = "schema")]
impl schemars::JsonSchema for PersonName {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "PersonName".into()
    }

    fn schema_id() -> std::borrow::Cow<'static, str> {
        "kernel::PersonName".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "title": "Прізвище, ім'я, по батькові",
            "description": "Об'єкт частин і повне ім'я (presentation обчислює сервер); на вході приймається й рядок «Прізвище Ім'я По батькові»",
            "oneOf": [
                {"type": "string"},
                {
                    "type": "object",
                    "properties": {
                        "lastName": {"type": "string", "title": "Прізвище"},
                        "firstName": {"type": "string", "title": "Власне ім'я"},
                        "middleName": {"type": "string", "title": "По батькові"},
                        "presentation": {"type": "string", "title": "Повне ім'я", "readOnly": true},
                    },
                    "additionalProperties": false,
                },
            ],
        })
    }
}

#[cfg(feature = "schema")]
impl schemars::JsonSchema for SignatoryName {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "SignatoryName".into()
    }

    fn schema_id() -> std::borrow::Cow<'static, str> {
        "kernel::SignatoryName".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "title": "Ім'я під підписом",
            "description": "«Власне ім'я ПРІЗВИЩЕ», складене програмою з ПІБ",
            "type": "string",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use serde_json::json;

    fn oleh() -> PersonName {
        PersonName::new("Бондаренко", "Олег", "Іванович")
    }

    /// The full name and the name under a signature.
    #[test]
    fn the_forms_of_a_name() {
        let n = oleh();
        assert_eq!(n.full(), "Бондаренко Олег Іванович");
        assert_eq!(n.signatory().as_str(), "Олег БОНДАРЕНКО");
        assert_eq!(n.to_string(), n.full());
        assert_eq!(
            PersonName::parse_text("Коваль").signatory().as_str(),
            "КОВАЛЬ"
        );
        assert!(PersonName::default().signatory().is_empty());
        assert!(PersonName::parse_text("  ").is_empty());
    }

    /// A name entered as in ЄДР or already in signature form gives «Власне ім'я ПРІЗВИЩЕ», never
    /// reversed («КЕЙСЕНКО ІРИНА») and never with initials.
    #[test]
    fn signatory_names() {
        let of = |s: &str| SignatoryName::of(s).to_string();
        assert_eq!(of("Кейсенко Ірина Сергіївна"), "Ірина КЕЙСЕНКО");
        assert_eq!(of("  Кейсенко   Ірина  Сергіївна "), "Ірина КЕЙСЕНКО");
        assert_eq!(of("Ірина КЕЙСЕНКО"), "Ірина КЕЙСЕНКО");
        assert_eq!(of(" Ірина   КЕЙСЕНКО "), "Ірина КЕЙСЕНКО");
        assert_eq!(
            of("Анна-Марія Д'ЯЧЕНКО-КОВАЛЬ"),
            "Анна-Марія Д'ЯЧЕНКО-КОВАЛЬ"
        );
        assert_eq!(
            of("Д'яченко-Коваль Анна-Марія"),
            "Анна-Марія Д'ЯЧЕНКО-КОВАЛЬ"
        );
        assert_eq!(of("Шевченко Марія"), "Марія ШЕВЧЕНКО");
        // Two words not in capitals are read surname first, so an own name written first is taken
        // for the surname (the limitation described in the help page `main-signatory-name-order`).
        assert_eq!(of("Ірина Кейсенко"), "Кейсенко ІРИНА");
        assert_eq!(of("Петренко"), "ПЕТРЕНКО");
        assert_eq!(of(""), "");
        assert_eq!(SignatoryName::BLANK, SignatoryName::of(" "));
        // The Latin form of a bilingual form keeps «Name SURNAME».
        let uk = SignatoryName::of("Кравець Андрій Олегович");
        let en = SignatoryName::of("Andrii KRAVETS");
        assert_eq!(en.as_str(), "Andrii KRAVETS");
        assert_eq!(
            uk.with_latin(&en).as_str(),
            "Андрій КРАВЕЦЬ\nAndrii KRAVETS"
        );
        assert_eq!(uk.with_latin(&SignatoryName::BLANK), uk);
        // A name with initials keeps its surname first.
        assert_eq!(of("Тестова О. І."), "О. ТЕСТОВА");
        // The whole name in capitals, as an extract of ЄДР may print it: the own name gets the
        // usual case, and the signature reads back as itself.
        assert_eq!(of("КЕЙСЕНКО ІРИНА СЕРГІЇВНА"), "Ірина КЕЙСЕНКО");
        assert_eq!(of("Ірина КЕЙСЕНКО"), of("КЕЙСЕНКО ІРИНА СЕРГІЇВНА"));
        assert_eq!(
            of("Д'ЯЧЕНКО-КОВАЛЬ АННА-МАРІЯ"),
            "Анна-Марія Д'ЯЧЕНКО-КОВАЛЬ"
        );
        // A user of the program.
        let user = |s: &str| SignatoryName::of_user(s).to_string();
        assert_eq!(user("Анна Коваль"), "Анна КОВАЛЬ");
        assert_eq!(user("Анна КОВАЛЬ"), "Анна КОВАЛЬ");
        assert_eq!(user("Коваль Анна Петрівна"), "Анна КОВАЛЬ");
        // Two words of a user are read the other way: own name first.
        assert_eq!(user("Коваль Анна"), "Коваль АННА");
        assert_eq!(user("Бухгалтер"), "Бухгалтер");
        assert_eq!(user(""), "");
        // the prescribed forms
        let ko = |s: &str| SignatoryName::on_blank(s, PrescribedBlank::NbuCash).to_string();
        assert_eq!(ko("Кейсенко Ірина Сергіївна"), "Кейсенко І. С.");
        assert_eq!(ko("Ірина КЕЙСЕНКО"), "Кейсенко І.");
        assert_eq!(ko(""), "");
        assert_eq!(
            SignatoryName::on_blank("Ірина КЕЙСЕНКО", PrescribedBlank::AdvanceReport).as_str(),
            "Кейсенко Ірина"
        );
        assert_eq!(
            SignatoryName::on_blank("Кейсенко Ірина Сергіївна", PrescribedBlank::AdvanceReport)
                .as_str(),
            "Кейсенко Ірина Сергіївна"
        );
        let journal =
            |s: &str| SignatoryName::on_blank(s, PrescribedBlank::MilitaryJournal).to_string();
        assert_eq!(journal("Коваль Оксана Петрівна"), "О. Коваль");
        assert_eq!(journal("Оксана КОВАЛЬ"), "О. Коваль");
        assert_eq!(journal(""), "");
        // The JSON is the line; read back, it is composed again.
        let s = SignatoryName::of("Кейсенко Ірина Сергіївна");
        assert_eq!(serde_json::to_value(&s).unwrap(), json!("Ірина КЕЙСЕНКО"));
        assert_eq!(
            serde_json::from_value::<SignatoryName>(json!("Кейсенко Ірина Сергіївна")).unwrap(),
            s
        );
    }

    #[test]
    fn the_same_person() {
        let same = PersonName::same_person;
        assert!(same("Шевченко Марія Петрівна", "шевченко  марія петрівна"));
        assert!(same("Шевченко Марія Петрівна", "Шевченко М. П."));
        assert!(same("Мельник Ольга Сергіївна", "Мельник О. С."));
        assert!(!same("Мельник Ольга Сергіївна", "Мельник О. П."));
        assert!(!same("Шевченко Марія Петрівна", "Шевченко Ольга Петрівна"));
        // Two full names with the same initials are two different people.
        assert!(!same(
            "Шевченко Марія Петрівна",
            "Шевченко Мирослава Петрівна"
        ));
        assert!(!same("", ""));
    }

    #[test]
    fn one_line_names_are_read() {
        assert_eq!(
            PersonName::parse_text("  Бондаренко   Олег Іванович "),
            oleh()
        );
        // «Власне ім'я ПРІЗВИЩЕ» of the signature fields
        let s = PersonName::parse_text("Марина КОВАЛЬЧУК");
        assert_eq!((s.last.as_str(), s.first.as_str()), ("Ковальчук", "Марина"));
        assert_eq!(s.signatory().as_str(), "Марина КОВАЛЬЧУК");
        let d = PersonName::parse_text("Анна-Марія Д'ЯЧЕНКО-КОВАЛЬ");
        assert_eq!(d.last, "Д'яченко-Коваль");
        assert_eq!(d.signatory().as_str(), "Анна-Марія Д'ЯЧЕНКО-КОВАЛЬ");
        // Ambiguous capitals stay surname-first; an initial is not a surname.
        assert_eq!(PersonName::parse_text("ТЕСТОВА ОЛЕНА").last, "ТЕСТОВА");
        assert_eq!(PersonName::parse_text("Тестова Олена Т.").middle, "Т.");
        // More words: the rest is the patronymic (`split_full_name`).
        assert_eq!(
            PersonName::parse_text("Огли Мамед Алі огли").middle,
            "Алі огли"
        );
    }

    #[test]
    fn json_forms() {
        let v = serde_json::to_value(oleh()).unwrap();
        assert_eq!(
            v,
            json!({"lastName": "Бондаренко", "firstName": "Олег", "middleName": "Іванович",
                   "presentation": "Бондаренко Олег Іванович"})
        );
        assert_eq!(serde_json::from_value::<PersonName>(v).unwrap(), oleh());
        assert_eq!(
            serde_json::from_value::<PersonName>(json!("Бондаренко Олег Іванович")).unwrap(),
            oleh()
        );
        assert!(
            serde_json::from_value::<PersonName>(json!(null))
                .unwrap()
                .is_empty()
        );
        let err = PersonName::from_json(&json!({"surname": "Х"})).unwrap_err();
        assert_eq!(err.to_string(), "Невідома частина імені «surname»");
        assert!(PersonName::from_json(&json!(5)).is_err());

        #[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
        struct Card {
            #[serde(with = "as_text")]
            director: PersonName,
        }
        let c: Card =
            serde_json::from_value(json!({"director": "Бондаренко Олег Іванович"})).unwrap();
        assert_eq!(
            serde_json::to_value(&c).unwrap(),
            json!({"director": "Бондаренко Олег Іванович"})
        );
        assert_eq!(PARTS[1], ("firstName", "Власне ім'я"));
    }

    proptest! {
        /// A name written and read back, as an object or as its full line, is the same name (for
        /// names with one word per part, as the card keeps them).
        #[test]
        fn round_trip(
            last in "[А-ЯІЇЄҐ][а-яіїєґ]{1,10}",
            first in "[А-ЯІЇЄҐ][а-яіїєґ]{1,10}",
            middle in prop_oneof![Just(String::new()), "[А-ЯІЇЄҐ][а-яіїєґ]{1,10}"],
        ) {
            let n = PersonName::new(&last, &first, &middle);
            let json = serde_json::to_value(&n).unwrap();
            prop_assert_eq!(serde_json::from_value::<PersonName>(json).unwrap(), n.clone());
            prop_assert_eq!(PersonName::parse_text(&n.full()), n.clone());
            // The signature form reads back as the same own name and surname.
            let o = PersonName::parse_text(n.signatory().as_str());
            prop_assert_eq!((o.last.as_str(), o.first.as_str()), (n.last.as_str(), n.first.as_str()));
        }

        /// The signature of any name of words, in any case, reads back as itself: a stored
        /// [`SignatoryName`] is composed again when read, so `of` must be idempotent.
        #[test]
        fn a_signature_reads_back_as_itself(
            name in proptest::collection::vec("[А-ЯІЇЄҐа-яіїєґ]{2,9}", 0..5),
        ) {
            let once = SignatoryName::of(&name.join(" "));
            prop_assert_eq!(SignatoryName::of(once.as_str()), once);
        }
    }
}
