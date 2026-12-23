//! Rules on the chart of accounts, the norms of the legislation and the accounting policy:
//!
//! * `engine.chart_attributes_frozen`: an account with entries does not change its kind or its
//!   quantitative, currency or off-balance accounting, and its subconto kinds can only be appended
//!   to (НП(С)БО 1 розд. III п. 6: послідовність — the same accounting of the same operations; the
//!   entries already made keep their meaning). The write API of the chart checks it
//!   (`upsert_account`);
//! * `engine.param_timeline_continuous`: from its first value on, a norm of the legislation has
//!   exactly one value on every date: explicit periods leave no gap and do not overlap (the basis
//!   is the norm of the parameter itself; норми законодавства — дані з датою дії);
//! * `engine.param_has_legal_ref`: every value of a parameter in force names its norm;
//! * `engine.policy_from_first_document`: the accounting policy of an organization is set from the
//!   date of its first document (Закон № 996-XIV ст. 8 ч. 5: підприємство самостійно визначає
//!   облікову політику). Every new legal entity gets the typical policy recorded from its first day
//!   of accounting (the core extension `TypicalPolicyOfNew`, `after(Created)`), so the finding only
//!   notifies that a document is dated before the recorded policy and never blocks (the document
//!   posts). The opening balances (posted against 00 on the day before the start of accounting) are
//!   not an operation under the policy: the first document is the first posted one other than them.
//!   If the organization's card gives the start of accounting, a document of the day before it that
//!   has no entries (the vacation balances) does not count either; a document of that day with
//!   entries is an operation (an accounting scenario covers this).

use std::collections::BTreeMap;

use chrono::NaiveDate;
use kernel::Id;
use serde::Serialize;

use super::links::value;

use super::{REDACTION_996, SINCE};
use crate::accounts::Account;
use crate::codes::CodeEnum;
use crate::ctx::WriteCtx;
use crate::error::{Error, Result};
use crate::platform::integrity::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};

/// The code of `engine.chart_attributes_frozen`.
pub const CHART_ATTRIBUTES_FROZEN: &str = "engine.chart_attributes_frozen";

/// `engine.chart_attributes_frozen` (L1 of the write API of the chart).
pub struct ChartAttributesFrozen;

impl Invariant for ChartAttributesFrozen {
    fn code(&self) -> &str {
        CHART_ATTRIBUTES_FROZEN
    }

    fn label(&self) -> &str {
        "Рахунок із проводками не змінює вид і ознаки обліку"
    }

    fn norm(&self) -> &str {
        "НП(С)БО 1 розд. III п. 6 (послідовність: облікова політика й облік однакових операцій не змінюються без підстав)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn write_time(&self) -> bool {
        true
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified(
                "НП(С)БО 1 «Загальні вимоги до фінансової звітності»",
                "розд. III п. 6",
                2025,
                12,
                23,
            ))
            .area("chart")
            .level(Level::L1)
            .gate(Gate::Commit)
            .outcome(Outcome::Business)
            .since(SINCE)
            .cost(Cost::PerKey)
            // Another meaning of an account with entries is a new (sub-)account and the transfer of
            // its balance by an accounting certificate (Положення № 88 п. 4.6).
            .legal_paths(&["manual_operation"])
            .violation_test("engine/crates/engine/tests/it/integrity_core_rules.rs::an_account_with_entries_keeps_its_attributes")
    }
}

/// The changes that an account with entries does not allow, as Ukrainian texts; empty if the change
/// keeps the meaning of the entries.
fn frozen_changes(old: &Account, new: &Account) -> Vec<String> {
    let mut out = Vec::new();
    if old.kind != new.kind {
        out.push(format!(
            "вид рахунку ({} → {})",
            old.kind.code(),
            new.kind.code()
        ));
    }
    let flag = |b: bool| if b { "так" } else { "ні" };
    if old.quantitative != new.quantitative {
        out.push(format!(
            "кількісний облік ({} → {})",
            flag(old.quantitative),
            flag(new.quantitative)
        ));
    }
    if old.currency != new.currency {
        out.push(format!(
            "валютний облік ({} → {})",
            flag(old.currency),
            flag(new.currency)
        ));
    }
    if old.off_balance != new.off_balance {
        out.push(format!(
            "позабалансовий облік ({} → {})",
            flag(old.off_balance),
            flag(new.off_balance)
        ));
    }
    if !new.subconto.starts_with(&old.subconto) {
        out.push(format!(
            "види аналітики ({} → {}; дописувати можна лише в кінець)",
            old.subconto.join(", "),
            new.subconto.join(", ")
        ));
    }
    out
}

/// The code of `engine.chart_leaf_stays_leaf`.
pub const CHART_LEAF_STAYS_LEAF: &str = "engine.chart_leaf_stays_leaf";

/// `engine.chart_leaf_stays_leaf` (L1 of the write API of the chart): a sub-account is not added
/// under a leaf account that already has entries. The entries of a leaf are on the account itself;
/// once it has a child, they would sit on a group account, where the program writes nothing
/// (entries go to the leaf accounts of the chart, `engine.entry_leaf_account`), and the turnovers
/// of the new sub-accounts would no longer add up to it. The analytics of such an account are its
/// subconto; a new sub-account goes under the synthetic account (Інструкція № 291 розд. I:
/// субрахунки — на розсуд підприємства; правило моделі плану, як у BAS **(unverified** норму**)**).
pub struct ChartLeafStaysLeaf;

impl Invariant for ChartLeafStaysLeaf {
    fn code(&self) -> &str {
        CHART_LEAF_STAYS_LEAF
    }

    fn label(&self) -> &str {
        "Субрахунок не додають до рахунку, на якому вже є проводки"
    }

    fn norm(&self) -> &str {
        "Інструкція № 291 розд. I (субрахунки другого порядку — на розсуд підприємства); правило моделі плану рахунків: проводки — лише на рахунки без субрахунків (норму ще звіряємо)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn write_time(&self) -> bool {
        true
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new("Інструкція № 291", "розд. I"))
            .area("chart")
            .level(Level::L1)
            .gate(Gate::Commit)
            .outcome(Outcome::Business)
            .since(super::SINCE_WAVE8)
            .cost(Cost::PerKey)
            // Add the sub-account under the synthetic account; an accounting certificate then moves
            // the balance of the leaf to it (Положення № 88 п. 4.6).
            .legal_paths(&["manual_operation"])
            .violation_test("engine/crates/engine/tests/it/integrity_core_rules.rs::a_leaf_with_entries_gets_no_sub_account")
    }
}

impl WriteCtx<'_> {
    /// `engine.chart_leaf_stays_leaf`: the parent of a new (or moved) account is not a leaf
    /// with entries.
    fn guard_leaf_stays_leaf(&mut self, new: &Account) -> Result<()> {
        let Some(parent) = new.parent_code.as_deref() else {
            return Ok(());
        };
        if self
            .account(&new.code)?
            .is_some_and(|old| old.parent_code.as_deref() == Some(parent))
        {
            return Ok(());
        }
        let (leaf, used): (bool, bool) = self
            .conn()
            .prepare_cached(
                "SELECT NOT EXISTS(SELECT 1 FROM pri_core_accounts WHERE parent_code = ?1 AND code <> ?2),
                    EXISTS(SELECT 1 FROM led_core_gl_entries WHERE dr_account = ?1)
                 OR EXISTS(SELECT 1 FROM led_core_gl_entries WHERE cr_account = ?1)",
            )?
            .query_row([parent, new.code.as_str()], |r| Ok((r.get(0)?, r.get(1)?)))?;
        if !leaf || !used {
            return Ok(());
        }
        let text = format!(
            "Рахунок {parent} не має субрахунків і вже має проводки: субрахунок {} до нього додати не можна — додайте субрахунок до рахунку вищого рівня або ведіть аналітику на ньому",
            new.code
        );
        let finding = Finding::new(text.clone())
            .key(value(&AccountKey { account: parent }))
            .details(value(&LeafFigures {
                account: parent,
                sub_account: &new.code,
            }));
        self.write_rule_violation(
            CHART_LEAF_STAYS_LEAF,
            finding,
            Error::field("parentCode", text),
        )
    }

    /// `engine.chart_attributes_frozen` and `engine.chart_leaf_stays_leaf`: the write API of the
    /// chart checks them before it replaces an account (`upsert_account`).
    pub(crate) fn guard_frozen_account(&mut self, new: &Account) -> Result<()> {
        self.guard_leaf_stays_leaf(new)?;
        let Some(old) = self.account(&new.code)? else {
            return Ok(());
        };
        let changes = frozen_changes(&old, new);
        if changes.is_empty() {
            return Ok(());
        }
        let used: bool = self
            .conn()
            .prepare_cached(
                "SELECT EXISTS(SELECT 1 FROM led_core_gl_entries WHERE dr_account = ?1)
                 OR EXISTS(SELECT 1 FROM led_core_gl_entries WHERE cr_account = ?1)",
            )?
            .query_row([&new.code], |r| r.get(0))?;
        if !used {
            return Ok(());
        }
        let text = format!(
            "Рахунок {} «{}» має проводки: не можна змінити {}",
            new.code,
            old.name,
            changes.join(", ")
        );
        let finding = Finding::new(text.clone())
            .key(value(&AccountKey { account: &new.code }))
            .details(value(&FrozenFigures {
                account: &new.code,
                changes: &changes,
            }));
        self.write_rule_violation(CHART_ATTRIBUTES_FROZEN, finding, Error::field("code", text))
    }
}

/// The versions of the norms calculations see: `code → [(valid_from, valid_to, legal_ref)]` in the
/// order of `valid_from`.
type Timeline = BTreeMap<String, Vec<(NaiveDate, Option<NaiveDate>, String)>>;

fn enacted(ctx: &CheckCtx<'_>) -> Result<Timeline> {
    // The versions calculations see: the accountant's over the built-in ones, without the withdrawn
    // ones and the drafts.
    let rows = crate::platform::ledger::norms::layered(&ctx.read.norm_version_rows(None)?);
    let mut out: Timeline = BTreeMap::new();
    for v in rows {
        out.entry(v.code)
            .or_default()
            .push((v.valid_from, v.valid_to, v.legal_ref));
    }
    Ok(out)
}

fn norm_label(ctx: &CheckCtx<'_>, code: &str) -> String {
    ctx.read
        .app()
        .norm_def(code)
        .map_or_else(|| code.to_string(), |d| d.label.to_string())
}

/// `engine.param_timeline_continuous`.
pub struct NormTimelineContinuous;

impl Invariant for NormTimelineContinuous {
    fn code(&self) -> &str {
        "engine.param_timeline_continuous"
    }

    fn label(&self) -> &str {
        "Норма законодавства має одну версію на кожну дату"
    }

    fn norm(&self) -> &str {
        "Підстава самої норми: версія діє з дати набрання чинності до дати наступної зміни (норми законодавства — дані з датою дії)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new(
                "Підстава норми",
                "дата набрання чинності кожного значення",
            ))
            .area("chart")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
            .since(SINCE)
            .cost(Cost::PerKey)
    }

    /// Parameters are shared by the whole database, so they are checked once per check run.
    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        _org: &Id,
        _area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        if !ctx.first_time(self.code()) {
            return Ok(());
        }
        for (code, values) in enacted(ctx)? {
            // A norm «не діє» without a version: the days between its versions are the days it was
            // not in force, not a gap of the data.
            let not_in_force = ctx.read.app().norm_def(&code).is_some_and(|d| {
                d.without_version == crate::platform::ledger::norms::WithoutVersion::NotInForce
            });
            for pair in values.windows(2) {
                let ((_, to, _), (next, _, _)) = (&pair[0], &pair[1]);
                // An open value lasts until the next one.
                let Some(to) = to else {
                    continue;
                };
                let problem = if next <= to {
                    Some((
                        "overlap",
                        format!(
                            "значення до {} перекривається зі значенням з {}",
                            kernel::format_date_ua(*to),
                            kernel::format_date_ua(*next)
                        ),
                    ))
                } else if !not_in_force && to.succ_opt().is_some_and(|d| d < *next) {
                    Some((
                        "gap",
                        format!(
                            "з {} до {} значення немає",
                            // saturate: the last date has no next day: itself
                            kernel::format_date_ua(to.succ_opt().unwrap_or(*to)),
                            // saturate: the first date has no previous day: itself
                            kernel::format_date_ua(next.pred_opt().unwrap_or(*next))
                        ),
                    ))
                } else {
                    None
                };
                if let Some((kind, text)) = problem {
                    out.push(
                        Finding::new(format!("Норма «{}»: {text}", norm_label(ctx, &code)))
                            .key(value(&NormDateKey {
                                param: &code,
                                date: next,
                            }))
                            .at(*next)
                            .details(value(&TimelineFigures {
                                param: &code,
                                problem: kind,
                                valid_to: to,
                                next_from: next,
                            })),
                    );
                }
            }
        }
        Ok(())
    }
}

/// `engine.param_has_legal_ref`.
pub struct NormHasLegalRef;

impl Invariant for NormHasLegalRef {
    fn code(&self) -> &str {
        "engine.param_has_legal_ref"
    }

    fn label(&self) -> &str {
        "Версія норми законодавства має посилання на акт"
    }

    fn norm(&self) -> &str {
        "Версія норми законодавства — з актом, що її встановив (правило програми)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new(
                "Правило програми",
                "норми законодавства — дані з датою дії і підставою",
            ))
            .area("chart")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
            .since(SINCE)
            .cost(Cost::PerKey)
    }

    /// Parameters are shared by the whole database, so they are checked once per check run.
    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        _org: &Id,
        _area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        if !ctx.first_time(self.code()) {
            return Ok(());
        }
        for (code, values) in enacted(ctx)? {
            for (from, _, legal) in values.iter().filter(|(_, _, l)| l.trim().is_empty()) {
                out.push(
                    Finding::new(format!(
                        "Норма «{}» з версією з {} не має посилання на акт",
                        norm_label(ctx, &code),
                        kernel::format_date_ua(*from)
                    ))
                    .key(value(&NormFromKey {
                        param: &code,
                        valid_from: from,
                    }))
                    .details(value(&LegalRefFigures {
                        param: &code,
                        valid_from: from,
                        legal_ref: legal,
                    })),
                );
            }
        }
        Ok(())
    }
}

/// `engine.policy_from_first_document`.
pub struct PolicyFromFirstDocument;

impl Invariant for PolicyFromFirstDocument {
    fn code(&self) -> &str {
        "engine.policy_from_first_document"
    }

    fn label(&self) -> &str {
        "Облікову політику задано з дати першого документа організації"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 8 ч. 5 (підприємство самостійно визначає облікову політику)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = REDACTION_996;
        RuleMeta::of(self)
            .norm(Basis::verified("Закон № 996-XIV", "ст. 8 ч. 5", y, m, d))
            .area("chart")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        _area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        // The first operation is a posted document that is not an entry of the opening balances.
        // Opening balances post against 00, and if the card gives the start of accounting, a
        // document of the day before it without entries also belongs to the opening (the vacation
        // balances: a database that starts on 1 July). A document of that day with entries not
        // against 00 is an operation before the policy.
        let start = match ctx.read.catalog_item_opt(org)? {
            Some(o) => crate::fields::Fields::get_date(&o.data, "accountingStartDate")?,
            None => None,
        };
        let opening_day = start.and_then(|s| s.pred_opt());
        let first: Option<NaiveDate> = ctx
            .read
            .conn()
            .prepare_cached(
                "SELECT MIN(d.date) FROM pri_core_documents d
              WHERE d.org_id = ?1 AND d.deletion_mark = 0 AND d.status = ?4
                AND (?3 IS NULL OR d.date <> ?3
                     OR EXISTS (SELECT 1 FROM led_core_gl_entries e WHERE e.recorder_id = d.id))
                AND NOT EXISTS (SELECT 1 FROM led_core_gl_entries g WHERE g.recorder_id = d.id
                                  AND (g.dr_account = ?2 OR g.cr_account = ?2))",
            )?
            .query_row(
                rusqlite::params![
                    org,
                    super::OPENING_ACCOUNT,
                    opening_day,
                    crate::DocStatus::Posted.sql()
                ],
                |r| r.get(0),
            )?;
        let Some(first) = first else {
            return Ok(());
        };
        // Закон № 996-XIV поширюється на юридичних осіб (ст. 2 ч. 1, unverified): a ФОП keeps
        // the records of the Tax Code, not an accounting policy
        if crate::accounting::tax_profile::TaxProfileReadExt::tax_profile(&ctx.read, org, first)?
            .is_fop()
        {
            return Ok(());
        }
        let policy: Option<NaiveDate> = ctx
            .read
            .conn()
            .prepare_cached(
                "SELECT MIN(period) FROM pri_core_info_records WHERE register = ?1 AND org_id = ?2",
            )?
            .query_row(
                rusqlite::params![crate::info::ACCOUNTING_POLICY, org],
                |r| r.get(0),
            )?;
        // The policy is set from the first day of a month (`SET_POLICY`).
        let month = kernel::Period::of(first).first_day();
        if policy.is_some_and(|p| p <= month) {
            return Ok(());
        }
        let text = match policy {
            None => "облікову політику не задано: діють типові налаштування програми".to_string(),
            Some(p) => format!(
                "облікову політику задано з {}, а перший документ організації — від {}",
                kernel::format_date_ua(p),
                kernel::format_date_ua(first)
            ),
        };
        out.push(
            Finding::new(format!("Організація «{}»: {text}", ctx.name(&org.to_string())))
                .key(value(&OrgKey { org }))
                .at(first)
                .cause("Облікову політику підприємство визначає саме, і вона діє з початку ведення обліку")
                .fix("Задайте облікову політику з першого дня місяця першого документа (Налаштування → Облікова політика)")
                .details(value(&PolicyFigures {
                    first_document: first,
                    policy_from: policy,
                })),
        );
        Ok(())
    }
}

/// The key of a finding about an account of the chart.
#[derive(Serialize)]
struct AccountKey<'a> {
    account: &'a str,
}

/// The details of an `engine.chart_leaf_stays_leaf` finding.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LeafFigures<'a> {
    account: &'a str,
    sub_account: &'a str,
}

/// The details of an `engine.chart_attributes_frozen` finding.
#[derive(Serialize)]
struct FrozenFigures<'a, C: Serialize> {
    account: &'a str,
    changes: C,
}

/// The key of a gap or an overlap in the timeline of a parameter.
#[derive(Serialize)]
struct NormDateKey<'a, D: Serialize> {
    param: &'a str,
    date: D,
}

/// The details of an `engine.param_timeline_continuous` finding.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TimelineFigures<'a, K: Serialize, T: Serialize, N: Serialize> {
    param: &'a str,
    problem: K,
    valid_to: T,
    next_from: N,
}

/// The key of a parameter value.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NormFromKey<'a, F: Serialize> {
    param: &'a str,
    valid_from: F,
}

/// The details of an `engine.param_has_legal_ref` finding.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LegalRefFigures<'a, F: Serialize, L: Serialize> {
    param: &'a str,
    valid_from: F,
    legal_ref: L,
}

/// The key of a finding about an organization.
#[derive(Serialize)]
struct OrgKey<O: Serialize> {
    org: O,
}

/// The details of an `engine.policy_from_first_document` finding.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PolicyFigures<F: Serialize, P: Serialize> {
    first_document: F,
    policy_from: P,
}
