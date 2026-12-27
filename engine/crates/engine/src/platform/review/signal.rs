//! A signal on the «Потребує уваги» panel of a section (the section's workplace): the third kind of
//! source of «Перевірка обліку», besides deadlines and remarks, is **a counter**. It is neither a
//! remark nor a deadline: it is a number of what waits for work in the area («Непроведені документи
//! — 3», «ПН не зареєстровано — 2, найближчий строк 15.12.2026»), with its explanation and the
//! screen it leads to ([`Target`]).
//!
//! Three kinds share one registry ([`super::ReviewRegistry::signals`]) and one run
//! (`review.signal.list`, `run_signals`):
//!
//! * **a module counter**: [`SignalSource`], registered by its owner with the verb `m.signals(s)`;
//!   it counts with its own queries in the review's read-only window;
//! * **a deadline group**: [`DeadlineSignal`], registered by the owner of a deadline source with
//!   `m.deadline_signal(g)`: the core takes the deadlines of that one source by the same run as the
//!   panel (`run_deadlines`) and counts them (how many, the nearest, how many overdue, the amount);
//!   the right is on every deadline (`requires`);
//! * **the core signal «Непроведені документи»**: one for every section with journals: it counts
//!   the documents of the section's types in the caller's menu (only types with `READ`) that are
//!   not posted, not marked for deletion and belong to the working period. The core names no module
//!   code: it follows the menu.
//!
//! A signal never writes and never blocks. Its declaration says who sees it ([`SignalMeta`]: the
//! rights `subjects`, the profile `visible`), with the same filter for a section's list of signals
//! (`meta.sections`, `workspace.signals`) and for the counts.

use chrono::NaiveDate;
use kernel::{Amount, Id};
use serde::Serialize;

use super::ctx::ReviewCtx;
use super::deadline::Deadline;
use crate::error::Result;
use crate::platform::access::Perm;
use crate::platform::api::target::Target;
use crate::platform::closing::Severity;
use crate::platform::ledger::norms::NormDef;
use crate::platform::meta::sections::{SectionRef, Visibility};

/// When a signal is counted: `LIGHT` at every refresh of the page, `HEAVY` only when the page opens
/// and on the button (an expensive query).
// The variants have no doc comments: the schema of the API is a plain enumeration whose values the
// line above explains (the size budget of `api.module meta FULL`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema, crate::CodeEnum)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "SignalCost")]
pub enum SignalCost {
    // Counted at every refresh (also after a write of a document of the section).
    #[value(code = "LIGHT")]
    Light,
    // Counted on the opening of the page and by the button only (the closing of a year, a report of
    // settlements).
    #[value(code = "HEAVY")]
    Heavy,
}

/// What a signal looks at: `PERIOD` is the working period (a month), `TODAY` the business date.
// No doc comments on the variants, as `SignalCost`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "SignalSpan")]
pub enum SignalSpan {
    // The working period of the page (a month).
    Period,
    // The business date, regardless of the period (deadlines, debts).
    Today,
}

/// Where a signal is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Places {
    /// In these sections, at these places of their panels.
    Sections(Vec<(SectionRef, u32)>),
    /// At this position in every section that has a journal of documents in the caller's menu (the
    /// core signal «Непроведені документи»).
    Journals(u32),
}

/// The declaration of a signal.
#[derive(Debug, Clone)]
pub struct SignalMeta {
    /// `<space>.<name>` (D03), in the space of its module, like the other codes.
    pub code: String,
    /// What it counts, as the name of a tile: «Непроведені документи».
    pub label: String,
    /// What to do about it, as a line of the list «Що зробити» on the desktop: «Виплатити
    /// зарплату» (D16: every signal says it).
    pub task: String,
    /// What it counts, in one or two sentences, for «ⓘ» and Shift+F1 (D15: not the label again).
    pub explain: String,
    pub(crate) places: Places,
    pub(crate) subjects: super::Subjects,
    /// The condition over the profile of the organization (a payer of VAT, has employees…).
    pub visible: Option<Visibility>,
    pub cost: SignalCost,
    pub span: SignalSpan,
    /// The norms it reads (D05).
    pub norms: &'static [NormDef],
    pub(crate) owner: String,
    /// The extension point whose owner the signal needs in the build ([`SignalMeta::with_point`]):
    /// its `TypeId` and code.
    pub(crate) point: Option<(std::any::TypeId, &'static str)>,
}

impl crate::app::App {
    /// The signals of the panels «Потребує уваги» in the order of the registration, with their
    /// declarations (the tests of their accounting scenarios read them; D16 checks the rest in
    /// `build`).
    pub fn signal_metas(&self) -> Vec<&SignalMeta> {
        super::registry::ReviewRegistry::of(self)
            .signals
            .iter()
            .map(|e| &e.meta)
            .collect()
    }
}

impl SignalMeta {
    /// A signal `code` named `label` that counts what `explain` says, seen by any of `subjects`.
    pub fn new(code: &str, label: &str, explain: &str, subjects: &'static [Perm]) -> Self {
        SignalMeta {
            code: code.to_string(),
            label: label.to_string(),
            task: String::new(),
            explain: explain.to_string(),
            places: Places::Sections(Vec::new()),
            subjects: super::Subjects::Perms(subjects),
            visible: None,
            cost: SignalCost::Light,
            span: SignalSpan::Period,
            norms: &[],
            owner: String::new(),
            point: None,
        }
    }

    /// What to do about what it counts, with a verb first («Виплатити зарплату»): the desktop lists
    /// the signals of every section as tasks. `build` rejects a signal without it (D16).
    pub fn task(mut self, task: &str) -> Self {
        self.task = task.to_string();
        self
    }

    /// Counted only in a build that declares the point `P`: for a module signal that reads what the
    /// owner of a point the module gathers keeps (its journal, the rights of its screens), and
    /// names them among its subjects. Without the owner in the build, the signal is dropped with a
    /// D05 finding (a report), as a contribution to that point is (`settle_points`).
    pub fn with_point<P: ?Sized + crate::platform::app::Point>(mut self) -> Self {
        self.point = Some((std::any::TypeId::of::<P>(), P::NAME));
        self
    }

    /// Adds a place: the panel of the section `section` at `order` (a tax invoice is in «ПДВ» and
    /// in «Продаж»). Give a core section by its type ([`crate::sections::Section`]) and a module
    /// section by [`SectionRef::own`].
    pub fn place(mut self, section: impl Into<SectionRef>, order: u32) -> Self {
        if let Places::Sections(places) = &mut self.places {
            places.push((section.into(), order));
        }
        self
    }

    /// Places it in every section with a journal of documents (the core signal).
    pub(crate) fn in_every_journal_section(mut self, order: u32) -> Self {
        self.places = Places::Journals(order);
        self
    }

    /// Seen with the right to read any document type (the signal of the core).
    pub(crate) fn of_any_document(mut self) -> Self {
        self.subjects = super::Subjects::AnyDocument;
        self
    }

    pub fn visible(mut self, visible: Visibility) -> Self {
        self.visible = Some(visible);
        self
    }

    /// Counted on the opening of the page and by the button only.
    pub fn heavy(mut self) -> Self {
        self.cost = SignalCost::Heavy;
        self
    }

    /// Looks at today, not at the working period.
    pub fn today(mut self) -> Self {
        self.span = SignalSpan::Today;
        self
    }

    pub fn norms(mut self, norms: &'static [NormDef]) -> Self {
        self.norms = norms;
        self
    }

    /// The module that registered the signal.
    pub fn owner(&self) -> &str {
        &self.owner
    }

    /// The signal's order in the menu section `section`, if it has a place there; `has_journal`
    /// means the section has a journal of documents in the caller's menu.
    pub(crate) fn order_in(&self, section: &str, has_journal: bool) -> Option<u32> {
        match &self.places {
            Places::Sections(places) => places
                .iter()
                .find(|(s, _)| s.code() == section)
                .map(|(_, o)| *o),
            Places::Journals(order) => has_journal.then_some(*order),
        }
    }
}

/// What one signal counts for one organization. Kept as it is by a remembered read of a heavy
/// signal (`platform::verdict::memo`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SignalValue {
    pub count: u32,
    /// The amount of the counted items («на 184 560,00 грн»).
    pub amount: Option<Amount>,
    /// The currency of `amount` if it is not hryvnias.
    pub currency: Option<String>,
    /// The oldest (debts) or the nearest (deadlines) date.
    pub date: Option<NaiveDate>,
    /// How many of them are overdue.
    pub overdue: Option<u32>,
    /// The explanation in words («Реалізації товарів і послуг — 2, Повернення товарів від
    /// покупців — 1»).
    pub text: String,
    /// The tone: `ERROR` if overdue, `WARNING` within the horizon, `INFO` for the area's regular
    /// work.
    pub severity: Severity,
    /// The screen it leads to: the filtered journal, the report, the processor.
    pub target: Target,
}

impl SignalValue {
    /// `count` of what the signal counts, in the words `text`, leading to `target`.
    pub fn new(count: u32, text: impl Into<String>, severity: Severity, target: Target) -> Self {
        SignalValue {
            count,
            amount: None,
            currency: None,
            date: None,
            overdue: None,
            text: text.into(),
            severity,
            target,
        }
    }

    pub fn amount(mut self, amount: Amount) -> Self {
        self.amount = Some(amount);
        self
    }

    pub fn currency(mut self, currency: impl Into<String>) -> Self {
        self.currency = Some(currency.into());
        self
    }

    pub fn date(mut self, date: NaiveDate) -> Self {
        self.date = Some(date);
        self
    }

    pub fn overdue(mut self, overdue: u32) -> Self {
        self.overdue = Some(overdue);
        self
    }
}

/// What a counter looks at: an organization, a section, the working period (both ends inclusive)
/// and the business date.
#[derive(Debug, Clone)]
pub struct SignalScope {
    pub org: Id,
    /// The code of the page's section; `None` when the core counts its documents for every section
    /// together (the desktop).
    pub section: Option<String>,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub today: NaiveDate,
    /// The setting «Строки панелі, днів наперед» (`review.attention_horizon_days`).
    pub horizon_days: i64,
    /// The section's document types in the caller's menu (journals they may read that are shown for
    /// the profile).
    pub types: Vec<String>,
    /// The caller's permissions: a counter runs on behalf of «Система» (every permission), so a
    /// counter whose objects have rights of their own (`regform:<форма>:VIEW` of a submission) asks
    /// [`SignalScope::caller_can`]: the right to one form does not open another.
    pub(crate) caller: crate::platform::access::AccessView,
}

impl SignalScope {
    /// Whether the caller of `review.signal.list` has the permission `code`. The value of a signal
    /// that asks this depends on the caller, so a remembered read does not keep it
    /// (`memo::personal`).
    pub fn caller_can(&self, code: &crate::platform::access::PermCode) -> bool {
        crate::platform::verdict::memo::personal();
        self.caller.can_code(code)
    }
}

/// A counter of a module: registered with `m.signals(s)`.
#[engine_macros::scoped]
pub trait SignalSource: Send + Sync {
    fn meta(&self) -> SignalMeta;
    /// Counts in the database snapshot without writing (the review's read-only window).
    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue>;
}

/// Which deadlines of a source a group counts: all, or those that `filter` keeps.
pub type DeadlineFilter = fn(&Deadline) -> bool;

/// A group of one source's deadlines as a signal, registered by the owner of the source with
/// `m.deadline_signal(g)`. The core counts the source's deadlines that the «Потребує уваги» panel
/// shows the caller today (overdue ones and those within the horizon). They are the same lines, so
/// the number and the nearest date are those of `review.attention.list` on the same day. The rights
/// of the source decide who sees it.
#[derive(Clone)]
pub struct DeadlineSignal {
    pub(crate) meta: SignalMeta,
    /// The code of the deadline provider whose deadlines the signal counts.
    pub(crate) provider: String,
    pub(crate) target: Target,
    pub(crate) filter: Option<DeadlineFilter>,
}

impl DeadlineSignal {
    /// The deadlines of the source `source` as the signal `code`, leading to `target`.
    pub fn new(code: &str, label: &str, explain: &str, source: &str, target: Target) -> Self {
        let mut meta = SignalMeta::new(code, label, explain, &[]).today();
        // No separate rights: `build` takes them from the source.
        meta.subjects = super::Subjects::Perms(&[]);
        DeadlineSignal {
            meta,
            provider: source.to_string(),
            target,
            filter: None,
        }
    }

    /// What to do about the deadlines ([`SignalMeta::task`]).
    pub fn task(mut self, task: &str) -> Self {
        self.meta = self.meta.task(task);
        self
    }

    pub fn place(mut self, section: impl Into<SectionRef>, order: u32) -> Self {
        self.meta = self.meta.place(section, order);
        self
    }

    pub fn visible(mut self, visible: Visibility) -> Self {
        self.meta = self.meta.visible(visible);
        self
    }

    /// Counted on the opening of the page and by the button only: the source reads more than
    /// a light signal may (50 ms).
    pub fn heavy(mut self) -> Self {
        self.meta = self.meta.heavy();
        self
    }

    /// Only the deadlines `filter` keeps (a group of a calendar: the taxes, the reports).
    pub fn filter(mut self, filter: DeadlineFilter) -> Self {
        self.filter = Some(filter);
        self
    }

    /// Counted only in a build where the extension point `P` is declared
    /// ([`SignalMeta::with_point`]). For a module's group over the deadlines of what the owner of
    /// the point keeps (the reporting calendar of `regforms` on the panel of the statements
    /// module).
    pub fn with_point<P: ?Sized + crate::platform::app::Point>(mut self) -> Self {
        self.meta = self.meta.with_point::<P>();
        self
    }
}

/// The code of the core signal «Непроведені документи».
pub const UNPOSTED_DOCUMENTS: &str = "engine.unposted_documents";

/// The position of the core signal in every section with journals: first.
pub(crate) const UNPOSTED_ORDER: u32 = 10;

/// The declaration of the core signal «Непроведені документи».
pub(crate) fn unposted_meta() -> SignalMeta {
    SignalMeta::new(
        UNPOSTED_DOCUMENTS,
        "Непроведені документи",
        "Документи розділу, які ще не проведено, з датою в робочому періоді. Документи без проводок \
         (рахунки на оплату) і документи з позначкою на вилучення не враховано",
        &[],
    )
    .task("Провести документи")
    .of_any_document()
    .in_every_journal_section(UNPOSTED_ORDER)
}

/// How a registered signal counts.
#[derive(Clone)]
pub(crate) enum Counter {
    /// A counter of a module.
    Source(std::sync::Arc<dyn SignalSource>),
    /// The deadlines of one source ([`DeadlineSignal`]).
    Deadlines {
        source: String,
        target: Target,
        filter: Option<DeadlineFilter>,
    },
    /// «Непроведені документи» of the core.
    Unposted,
}

/// A registered signal with its declaration, the owner filled in. A group of deadlines has the
/// rights of its source, settled by `build`.
#[derive(Clone)]
pub(crate) struct SignalEntry {
    pub meta: SignalMeta,
    pub counter: Counter,
}

/// The entry of a counter the verb `m.signals` registers.
pub(crate) fn source_entry(
    source: std::sync::Arc<dyn SignalSource>,
    meta: SignalMeta,
) -> SignalEntry {
    SignalEntry {
        meta,
        counter: Counter::Source(source),
    }
}

/// The entry of a group of deadlines the verb `m.deadline_signal` registers.
pub(crate) fn deadline_entry(g: DeadlineSignal, owner: &str) -> SignalEntry {
    let DeadlineSignal {
        mut meta,
        provider: source,
        target,
        filter,
    } = g;
    meta.owner = owner.to_string();
    SignalEntry {
        meta,
        counter: Counter::Deadlines {
            source,
            target,
            filter,
        },
    }
}

/// The registry entry of the core signal «Непроведені документи».
pub(crate) fn unposted_entry() -> SignalEntry {
    let mut meta = unposted_meta();
    meta.owner = crate::platform::declare::ENGINE.to_string();
    SignalEntry {
        meta,
        counter: Counter::Unposted,
    }
}

/// The order of the signal `e` in the section `section` of the caller's menu for the profile
/// `profile`, or `None` if it is not shown: no place there, no right, the profile excludes it, or
/// the module does not apply to the organization.
pub(crate) fn order_for(
    app: &crate::app::App,
    profile: Option<&dyn crate::platform::meta::sections::ProfileFacts>,
    view: &crate::platform::access::AccessView,
    section: &crate::platform::meta::sections::MenuSection,
    e: &SignalEntry,
) -> Option<u32> {
    let has_journal = !crate::platform::meta::workspace::journal_types(app, section).is_empty();
    let order = e.meta.order_in(&section.code, has_journal)?;
    if !super::filter::sees_check(view, &e.meta.subjects) {
        return None;
    }
    if let Some(p) = profile
        && !app.applies(
            crate::platform::manifest::Applied::Module(&e.meta.owner),
            e.meta.visible.as_ref(),
            p,
        )
    {
        return None;
    }
    Some(order)
}

/// The signals of the section `section` in the caller's menu, in order (`workspace.signals`).
pub(crate) fn signals_of(
    app: &crate::app::App,
    profile: Option<&dyn crate::platform::meta::sections::ProfileFacts>,
    view: &crate::platform::access::AccessView,
    section: &crate::platform::meta::sections::MenuSection,
) -> Vec<crate::platform::meta::workspace::SignalInfo> {
    let registry = super::ReviewRegistry::of(app);
    let mut out: Vec<crate::platform::meta::workspace::SignalInfo> = registry
        .signals
        .iter()
        .filter_map(|e| {
            order_for(app, profile, view, section, e).map(|order| {
                crate::platform::meta::workspace::SignalInfo {
                    code: e.meta.code.clone(),
                    label: e.meta.label.clone(),
                    order,
                    cost: e.meta.cost,
                    scope: e.meta.span,
                    explain: e.meta.explain.clone(),
                }
            })
        })
        .collect();
    out.sort_by_key(|s| s.order);
    out
}
