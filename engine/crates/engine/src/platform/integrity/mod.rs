//! Invariants of the books: rules that must hold in every committed state of the database.
//!
//! Two kinds of rules:
//!
//! * **document invariants** ([`InvariantKind::Document`], level L2) hold for every recorder
//!   (document) separately, e.g. «the movements of the `settlements` register of a document equal
//!   its entries on 361/362/681 and 631/632/371». The engine checks them before every commit for
//!   the recorders whose movements or entries the transaction wrote, replaced or deleted
//!   ([`WriteCtx::check_invariants`]): in the RPC dispatcher, the seeders of `App::init` and the
//!   test harness. If every document keeps its movements consistent with its entries, the balances
//!   of the registers and of the accounts agree too.
//! * **state invariants** ([`InvariantKind::State`], L3) are about balances at a moment (accounts
//!   of income and expenses after the month closing, stock with zero quantity). They are checked by
//!   `integrity.start` (a full check of the database, or of an organization and period), after
//!   every accounting scenario and, for the rules of the closing gate, by a closing step
//!   ([`WriteCtx::check_rules`]).
//!
//! Every rule has metadata ([`RuleMeta`], [`Invariant::meta`]): where it blocks ([`Gate`]) and how
//! ([`Outcome`]), its norm, the dates the norm is in force, what it reads (the index of the commit
//! check, [`Registry`]), the documents of its legal operations and the Rust tests of its violation.
//! What the rule finds and does not block is kept in the table `led_core_integrity_findings`
//! ([`findings`]). The commit check is differential ([`commit`]): it blocks only a violation that
//! the transaction introduced or made worse.
//!
//! Modules register their rules with [`crate::AppBuilder::invariant`] (like closing steps). The
//! accounting core registers the rules of its shared registers
//! ([`crate::accounting::invariants::core_invariants`]). The method `meta.invariants` is the
//! catalogue of the registered rules.
//!
//! Закон № 996-XIV ст. 9 ч. 3 абз. 2: дані аналітичних рахунків тотожні оборотам і залишкам
//! синтетичного обліку на кінець останнього дня кожного місяця; Положення № 88, п. 1.3, 3.1; наказ
//! № 356, п. 7, 13 — відповідність регістрів записам.

use std::cell::RefCell;
use std::collections::HashMap;

use chrono::NaiveDate;
use kernel::{Decimal, Id};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::Result;
use crate::gl::StoredGlEntry;
use crate::platform::closing::Link;
use crate::platform::ledger::accounts::Chart;
use crate::platform::ledger::registers::StoredMovement;

mod acts;
mod close;
mod commit;
mod findings;
mod guarantees;
mod index;
mod ledger_match;
mod meta;
pub mod mirror;
mod month_end;
pub mod names;
mod norms;
mod period_lock;
mod profile;
mod recorder_memo;
mod rule_sets;
mod run;
pub mod templates;
mod unregistered_types;

pub use acts::{ACTS, ActUrl, act_url};
pub use close::RuleScope;
pub(crate) use commit::{Mark, TxIntegrity};
pub use findings::{FindingFilter, FindingRow, StoredFinding};
pub use guarantees::{
    DerivedMatchesFull, IncrementalEqualsFull, LedgerJournalIntact, MomentUnique, guarantee_rules,
};
pub use index::Registry;
pub use ledger_match::{
    ExtraAccounts, ForeignKey, LedgerGroup, LedgerMatch, Measure, MeasuredMatch,
};
pub use names::{DeclaredNames, DocPart, DocValueName, RegisterNames};
pub use norms::gap_finding;
// `mirror::From` (where a dimension comes from) stays in its module: a glob import of the
// framework must not shadow `std::convert::From`
pub use meta::{
    ANY_ACCOUNT, Basis, Cost, DateRange, Declared, Gate, InvariantExt, Level, Outcome, RuleMeta,
};
pub use mirror::{
    Allow, DeriveDim, EntryPolicy, KeyFilter, Mirror, MirrorGroup, MirrorResource, MirrorRule,
    Place, ResourceRule, RuleDecl, Side, SideCur, SideFields, SideInput, SideNotice, SideProblem,
    SideRules,
};
pub use period_lock::{
    GuardedOpening, PERIOD_LOCK_MOVEMENTS, PeriodKey, PeriodOpenGuard, PeriodOperation,
};
pub(crate) use period_lock::{LockedRow, PeriodGuardSlot, effective_lock};
pub use rule_sets::RuleSetStamp;
pub(crate) use run::integrity_text;
// The adapter of the rules of «Перевірка обліку» reads the evaluated findings themselves, not the
// violations trimmed for the API.
pub use run::{AreaCheck, check_area, check_area_full, check_recorders, check_recorders_where};
pub(crate) use run::{
    Evaluated, Titles, area_document_spans, check_area_documents, check_area_state,
    evaluate_recorder, evaluate_state, recorder_data,
};
pub use templates::{
    Absent, Aggregate, Allowed, BalanceSign, BasisRef, BookSide, Bound, BoundBreach, Bounded, By,
    Claim, Compare, CoverKey, CoverageByDeadline, Covers, Deadline, Demand, Demands, Direction,
    DocRecompute, DocTotalsMirror, Event, Excess, Factor, Filing, FormLine, FormSource, Formula,
    Judged, KeyRateBreach, KeyRateOf, Lifecycle, LineBreach, LineCheck, LineRelation, Moments,
    Moved, NormPresent, Offer, Parts, Permit, Presence, Rate, RateBreach, RateDate, RateKey,
    RateOf, RateTimesBase, RateTimesBaseByKey, Recomputed, Relation, ReportFrom, Share, SignBreach,
    SignMoment, Since, Span, State, Term, Through, Tolerance, Total, TotalsBreach, Uncovered,
    Unkeyed, Unstable, Window, recompute_document,
};

/// When a rule is checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum InvariantKind {
    /// For every recorder: before every commit (changed recorders) and in the full check.
    Document,
    /// Balances at a moment: in the full check and by a closing step.
    State,
}

/// What a full check looks at (`integrity.start {org?, dateFrom?, dateTo?}`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Area {
    /// One organization; `None` means every organization in the database.
    pub org: Option<Id>,
    /// Documents dated from (inclusive); closed months from this month.
    pub from: Option<NaiveDate>,
    /// Documents dated up to (inclusive); balances of the state rules at the end of this day.
    pub to: Option<NaiveDate>,
}

/// One finding of a rule: what is wrong, where, and the figures.
#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    /// The organization of the finding.
    pub org: Option<Id>,
    /// The recorder the finding is about (`None` for a balance of an organization).
    pub document: Option<Id>,
    /// Ukrainian text for the accountant and the developer.
    pub message: String,
    /// Machine-readable figures: the key, the amount of the register and of the ledger, and the
    /// difference.
    pub details: Value,
    /// What the finding is about within the recorder or the organization (the register key, the
    /// account): the differential commit check compares findings with the same key. `None` means
    /// `details.key`, or one key for the whole recorder.
    pub key: Option<Value>,
    /// The size of the discrepancy (≥ 0): a finding with the same key blocks only when the size
    /// grew. `None` means `|details.difference|`, or 0.
    pub magnitude: Option<kernel::Exact>,
    /// The date the finding is about (the document date, the end of the period): the rule applies
    /// if its norm is in force on it ([`RuleMeta::legal_effective`]). `None` means the document
    /// date for a document rule and the end of the area for a state rule.
    pub at: Option<NaiveDate>,
    /// The field of the document the accountant corrects ([`Outcome::Business`]: 1001).
    pub field: Option<String>,
    /// The cause, the fix, the object and the deadline as a closing diagnostic shows them
    /// (closing diagnostics that move into the registry keep them).
    pub cause: Option<String>,
    pub fix: Option<String>,
    pub link: Option<Link>,
    pub deadline: Option<NaiveDate>,
}

impl Finding {
    pub fn new(message: impl Into<String>) -> Self {
        Finding {
            org: None,
            document: None,
            message: message.into(),
            details: json!({}),
            key: None,
            magnitude: None,
            at: None,
            field: None,
            cause: None,
            fix: None,
            link: None,
            deadline: None,
        }
    }

    pub fn org(mut self, org: Id) -> Self {
        self.org = Some(org);
        self
    }

    pub fn document(mut self, id: Id) -> Self {
        self.document = Some(id);
        self
    }

    pub fn details(mut self, details: Value) -> Self {
        self.details = details;
        self
    }

    /// See [`Finding::key`].
    pub fn key(mut self, key: Value) -> Self {
        self.key = Some(key);
        self
    }

    /// See [`Finding::magnitude`].
    pub fn magnitude(mut self, magnitude: Decimal) -> Self {
        self.magnitude = Some(kernel::Exact::new(magnitude.abs()));
        self
    }

    /// See [`Finding::at`].
    pub fn at(mut self, date: NaiveDate) -> Self {
        self.at = Some(date);
        self
    }

    /// See [`Finding::field`].
    pub fn field(mut self, field: impl Into<String>) -> Self {
        self.field = Some(field.into());
        self
    }

    pub fn cause(mut self, cause: impl Into<String>) -> Self {
        self.cause = Some(cause.into());
        self
    }

    pub fn fix(mut self, fix: impl Into<String>) -> Self {
        self.fix = Some(fix.into());
        self
    }

    pub fn link(mut self, link: Link) -> Self {
        self.link = Some(link);
        self
    }

    /// The last day the finding is a warning (a legal deadline the accountant can still meet,
    /// `Diagnostic::until`).
    pub fn until(mut self, deadline: NaiveDate) -> Self {
        self.deadline = Some(deadline);
        self
    }

    /// The key the differential check and the table of findings use: [`Finding::key`],
    /// `details.key`, or `null`.
    pub fn effective_key(&self) -> Value {
        self.key
            .clone()
            .or_else(|| self.details.get("key").cloned())
            // saturate: documented: a finding with neither its own key nor `details.key` has the
            // key `null`
            .unwrap_or(Value::Null)
    }

    /// [`Finding::magnitude`], `|details.difference|`, or 0.
    pub fn effective_magnitude(&self) -> Decimal {
        if let Some(m) = self.magnitude {
            return m.decimal();
        }
        let difference = match self.details.get("difference") {
            // saturate: a `details.difference` that is not a number (a text difference) gives no magnitude; the magnitude only orders and compares findings
            Some(Value::String(s)) => s.parse::<Decimal>().ok(),
            // saturate: a `details.difference` that is not a number gives no magnitude; the magnitude only orders and compares findings
            Some(Value::Number(n)) => n.to_string().parse::<Decimal>().ok(),
            _ => None,
        };
        // saturate: documented: a finding without a magnitude nor a numeric `details.difference` has magnitude 0
        difference.map(|d| d.abs()).unwrap_or_default()
    }
}

/// A violation of a rule as the API returns it (`integrity.start`, error 1008).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Violation {
    /// Code of the rule (`engine.settlements_match_ledger`).
    pub code: String,
    /// Name of the rule in Ukrainian.
    pub label: String,
    /// The norm the rule comes from.
    pub norm: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub org: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document: Option<Id>,
    /// Title of the document («Реалізація товарів і послуг РН-000012 від 15.03.2026»).
    #[serde(rename = "document$", default, skip_serializing_if = "Option::is_none")]
    pub document_title: Option<String>,
    pub details: Value,
}

/// The movements and entries of one recorder, read once for all document rules.
#[derive(Debug, Clone)]
pub struct RecorderData {
    pub id: Id,
    pub org: Id,
    /// Document type code.
    pub doc_type: String,
    /// Document date.
    pub date: NaiveDate,
    /// GL entries of every source (primary, calculators, closing steps).
    pub entries: Vec<StoredGlEntry>,
    /// Register movements of every source.
    pub movements: Vec<StoredMovement>,
}

/// Shared state of one check: the chart (loaded once), display names, memos of the rules and
/// the rule set stamps of closed periods.
pub struct CheckCtx<'a> {
    pub read: ReadCtx<'a>,
    pub chart: Chart,
    names: RefCell<HashMap<String, String>>,
    /// Per-rule memo (e.g. resolved account groups), keyed by the rule code.
    memo: RefCell<HashMap<String, Value>>,
    /// The rule set stamps by (organization, `YYYY-MM`), read once per check.
    stamps: RefCell<HashMap<(Id, String), Option<RuleSetStamp>>>,
    /// Catalog items and documents named by subconto values, read once per check.
    refs: RefCell<HashMap<String, Option<ItemRef>>>,
    /// Keys of the work done once per check ([`CheckCtx::first_time`]).
    once: RefCell<std::collections::HashSet<String>>,
    /// Typed values shared by the rules of one check ([`CheckCtx::shared_typed`]).
    typed: RefCell<HashMap<String, std::rc::Rc<dyn std::any::Any>>>,
    /// Per-rule timings (`OBLIK_INTEGRITY_PROFILE`), printed when the check ends.
    profile: Option<profile::Profile>,
    /// The documents as they were before the write transaction whose commit this check judges
    /// ([`CheckCtx::document_judged`]). `None` if the check judges the database as it is.
    before: Option<std::rc::Rc<DocsBefore>>,
    /// The norms the rule being run read and the gaps it met ([`CheckCtx::norm`]).
    norm_reads: RefCell<norms::NormReads>,
}

/// The documents a write transaction changed, as they were before it first wrote each one (`None`
/// if the document did not exist). The commit keeps them for the rules that judge the documents
/// themselves ([`Invariant::judges_documents`]).
pub(crate) type DocsBefore = HashMap<Id, Option<crate::platform::document::Document>>;

/// What a subconto value refers to, as the rules of the entries see it
/// ([`CheckCtx::item_ref`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemRef {
    /// The item's catalog type; `None` if the value is a document.
    pub catalog: Option<String>,
    /// The organization of an item in a per-organization catalog.
    pub org: Option<Id>,
    /// The counterparty of a contract (`data.counterparty`).
    pub counterparty: Option<String>,
}

impl<'a> CheckCtx<'a> {
    pub fn new(read: ReadCtx<'a>) -> Result<Self> {
        Ok(CheckCtx {
            chart: read.chart()?,
            names: RefCell::new(HashMap::new()),
            read,
            memo: RefCell::new(HashMap::new()),
            stamps: RefCell::new(HashMap::new()),
            refs: RefCell::new(HashMap::new()),
            once: RefCell::new(std::collections::HashSet::new()),
            typed: RefCell::new(HashMap::new()),
            profile: profile::Profile::new(),
            before: None,
            norm_reads: RefCell::default(),
        })
    }

    /// A check of the state before a write transaction (the differential commit,
    /// `commit.rs`): the documents the transaction changed are read as they were before it
    /// ([`CheckCtx::document_judged`]).
    pub(crate) fn before_transaction(
        read: ReadCtx<'a>,
        docs: std::rc::Rc<DocsBefore>,
    ) -> Result<Self> {
        let mut check = CheckCtx::new(read)?;
        check.before = Some(docs);
        Ok(check)
    }

    /// Whether the document `id` is posted and not marked for deletion, in the state this check
    /// judges (like [`CheckCtx::document_judged`]). It reads cheaply, only the status and the mark,
    /// unless the check judges the state before a write transaction that changed the document.
    /// `None` if the document does not exist (then or now).
    pub fn document_posted(&self, id: &Id) -> Result<Option<bool>> {
        if let Some(before) = &self.before
            && let Some(doc) = before.get(id)
        {
            return Ok(doc.as_ref().map(|d| {
                d.status == crate::platform::document::DocStatus::Posted && !d.deletion_mark
            }));
        }
        let row: Option<(String, bool)> = rusqlite::OptionalExtension::optional(
            self.read
                .conn()
                .prepare_cached(
                    "SELECT status, deletion_mark FROM pri_core_documents WHERE id = ?1",
                )?
                .query_row([id], |r| Ok((r.get(0)?, r.get(1)?))),
        )?;
        Ok(row.map(|(status, deleted)| status == "POSTED" && !deleted))
    }

    /// The document `id` in the state this check judges: as it is, or as it was before the write
    /// transaction when the check judges the state before it (`None` if it did not exist). A rule
    /// that reads documents themselves, not only the rows of a recorder (Т6 `Covers`), reads them
    /// here, so the commit can compare the excess before and after.
    pub fn document_judged(&self, id: &Id) -> Result<Option<crate::platform::document::Document>> {
        if let Some(before) = &self.before
            && let Some(doc) = before.get(id)
        {
            return Ok(doc.clone());
        }
        self.read.document_opt(id)
    }

    /// The documents changed by the write transaction being judged, when the check judges the state
    /// before it; empty otherwise. A query of the current database misses those that were different
    /// before, so a rule adds these to what it found and reads each with
    /// [`CheckCtx::document_judged`].
    pub fn documents_changed(&self) -> Vec<Id> {
        match &self.before {
            Some(b) => b.keys().copied().collect(),
            None => Vec::new(),
        }
    }

    /// The catalog item or document that `id` names, read once per check; `None` if neither exists
    /// (or `id` is not an id).
    pub fn item_ref(&self, id: &str) -> Result<Option<ItemRef>> {
        // Reads the card by its id and its field `counterparty` (a contract, an account), with the
        // SQL text of the key generator (`store::card_value!`).
        const ITEM_REF: &str = concat!(
            "SELECT type, org_id, ",
            store::card_value!("counterparty"),
            " FROM pri_core_catalog_items WHERE id = ?1"
        );
        if let Some(r) = self.refs.borrow().get(id) {
            return Ok(r.clone());
        }
        let found = match Id::parse(id) {
            // saturate: documented: a text that is not an id names neither a catalog item nor a document
            Err(_) => None,
            Ok(parsed) => {
                let item: Option<ItemRef> = rusqlite::OptionalExtension::optional(
                    self.read
                        .conn()
                        .prepare_cached(ITEM_REF)?
                        .query_row([parsed], |r| {
                            Ok(ItemRef {
                                catalog: Some(r.get(0)?),
                                org: r.get(1)?,
                                counterparty: r.get(2)?,
                            })
                        }),
                )?;
                match item {
                    Some(i) => Some(i),
                    None => {
                        let doc: bool = self
                            .read
                            .conn()
                            .prepare_cached(
                                "SELECT EXISTS(SELECT 1 FROM pri_core_documents WHERE id = ?1)",
                            )?
                            .query_row([parsed], |r| r.get(0))?;
                        doc.then_some(ItemRef {
                            catalog: None,
                            org: None,
                            counterparty: None,
                        })
                    }
                }
            }
        };
        self.refs.borrow_mut().insert(id.to_string(), found.clone());
        Ok(found)
    }

    /// Whether `key` is seen for the first time in this check: a rule about the whole database (the
    /// audit chain, the parameters) runs for the first organization only.
    pub fn first_time(&self, key: &str) -> bool {
        self.once.borrow_mut().insert(key.to_string())
    }

    /// Display name of a catalog item or document id.
    pub fn name(&self, id: &str) -> String {
        if let Some(n) = self.names.borrow().get(id) {
            return n.clone();
        }
        let n = self.read.names().get(id);
        self.names.borrow_mut().insert(id.to_string(), n.clone());
        n
    }
}

/// A rule of the books. See the module documentation.
#[engine_macros::scoped]
pub trait Invariant: Send + Sync {
    /// `snake_case` code, unique in the application: `<module>.<rule>` for a new rule (the
    /// prefix is the module that registers it, `engine` for the core).
    fn code(&self) -> &str;
    /// Name in Ukrainian («Розрахунки з контрагентами відповідають проводкам»).
    fn label(&self) -> &str;
    /// The norm («Закон № 996-XIV ст. 9 ч. 3; Положення № 88 п. 3.1»).
    fn norm(&self) -> &str;
    fn kind(&self) -> InvariantKind;
    /// The rule's metadata. By default ([`RuleMeta::of`]) a document rule blocks every new
    /// violation before the commit with 1008, and a state rule is reported by `integrity.start`.
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
    }
    /// The metadata names that a rule declared as data refers to: the accounts, registers,
    /// resources, dimensions, parameters and document values of a template ([`names`]).
    /// `App::build` checks that they exist. A hand-written rule names nothing here.
    fn declared_names(&self) -> DeclaredNames {
        DeclaredNames::default()
    }
    /// Checks one recorder (document rules).
    fn check_document(
        &self,
        _ctx: &CheckCtx<'_>,
        _doc: &RecorderData,
        _out: &mut Vec<Finding>,
    ) -> Result<()> {
        Ok(())
    }
    /// Checks the balances of one organization (state rules).
    fn check_state(
        &self,
        _ctx: &CheckCtx<'_>,
        _org: &Id,
        _area: &Area,
        _out: &mut Vec<Finding>,
    ) -> Result<()> {
        Ok(())
    }
    /// Marks a rule that the platform write API checks itself, at the time of the write (levels L0,
    /// L1: the period lock of `insert_gl_entry`, the frozen attributes of `upsert_account`). The
    /// commit checks and `integrity.start` do not evaluate it; they list what the write API
    /// recorded for it (`WriteCtx::write_rule_violation`). The registry supplies its metadata,
    /// including the outcome the write API applies.
    fn write_time(&self) -> bool {
        false
    }
    /// Marks a document rule that judges the documents themselves, not only the rows of a recorder
    /// (Т6 `Covers`: the tables of a basis and of its consequences). It also runs on a recorder
    /// without rows (an unposted basis), and the commit keeps the documents as they were before the
    /// transaction so that the rule can evaluate the earlier state ([`CheckCtx::document_judged`]).
    fn judges_documents(&self) -> bool {
        false
    }
}

/// Description of a registered rule (catalogue, `integrity.start`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InvariantInfo {
    pub code: String,
    pub label: String,
    pub norm: String,
    pub kind: InvariantKind,
    pub module: String,
    /// The metadata of v2 ([`Invariant::meta`] with the owner filled by the registry).
    #[serde(skip)]
    pub meta: RuleMeta,
}

impl WriteCtx<'_> {
    /// The integrity state of this transaction (baselines of the touched recorders, primary
    /// writes), see `commit.rs`.
    pub(crate) fn integrity_state(&mut self) -> &mut TxIntegrity {
        &mut self.integrity
    }
}
