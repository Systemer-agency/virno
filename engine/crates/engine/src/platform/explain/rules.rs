//! The registry of calculation rules holds what a trace does not carry and the API adds when it is
//! read: the rule's name, its norms ([`Basis`], the same as the rules of the books), the operands
//! and reasons it declares, the legal norms and policy options it reads, the rules of the books
//! that share its norm and the addresses it explains on each document type. Why the rule is what it
//! is (the basis of the decision, the register of decisions) and the accounting scenarios that
//! prove the rule are not part of the code. The knowledge base keeps them (the proof map keyed by
//! rule code), and the explanations of another edition show the basis.
//!
//! A module registers a rule next to its document types:
//!
//! ```
//! use engine::explain::{CalcRule, CalcRules, Tone};
//! use engine::Basis;
//! use kernel::trace::Unit;
//! # fn register(m: &mut engine::app::ModuleBuilder<'_>) {
//! m.contribute::<CalcRules>(
//!     CalcRule::new("payroll.pdfo", "Податок на доходи фізичних осіб із зарплати")
//!         .norm(Basis::verified("ПКУ", "п. 167.1", 2026, 11, 1))
//!         .operand("income", "Дохід для ПДФО за місяць", Unit::Money)
//!         .operand("rate", "Ставка ПДФО", Unit::Rate)
//!         .reason("PSP_INCOME_OVER_LIMIT", Tone::Info, "Пільгу не застосовано: дохід {income} перевищує граничний {limit}")
//!         .reads_norm("pdfo_rate")
//!         .subject("payroll_accrual", "field:taxes/*/pdfo"),
//! );
//! # }
//! ```
//!
//! `AppBuilder::build` checks the registrations (a build step that reads the contributions to
//! [`CalcRules`]): the code is `<module>.<rule>` of the registering module (or uses a rule prefix
//! of its manifest) and is not repeated, operand and reason codes are unique, the parameters are
//! declared, the policy options and rules of the books exist, and so do the document types and
//! fields in the addresses. The norms are judged by the inventory ([`super::inventory`]), as the
//! rules of the books are.

use chrono::NaiveDate;
use serde::{Serialize, Serializer};

use crate::app::{App, AppBuilder};
use crate::platform::integrity::{Basis, DateRange};

use super::subject::{SubjectKind, SubjectPattern};

/// What the platform does with a defect of an explanation: a trace of the recalculation that
/// does not agree with the document, an unknown rule, a trace that cannot be stored.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ExplainPolicy {
    /// The trace is not stored and the save goes on; the defect is reported under the rule of the
    /// books [`super::EXPLANATION_RULE`] (a finding when the rule is registered with a non-blocking
    /// outcome) and logged. The `ledgerd` build uses this.
    #[default]
    Record,
    /// The save fails with an internal error naming the defect: the tests and the runner of
    /// the cases.
    Fail,
}

/// The tone of a reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, crate::CodeEnum)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Tone {
    #[value(code = "INFO")]
    Info,
    /// A limit was applied (a minimum, a maximum, a cap).
    #[value(code = "LIMIT")]
    Limit,
    #[value(code = "WARNING")]
    Warning,
}

/// What the norm of a rule is about when it names a code ([`RuleNorm::of`]): an operand or a
/// reason of the rule (`ofKind` of the API).
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
pub enum NormOfKind {
    #[value(code = "OPERAND")]
    Operand,
    #[value(code = "REASON")]
    Reason,
}

/// A norm of a rule: the reference, the dates it is in force and the code of the reason or operand
/// it is about (`None` for the whole rule).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleNorm {
    #[serde(flatten)]
    pub norm: Basis,
    #[serde(skip_serializing_if = "DateRange::is_open")]
    pub effective: DateRange,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub of: Option<String>,
}

/// An operand a rule declares: its code in the trace, its name, its unit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OperandDef {
    pub code: String,
    pub label: String,
    pub unit: kernel::trace::Unit,
}

/// A reason that a rule declares: its code in the trace (`UPPER_SNAKE`), the template of its text
/// (`{param}` is a parameter of the reason), its tone and the norm of the branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReasonDef {
    pub code: String,
    pub label: String,
    pub tone: Tone,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub norm: Option<Basis>,
}

/// A table a rule puts in its traces (`TraceTable`): its name and the names of its columns for
/// the explanation the API returns (the trace keeps only the codes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TableDef {
    pub code: String,
    pub label: String,
    /// `(key, label)` of the columns.
    #[serde(serialize_with = "column_pairs")]
    pub columns: Vec<(String, String)>,
    /// `(value, label)` pairs for the codes a text cell holds that are not reasons of the rule
    /// (`MONTHS`, a bonus counted by the months). A cell with reason codes is named by the reasons
    /// ([`CalcRule::reason`]).
    #[serde(serialize_with = "value_pairs", skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<(String, String)>,
}

fn value_pairs<S: Serializer>(v: &[(String, String)], s: S) -> Result<S::Ok, S::Error> {
    let list: Vec<serde_json::Value> = v
        .iter()
        .map(|(value, label)| serde_json::json!({"value": value, "label": label}))
        .collect();
    serde::Serialize::serialize(&list, s)
}

fn column_pairs<S: Serializer>(v: &[(String, String)], s: S) -> Result<S::Ok, S::Error> {
    let list: Vec<serde_json::Value> = v
        .iter()
        .map(|(key, label)| serde_json::json!({"key": key, "label": label}))
        .collect();
    serde::Serialize::serialize(&list, s)
}

impl TableDef {
    /// The name of a column, or `None` if it is not declared.
    pub fn column(&self, key: &str) -> Option<&str> {
        self.columns
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, l)| l.as_str())
    }

    /// The name of a code that a text cell holds, or `None` if it is not declared.
    pub fn value(&self, value: &str) -> Option<&str> {
        self.values
            .iter()
            .find(|(v, _)| v == value)
            .map(|(_, l)| l.as_str())
    }
}

/// An address pattern a rule explains on a document type (`field:taxes/*/pdfo`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleSubject {
    pub doc_type: String,
    pub pattern: String,
}

impl RuleSubject {
    /// The parsed pattern (checked by `AppBuilder::build`).
    pub fn parsed(&self) -> Option<SubjectPattern> {
        // saturate: a pattern is checked by AppBuilder::build: a parsed one always parses here
        SubjectPattern::parse(&self.pattern).ok()
    }
}

fn some_pair<S: Serializer>(v: &Option<(String, String)>, s: S) -> Result<S::Ok, S::Error> {
    match v {
        Some((page, anchor)) => {
            serde::Serialize::serialize(&serde_json::json!({"page": page, "anchor": anchor}), s)
        }
        None => s.serialize_none(),
    }
}

/// A calculation rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalcRule {
    /// `<module>.<rule>`, `snake_case`.
    pub code: String,
    pub label: String,
    pub norms: Vec<RuleNorm>,
    pub operands: Vec<OperandDef>,
    pub reasons: Vec<ReasonDef>,
    /// The tables of its traces, with the names of their columns.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tables: Vec<TableDef>,
    /// Codes of the legislative norms the rule reads (`params` on the wire).
    #[serde(rename = "params")]
    pub norm_codes: Vec<String>,
    /// Options of the accounting policy: `(section, option)`.
    pub policy: Vec<(String, String)>,
    /// Codes of the rules of the books of the same norm.
    pub invariants: Vec<String>,
    pub subjects: Vec<RuleSubject>,
    /// The help page and an anchor in it.
    #[serde(serialize_with = "some_pair", skip_serializing_if = "Option::is_none")]
    pub help: Option<(String, String)>,
    /// The chekchek version in which the rule appeared.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub since: String,
    /// The module that registered it (set by the registry).
    pub owner: String,
}

impl CalcRule {
    pub fn new(code: &str, label: &str) -> Self {
        CalcRule {
            code: code.to_string(),
            label: label.to_string(),
            norms: Vec::new(),
            operands: Vec::new(),
            reasons: Vec::new(),
            tables: Vec::new(),
            norm_codes: Vec::new(),
            policy: Vec::new(),
            invariants: Vec::new(),
            subjects: Vec::new(),
            help: None,
            since: String::new(),
            owner: String::new(),
        }
    }

    /// A norm of the whole rule, always in force.
    pub fn norm(self, norm: Basis) -> Self {
        self.norm_in(norm, DateRange::OPEN, None)
    }

    /// A norm about a reason or an operand of the rule (`of`).
    pub fn norm_of(self, norm: Basis, of: &str) -> Self {
        self.norm_in(norm, DateRange::OPEN, Some(of))
    }

    /// A norm in force in `effective` (a redaction of the law that changed the rule).
    pub fn norm_in(mut self, norm: Basis, effective: DateRange, of: Option<&str>) -> Self {
        self.norms.push(RuleNorm {
            norm,
            effective,
            of: of.map(str::to_string),
        });
        self
    }

    pub fn operand(mut self, code: &str, label: &str, unit: kernel::trace::Unit) -> Self {
        self.operands.push(OperandDef {
            code: code.to_string(),
            label: label.to_string(),
            unit,
        });
        self
    }

    pub fn reason(mut self, code: &str, tone: Tone, label: &str) -> Self {
        self.reasons.push(ReasonDef {
            code: code.to_string(),
            label: label.to_string(),
            tone,
            norm: None,
        });
        self
    }

    /// A reason with the norm of its branch.
    pub fn reason_norm(mut self, code: &str, tone: Tone, label: &str, norm: Basis) -> Self {
        self.reasons.push(ReasonDef {
            code: code.to_string(),
            label: label.to_string(),
            tone,
            norm: Some(norm),
        });
        self
    }

    /// Adds a table of the rule's traces: its code in the trace, its name and the names of its
    /// columns (`(key, label)`).
    pub fn table(mut self, code: &str, label: &str, columns: &[(&str, &str)]) -> Self {
        self.tables.push(TableDef {
            code: code.to_string(),
            label: label.to_string(),
            columns: columns
                .iter()
                .map(|(k, l)| ((*k).to_string(), (*l).to_string()))
                .collect(),
            values: Vec::new(),
        });
        self
    }

    /// The names of the codes the text cells of a declared table hold (`(value, label)`), which
    /// are not reasons of the rule.
    pub fn table_values(mut self, code: &str, values: &[(&str, &str)]) -> Self {
        if let Some(t) = self.tables.iter_mut().find(|t| t.code == code) {
            t.values.extend(
                values
                    .iter()
                    .map(|(v, l)| ((*v).to_string(), (*l).to_string())),
            );
        }
        self
    }

    /// Adds a legislative norm that the rule reads, by its code.
    pub fn reads_norm(mut self, code: &str) -> Self {
        self.norm_codes.push(code.to_string());
        self
    }

    pub fn policy(mut self, section: &str, option: &str) -> Self {
        self.policy.push((section.to_string(), option.to_string()));
        self
    }

    pub fn invariant(mut self, code: &str) -> Self {
        self.invariants.push(code.to_string());
        self
    }

    /// An address pattern the rule explains on documents of `doc_type`.
    pub fn subject(mut self, doc_type: &str, pattern: &str) -> Self {
        self.subjects.push(RuleSubject {
            doc_type: doc_type.to_string(),
            pattern: pattern.to_string(),
        });
        self
    }

    pub fn help(mut self, page: &str, anchor: &str) -> Self {
        self.help = Some((page.to_string(), anchor.to_string()));
        self
    }

    pub fn since(mut self, version: &str) -> Self {
        self.since = version.to_string();
        self
    }

    /// The norms in force on `date`.
    pub fn norms_on(&self, date: NaiveDate) -> impl Iterator<Item = &RuleNorm> {
        self.norms
            .iter()
            .filter(move |n| n.effective.contains(date))
    }

    /// Whether some norm of the rule is not checked against the primary source.
    pub fn has_unverified_norm(&self) -> bool {
        self.norms.iter().any(|n| !n.norm.verified)
            || self
                .reasons
                .iter()
                .any(|r| r.norm.as_ref().is_some_and(|n| !n.verified))
    }

    pub fn operand_def(&self, code: &str) -> Option<&OperandDef> {
        self.operands.iter().find(|o| o.code == code)
    }

    pub fn reason_def(&self, code: &str) -> Option<&ReasonDef> {
        self.reasons.iter().find(|r| r.code == code)
    }

    /// What a code a norm names is ([`RuleNorm::of`]): an operand of the rule, else a reason.
    pub fn norm_of_kind(&self, code: &str) -> NormOfKind {
        if self.operand_def(code).is_some() {
            NormOfKind::Operand
        } else {
            NormOfKind::Reason
        }
    }

    /// A table of the traces; `code` is given without the `#2` of a repeated table.
    pub fn table_def(&self, code: &str) -> Option<&TableDef> {
        // saturate: a code without «#» is the table itself
        let code = code.split('#').next().unwrap_or(code);
        self.tables.iter().find(|t| t.code == code)
    }
}

/// The point of the calculation rules (`Many`): a module contributes its rules
/// (`m.contribute::<CalcRules>(..)`); the owner of a rule is the module that contributes it.
pub struct CalcRules;

// surface: the point CalcRules — the extension point of calculation rules (`Many`)
impl crate::platform::app::Point for CalcRules {
    type Item = CalcRule;
    type Arity = crate::platform::app::Many;
    const NAME: &'static str = "calc_rules";
}

/// The registry of the built application: the rules of [`CalcRules`] in the order of the
/// contributions, each with its owner, and the policy of the defects (a slot).
#[derive(Default)]
pub struct CalcRuleRegistry {
    rules: Vec<CalcRule>,
    policy: ExplainPolicy,
}

impl CalcRuleRegistry {
    /// Every rule, in registration order.
    pub fn all(&self) -> &[CalcRule] {
        &self.rules
    }

    pub fn get(&self, code: &str) -> Option<&CalcRule> {
        self.rules.iter().find(|r| r.code == code)
    }

    pub fn policy(&self) -> ExplainPolicy {
        self.policy
    }

    /// Whether some rule explains documents of `doc_type`. Such a document has a set for every
    /// version computed, even an empty one.
    pub fn explains_type(&self, doc_type: &str) -> bool {
        self.rules
            .iter()
            .any(|r| r.subjects.iter().any(|s| s.doc_type == doc_type))
    }
}

/// Page titles of the help «Можливості програми» (`engine/docs/help/`) and their heading texts by
/// anchor. The layer that has the pages (the server, `server::help`) gives them to the application,
/// so the explanation and `meta.calcRules` name the help of a rule («Зарплата → Нарахування
/// зарплати») next to its page and anchor.
#[derive(Debug, Default)]
pub struct HelpTitles {
    /// page id → (title of the page, anchor → text of the heading).
    pages: std::collections::BTreeMap<String, (String, std::collections::BTreeMap<String, String>)>,
}

impl HelpTitles {
    /// `(title of the page, text of the heading of the anchor)`, or `None` if there is no such
    /// page.
    pub fn of(&self, page: &str, anchor: &str) -> Option<(&str, Option<&str>)> {
        let (title, headings) = self.pages.get(page)?;
        Some((title.as_str(), headings.get(anchor).map(String::as_str)))
    }
}

impl crate::app::CoreBuilder<'_> {
    /// The titles of the help pages: `(page id, title, [(anchor, heading)])` ([`HelpTitles`]).
    pub fn help_titles<I>(&mut self, pages: I) -> &mut Self
    where
        I: IntoIterator<Item = (String, String, Vec<(String, String)>)>,
    {
        let titles = self.app().slot_mut::<HelpTitles>();
        for (id, title, headings) in pages {
            titles
                .pages
                .insert(id, (title, headings.into_iter().collect()));
        }
        self
    }

    /// What a defect of an explanation does ([`ExplainPolicy`]); the default is
    /// [`ExplainPolicy::Record`].
    pub fn explain_policy(&mut self, policy: ExplainPolicy) -> &mut Self {
        self.app().slot_mut::<CalcRuleRegistry>().policy = policy;
        self
    }
}

impl App {
    /// The calculation rules, in registration order (`meta.calcRules`).
    pub fn calc_rules(&self) -> &[CalcRule] {
        self.slot::<CalcRuleRegistry>()
            // saturate: a build without calculation rules has none
            .map_or(&[][..], CalcRuleRegistry::all)
    }

    /// A calculation rule by its code.
    pub fn calc_rule(&self, code: &str) -> Option<&CalcRule> {
        self.slot::<CalcRuleRegistry>().and_then(|r| r.get(code))
    }

    /// `(title of the page, heading of the anchor)` of a help page ([`HelpTitles`]). `None` if the
    /// application was given no titles or has no such page.
    pub fn help_title(&self, page: &str, anchor: &str) -> Option<(&str, Option<&str>)> {
        self.slot::<HelpTitles>()?.of(page, anchor)
    }

    /// The help pages given to the application: `(page id, title)`, ordered by id ([`HelpTitles`];
    /// used by the search of the screens).
    pub fn help_pages(&self) -> impl Iterator<Item = (&str, &str)> {
        self.slot::<HelpTitles>()
            .into_iter()
            .flat_map(|t| t.pages.iter())
            .map(|(id, (title, _))| (id.as_str(), title.as_str()))
    }

    /// What a defect of an explanation does.
    pub fn explain_policy(&self) -> ExplainPolicy {
        self.slot::<CalcRuleRegistry>()
            .map(CalcRuleRegistry::policy)
            // saturate: a build without calculation rules reads no policy
            .unwrap_or_default()
    }

    /// Whether some calculation rule explains documents of `doc_type`.
    pub fn explains_type(&self, doc_type: &str) -> bool {
        self.slot::<CalcRuleRegistry>()
            .is_some_and(|r| r.explains_type(doc_type))
    }

    /// The value of a policy option when no record sets it: the default of its metadata
    /// (`FieldMeta::default`). `None` if the option is not registered or has no default. A trace
    /// reads such a value from a `POLICY` source without `validFrom`.
    pub fn policy_option_default(&self, section: &str, option: &str) -> Option<&serde_json::Value> {
        self.policy_options()
            .find(|o| o.module == section && o.field.name == option)
            .and_then(|o| o.field.default.as_ref())
            .filter(|v| !v.is_null())
    }
}

fn is_snake(s: &str) -> bool {
    !s.is_empty()
        && s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn is_camel(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_lowercase()) && s.chars().all(|c| c.is_ascii_alphanumeric())
}

/// The problems with one rule's codes, operands and reasons.
fn code_errors(rule: &CalcRule, owns: bool, errors: &mut Vec<String>) {
    let who = format!(
        "calculation rule `{}` of module `{}`",
        rule.code, rule.owner
    );
    match rule.code.split_once('.') {
        Some((prefix, name)) if is_snake(prefix) && is_snake(name) => {
            if !owns {
                errors.push(format!(
                    "{who}: the prefix `{prefix}` is not the module's (`<module>.<rule>` or a rule prefix of its manifest)"
                ));
            }
        }
        _ => errors.push(format!(
            "{who}: the code is not `<module>.<rule>` in snake_case"
        )),
    }
    if rule.label.trim().is_empty() {
        errors.push(format!("{who}: no name"));
    }
    let mut seen = std::collections::HashSet::new();
    for o in &rule.operands {
        if !is_camel(&o.code) {
            errors.push(format!("{who}: operand `{}` is not camelCase", o.code));
        }
        if !seen.insert(("operand", o.code.as_str())) {
            errors.push(format!("{who}: operand `{}` declared twice", o.code));
        }
    }
    for r in &rule.reasons {
        if !crate::codes::is_value_code(&r.code) {
            errors.push(format!("{who}: reason `{}` is not UPPER_SNAKE", r.code));
        }
        if !seen.insert(("reason", r.code.as_str())) {
            errors.push(format!("{who}: reason `{}` declared twice", r.code));
        }
    }
    for n in &rule.norms {
        if let Some(of) = &n.of
            && rule.operand_def(of).is_none()
            && rule.reason_def(of).is_none()
        {
            errors.push(format!(
                "{who}: the norm «{} {}» is about `{of}`, which the rule does not declare",
                n.norm.act, n.norm.article
            ));
        }
    }
}

/// Whether the field of an address exists in the metadata of the document type.
fn subject_error(app: &AppBuilder, doc_type: &str, pattern: &SubjectPattern) -> Option<String> {
    let Some(entry) = app.documents.get(doc_type) else {
        return Some(format!("unknown document type `{doc_type}`"));
    };
    let meta = &entry.meta;
    let parts: Vec<&str> = pattern.path().split('/').collect();
    let header = |name: &str| {
        meta.fields
            .iter()
            .chain(&meta.standard_fields)
            .any(|f| f.name == name)
    };
    let known = match (pattern.kind(), parts.as_slice()) {
        (SubjectKind::Field, [name]) => header(name),
        (SubjectKind::Field, [table, _, field]) => meta
            .tables
            .iter()
            .any(|t| t.name == *table && t.fields.iter().any(|f| f.name == *field)),
        // A total the type names (`DocumentTypeMeta::total`, `lines_total`) or the standard total
        // `total` of a document («Разом», known to the client by its key).
        (SubjectKind::Total, [key]) => {
            *key == "total"
                || meta.totals.iter().any(|t| t.key == *key)
                || meta.line_totals.iter().any(|t| t.key == *key)
        }
        (SubjectKind::Movement, [register, ..]) => {
            app.registers.contains_key(*register) || app.info_registers.contains_key(*register)
        }
        (SubjectKind::Step, [step, ..]) => app.closing_steps.iter().any(|s| s.code() == *step),
        (SubjectKind::Entry, _) => true,
        (SubjectKind::Cell, _) => {
            return Some("a cell of a report is not a subject of a document".into());
        }
        _ => false,
    };
    (!known).then(|| format!("`{pattern}` names nothing the type `{doc_type}` declares"))
}

/// The step of `AppBuilder::build` that checks the registrations (see the module docs).
fn check(app: &mut AppBuilder, errors: &mut Vec<String>) {
    let Some(registry) = app.slot_ref::<CalcRuleRegistry>() else {
        return;
    };
    // The rule namespace of a module: its code, its areas and its rule prefixes (D03;
    // `declare::spaces` is the one place that computes it).
    let spaces = crate::platform::declare::spaces::Spaces::of(app);
    let mut codes: std::collections::HashMap<&str, &str> = std::collections::HashMap::new();
    // A code given twice: D02.
    let mut twice: Vec<(String, String, String)> = Vec::new();
    for rule in &registry.rules {
        let who = format!(
            "calculation rule `{}` of module `{}`",
            rule.code, rule.owner
        );
        if let Some(first) = codes.get(rule.code.as_str()) {
            twice.push((
                rule.owner.to_string(),
                format!("calc_rule:{}", rule.code),
                format!(
                    "правило розрахунку «{}» оголошено двічі: модулями «{first}» і «{}»",
                    rule.code, rule.owner
                ),
            ));
        } else {
            codes.insert(rule.code.as_str(), &rule.owner);
        }
        let owns = rule.code.split_once('.').is_some_and(|(prefix, _)| {
            prefix == rule.owner
                || spaces
                    .rules_of(&rule.owner)
                    .is_some_and(|ps| ps.contains(prefix))
        });
        code_errors(rule, owns, errors);
        for p in &rule.norm_codes {
            let declared = app.hooks.norm_defs.iter().any(|d| d.code == p)
                || app
                    .hooks
                    .norm_def_families
                    .iter()
                    .any(|f| f.describe(p).is_some());
            if !declared {
                errors.push(format!("{who}: parameter `{p}` is not declared"));
            }
        }
        for (section, option) in &rule.policy {
            match app
                .policy_options
                .iter()
                .find(|o| &o.module == section && &o.field.name == option)
            {
                None => errors.push(format!(
                    "{who}: option `{section}.{option}` of the policy is not registered"
                )),
                // The explanation names «пункт 9.5 наказу …», so an option that a rule reads must
                // be a clause of the order on the accounting policy.
                Some(o) if o.clause.is_none() => errors.push(format!(
                    "{who}: option `{section}.{option}` of the policy has no clause of the order (`.clause(n)`)"
                )),
                Some(_) => {}
            }
        }
        for i in &rule.invariants {
            if !app.invariants.iter().any(|(r, _)| r.code() == i) {
                errors.push(format!("{who}: rule of the books `{i}` is not registered"));
            }
        }
        for s in &rule.subjects {
            match SubjectPattern::parse(&s.pattern) {
                Err(e) => errors.push(format!("{who}: {e}")),
                Ok(p) => {
                    if let Some(e) = subject_error(app, &s.doc_type, &p) {
                        errors.push(format!("{who}: {e}"));
                    }
                }
            }
        }
    }
    for (module, subject, body) in twice {
        crate::platform::declare::push_as(
            app,
            crate::platform::declare::Check::D02,
            crate::platform::declare::Mode::Error,
            &module,
            subject,
            body,
        );
    }
}

/// At the start of `build`, makes the registry of rules from the contributions to [`CalcRules`]
/// (the owner of a rule is its module), and adds the `build` step that checks the rules, if there
/// are any.
pub(crate) fn resolve(app: &mut AppBuilder) {
    let rules: Vec<CalcRule> = app
        .contributed::<CalcRules>()
        .iter()
        .map(|c| {
            let mut rule = c.item().clone();
            rule.owner = c.module().as_str().to_string();
            rule
        })
        .collect();
    if rules.is_empty() {
        return;
    }
    app.slot_mut::<CalcRuleRegistry>().rules = rules;
    app.build_step(check);
}
