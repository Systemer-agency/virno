//! Where an operand came from and why a branch was taken: plain data, no I/O.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use super::Value;
use crate::{Date, Id};

/// A document an operand was read from, as it was at the moment of the calculation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocRef {
    pub id: Id,
    #[serde(rename = "type")]
    pub doc_type: String,
    pub number: String,
    pub date: Date,
    /// The stored version that was read; `None` when the calculation does not know it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<i64>,
}

impl DocRef {
    pub fn new(id: Id, doc_type: impl Into<String>, number: impl Into<String>, date: Date) -> Self {
        DocRef {
            id,
            doc_type: doc_type.into(),
            number: number.into(),
            date,
            version: None,
        }
    }

    /// The stored version of the document that was read.
    pub fn version(mut self, version: i64) -> Self {
        self.version = Some(version);
        self
    }
}

/// The basis of a version of a norm of the legislation and the norm of a rule.
//
//
// The basis of a version of a legal norm, and a rule's reference to the law: the act that set it,
// the date the act was adopted, the article that states the value, the redaction it was checked
// against, the explanation of how the number was obtained and whether it was checked against the
// primary source. It is the only description of a reference to the law: `engine::integrity::Basis`
// is this type.
//
// An end of validity tied to an event («до припинення воєнного стану і ще дванадцять місяців») is
// not a date: the version has no «діє по», and [`Basis::note`] names the event; a release or the
// accountant sets the date when the event happens.
/// The date of the redaction of an act that a reference was checked against, `(year, month, day)`:
/// the arguments of [`Basis::verified`], kept in a constant that several rules share. It is a
/// citation, not a value of the law, so `cargo xtask check-deps` (`law-literals`) does not count a
/// constant of this type, just as it does not count the arguments of [`Basis::verified`].
pub type Redaction = (i32, u32, u32);

#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schema", schemars(transform = verified_optional))]
#[serde(rename_all = "camelCase")]
pub struct Basis {
    /// The act («Закон № 996-XIV»).
    pub act: String,
    /// The date the act was adopted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub act_date: Option<Date>,
    /// The article, part, point («ст. 9 ч. 3 абз. 2»).
    pub article: String,
    /// The redaction the reference was checked against.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redaction: Option<Date>,
    /// How the value was obtained, or the event its end is tied to.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// Checked against the primary source; `false` means marked **(unverified)**. Optional in
    /// responses: the open build leaves it out (`engine::platform::explain::CHECKED`).
    #[serde(default)]
    pub verified: bool,
}

/// The schema of [`Basis`] in responses: `verified` is not required because the open build leaves
/// it out (`engine::platform::explain::CHECKED`), although every stored basis has it.
#[cfg(feature = "schema")]
fn verified_optional(schema: &mut schemars::Schema) {
    if let Some(serde_json::Value::Array(required)) = schema.get_mut("required") {
        required.retain(|r| r != "verified");
    }
}

impl Basis {
    /// A reference not checked against the primary source yet.
    pub fn new(act: &str, article: &str) -> Self {
        Basis {
            act: act.to_string(),
            article: article.to_string(),
            ..Basis::default()
        }
    }

    /// A reference checked against the redaction `y-m-d` of the act.
    pub fn verified(act: &str, article: &str, y: i32, m: u32, d: u32) -> Self {
        Basis {
            act: act.to_string(),
            article: article.to_string(),
            redaction: Date::from_ymd_opt(y, m, d),
            verified: true,
            ..Basis::default()
        }
    }

    /// The basis written as one line of text (the reference of a version before its basis is
    /// split into fields): the whole text is the article.
    pub fn text(text: impl Into<String>) -> Self {
        Basis {
            article: text.into(),
            ..Basis::default()
        }
    }

    /// The date the act was adopted.
    pub fn adopted(mut self, date: Date) -> Self {
        self.act_date = Some(date);
        self
    }

    /// How the value was obtained, or the event an end of validity is tied to.
    pub fn note(mut self, note: impl Into<String>) -> Self {
        self.note = note.into();
        self
    }

    /// Whether the act and the article are given.
    pub fn is_given(&self) -> bool {
        !self.act.trim().is_empty() && !self.article.trim().is_empty()
    }

    /// Whether the basis is one line of text only ([`Basis::text`]): no act, no dates, no
    /// explanation, not checked. In a trace it is written as that text.
    pub fn is_text(&self) -> bool {
        self.act.is_empty()
            && self.act_date.is_none()
            && self.redaction.is_none()
            && self.note.is_empty()
            && !self.verified
    }

    /// Whether nothing is given.
    pub fn is_empty(&self) -> bool {
        self.is_text() && self.article.is_empty()
    }
}

/// The basis of a norm in a trace (`legalRef`): one line of text while the basis is only text (the
/// form of every trace stored before a basis was split into fields), otherwise the structure.
mod basis_in_trace {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::Basis;

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Wire {
        Text(String),
        Fields(Basis),
    }

    pub fn serialize<S: Serializer>(basis: &Option<Basis>, s: S) -> Result<S::Ok, S::Error> {
        match basis {
            Some(b) if b.is_text() => b.article.serialize(s),
            Some(b) => b.serialize(s),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Basis>, D::Error> {
        Ok(match Option::<Wire>::deserialize(d)? {
            None => None,
            Some(Wire::Text(t)) => Some(Basis::text(t)).filter(|b| !b.is_empty()),
            Some(Wire::Fields(b)) => Some(b),
        })
    }
}

/// Where an operand's value came from. In JSON it is an object tagged by `kind`
/// (`{"kind": "NORM", "code": "pdfo_rate", "validFrom": "2016-01-01", "legalRef": "…"}`); fields
/// that are `None` or empty are left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "SCREAMING_SNAKE_CASE",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Source {
    /// A legal norm: its code, the start of the version in force and the basis of that version
    /// ([`Basis`]; `legalRef` in JSON is its text while the basis is only text).
    Norm {
        code: String,
        valid_from: Date,
        #[serde(
            default,
            rename = "legalRef",
            with = "basis_in_trace",
            skip_serializing_if = "Option::is_none"
        )]
        basis: Option<Basis>,
    },
    /// An option of the accounting policy; `valid_from` is the start of the policy record (`None`
    /// means the option's default, with no record).
    Policy {
        section: String,
        option: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        valid_from: Option<Date>,
    },
    /// A field of the document being calculated; the path is the same as in `fieldStates`
    /// (`taxes/0/pdfoBase`).
    Field { path: String },
    /// Another document (an order, a sick leave); `path` is its field, if the operand is one.
    Document {
        id: Id,
        #[serde(rename = "type")]
        doc_type: String,
        number: String,
        date: Date,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
    },
    /// A catalog item (an employee's card) and its field.
    Catalog {
        #[serde(rename = "type")]
        catalog: String,
        id: Id,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        field: Option<String>,
    },
    /// Rows of a table part of the document being calculated: the table, what selects the
    /// rows and how many of them there are.
    Rows {
        table: String,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        filter: BTreeMap<String, String>,
        count: u32,
    },
    /// A register: what selects its records, the date the records are taken through and the
    /// documents that made them.
    Register {
        register: String,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        filter: BTreeMap<String, String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        through: Option<Date>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        documents: Vec<DocRef>,
    },
    /// A value from a table of the same trace.
    Table { table: String, column: String },
    /// The production calendar of an interval of dates.
    Calendar { from: Date, to: Date },
    /// A program setting: its code and the value it had, from which a search, a reminder or a
    /// warning took its window or horizon. Not a norm: a setting never changes an entry, a tax or a
    /// report.
    Setting { code: String, value: String },
    /// A number written in the text of a norm (100, 2/3, 12 months).
    Constant,
    /// A value given to the calculation by its caller or entered by the user.
    Input,
}

fn non_empty(text: impl Into<String>) -> Option<String> {
    Some(text.into()).filter(|t| !t.is_empty())
}

impl Source {
    /// A legal norm whose basis is one line of text; an empty `legal_ref` is left out.
    pub fn norm(code: impl Into<String>, valid_from: Date, legal_ref: impl Into<String>) -> Self {
        Source::norm_with(code, valid_from, Basis::text(legal_ref))
    }

    /// A norm of the legislation with the basis of the version read; an empty basis is left
    /// out.
    pub fn norm_with(code: impl Into<String>, valid_from: Date, basis: Basis) -> Self {
        Source::Norm {
            code: code.into(),
            valid_from,
            basis: Some(basis).filter(|b| !b.is_empty()),
        }
    }

    /// A setting of the program and the value read (`60`, `true`, `BY_TERM`).
    pub fn setting(code: impl Into<String>, value: impl Into<String>) -> Self {
        Source::Setting {
            code: code.into(),
            value: value.into(),
        }
    }

    /// An accounting policy option.
    pub fn policy(
        section: impl Into<String>,
        option: impl Into<String>,
        valid_from: Option<Date>,
    ) -> Self {
        Source::Policy {
            section: section.into(),
            option: option.into(),
            valid_from,
        }
    }

    /// A field of the document being calculated.
    pub fn field(path: impl Into<String>) -> Self {
        Source::Field { path: path.into() }
    }

    /// Another document as a whole.
    pub fn document(doc: DocRef) -> Self {
        Source::document_field(doc, "")
    }

    /// A field of another document; an empty `path` means the whole document.
    pub fn document_field(doc: DocRef, path: impl Into<String>) -> Self {
        Source::Document {
            id: doc.id,
            doc_type: doc.doc_type,
            number: doc.number,
            date: doc.date,
            version: doc.version,
            path: non_empty(path),
        }
    }

    /// A field of a catalog item; an empty `field` means the whole item.
    pub fn catalog(catalog: impl Into<String>, id: Id, field: impl Into<String>) -> Self {
        Source::Catalog {
            catalog: catalog.into(),
            id,
            field: non_empty(field),
        }
    }

    /// `count` rows of a table part of the document being calculated; [`Source::filter`] says what
    /// selects them.
    pub fn rows(table: impl Into<String>, count: usize) -> Self {
        Source::Rows {
            table: table.into(),
            filter: BTreeMap::new(),
            // saturate: a table part has far fewer than 2³² rows
            count: u32::try_from(count).unwrap_or(u32::MAX),
        }
    }

    /// Records of a register; narrowed by [`Source::filter`], [`Source::through`] and
    /// [`Source::documents`].
    pub fn register(register: impl Into<String>) -> Self {
        Source::Register {
            register: register.into(),
            filter: BTreeMap::new(),
            through: None,
            documents: Vec::new(),
        }
    }

    /// A value of a table of the same trace.
    pub fn table(table: impl Into<String>, column: impl Into<String>) -> Self {
        Source::Table {
            table: table.into(),
            column: column.into(),
        }
    }

    /// The production calendar from `from` through `to`.
    pub fn calendar(from: Date, to: Date) -> Self {
        Source::Calendar { from, to }
    }

    /// Adds a condition that selects the rows of [`Source::rows`] or the records of
    /// [`Source::register`] (`employee`, `actionPeriod`); other sources are returned unchanged.
    pub fn filter(mut self, key: impl Into<String>, value: impl fmt::Display) -> Self {
        if let Source::Rows { filter, .. } | Source::Register { filter, .. } = &mut self {
            filter.insert(key.into(), value.to_string());
        }
        self
    }

    /// The date the records of [`Source::register`] are taken through.
    pub fn through(mut self, date: Date) -> Self {
        if let Source::Register { through, .. } = &mut self {
            *through = Some(date);
        }
        self
    }

    /// The documents that made the records of [`Source::register`].
    pub fn documents(mut self, docs: impl IntoIterator<Item = DocRef>) -> Self {
        if let Source::Register { documents, .. } = &mut self {
            documents.extend(docs);
        }
        self
    }

    /// The `kind` of the source in JSON (`NORM`, `FIELD`, …).
    pub fn kind(&self) -> &'static str {
        match self {
            Source::Norm { .. } => "NORM",
            Source::Policy { .. } => "POLICY",
            Source::Field { .. } => "FIELD",
            Source::Document { .. } => "DOCUMENT",
            Source::Catalog { .. } => "CATALOG",
            Source::Rows { .. } => "ROWS",
            Source::Register { .. } => "REGISTER",
            Source::Table { .. } => "TABLE",
            Source::Calendar { .. } => "CALENDAR",
            Source::Setting { .. } => "SETTING",
            Source::Constant => "CONSTANT",
            Source::Input => "INPUT",
        }
    }

    /// Every `kind`, in the order of the JSON Schema.
    pub const KINDS: [&'static str; 12] = [
        "NORM", "POLICY", "FIELD", "DOCUMENT", "CATALOG", "ROWS", "REGISTER", "TABLE", "CALENDAR",
        "SETTING", "CONSTANT", "INPUT",
    ];
}

/// Why the calculation took a branch: a code declared by the rule (`UPPER_SNAKE_CASE`) and the
/// values that decided the branch. The reason's text, tone and norm belong to the rule registry,
/// not to the trace. In JSON it is
/// `{"code": "PSP_APPLIED", "params": {"income": {"unit": "MONEY", "value": "4500.00"}}}`, with the
/// parameters ordered by name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reason {
    pub(crate) code: Cow<'static, str>,
    pub(crate) params: BTreeMap<Cow<'static, str>, Value>,
}

impl Reason {
    pub fn new(code: &'static str) -> Self {
        Reason {
            code: Cow::Borrowed(code),
            params: BTreeMap::new(),
        }
    }

    /// Adds a value the branch was decided on (the income and the limit it was compared with).
    pub fn param(mut self, name: &'static str, value: impl Into<Value>) -> Self {
        self.params.insert(Cow::Borrowed(name), value.into());
        self
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    /// The parameters in the order of their names.
    pub fn params(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.params.iter().map(|(k, v)| (&**k, v))
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.params.get(name)
    }
}
