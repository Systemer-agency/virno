//! «Перевірка обліку»: one format of a remark for everything the program checks, the class of
//! «огляд» rules that never block, the thresholds with effective dates and the deadlines of the
//! «Потребує уваги» panel.
//!
//! * **A remark** ([`Remark`], `remark.rs`): what is wrong · why · how to fix it · where to go ·
//!   how important · by which date. Every source maps into it without losing a field (`sources/`
//!   holds the core's adapters; modules keep theirs in `src/review/`).
//! * **A review** ([`Review`]): a check a module registers with the verb `m.review(r)`. It only
//!   reads (every [`Review::run`] goes in a read-only window) and never blocks (no gate, no
//!   outcome; a module builds only a `WARNING` or an `INFO`, and an `ERROR` of a module is a gate
//!   rejection that the core evaluated, [`Refusal`]). Its declaration, [`ReviewMeta`], says what it
//!   looks for, the right of its source ([`Source`]), its thresholds and norms, when it applies,
//!   and how its identity and its mark behave (no default: [`Identity`], [`MarkRule`]).
//! * **A platform adapter** ([`ReviewAdapter`]): a check of a platform crate (`regforms`)
//!   registered with `CoreBuilder::review_adapter`: its remarks keep the severity and block of the
//!   source's diagnostics ([`Adapter`]). By its types, a module has neither a `CoreBuilder` nor an
//!   [`Adapter`], so it cannot issue its own `ERROR` or block.
//! * **A threshold** ([`Threshold`], `threshold.rs`): a number of professional judgement, with
//!   versions in a data file of the module (`m.thresholds`); a number of the law is a norm.
//! * **A deadline** ([`Deadline`], `deadline.rs`): «треба зробити до дати», from a source
//!   `m.deadlines(s)`; not a remark, no mark.
//! * **A signal** ([`SignalMeta`], `signal.rs`): a counter on the «Потребує уваги» panel of a
//!   section (the section's workplace): a counter of a module (`m.signals(s)`), a group of a
//!   source's deadlines (`m.deadline_signal(g)`) or the core's «Непроведені документи»; counted by
//!   `review.signal.list` in the read-only window.
//! * **The registry** ([`ReviewRegistry`], `pub(crate)`): a slot of the application. The commit,
//!   the closing, the approval and `integrity.start` iterate the rules of the books
//!   ([`crate::invariants::Registry`]) and never see it.
//! * **The run** (`run.rs`): one function for the light review, the heavy one, one remark and the
//!   panel: applicability, the read-only window, the identity, the permission filter (`filter.rs`)
//!   and the order (`order.rs`).

mod adapter;
mod ctx;
mod deadline;
pub(crate) mod filter;
mod identity;
mod kept;
mod order;
mod registry;
mod remark;
pub(crate) mod run;
pub(crate) mod signal;
pub(crate) mod signal_run;
pub(crate) mod sources;
mod threshold;

pub(crate) use adapter::AdapterReview;
pub use adapter::{Adapter, Refusal, ReviewAdapter};
pub use ctx::{ReviewCtx, ReviewScope};
pub use deadline::{
    Deadline, DeadlineAction, DeadlineId, DeadlineMeta, DeadlineSource, DeadlineStatus,
};
pub use identity::{amount_text, canonical_json};
pub(crate) use kept::memo_kinds;
pub(crate) use registry::{ReviewRegistry, deadline_entry, registry_entry};
pub use remark::{Remark, RemarkId, RemarkObject, RemarkObjectKind, Seen};
pub(crate) use signal::signals_of;
pub use signal::{
    DeadlineFilter, DeadlineSignal, SignalCost, SignalMeta, SignalScope, SignalSource, SignalSpan,
    SignalValue, UNPOSTED_DOCUMENTS,
};
pub(crate) use threshold::problems as threshold_problems;
pub use threshold::{
    Threshold, ThresholdBasis, ThresholdData, ThresholdDef, ThresholdUnit, ThresholdValue,
    ThresholdVersion,
};

pub(crate) use sources::rules::SINCE;
pub use sources::rules::ordinals;

/// Program setting: how many days ahead the «Потребує уваги» panel and the section counters show
/// deadlines, for every source alike: the tax calendar of a ФОП, the local taxes, the registration
/// of tax invoices, the reporting calendar of a legal entity. It is how the panel looks, not a
/// threshold of a check: 7 by default, from 1 to 60.
pub const ATTENTION_HORIZON_DAYS: crate::platform::settings::Setting<kernel::Days> =
    crate::platform::settings::Setting::days(
        crate::platform::settings::about(
            "review.attention_horizon_days",
            "Строки панелі, днів наперед",
            "За скільки днів до строку він з'являється на панелі «Потребує уваги» і в показниках розділів: 7 — строк сьогодні й у наступні сім днів. Однаково для всіх строків — податкового календаря ФОП, місцевих податків, реєстрації податкових накладних, календаря звітності. Прострочене показується завжди",
        ),
        7,
        crate::platform::settings::bounds(1, 60),
    );

/// The review settings ([`ATTENTION_HORIZON_DAYS`]).
pub(crate) const SETTING_DEFS: &[crate::platform::settings::SettingDef] =
    &[ATTENTION_HORIZON_DAYS.def()];

use chrono::NaiveDate;
use serde::Serialize;

use crate::error::Result;
use crate::platform::access::{AccessView, ObjectKind, Perm, PermCode, ProcAction};
use crate::platform::integrity::{Basis, Cost, DateRange};
use crate::platform::ledger::norms::NormDef;

/// A review of «Перевірка обліку».
#[engine_macros::scoped]
pub trait Review: Send + Sync {
    fn meta(&self) -> ReviewMeta;
    /// Finds the remarks of `scope`; only reads.
    fn run(&self, ctx: &ReviewCtx<'_>, scope: &ReviewScope, out: &mut Vec<Remark>) -> Result<()>;
}

/// Whether a remark stays the same one across periods (a debt) or there is one per period (the
/// payroll of a month). No default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "ReviewIdentity")]
pub enum Identity {
    AcrossPeriods,
    PerPeriod,
}

/// What happens to a «це нормально» mark when the data changes. No default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkRule {
    /// The mark holds while the size has not grown and the fact of the start is the same.
    Grows,
    /// The mark holds while the essence is the same: any change of the data brings the remark back.
    Same,
    /// The mark depends on dates only («до», the deadline), with its basis (D15).
    Dates { basis: &'static str },
}

impl MarkRule {
    /// `GROWS`, `SAME`, `DATES`.
    pub fn code(self) -> &'static str {
        match self {
            MarkRule::Grows => "GROWS",
            MarkRule::Same => "SAME",
            MarkRule::Dates { .. } => "DATES",
        }
    }
}

/// The right of a check's source: what the method or screen that the check adapts requires. It is
/// the same right, so a remark never shows what the source does not. It is an argument of
/// [`ReviewMeta::new`] with no default: a review without it does not compile. The core decides by
/// it, in one place ([`filter`]), whether to count a check and show a remark, a summary line or a
/// panel row; a remark has no right of its own (the source decides).
#[derive(Debug, Clone, Copy)]
pub struct Source(pub(crate) Subjects);

impl Source {
    /// Any of the markers `perms` (D05: they are in the catalog of the permissions): the right of
    /// the module's screen or method that the check reads.
    pub const fn any_of(perms: &'static [Perm]) -> Self {
        Source(Subjects::Perms(perms))
    }

    /// The right `<kind>:<object>:<action>` on the object of each remark (a form of the DPS by its
    /// code): the right to one object does not open another; the check is counted for a caller with
    /// the right to any object of the kind.
    pub const fn per_object(kind: &'static ObjectKind, action: &'static str) -> Self {
        Source(Subjects::Object(kind, action))
    }

    /// `special:audit`: the rules of the books, the repost, the reconciliation.
    pub(crate) const fn audit() -> Self {
        Source(Subjects::Audit)
    }

    /// `processor:<code>:<action>`: a processor of the core (the closing).
    pub(crate) const fn processor(code: &'static str, action: ProcAction) -> Self {
        Source(Subjects::Processor(code, action))
    }

    /// `report:<code>:RUN`: a report of the core (the reconciliation of the registers).
    pub(crate) const fn report(code: &'static str) -> Self {
        Source(Subjects::Report(code))
    }

    /// `document:<type>:READ` on each remark's document.
    pub(crate) const fn any_document() -> Self {
        Source(Subjects::AnyDocument)
    }
}

/// Who may see the remarks of a check at all: any of the permissions.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Subjects {
    Perms(&'static [Perm]),
    /// `special:audit`: the rules of the books, the repost.
    Audit,
    /// `processor:<code>:<action>`.
    Processor(&'static str, ProcAction),
    /// `report:<code>:RUN`.
    Report(&'static str),
    /// `<kind>:<object>:<action>` on the object of each remark (`regform:<форма>:VIEW`).
    Object(&'static ObjectKind, &'static str),
    /// `document:<type>:READ` of the document type of each remark.
    AnyDocument,
}

impl Subjects {
    /// Whether the caller has any of the permissions.
    pub(crate) fn visible(&self, view: &AccessView) -> bool {
        if view.is_all() {
            return true;
        }
        match self {
            Subjects::Perms(perms) => perms.iter().any(|p| view.can(*p)),
            Subjects::Audit | Subjects::Processor(..) | Subjects::Report(_) => {
                self.codes().iter().any(|c| view.can_code(c))
            }
            Subjects::Object(kind, action) => {
                let (prefix, suffix) = (format!("{}:", kind.code()), format!(":{action}"));
                view.perms()
                    .any(|p| p.as_str().starts_with(&prefix) && p.as_str().ends_with(&suffix))
            }
            Subjects::AnyDocument => view
                .perms()
                .any(|p| p.as_str().starts_with("document:") && p.as_str().ends_with(":READ")),
        }
    }

    /// The codes that every remark of the check requires; empty for a per-object right
    /// ([`Subjects::of_remark`]).
    pub(crate) fn codes(&self) -> Vec<PermCode> {
        match self {
            Subjects::Perms(perms) => perms.iter().map(|p| p.code()).collect(),
            Subjects::Audit => vec![Perm::special(&crate::platform::access::AUDIT).code()],
            Subjects::Processor(code, action) => vec![PermCode::processor(code, *action)],
            Subjects::Report(code) => vec![PermCode::report(code)],
            Subjects::Object(..) | Subjects::AnyDocument => Vec::new(),
        }
    }

    /// The right for one remark of the check: the check's, or that of the remark's object (its
    /// form, its document type); `None` for a per-object right when the remark has no object.
    pub(crate) fn of_remark(&self, object: Option<&RemarkObject>) -> Option<Vec<PermCode>> {
        match self {
            Subjects::Perms(_)
            | Subjects::Audit
            | Subjects::Processor(..)
            | Subjects::Report(_) => Some(self.codes()),
            Subjects::Object(kind, action) => object
                .and_then(|o| o.type_code.as_deref())
                .map(|code| vec![PermCode::object(kind, code, action)]),
            // The adapter of the warnings names the type of each document (the type is not in the
            // object of a remark).
            Subjects::AnyDocument => None,
        }
    }

    /// The codes as the catalog of the checks shows them (`regform:*:VIEW`).
    pub(crate) fn texts(&self) -> Vec<String> {
        match self {
            Subjects::Object(kind, action) => vec![format!("{}:*:{action}", kind.code())],
            Subjects::AnyDocument => vec!["document:*:READ".to_string()],
            Subjects::Perms(_)
            | Subjects::Audit
            | Subjects::Processor(..)
            | Subjects::Report(_) => self
                .codes()
                .iter()
                .map(|c| c.as_str().to_string())
                .collect(),
        }
    }

    /// The markers of a module (D05 checks they are in the catalog of the permissions).
    pub(crate) fn perms(&self) -> &'static [Perm] {
        match self {
            Subjects::Perms(p) => p,
            Subjects::Audit
            | Subjects::Processor(..)
            | Subjects::Report(_)
            | Subjects::Object(..)
            | Subjects::AnyDocument => &[],
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        match self {
            Subjects::Perms(p) => p.is_empty(),
            Subjects::Audit
            | Subjects::Processor(..)
            | Subjects::Report(_)
            | Subjects::Object(..)
            | Subjects::AnyDocument => false,
        }
    }
}

/// The declaration of a review. `identity` and `mark` are arguments of [`ReviewMeta::new`], so a
/// review without them does not compile.
#[derive(Debug, Clone)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent properties of a check of the review, each declared by its own attribute"
)]
pub struct ReviewMeta {
    /// `<space>.<name>` (D03), one namespace with the rules of the books (D02).
    pub code: String,
    /// «Давні борги».
    pub label: String,
    /// What it looks for, in the words of the accountant (D15: not the label again).
    pub looks_for: String,
    pub(crate) subjects: Subjects,
    pub thresholds: &'static [ThresholdDef],
    pub norms: &'static [NormDef],
    pub norm: Basis,
    pub more_norms: Vec<Basis>,
    /// The screen area («Розрахунки», «Склад»).
    pub area: String,
    /// The fixed bounds of the code, by the date `to` of the review.
    pub legal_effective: DateRange,
    /// A legal switch (a norm of the «перемикач» form): the check applies on `to` only if its
    /// version says so («без версії — ні»).
    pub in_force: Option<NormDef>,
    pub identity: Identity,
    pub mark: MarkRule,
    /// The program version of the check; changing it removes the marks.
    pub since: String,
    pub cost: Cost,
    /// In the default set of the screen.
    pub default_on: bool,
    /// Counted for the panel «Потребує уваги».
    pub on_panel: bool,
    /// Rust tests that produce the check's remark where no accounting scenario can
    /// (`<file>.rs::<test>`). The accounting scenarios of a check, with and without a remark, are
    /// not listed in the code: the knowledge base maps the code of the check to them.
    pub tests: Vec<String>,
    pub(crate) owner: String,
    /// Only the core: a check with a dry run, counted by the heavy method.
    pub(crate) recalculation: bool,
    /// Counted only when the caller names it (`regforms.controls`, `engine.document_warnings`).
    pub(crate) on_request: bool,
    /// Whether it is a platform source adapter (registered with
    /// [`crate::app::CoreBuilder::review_adapter`]): its remarks keep the severity and block of the
    /// source's diagnostics ([`Adapter`]). Only the registry sets it.
    pub(crate) adapter: bool,
    /// The same module's rule of the books whose fact this review shows
    /// ([`ReviewMeta::shows_rule`]), so that a caller who sees the review sees the fact in one
    /// place.
    pub(crate) shows: Option<String>,
}

impl ReviewMeta {
    /// A review `code` that looks for `looks_for`, with its identity, its mark rule and the right
    /// of its source ([`Source`]).
    pub fn new(
        code: &str,
        label: &str,
        looks_for: &str,
        identity: Identity,
        mark: MarkRule,
        source: Source,
    ) -> Self {
        ReviewMeta {
            code: code.to_string(),
            label: label.to_string(),
            looks_for: looks_for.to_string(),
            subjects: source.0,
            thresholds: &[],
            norms: &[],
            norm: Basis::new("", ""),
            more_norms: Vec::new(),
            area: String::new(),
            legal_effective: DateRange::OPEN,
            in_force: None,
            identity,
            mark,
            since: String::new(),
            cost: Cost::PerOrgPeriod,
            default_on: false,
            on_panel: false,
            tests: Vec::new(),
            owner: String::new(),
            recalculation: false,
            on_request: false,
            adapter: false,
            shows: None,
        }
    }

    /// The review shows the fact of `rule`, a rule of the books of its own module (the rule stays
    /// the only definition of the fact and the gate of the closing). In a call where this review
    /// ran and the caller sees it, the rule's remark through `engine.rules` is not given again, on
    /// screen or on the panel; a caller who does not see the review still sees the rule (so an
    /// entrepreneur's exceeded limit shows once). D15 checks the rule.
    pub fn shows_rule(mut self, rule: &str) -> Self {
        self.shows = Some(rule.to_string());
        self
    }

    pub(crate) fn recalculation(mut self) -> Self {
        self.recalculation = true;
        self
    }

    /// Counted only when the caller names it (an expensive check: the forms of the DPS, the
    /// warnings of every document of the period).
    pub fn on_request(mut self) -> Self {
        self.on_request = true;
        self.default_on = false;
        self
    }

    pub fn thresholds(mut self, thresholds: &'static [ThresholdDef]) -> Self {
        self.thresholds = thresholds;
        self
    }

    pub fn norms(mut self, norms: &'static [NormDef]) -> Self {
        self.norms = norms;
        self
    }

    pub fn norm(mut self, norm: Basis) -> Self {
        self.norm = norm;
        self
    }

    pub fn also(mut self, norm: Basis) -> Self {
        self.more_norms.push(norm);
        self
    }

    pub fn area(mut self, area: &str) -> Self {
        self.area = area.to_string();
        self
    }

    pub fn effective(mut self, range: DateRange) -> Self {
        self.legal_effective = range;
        self
    }

    pub fn in_force(mut self, switch: NormDef) -> Self {
        self.in_force = Some(switch);
        self
    }

    pub fn since(mut self, version: &str) -> Self {
        self.since = version.to_string();
        self
    }

    pub fn cost(mut self, cost: Cost) -> Self {
        self.cost = cost;
        self
    }

    pub fn default_on(mut self, on: bool) -> Self {
        self.default_on = on;
        self
    }

    pub fn on_panel(mut self, on: bool) -> Self {
        self.on_panel = on;
        self
    }

    /// A Rust test that produces a remark of the check (`<file>.rs::<test>`).
    pub fn violation_test(mut self, test: &str) -> Self {
        self.tests.push(test.to_string());
        self
    }

    /// The module that registered the review (set by the registry).
    pub fn owner(&self) -> &str {
        &self.owner
    }

    /// What happens to a «це нормально» mark when the data changes (the field `mark`; read under
    /// this name so that the readers of the marks of a checked call, `access::key_sites`, do not
    /// mistake it for one).
    pub fn mark_rule(&self) -> MarkRule {
        let ReviewMeta { mark, .. } = self;
        *mark
    }

    /// Whether the review is counted by the heavy method.
    pub fn is_recalculation(&self) -> bool {
        self.recalculation
    }

    /// The `subjects` codes as the check catalog shows them.
    pub fn subject_texts(&self) -> Vec<String> {
        self.subjects.texts()
    }

    /// Whether the fixed bounds of the code hold `date`.
    pub(crate) fn effective_on(&self, date: NaiveDate) -> bool {
        self.legal_effective.contains(date)
    }
}
