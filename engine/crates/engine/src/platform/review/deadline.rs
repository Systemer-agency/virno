//! A deadline («треба зробити до дати») is not a remark about the data. It has the same six facets
//! as a [`super::Remark`] but a different meaning, its own identity type ([`DeadlineId`], `dl_`)
//! and, by its type, no mark. A module gives its deadlines through a source ([`DeadlineSource`],
//! the verb `m.deadlines`); they are shown only on the «Потребує уваги» panel.

use chrono::NaiveDate;
use kernel::{Amount, Id};
use serde::Serialize;
use serde_json::{Value, json};

use super::ctx::ReviewCtx;
use super::remark::RemarkObject;
use crate::error::Result;
use crate::platform::access::{Perm, PermCode};
use crate::platform::api::target::Target;
use crate::platform::closing::{DiagnosticTable, Link, Severity};
use crate::platform::ledger::norms::NormDef;

/// The identity of a deadline: `dl_` and 26 characters. It is a separate type from
/// [`super::RemarkId`], so a deadline is never taken for a remark.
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
pub struct DeadlineId(pub(crate) String);

impl DeadlineId {
    pub const PREFIX: &'static str = "dl_";

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What to do by the date.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "ReviewDeadlineAction")]
pub enum DeadlineAction {
    /// Подати (a declaration, a report).
    File,
    /// Сплатити.
    Pay,
    /// Зареєструвати (a tax invoice in ЄРПН).
    Register,
    Other,
}

/// The state of an unmet deadline (a met one is not a deadline).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "ReviewDeadlineStatus")]
pub enum DeadlineStatus {
    Due,
    Overdue,
}

/// A deadline.
#[derive(Debug, Clone, PartialEq, Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ReviewDeadline")]
pub struct Deadline {
    pub(crate) id: DeadlineId,
    /// The code of the deadline provider (a module's calendar; `source` in JSON).
    #[serde(rename = "source")]
    pub(crate) provider: String,
    /// The kind of the obligation.
    pub(crate) code: String,
    pub(crate) label: String,
    pub(crate) owner: String,
    pub(crate) key: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) org: Option<Id>,
    /// The period of the obligation: `2026-11`, `2026-Q4`, `2026`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) period: Option<String>,
    pub(crate) action: DeadlineAction,
    /// What to do («Подати декларацію з ПДВ за листопад»).
    pub(crate) what: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) why: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) fix: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) object: Option<RemarkObject>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) link: Option<Link>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<crate::usecase::refs::Target>")]
    pub(crate) target: Option<Target>,
    pub(crate) due: NaiveDate,
    pub(crate) status: DeadlineStatus,
    /// Derived from `due` and the business date: `ERROR` if overdue, `WARNING` within the horizon,
    /// `INFO` later.
    pub(crate) severity: Severity,
    /// The date after which it can no longer be done (set by a norm).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) ends: Option<NaiveDate>,
    /// The amount to pay, the VAT of a tax invoice.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>")]
    pub(crate) amount: Option<Amount>,
    pub(crate) details: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) table: Option<DiagnosticTable>,
    #[serde(skip)]
    pub(crate) requires: Vec<PermCode>,
    /// Nothing is due yet (nothing accrued): an `INFO` until it is overdue.
    #[serde(skip)]
    pub(crate) pending: bool,
}

impl Deadline {
    /// A deadline of the kind `code`: do `what` by `due`.
    pub fn new(
        code: &str,
        action: DeadlineAction,
        what: impl Into<String>,
        due: NaiveDate,
    ) -> Self {
        Deadline {
            id: DeadlineId(String::new()),
            provider: String::new(),
            code: code.to_string(),
            label: String::new(),
            owner: String::new(),
            key: Value::Null,
            org: None,
            period: None,
            action,
            what: what.into(),
            why: None,
            fix: None,
            object: None,
            link: None,
            target: None,
            due,
            status: DeadlineStatus::Due,
            severity: Severity::Info,
            ends: None,
            amount: None,
            details: json!({}),
            table: None,
            requires: Vec::new(),
            pending: false,
        }
    }

    /// Marks that nothing is due yet (the source says so: nothing accrued before the date), so it
    /// stays `INFO` until overdue.
    pub fn pending(mut self) -> Self {
        self.pending = true;
        self
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// The subject of the obligation: a document, a tax and its period.
    pub fn key(mut self, key: Value) -> Self {
        self.key = key;
        self
    }

    pub fn period(mut self, period: impl Into<String>) -> Self {
        self.period = Some(period.into());
        self
    }

    pub fn why(mut self, why: impl Into<String>) -> Self {
        self.why = Some(why.into());
        self
    }

    pub fn fix(mut self, fix: impl Into<String>) -> Self {
        self.fix = Some(fix.into());
        self
    }

    pub fn object(mut self, object: RemarkObject) -> Self {
        self.object = Some(object);
        self
    }

    pub fn link(mut self, link: Link) -> Self {
        self.link = Some(link);
        self
    }

    /// Marks it overdue as the source reports (from its own reconciliation of the payments);
    /// otherwise the core decides it from `due` and the business date.
    pub fn overdue(mut self) -> Self {
        self.status = DeadlineStatus::Overdue;
        self
    }

    pub fn ends(mut self, ends: NaiveDate) -> Self {
        self.ends = Some(ends);
        self
    }

    pub fn amount(mut self, amount: Amount) -> Self {
        self.amount = Some(amount);
        self
    }

    pub fn details(mut self, details: Value) -> Self {
        self.details = details;
        self
    }

    pub fn table(mut self, table: DiagnosticTable) -> Self {
        self.table = Some(table);
        self
    }

    /// One more permission with which the deadline is seen (a marker only).
    pub fn requires(mut self, perm: Perm) -> Self {
        self.requires.push(perm.code());
        self
    }

    /// Adds one more permission, by its code, with which the deadline is seen: the right to the
    /// object of the deadline (`regform:<форма>:VIEW` for a line of the reporting calendar; the
    /// right to one form does not open another). The source's right is not added with it: the
    /// source's own right gates running the source, and this one gates each line.
    pub fn requires_code(mut self, code: PermCode) -> Self {
        self.requires.push(code);
        self
    }

    pub fn id(&self) -> &DeadlineId {
        &self.id
    }

    pub fn due(&self) -> NaiveDate {
        self.due
    }

    pub fn status(&self) -> DeadlineStatus {
        self.status
    }

    pub fn severity(&self) -> Severity {
        self.severity
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn source(&self) -> &str {
        &self.provider
    }

    /// The fields of the source (`details`): what the filter of a deadline group
    /// (`DeadlineSignal::filter`) may read besides the code, such as the state of a tax invoice in
    /// ЄРПН.
    pub fn fields(&self) -> &Value {
        &self.details
    }
}

/// What a source of deadlines declares.
#[derive(Debug, Clone)]
pub struct DeadlineMeta {
    pub code: String,
    pub label: String,
    /// Who may see its deadlines: any of the permissions (D05).
    pub(crate) subjects: super::Subjects,
    /// The norms it reads (D05).
    pub norms: &'static [NormDef],
    /// A switch of the law that turns the source on or off (a norm of the form «перемикач»).
    pub in_force: Option<NormDef>,
    pub(crate) owner: String,
}

impl DeadlineMeta {
    /// A source `code` seen by any of `subjects`.
    pub fn new(code: &str, label: &str, subjects: &'static [Perm]) -> Self {
        DeadlineMeta {
            code: code.to_string(),
            label: label.to_string(),
            subjects: super::Subjects::Perms(subjects),
            norms: &[],
            in_force: None,
            owner: String::new(),
        }
    }

    pub fn norms(mut self, norms: &'static [NormDef]) -> Self {
        self.norms = norms;
        self
    }

    pub fn in_force(mut self, switch: NormDef) -> Self {
        self.in_force = Some(switch);
        self
    }

    pub fn owner(&self) -> &str {
        &self.owner
    }
}

/// A module's source of deadlines: every unmet obligation whose `due` is within `from..=to`, and
/// every overdue one whose `ends` (if any) has not passed, regardless of `from`.
#[engine_macros::scoped]
pub trait DeadlineSource: Send + Sync {
    fn meta(&self) -> DeadlineMeta;
    fn list(
        &self,
        ctx: &ReviewCtx<'_>,
        org: &Id,
        from: NaiveDate,
        to: NaiveDate,
        out: &mut Vec<Deadline>,
    ) -> Result<()>;
}
