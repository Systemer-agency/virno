//! The single format of a remark of «Перевірка обліку»: what is wrong · why · how to fix it · where
//! to go · how important · by which date. Every source maps into it, and the modules' reviews build
//! it only with the constructors of this file, [`Remark::warning`] and [`Remark::info`]. A module
//! cannot set `ERROR`, `blocks`, the program defect flag, the owner, the identity or whether it may
//! be marked: the core sets those.

use chrono::NaiveDate;
use kernel::{Decimal, Id};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::platform::access::PermCode;
use crate::platform::api::target::Target;
use crate::platform::closing::{Diagnostic, DiagnosticTable, Link, Severity};
use crate::platform::integrity::Gate;

/// The identity of a remark: `rk_` and 26 base32 characters of the SHA-256 of the canonical JSON
/// `[org, check, code, key]`, the same for the same remark in any run.
#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(transparent)]
#[repr(transparent)]
pub struct RemarkId(pub(crate) String);

impl RemarkId {
    /// The prefix of the identity of a remark (a deadline has another one, `dl_`).
    pub const PREFIX: &'static str = "rk_";

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Parses a string of the form of a remark identity; `None` if it is not one (a deadline
    /// identity, any other text).
    pub fn parse(s: &str) -> Option<RemarkId> {
        super::identity::is_id(s, Self::PREFIX).then(|| RemarkId(s.to_string()))
    }
}

/// What a remark is about, with its name for the accountant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ReviewRemarkObject")]
pub struct RemarkObject {
    pub kind: RemarkObjectKind,
    /// The type of a document, the catalog of an item, the register of a key, the code of a form.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub type_code: Option<String>,
    /// The id of the document or item, or the code of an account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The name («Реалізація товарів і послуг РН-000012 від 15.03.2026», «Рахунок 361»).
    pub label: String,
}

/// The kind of a [`RemarkObject`].
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "ReviewRemarkObjectKind")]
pub enum RemarkObjectKind {
    Document,
    CatalogItem,
    Account,
    RegisterKey,
    /// A form of the reporting (a form of the DPS, a form of the financial statements).
    Form,
    Organization,
}

impl RemarkObject {
    /// A document with its title.
    pub fn document(id: Id, label: impl Into<String>) -> Self {
        RemarkObject {
            kind: RemarkObjectKind::Document,
            type_code: None,
            id: Some(id.to_string()),
            label: label.into(),
        }
    }

    /// An item of the catalog `catalog`, with its name.
    pub fn catalog_item(catalog: &str, id: Id, label: impl Into<String>) -> Self {
        RemarkObject {
            kind: RemarkObjectKind::CatalogItem,
            type_code: Some(catalog.to_string()),
            id: Some(id.to_string()),
            label: label.into(),
        }
    }

    /// A chart account, by its code.
    pub fn account(code: &str, label: impl Into<String>) -> Self {
        RemarkObject {
            kind: RemarkObjectKind::Account,
            type_code: None,
            id: Some(code.to_string()),
            label: label.into(),
        }
    }

    /// A key of the register `register` (the label names its dimensions).
    pub fn register_key(register: &str, label: impl Into<String>) -> Self {
        RemarkObject {
            kind: RemarkObjectKind::RegisterKey,
            type_code: Some(register.to_string()),
            id: None,
            label: label.into(),
        }
    }

    /// A reporting form, by its code.
    pub fn form(code: &str, label: impl Into<String>) -> Self {
        RemarkObject {
            kind: RemarkObjectKind::Form,
            type_code: Some(code.to_string()),
            id: None,
            label: label.into(),
        }
    }

    /// The organization itself.
    pub fn organization(id: Id, label: impl Into<String>) -> Self {
        RemarkObject {
            kind: RemarkObjectKind::Organization,
            type_code: None,
            id: Some(id.to_string()),
            label: label.into(),
        }
    }
}

/// When a commit or a closing recorded the finding first and last (`led_core_integrity_findings`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize, schemars::JsonSchema)]
#[schemars(rename = "ReviewSeen")]
pub struct Seen {
    pub first: String,
    pub last: String,
}

/// A remark. The fields are the core's; a review of a module builds one with
/// [`Remark::warning`] / [`Remark::info`] and the setters below.
#[derive(Debug, Clone, PartialEq, Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ReviewRemark")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent marks of a remark of the review (a defect of the program, overdue, markable, adapted)"
)]
pub struct Remark {
    /// The identity: the same remark has the same `id` in any run.
    pub(crate) id: RemarkId,
    /// The code of the registered check (an adapter or a review).
    pub(crate) check: String,
    /// The finer code: the rule, the code of a diagnostic or a control; for a review, `check`.
    pub(crate) code: String,
    pub(crate) label: String,
    /// The module that owns `code` (set by the registry).
    pub(crate) owner: String,
    /// The subject of the remark, as its key rule defines it.
    pub(crate) key: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) org: Option<Id>,
    /// The date the remark is about (of the document, the end of the month).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) at: Option<NaiveDate>,
    /// `YYYY-MM` of `at`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) period: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) object: Option<RemarkObject>,
    /// What is wrong (the text for the accountant).
    pub(crate) what: String,
    /// Why: the cause and the norm in words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) why: Option<String>,
    /// How to fix it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) fix: Option<String>,
    /// Where to go: a document, a report with its params, an item of a catalog.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) link: Option<Link>,
    /// The screen of the program (`Target`), from `link` or from the kind of the source.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<crate::usecase::refs::Target>")]
    pub(crate) target: Option<Target>,
    /// The field of the document (`goods[0].qty`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) field: Option<String>,
    /// The pointer (`/tables/goods/2/qty`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) pointer: Option<String>,
    pub(crate) severity: Severity,
    /// What it already blocks: `COMMIT`, `CLOSE`, `APPROVE`; absent if nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) blocks: Option<Gate>,
    /// A defect of the program rather than of the data («повідомте про неї»).
    pub(crate) program_defect: bool,
    /// By which date.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) deadline: Option<NaiveDate>,
    /// The deadline has passed (by the business date).
    pub(crate) overdue: bool,
    /// The size: a difference, an amount of a debt (≥ 0).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>")]
    pub(crate) magnitude: Option<kernel::Exact>,
    /// The source's machine-readable values, without loss.
    pub(crate) details: Value,
    /// The calculation row by row.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) table: Option<DiagnosticTable>,
    /// The norm in words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) norm: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) seen: Option<Seen>,
    /// The permissions that let this remark be seen (any of them); never empty; not included in the
    /// JSON.
    #[serde(skip)]
    pub(crate) requires: Vec<PermCode>,
    /// Whether it may be marked «це нормально».
    pub(crate) markable: bool,
    /// The essence facts that a review names; the core keeps them for the mark.
    #[serde(skip)]
    pub(crate) essence: Option<Value>,
    /// Built from a diagnostic of a source ([`Remark::from_diagnostic`]).
    #[serde(skip)]
    pub(crate) adapted: bool,
}

impl Remark {
    /// A remark of `severity` (the core's: a module has [`Remark::warning`] and [`Remark::info`]).
    pub(crate) fn of(severity: Severity, code: &str, what: impl Into<String>) -> Self {
        Remark {
            id: RemarkId(String::new()),
            check: String::new(),
            code: code.to_string(),
            label: String::new(),
            owner: String::new(),
            key: Value::Null,
            org: None,
            at: None,
            period: None,
            object: None,
            what: what.into(),
            why: None,
            fix: None,
            link: None,
            target: None,
            field: None,
            pointer: None,
            severity,
            blocks: None,
            program_defect: false,
            deadline: None,
            overdue: false,
            magnitude: None,
            details: json!({}),
            table: None,
            norm: None,
            seen: None,
            requires: Vec::new(),
            markable: false,
            essence: None,
            adapted: false,
        }
    }

    /// A warning of the review `code` (the review's own code).
    pub fn warning(code: &str, what: impl Into<String>) -> Self {
        Remark::of(Severity::Warning, code, what)
    }

    /// An info remark of the review `code`.
    pub fn info(code: &str, what: impl Into<String>) -> Self {
        Remark::of(Severity::Info, code, what)
    }

    /// The remark for a source diagnostic that already says how severe it is and what it blocks (a
    /// diagnostic of the financial statements, a control of a form), with the severity, code, text,
    /// cause, fix, link, deadline and table of the diagnostic; an `ERROR` blocks `blocks_on_error`
    /// (`Gate::Approve` for the approval). Core only: a platform adapter builds it with
    /// [`super::Adapter::diagnostic`].
    pub(crate) fn from_diagnostic(d: &Diagnostic, blocks_on_error: Option<Gate>) -> Self {
        let Diagnostic {
            severity,
            code,
            message,
            cause,
            fix,
            link,
            deadline,
            table,
        } = d;
        let blocks = match severity {
            Severity::Error => blocks_on_error,
            Severity::Warning | Severity::Info => None,
        };
        let mut r = Remark::of(*severity, code, message.clone())
            .maybe_why(cause.clone())
            .maybe_fix(fix.clone())
            .maybe_link(link.clone())
            .maybe_deadline(*deadline)
            .maybe_table(table.clone())
            .blocking(blocks)
            .essence(json!({"message": message, "table": table, "link": link}));
        r.adapted = true;
        r
    }

    /// The remark for a source problem that is not a diagnostic of the closing (a remark of a
    /// package of a form of the ДПС, whose own code is in its details), with the severity, the code
    /// and the text, as [`Remark::from_diagnostic`] would give for a diagnostic with nothing else;
    /// an `ERROR` blocks `blocks_on_error`. Core only: a platform adapter builds it with
    /// [`super::Adapter::problem`].
    pub(crate) fn of_problem(
        severity: Severity,
        code: &str,
        message: String,
        blocks_on_error: Option<Gate>,
    ) -> Self {
        let blocks = match severity {
            Severity::Error => blocks_on_error,
            Severity::Warning | Severity::Info => None,
        };
        let mut r = Remark::of(severity, code, message.clone())
            .blocking(blocks)
            .essence(json!({"message": message, "table": null, "link": null}));
        r.adapted = true;
        r
    }

    /// Why: the cause and the norm in words.
    pub fn why(mut self, why: impl Into<String>) -> Self {
        self.why = Some(why.into());
        self
    }

    /// How to fix it.
    pub fn fix(mut self, fix: impl Into<String>) -> Self {
        self.fix = Some(fix.into());
        self
    }

    /// Where to go.
    pub fn link(mut self, link: Link) -> Self {
        self.link = Some(link);
        self
    }

    /// What the remark is about.
    pub fn object(mut self, object: RemarkObject) -> Self {
        self.object = Some(object);
        self
    }

    /// The subject (a document, an item, an employee, a contract or an account) as identifiers,
    /// never as text.
    pub fn key(mut self, key: Value) -> Self {
        self.key = key;
        self
    }

    /// The size (its absolute value).
    pub fn magnitude(mut self, magnitude: Decimal) -> Self {
        self.magnitude = Some(kernel::Exact::new(magnitude.abs()));
        self
    }

    /// The date the remark is about.
    pub fn at(mut self, date: NaiveDate) -> Self {
        self.at = Some(date);
        self
    }

    /// The last day the remark is a warning; after it, it is an overdue error, which still blocks
    /// nothing.
    pub fn until(mut self, deadline: NaiveDate) -> Self {
        self.deadline = Some(deadline);
        self
    }

    /// The calculation row by row.
    pub fn table(mut self, table: DiagnosticTable) -> Self {
        self.table = Some(table);
        self
    }

    /// The machine-readable values.
    pub fn details(mut self, details: Value) -> Self {
        self.details = details;
        self
    }

    /// The facts that make this remark this one, with the fact of its start (the date of the first
    /// unpaid document of a debt, the document date).
    pub fn essence(mut self, facts: Value) -> Self {
        self.essence = Some(facts);
        self
    }

    /// The document field.
    pub fn field(mut self, field: impl Into<String>) -> Self {
        self.field = Some(field.into());
        self
    }

    /// The pointer into the document.
    pub fn pointer(mut self, pointer: impl Into<String>) -> Self {
        self.pointer = Some(pointer.into());
        self
    }

    /// The norm in words.
    pub fn norm(mut self, norm: impl Into<String>) -> Self {
        self.norm = Some(norm.into());
        self
    }

    // --- the core's ---

    pub(crate) fn label_as(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    pub(crate) fn org_of(mut self, org: Option<Id>) -> Self {
        self.org = org;
        self
    }

    pub(crate) fn blocking(mut self, gate: Option<Gate>) -> Self {
        self.blocks = gate.filter(|g| g.blocks());
        self
    }

    pub(crate) fn defect(mut self, defect: bool) -> Self {
        self.program_defect = defect;
        self
    }

    pub(crate) fn seen_at(mut self, seen: Option<Seen>) -> Self {
        self.seen = seen;
        self
    }

    /// The screen to go to when the source's link does not name it (a reporting form for its
    /// period, the screen of the statements package).
    pub fn target(self, target: Target) -> Self {
        self.target_of(target)
    }

    pub(crate) fn requires_code(mut self, code: PermCode) -> Self {
        if !self.requires.contains(&code) {
            self.requires.push(code);
        }
        self
    }

    pub(crate) fn target_of(mut self, target: Target) -> Self {
        self.target = Some(target);
        self
    }

    pub(crate) fn maybe_why(mut self, why: Option<String>) -> Self {
        self.why = why;
        self
    }

    pub(crate) fn maybe_fix(mut self, fix: Option<String>) -> Self {
        self.fix = fix;
        self
    }

    pub(crate) fn maybe_link(mut self, link: Option<Link>) -> Self {
        self.link = link;
        self
    }

    pub(crate) fn maybe_deadline(mut self, deadline: Option<NaiveDate>) -> Self {
        self.deadline = deadline;
        self
    }

    pub(crate) fn maybe_field(mut self, field: Option<String>) -> Self {
        self.field = field;
        self
    }

    pub(crate) fn maybe_table(mut self, table: Option<DiagnosticTable>) -> Self {
        self.table = table;
        self
    }

    pub(crate) fn maybe_object(mut self, object: Option<RemarkObject>) -> Self {
        self.object = object;
        self
    }

    pub(crate) fn maybe_at(mut self, at: Option<NaiveDate>) -> Self {
        self.at = at;
        self
    }

    // --- reading (the methods, the runner of the cases, the tests) ---

    pub fn id(&self) -> &RemarkId {
        &self.id
    }

    pub fn check(&self) -> &str {
        &self.check
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn severity(&self) -> Severity {
        self.severity
    }

    pub fn blocks(&self) -> Option<Gate> {
        self.blocks
    }

    pub fn markable(&self) -> bool {
        self.markable
    }

    pub fn key_value(&self) -> &Value {
        &self.key
    }

    pub fn what(&self) -> &str {
        &self.what
    }

    pub fn details_value(&self) -> &Value {
        &self.details
    }

    pub fn deadline(&self) -> Option<NaiveDate> {
        self.deadline
    }

    pub fn overdue(&self) -> bool {
        self.overdue
    }

    pub fn requires_codes(&self) -> &[PermCode] {
        &self.requires
    }
}

/// A source's details with more fields added: an object stays an object (its keys first), and any
/// other value goes under `value`.
pub(crate) fn details_with(details: &Value, more: &[(&str, Value)]) -> Value {
    let mut map = match details {
        Value::Object(m) => m.clone(),
        Value::Null => Map::new(),
        Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            let mut m = Map::new();
            m.insert("value".to_string(), details.clone());
            m
        }
    };
    for (k, v) in more {
        map.insert((*k).to_string(), v.clone());
    }
    Value::Object(map)
}
