//! Metadata of a rule of the books: where the rule blocks ([`Gate`]), how ([`Outcome`]), its level,
//! the norm it comes from, when the norm is in force ([`DateRange`]), what it reads (for the index
//! of the commit check), the documents that carry its legal operations (`legal_paths`) and the Rust
//! tests where the violating operation is stopped (`tests`). The accounting scenarios that prove a
//! rule are not listed in the code: the knowledge base maps the code of the rule to them.
//!
//! A rule gets its metadata from [`Invariant::meta`]. The default is computed from the fields of
//! the rule (`code`, `label`, `norm`, `kind`), so a module that declares no metadata compiles and
//! gets these defaults: a document rule blocks every new violation with 1008 before the commit, and
//! `integrity.start` reports a state rule. A module declares the real metadata by overriding `meta`
//! or, for a declarative rule, with [`InvariantExt::declared`].

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::{Area, CheckCtx, Finding, Invariant, InvariantKind, RecorderData};
use crate::error::Result;
use kernel::Id;

/// Where a rule blocks: the earliest point at which a violation stops the accountant.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
    crate::CodeEnum,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Gate {
    /// Before the commit of every call (document rules for the touched recorders).
    #[value(code = "COMMIT")]
    Commit,
    /// The month or year closing (`WriteCtx::check_rules` from a closing step).
    #[value(code = "CLOSE")]
    Close,
    /// Approval of the statements or filing of a return (L4).
    #[value(code = "APPROVE")]
    Approve,
    /// Never blocks: only `integrity.start` and the runner of the accounting scenarios report it.
    #[value(code = "INTEGRITY")]
    Integrity,
}

impl Gate {
    /// Whether the gate stops an operation (every gate but [`Gate::Integrity`]).
    pub fn blocks(self) -> bool {
        self != Gate::Integrity
    }
}

/// How severe a violation is.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Outcome {
    /// A defect of the program, not of the data: 1008 «Операцію скасовано: порушено правило
    /// цілісності… повідомте про неї».
    Bug,
    /// The accountant can fix the data: 1001 with the field and the text.
    Business,
    /// A warning: a finding in `led_core_integrity_findings`, a warning of the closing.
    Warn,
    /// Information without an action.
    Info,
}

impl Outcome {
    pub fn code(self) -> &'static str {
        match self {
            Outcome::Bug => "BUG",
            Outcome::Business => "BUSINESS",
            Outcome::Warn => "WARN",
            Outcome::Info => "INFO",
        }
    }

    /// Whether a violation with this outcome stops the operation at the rule's gate.
    pub fn blocks(self) -> bool {
        matches!(self, Outcome::Bug | Outcome::Business)
    }

    pub fn parse(code: &str) -> Option<Outcome> {
        [
            Outcome::Bug,
            Outcome::Business,
            Outcome::Warn,
            Outcome::Info,
        ]
        .into_iter()
        .find(|o| o.code() == code)
    }
}

/// The level of a rule.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
    crate::CodeEnum,
)]
pub enum Level {
    /// The write mechanism: the authorizer, the period lock in the write API, the journal.
    #[value(code = "L0")]
    L0,
    /// Structural: every entry and movement as it is written.
    #[value(code = "L1")]
    L1,
    /// A document: before the commit, for the touched recorders.
    #[value(code = "L2")]
    L2,
    /// The state: balances at a moment (`integrity.start`, the closing).
    #[value(code = "L3")]
    L3,
    /// The reporting: the approval of the statements, the filing of declarations.
    #[value(code = "L4")]
    L4,
}

/// What one evaluation of a rule costs: the unit it is run for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Cost {
    /// The rows of one recorder.
    PerRecorder,
    /// One key of a register or an account.
    PerKey,
    /// The balances of an organization for a period.
    PerOrgPeriod,
}

/// A norm that a rule comes from, and the basis of a version of a norm of the legislation: a single
/// description of a reference to the law. It lives in the kernel because the trace of a calculation
/// carries the basis of the version it read ([`kernel::trace::Source::Norm`]).
pub use kernel::trace::Basis;

/// A range of dates, both ends inclusive; `None` is an open end.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema,
)]
pub struct DateRange {
    #[serde(default)]
    pub from: Option<NaiveDate>,
    #[serde(default)]
    pub to: Option<NaiveDate>,
}

impl DateRange {
    /// Always in force.
    pub const OPEN: DateRange = DateRange {
        from: None,
        to: None,
    };

    /// In force from `date`.
    pub fn from(date: NaiveDate) -> Self {
        DateRange {
            from: Some(date),
            to: None,
        }
    }

    /// In force up to `date` (inclusive).
    pub fn until(self, date: NaiveDate) -> Self {
        DateRange {
            to: Some(date),
            ..self
        }
    }

    pub fn contains(&self, date: NaiveDate) -> bool {
        self.from.is_none_or(|f| date >= f) && self.to.is_none_or(|t| date <= t)
    }

    pub fn is_open(&self) -> bool {
        self.from.is_none() && self.to.is_none()
    }
}

/// «Reads any account» in [`RuleMeta::accounts`]: the accounts of the rule come from the
/// accounting policy, so the index cannot narrow them.
pub const ANY_ACCOUNT: &str = "*";

/// The metadata of a rule of the books.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RuleMeta {
    /// `<module>.<rule>` (`snake_case`); the 8 rules of stage 1 keep their codes without a
    /// prefix.
    pub code: String,
    /// The name in Ukrainian.
    pub label: String,
    /// A document rule (one recorder) or a state rule (balances of an organization).
    pub kind: InvariantKind,
    /// The norm as the user sees it (`Violation::norm`).
    pub citation: String,
    /// The main norm.
    pub norm: Basis,
    /// More norms the rule rests on.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub more_norms: Vec<Basis>,
    /// The area: `entry`, `balance`, `mirror`, `document`, `closing`, `reporting`, `chart`
    /// (groups A–G of the catalogue) or the code of a module.
    pub area: String,
    pub level: Level,
    pub gate: Gate,
    pub outcome: Outcome,
    /// When the norm is in force: by the date of the document (L1, L2), the period (L3) or the
    /// reporting period (L4).
    pub legal_effective: DateRange,
    /// The version of the program that added the rule (in its current form); `None` if not given.
    pub since: Option<String>,
    /// The module that registered the rule (filled by the registry).
    pub owner: String,
    pub cost: Cost,
    /// Registers whose movements the rule reads (the index of the commit check).
    pub registers: Vec<String>,
    /// Account groups whose entries the rule reads (with sub-accounts); [`ANY_ACCOUNT`] means any
    /// account. With neither registers nor accounts, the rule runs for every recorder.
    pub accounts: Vec<String>,
    /// Document types that carry the legal operations on the accounts of the rule
    /// («операція → документ»).
    pub legal_paths: Vec<String>,
    /// The Rust tests where the operation that breaks the rule is stopped, as
    /// `<engine|modules|edition>/…/<file>.rs::<test>` from the root of the repository. They are for
    /// violations that the public API cannot produce (a defect of the program, [`Outcome::Bug`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<String>,
    /// The keys (`<area>/<name>`) of the accounting scenarios where the operation that breaks the
    /// rule is stopped. The scenarios are kept in a separate system outside this repository
    /// (`ENGINEERING.md`, «Тести — це специфікація»); its gate checks that every key here has a
    /// scenario.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub scenarios: Vec<String>,
    /// The codes of the norms the rule reads through the check ([`super::CheckCtx::norm`]):
    /// who reads a norm, and the reads a debug build of the check allows.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub norms: Vec<String>,
    /// The rule recalculates in a dry run (a calculator against its full recalculation, a
    /// closed month against a dry run of its closing, a document against a dry run of its
    /// repost): the light review of «Перевірка обліку» does not run it, the heavy one does.
    /// Only the constructors of the core set it; not part of `meta.invariants`.
    #[serde(skip)]
    #[schemars(skip)]
    pub(crate) recalculation: bool,
    /// The rule reads reporting made for a quarter or a year (the financial statements): the light
    /// review of «Перевірка обліку» runs it live only when its period ends a quarter or a year, and
    /// otherwise shows what was recorded for it (a monthly return is not such reporting). Not part
    /// of `meta.invariants`.
    #[serde(skip)]
    #[schemars(skip)]
    pub(crate) quarterly: bool,
}

impl RuleMeta {
    /// The metadata of a rule with the defaults for its kind: a document rule is L2, blocks before
    /// the commit with 1008 and runs for every recorder; a state rule is L3 and is reported by
    /// `integrity.start`.
    pub fn new(code: &str, label: &str, kind: InvariantKind) -> Self {
        let (area, level, gate, cost) = match kind {
            InvariantKind::Document => ("document", Level::L2, Gate::Commit, Cost::PerRecorder),
            InvariantKind::State => ("balance", Level::L3, Gate::Integrity, Cost::PerOrgPeriod),
        };
        RuleMeta {
            code: code.to_string(),
            label: label.to_string(),
            kind,
            citation: String::new(),
            norm: Basis::new("", ""),
            more_norms: Vec::new(),
            area: area.to_string(),
            level,
            gate,
            outcome: Outcome::Bug,
            legal_effective: DateRange::OPEN,
            since: None,
            owner: String::new(),
            cost,
            registers: Vec::new(),
            accounts: Vec::new(),
            legal_paths: Vec::new(),
            tests: Vec::new(),
            scenarios: Vec::new(),
            norms: Vec::new(),
            recalculation: false,
            quarterly: false,
        }
    }

    /// The norms the rule reads through the check ([`RuleMeta::norms`]): `KEY.code()` of each.
    pub fn reads_norms(mut self, codes: &[&str]) -> Self {
        for c in codes {
            if !self.norms.iter().any(|n| n == c) {
                self.norms.push((*c).to_string());
            }
        }
        self
    }

    /// The rule recalculates in a dry run ([`RuleMeta::recalculation`]).
    pub(crate) fn recalculating(mut self) -> Self {
        self.recalculation = true;
        self
    }

    /// The rule reads a reporting of a quarter or a year ([`RuleMeta::quarterly`]).
    pub fn quarterly(mut self) -> Self {
        self.quarterly = true;
        self
    }

    /// Whether the rule reads a reporting of a quarter or a year.
    pub fn is_quarterly(&self) -> bool {
        self.quarterly
    }

    /// Whether the rule recalculates in a dry run.
    pub fn is_recalculation(&self) -> bool {
        self.recalculation
    }

    /// The default metadata of a rule ([`Invariant::meta`]): [`RuleMeta::new`] with the norm
    /// text of the rule as the citation and as the act of an unverified norm without an
    /// article (a rule of the application declares its norm: `invariants_inventory.rs`).
    pub fn of(rule: &(impl Invariant + ?Sized)) -> Self {
        let citation = rule.norm().to_string();
        let mut meta = RuleMeta::new(rule.code(), rule.label(), rule.kind());
        meta.norm = Basis::new(&citation, "");
        meta.citation = citation;
        meta
    }

    /// The norm as the user sees it (replaces the citation taken from [`Invariant::norm`]).
    pub fn citation(mut self, text: &str) -> Self {
        self.citation = text.to_string();
        self
    }

    /// Replaces the main norm; the earlier one is dropped.
    pub fn norm(mut self, norm: Basis) -> Self {
        self.norm = norm;
        self
    }

    /// Adds a norm the rule rests on.
    pub fn also(mut self, norm: Basis) -> Self {
        self.more_norms.push(norm);
        self
    }

    pub fn area(mut self, area: &str) -> Self {
        self.area = area.to_string();
        self
    }

    pub fn level(mut self, level: Level) -> Self {
        self.level = level;
        self
    }

    pub fn gate(mut self, gate: Gate) -> Self {
        self.gate = gate;
        self
    }

    pub fn outcome(mut self, outcome: Outcome) -> Self {
        self.outcome = outcome;
        self
    }

    pub fn effective(mut self, range: DateRange) -> Self {
        self.legal_effective = range;
        self
    }

    pub fn since(mut self, version: &str) -> Self {
        self.since = Some(version.to_string());
        self
    }

    pub fn cost(mut self, cost: Cost) -> Self {
        self.cost = cost;
        self
    }

    /// The registers the rule reads (replaces the list).
    pub fn registers(mut self, registers: &[&str]) -> Self {
        self.registers = registers.iter().map(|r| r.to_string()).collect();
        self
    }

    /// Sets the account groups the rule reads (replaces the list); [`ANY_ACCOUNT`] means any
    /// account.
    pub fn accounts(mut self, accounts: &[&str]) -> Self {
        self.accounts = accounts.iter().map(|a| a.to_string()).collect();
        self
    }

    pub fn legal_paths(mut self, doc_types: &[&str]) -> Self {
        self.legal_paths = doc_types.iter().map(|d| d.to_string()).collect();
        self
    }

    /// A Rust test where the operation that breaks the rule is stopped
    /// (`engine/…/<file>.rs::<test>`, from the root of the program).
    pub fn violation_test(mut self, test: &str) -> Self {
        self.tests.push(test.to_string());
        self
    }

    /// An accounting scenario where the operation that breaks the rule is stopped, by its key
    /// ([`RuleMeta::scenarios`]).
    pub fn violation_scenario(mut self, key: &str) -> Self {
        self.scenarios.push(key.to_string());
        self
    }

    /// Whether the rule stops an operation somewhere (a blocking gate and outcome).
    pub fn blocks(&self) -> bool {
        self.gate.blocks() && self.outcome.blocks()
    }

    /// The rule's entry in a rule set stamp: `<code>@<since>`.
    pub fn stamp_entry(&self) -> String {
        // saturate: a rule without `since` stamps as `<code>@`; the stamp only compares rule sets
        format!("{}@{}", self.code, self.since.as_deref().unwrap_or(""))
    }

    /// The module of a dotted code (`vat.output_matches_ledger` → `vat`).
    pub fn code_module(&self) -> Option<&str> {
        self.code.split_once('.').map(|(m, _)| m)
    }
}

/// A rule with declared metadata: [`InvariantExt::declared`].
pub struct Declared<R> {
    rule: R,
    declare: fn(RuleMeta) -> RuleMeta,
}

impl<R: Invariant> Invariant for Declared<R> {
    fn code(&self) -> &str {
        self.rule.code()
    }
    fn label(&self) -> &str {
        self.rule.label()
    }
    fn norm(&self) -> &str {
        self.rule.norm()
    }
    fn kind(&self) -> InvariantKind {
        self.rule.kind()
    }
    fn meta(&self) -> RuleMeta {
        (self.declare)(self.rule.meta())
    }
    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        self.rule.check_document(ctx, doc, out)
    }
    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        self.rule.check_state(ctx, org, area, out)
    }
    fn write_time(&self) -> bool {
        self.rule.write_time()
    }
}

/// Declaring the metadata of a rule that does not override [`Invariant::meta`] (a
/// [`super::LedgerMatch`]): `engine.stock_matches_ledger().declared(|m| m.since("0.5.0") …)`.
pub trait InvariantExt: Invariant + Sized {
    /// The rule with its metadata changed by `declare` (applied to the rule's own metadata).
    fn declared(self, declare: fn(RuleMeta) -> RuleMeta) -> Declared<Self> {
        Declared {
            rule: self,
            declare,
        }
    }
}

impl<R: Invariant> InvariantExt for R {}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn a_date_range_includes_both_ends() {
        let r = DateRange::from(day(2024, 12, 1)).until(day(2025, 12, 31));
        assert!(!r.contains(day(2024, 11, 30)));
        assert!(r.contains(day(2024, 12, 1)));
        assert!(r.contains(day(2025, 12, 31)));
        assert!(!r.contains(day(2026, 1, 1)));
        assert!(DateRange::OPEN.contains(day(1990, 1, 1)));
        assert!(DateRange::OPEN.is_open() && !r.is_open());
    }

    #[test]
    fn defaults_follow_the_kind_and_serialize_in_upper_snake() {
        let d = RuleMeta::new("x", "Х", InvariantKind::Document);
        assert_eq!(
            (d.level, d.gate, d.outcome),
            (Level::L2, Gate::Commit, Outcome::Bug)
        );
        assert!(d.blocks());
        let s = RuleMeta::new("y", "У", InvariantKind::State);
        assert_eq!((s.level, s.gate), (Level::L3, Gate::Integrity));
        assert!(!s.blocks());
        let d = d
            .violation_test("engine/crates/x/tests/it/a.rs::b")
            .violation_scenario("trade/a-sale-off-its-totals");
        let v = serde_json::to_value(d).unwrap();
        assert_eq!(v["gate"], "COMMIT");
        assert_eq!(v["outcome"], "BUG");
        assert_eq!(v["level"], "L2");
        assert_eq!(v["cost"], "PER_RECORDER");
        assert_eq!(v["kind"], "DOCUMENT");
        assert_eq!(
            v["legalEffective"],
            serde_json::json!({"from": null, "to": null})
        );
        assert_eq!(v["tests"][0], "engine/crates/x/tests/it/a.rs::b");
        assert_eq!(v["scenarios"][0], "trade/a-sale-off-its-totals");
        assert_eq!(Gate::parse("CLOSE"), Some(Gate::Close));
        assert_eq!(Outcome::parse("WARN"), Some(Outcome::Warn));
    }
}
