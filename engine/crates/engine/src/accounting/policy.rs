//! An organization's accounting policy: a typed view over the platform's policy record
//! ([`crate::platform::policy::Policy`], the information register [`ACCOUNTING_POLICY`]) that
//! covers inventory valuation, negative stock and the closing of 79. This module holds its reader
//! and writer, the checks of module sections that `policy.set` runs, and the `policy.*` use cases.
//! The module sections of the policy are kept in `extra`; `policy.set` rejects a key that no option
//! or declared key names ([`check_policy`]).
//!
//! The options of the accounting core are declared with metadata, like module options
//! ([`CORE_SECTION`], `meta.policyOptions {core: true}`): the labels, the hints citing the norms
//! and the clauses of the order on the accounting policy. Their values are still flat keys of the
//! record.
//!
//! The core keeps only the options that it reads itself. A module option lives in its owner's
//! section and is declared, checked and read there (the principle «an option is read by its owner
//! only»): the fixed asset threshold and the МНМА method are in `policy.assets.*` (`mod-assets`),
//! the profit tax period and the tax differences in `policy.closing.*` (`mod-closing`).
//! `AccountingPolicy` has no fields for them, so the compiler keeps other modules from reading
//! them.
//!
//! The reader and the writer are extension traits of the platform contexts ([`PolicyReadExt`],
//! [`PolicyWriteExt`], [`PostingPolicyExt`]), and a check is registered as a contribution to the
//! extension point [`PolicyChecks`]; all of these are in `engine::prelude`.

use std::sync::Arc;

use chrono::NaiveDate;
use kernel::Id;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::app::CoreBuilder;
use crate::catalog::CatalogItem;
use crate::codes::CodeEnum;
use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::{Error, FieldError, Result};
use crate::fields::{Fields, Row};
use crate::meta::FieldMeta;
use crate::notice::{EnginePolicyNotice, Notice};
use crate::platform::document::posting::{PostingCtx, PostingReads};
use crate::platform::integrity::Basis;
use crate::platform::ledger::info::ACCOUNTING_POLICY;
use crate::platform::policy::{
    OptionClass, Policy, PolicyIssues, PolicyOrderSection, normalize_flat_keys, read_section,
};
use crate::policy::PolicySection;
use crate::typed::DocFields;

/// Reading the typed accounting policy (`ctx.policy(org, date)`).
pub trait PolicyReadExt {
    /// Accounting policy of an organization on a date (defaults when nothing is set).
    fn policy(&self, org: &Id, date: NaiveDate) -> Result<AccountingPolicy>;
}

impl PolicyReadExt for ReadCtx<'_> {
    fn policy(&self, org: &Id, date: NaiveDate) -> Result<AccountingPolicy> {
        AccountingPolicy::from_record(&self.policy_record(org, date)?)
    }
}

/// The policy for a posting helper that takes `&dyn PostingReads`. It is not implemented for every
/// `PostingReads`: on a `PostingCtx`, `ctx.policy()` is the policy on the document date
/// ([`PostingPolicyExt`]).
impl PolicyReadExt for dyn PostingReads + '_ {
    fn policy(&self, org: &Id, date: NaiveDate) -> Result<AccountingPolicy> {
        AccountingPolicy::from_record(&self.policy_record(org, date)?)
    }
}

/// The policy is a bounded read (one record of an organization on a date).
impl PolicyReadExt for dyn crate::posting::BoundedReads + '_ {
    fn policy(&self, org: &Id, date: NaiveDate) -> Result<AccountingPolicy> {
        AccountingPolicy::from_record(&self.policy_record(org, date)?)
    }
}

/// The policy in an interactive read use case (a bounded read).
impl PolicyReadExt for dyn crate::InteractiveReads + '_ {
    fn policy(&self, org: &Id, date: NaiveDate) -> Result<AccountingPolicy> {
        AccountingPolicy::from_record(&self.policy_record(org, date)?)
    }
}

/// The accounting policy of the document's organization on its date (`ctx.policy()` inside
/// `DocumentType::post`).
pub trait PostingPolicyExt {
    /// Accounting policy of the organization on the document date.
    fn policy(&self) -> Result<AccountingPolicy>;
}

impl PostingPolicyExt for PostingCtx<'_> {
    fn policy(&self) -> Result<AccountingPolicy> {
        PolicyReadExt::policy(self.reads(), &self.org(), self.date())
    }
}

/// Setting the accounting policy (`ctx.set_policy(org, validFrom, &policy)`).
pub trait PolicyWriteExt {
    /// Sets the accounting policy of an organization from a date (first day of a month).
    /// The module checks run first (see [`PolicyWriteExt::set_policy_with_warnings`]).
    fn set_policy(
        &mut self,
        org: &Id,
        valid_from: NaiveDate,
        policy: &AccountingPolicy,
    ) -> Result<()>;

    /// Sets the accounting policy and returns the warnings of the module checks. Before writing, it
    /// checks the options declared by modules against their metadata and runs every check
    /// contributed to [`PolicyChecks`]. All errors of all modules are returned together (1001,
    /// paths `policy.<module>.<key>`), and nothing is written.
    fn set_policy_with_warnings(
        &mut self,
        org: &Id,
        valid_from: NaiveDate,
        policy: &AccountingPolicy,
    ) -> Result<crate::notice::Notices>;
}

impl PolicyWriteExt for WriteCtx<'_> {
    fn set_policy(
        &mut self,
        org: &Id,
        valid_from: NaiveDate,
        policy: &AccountingPolicy,
    ) -> Result<()> {
        self.set_policy_with_warnings(org, valid_from, policy)
            .map(|_| ())
    }

    fn set_policy_with_warnings(
        &mut self,
        org: &Id,
        valid_from: NaiveDate,
        policy: &AccountingPolicy,
    ) -> Result<crate::notice::Notices> {
        use chrono::Datelike;
        if valid_from.day() != 1 {
            return Err(Error::field(
                "validFrom",
                "Облікову політику можна змінювати лише з першого числа місяця",
            ));
        }
        self.catalog_item_of("organization", org)?;
        // One form for every key: a flat `module.name` key is moved into its section before
        // anything reads or writes the policy.
        let mut normalized = policy.normalized(self.app());
        // A value removed from an option is written as its legal code, with a warning (the journal
        // of changes keeps the change, below).
        let retired = normalized.retire(self.app());
        let policy = &normalized;
        let mut errors = match policy.validate() {
            Ok(()) => Vec::new(),
            Err(Error::Validation { messages }) => messages,
            Err(e) => return Err(e),
        };
        let mut issues = check_policy(
            &self.read(),
            &PolicyCheckRequest {
                org: *org,
                valid_from,
                policy,
            },
        )?;
        // A field that the typed record rejected gets no further error; all errors of the options
        // and of the module checks are kept (`check_policy`).
        let validated: Vec<String> = errors.iter().map(|e| e.field.clone()).collect();
        for e in issues.errors {
            if !validated.contains(&e.field) {
                errors.push(e);
            }
        }
        Error::check(errors)?;
        let in_force = self.read().policy_record(org, valid_from)?;
        let same_accounting = keeps_accounting(self.app(), &in_force, policy)?;
        // The policy drives the cost of goods, negative stock control and the closing steps, so a
        // change inside a closed period would silently rewrite its figures: reopen the period
        // first. An edition already in force from a closed day can still get the details of the
        // order that approves it (its number, date, place, the ground of a change). They change no
        // figure, so they are written without reopening (Закон № 996-XIV ст. 8 ч. 5: the order is
        // an administrative document of the enterprise; ст. 9 ч. 5, 7: the lock keeps the period's
        // records of operations, and the options stay locked).
        let requisites_only = match self.check_period_open(org, valid_from) {
            Ok(()) => false,
            Err(locked @ Error::PeriodLocked { .. }) => {
                // A new edition is never only the order: it changes the accounting from its first
                // day.
                if !(same_accounting && in_force.valid_from == Some(valid_from)) {
                    return Err(locked);
                }
                true
            }
            Err(e) => return Err(e),
        };
        let before = serde_json::to_value(AccountingPolicy::from_record(&in_force)?)?;
        let value = serde_json::to_value(policy)?;
        if requisites_only {
            let key = crate::PeriodKey {
                org: *org,
                from: valid_from,
                operation: crate::PeriodOperation::OrderRequisites,
            };
            self.with_period_key(key, |ctx| {
                ctx.set_core_info(ACCOUNTING_POLICY, Some(org), valid_from, &[], value)
            })?;
        } else if same_accounting {
            self.restate_core_info(ACCOUNTING_POLICY, Some(org), valid_from, &[], value)?;
        } else {
            // The writer of the record recalculates the derived movements that depend on the policy
            // (the cost of goods) from its date: every calculator reads the policy it declares
            // (`Calculator::reads`, `platform::ledger::calc_reads`).
            self.set_core_info(ACCOUNTING_POLICY, Some(org), valid_from, &[], value)?;
        }
        let after = serde_json::to_value(policy)?;
        let (before, after) = changed_keys(&before, &after);
        let label = self
            .catalog_item_opt(org)?
            .map(|o| o.name)
            // saturate: the journal names an organization without a card by its id alone
            .unwrap_or_default();
        self.audit_entry(crate::audit::AuditEntry {
            action: "SET_POLICY",
            entity: crate::audit::AuditEntity::Organization.into(),
            entity_id: org.to_string(),
            object_type: "organization".into(),
            label,
            org: Some(*org),
            version: None,
            details: json!({"validFrom": valid_from, "before": before, "after": after}),
        })?;
        self.notify(crate::audit::AuditEntity::Policy, org, "CHANGED");
        issues.warnings.extend(retired);
        Ok(issues.warnings)
    }
}

/// Whether the accounting reads the same from `policy` as from the edition `in_force` on its day
/// ([`accounting_options`]): the two differ at most in the details of the order on the policy
/// ([`APPROVAL_SECTION`]: its number, date and place, the ground of a change), so no figure from
/// that day changes. With no edition in force, every option is new.
fn keeps_accounting(
    app: &crate::app::App,
    in_force: &Policy,
    policy: &AccountingPolicy,
) -> Result<bool> {
    if in_force.valid_from.is_none() {
        return Ok(false);
    }
    let in_force = AccountingPolicy::from_record(in_force)?;
    Ok(accounting_options(app, &in_force)? == accounting_options(app, policy)?)
}

/// The policy as the accounting reads it: every key except the details of the order. An unset
/// option takes its default, `null` counts as absent, and a flat `module.name` key is moved into
/// its section (`option_in` reads both).
fn accounting_options(
    app: &crate::app::App,
    policy: &AccountingPolicy,
) -> Result<Map<String, Value>> {
    let Value::Object(raw) = serde_json::to_value(policy)? else {
        return Ok(Map::new());
    };
    let mut m = Map::new();
    for (k, v) in raw {
        match k.split_once('.') {
            Some((module, name)) if !v.is_null() => {
                let section = m.entry(module.to_string()).or_insert_with(|| json!({}));
                if let Value::Object(s) = section {
                    s.entry(name.to_string()).or_insert(v);
                }
            }
            _ => match (m.get_mut(&k), v) {
                (Some(Value::Object(s)), Value::Object(own)) => {
                    for (name, x) in own {
                        s.insert(name, x);
                    }
                }
                (_, v) => {
                    m.insert(k, v);
                }
            },
        }
    }
    for o in app.policy_options().filter(|o| !o.flat) {
        if let (Some(d), Value::Object(s)) = (
            &o.field.default,
            m.entry(o.module.clone()).or_insert_with(|| json!({})),
        ) && s.get(&o.field.name).is_none_or(Value::is_null)
        {
            s.insert(o.field.name.clone(), d.clone());
        }
    }
    m.remove(APPROVAL_SECTION);
    fn prune(v: &mut Value) -> bool {
        match v {
            Value::Null => false,
            Value::Object(o) => {
                o.retain(|_, x| prune(x));
                !o.is_empty()
            }
            Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => true,
        }
    }
    m.retain(|_, x| prune(x));
    Ok(m)
}

/// The input of a module check that `policy.set` runs.
#[derive(Debug, Clone, Copy)]
pub struct PolicyCheckRequest<'p> {
    pub org: Id,
    /// First day of the month the policy applies from.
    pub valid_from: NaiveDate,
    pub policy: &'p AccountingPolicy,
}

impl PolicyCheckRequest<'_> {
    /// The editions of the policy already written that the record replaces (the one in force on its
    /// first day) or follows (the one in force the day before). A value that one of them has is not
    /// rejected by a check that an earlier release did not run; it only raises a warning to fix it.
    /// This applies to the metadata checks of `check_policy` and to the module checks alike.
    pub fn written(&self, ctx: &dyn PostingReads) -> Result<Vec<AccountingPolicy>> {
        let mut out = Vec::new();
        for date in [Some(self.valid_from), self.valid_from.pred_opt()]
            .into_iter()
            .flatten()
        {
            let record = ctx.policy_record(&self.org, date)?;
            if record.valid_from.is_some() {
                out.push(AccountingPolicy::from_record(&record)?);
            }
        }
        Ok(out)
    }
}

/// A check of the policy registered by a module.
pub type PolicyCheckFn = Arc<PolicyCheck>;

/// A check of the accounting policy a module contributes: it reads through `&dyn PostingReads`
/// and cannot write.
///
/// ```compile_fail,E0599
/// # use engine::prelude::*;
/// use engine::policy_checks::{PolicyCheckRequest, PolicyIssues};
/// fn check(r: &dyn PostingReads, _: &PolicyCheckRequest<'_>, _: &mut PolicyIssues) -> Result<()> {
///     r.conn().execute("INSERT INTO yy_data (v) VALUES ('x')", [])?;
///     Ok(())
/// }
/// ```
pub type PolicyCheck = dyn Fn(&dyn crate::posting::PostingReads, &PolicyCheckRequest<'_>, &mut PolicyIssues) -> Result<()>
    + Send
    + Sync;

/// The extension point for checks of the accounting policy (`Many`): `policy.set` runs them in the
/// order they were contributed (`m.contribute::<PolicyChecks>(check)`).
pub struct PolicyChecks;

// surface: the point PolicyChecks — the extension point for checks of the accounting policy
// (`Many`)
impl crate::platform::app::Point for PolicyChecks {
    type Item = PolicyCheck;
    type Arity = crate::platform::app::Many;
    const NAME: &'static str = "policy_checks";

    // The check runs as the module that contributed it, so the guard of module tables applies.
    fn scoped(
        item: std::sync::Arc<PolicyCheck>,
        scope: crate::platform::acting::ModuleScope,
    ) -> std::sync::Arc<PolicyCheck> {
        std::sync::Arc::new(
            move |r: &dyn crate::posting::PostingReads,
                  req: &PolicyCheckRequest<'_>,
                  out: &mut PolicyIssues| scope.run(|| item(r, req, out)),
        )
    }
}

impl<F> crate::platform::app::Accepts<F> for PolicyChecks
where
    F: Fn(
            &dyn crate::posting::PostingReads,
            &PolicyCheckRequest<'_>,
            &mut PolicyIssues,
        ) -> Result<()>
        + Send
        + Sync
        + 'static,
{
    fn item(value: F) -> Arc<PolicyCheck> {
        Arc::new(value)
    }
}

/// Rejects keys that the application does not know, checks the declared options and runs the module
/// checks; returns the issues of all modules.
///
/// A key of the record that is neither an option nor a declared key ([`crate::app::Policy::key`])
/// is an error on its path, `UNKNOWN_FIELD`. Otherwise a section without its own check would
/// silently keep such a key (left over from a removed option, say), and nobody would read it. The
/// options and the module checks see the policy without such keys.
pub(crate) fn check_policy(
    ctx: &ReadCtx<'_>,
    req: &PolicyCheckRequest<'_>,
) -> Result<PolicyIssues> {
    let app = ctx.app();
    let mut issues = PolicyIssues::default();
    let mut known = req.policy.clone();
    issues.errors.extend(crate::platform::policy::unknown_keys(
        &app.policy_known_keys(),
        &mut known.extra,
    ));
    // Paths of values whose kind the metadata rejected (hidden from the module checks).
    let mut unreadable: Vec<String> = Vec::new();
    // The editions already written that the record replaces or follows: their values are not
    // refused by a check a release before did not have (below).
    let editions = req.written(ctx)?;
    check_by_metadata(
        app,
        Some((ctx, req, &editions)),
        &known.extra,
        "policy",
        &mut issues,
        &mut unreadable,
    )?;
    // The module checks see the policy without the values whose kind the metadata rejected:
    // otherwise a module that reads its whole section (`ClosingPolicy`) would reject the section
    // again for the same value. A number outside its limits or an account outside its conditions
    // still has the right kind, so the module reads the section and checks its other options (for a
    // share of VAT given without its year, both errors are reported together).
    for o in app.policy_options() {
        let path = o.path();
        let dotted = format!("{path}.");
        if !unreadable
            .iter()
            .any(|f| *f == path || f.starts_with(&dotted))
        {
            continue;
        }
        if o.flat {
            known.extra.remove(&o.field.name);
            continue;
        }
        if let Some(Value::Object(section)) = known.extra.get_mut(&o.module) {
            match &o.group {
                None => {
                    section.remove(&o.field.name);
                }
                Some(g) => {
                    if let Some(Value::Object(group)) = section.get_mut(g) {
                        group.remove(&o.field.name);
                    }
                }
            }
        }
    }
    // Reads the typed sections as their owners will, with the metadata defaults and the rules
    // between the options of a section. Their errors are rejected here, so a stored policy can
    // always be read.
    let by_metadata: Vec<String> = issues.errors.iter().map(|e| e.field.clone()).collect();
    for reader in app.policy_readers() {
        let stored = if reader.flat {
            Some(&known.extra)
        } else {
            known.extra.get(reader.key).and_then(Value::as_object)
        };
        if known
            .extra
            .get(reader.key)
            .is_some_and(|v| !v.is_object() && !v.is_null())
            && !reader.flat
        {
            continue;
        }
        match (reader.read)(stored) {
            Ok(_) => {}
            Err(Error::Validation { messages }) => {
                for e in messages {
                    let taken = by_metadata.iter().chain(unreadable.iter()).any(|f| {
                        *f == e.field
                            || e.field.starts_with(&format!("{f}."))
                            || e.field.starts_with(&format!("{f}["))
                    });
                    if !taken && !issues.errors.iter().any(|x| x.field == e.field) {
                        issues.errors.push(e);
                    }
                }
            }
            Err(e) => return Err(e),
        }
    }
    let req = &PolicyCheckRequest {
        policy: &known,
        ..*req
    };
    // Module checks: a field that the metadata rejected above gets no further error, and a check
    // reports only the first error of each of its fields. Errors on one field from two different
    // checks are all kept (D12), so what a policy shows does not depend on the order of the
    // modules. An identical error is kept once.
    let by_metadata: Vec<String> = issues.errors.iter().map(|e| e.field.clone()).collect();
    for check in app.contributions::<PolicyChecks>() {
        let mut own = PolicyIssues::default();
        (check.item())(ctx, req, &mut own)?;
        let mut fields: Vec<String> = Vec::new();
        for e in own.errors {
            if by_metadata.contains(&e.field) || fields.contains(&e.field) {
                continue;
            }
            fields.push(e.field.clone());
            if !issues
                .errors
                .iter()
                .any(|x| x.field == e.field && x.message == e.message)
            {
                issues.errors.push(e);
            }
        }
        issues.warnings.append(own.warnings);
    }
    Ok(issues)
}

/// Replaces the values in `extra` (the module sections and the flat keys of a policy) that the
/// options of the typed sections no longer allow (`PolicySection::RETIRED`) with their legal codes.
/// Returns each replaced value with the prefix of its section (`policy`, `policy.<key>`). The
/// record ([`AccountingPolicy::retire`]) and the input check of `policy.set` and of the wizard
/// share this rule, so the check judges the value that will be written.
pub(crate) fn retire_extra(
    app: &crate::app::App,
    extra: &mut Map<String, Value>,
) -> Vec<(String, crate::platform::policy::RetiredValue)> {
    let mut out = Vec::new();
    for reader in app.policy_readers().filter(|r| !r.retired.is_empty()) {
        let (done, prefix) = if reader.flat {
            (
                crate::platform::policy::retire(reader.retired, extra),
                "policy".to_string(),
            )
        } else {
            match extra.get_mut(reader.key) {
                Some(Value::Object(section)) => (
                    crate::platform::policy::retire(reader.retired, section),
                    format!("policy.{}", reader.key),
                ),
                _ => continue,
            }
        };
        out.extend(done.into_iter().map(|r| (prefix.clone(), r)));
    }
    out
}

/// What the metadata checks of the options read from the database: the context, the record being
/// checked and the editions already written ([`PolicyCheckRequest::written`]).
type PolicyBase<'a, 'c, 'r> = (
    &'a ReadCtx<'c>,
    &'a PolicyCheckRequest<'r>,
    &'a [AccountingPolicy],
);

/// Checks the module options in `extra` (the module sections and the flat keys of a policy, at
/// `root`: `policy`, `draft.policy`) against their metadata. Without the database (`base` is
/// `None`: the input check of `policy.set` and of the wizard), it runs every check that needs no
/// database and reports all errors together: the shape of a section, the kind of a value (an
/// enumeration named by the labels of its values, yes/no, a date, a number), the keys and the kinds
/// of the parts of a composite option. With the database (`check_policy`), it also reads references
/// and accounts, and checks the limits of numbers and the conditions of choice (softened for a
/// value that an edition already written has).
fn check_by_metadata(
    app: &crate::app::App,
    base: Option<PolicyBase<'_, '_, '_>>,
    extra: &Map<String, Value>,
    root: &str,
    issues: &mut PolicyIssues,
    unreadable: &mut Vec<String>,
) -> Result<()> {
    // Checks options against their metadata one holder at a time: a module section or a group of
    // options inside it (paths `policy.<module>.<name>`, `policy.<module>.<group>.<name>`). The
    // options of the accounting core are fields of the typed policy: reading the record checks
    // them, and `AccountingPolicy::validate` checks the rest.
    let mut holders: Vec<(String, String, Option<String>)> = Vec::new();
    for o in app.policy_options().filter(|o| !o.flat) {
        let h = (o.form_key(), o.module.clone(), o.group.clone());
        if !holders.contains(&h) {
            holders.push(h);
        }
    }
    for (holder, module, group) in holders {
        let options: Vec<&crate::platform::policy::PolicyOption> = app
            .policy_options()
            .filter(|o| !o.flat && o.form_key() == holder)
            .collect();
        let fields: Vec<FieldMeta> = options.iter().map(|o| o.field.clone()).collect();
        let mut values = Row::new();
        for o in &options {
            if let Some(v) = o.value_in(extra) {
                values.insert(o.field.name.clone(), v.clone());
            }
        }
        let shape_error = |path: String, label: &str| {
            FieldError::new(
                path,
                format!("Розділ «{label}» облікової політики має бути набором параметрів"),
            )
        };
        match extra.get(&module) {
            Some(section) if !section.is_object() && !section.is_null() => {
                if group.is_none() {
                    issues
                        .errors
                        .push(shape_error(format!("{root}.{module}"), &module));
                }
                continue;
            }
            Some(Value::Object(section)) => {
                if let Some(g) = &group
                    && let Some(v) = section.get(g)
                    && !v.is_object()
                    && !v.is_null()
                {
                    issues.errors.push(shape_error(
                        format!("{root}.{holder}"),
                        &format!("{module}.{g}"),
                    ));
                    unreadable.push(format!("{root}.{holder}"));
                    continue;
                }
            }
            Some(_) | None => {}
        }
        let at = base.map(|(ctx, req, editions)| {
            let written = editions
                .iter()
                .map(|w| {
                    options
                        .iter()
                        .filter_map(|o| {
                            o.value_in(&w.extra)
                                .map(|v| (o.field.name.clone(), v.clone()))
                        })
                        .collect()
                })
                .collect();
            (ctx, OptionsAt::of(req, written))
        });
        check_options(
            at.as_ref().map(|(ctx, at)| (*ctx, at)),
            &fields,
            &values,
            &format!("{root}.{holder}"),
            issues,
            unreadable,
        )?;
    }
    // The options of the flat sections that are not fields of the typed policy are top-level
    // keys of `extra` (`fxNonOperatingAccounts`): by their metadata as well (paths
    // `policy.<name>`).
    let flat: Vec<FieldMeta> = app
        .policy_options()
        .filter(|o| o.flat && extra.contains_key(&o.field.name))
        .map(|o| o.field.clone())
        .collect();
    if !flat.is_empty() {
        let mut values = Row::new();
        for f in &flat {
            if let Some(v) = extra.get(&f.name) {
                values.insert(f.name.clone(), v.clone());
            }
        }
        let at = base.map(|(ctx, req, editions)| {
            let written = editions
                .iter()
                .map(|w| {
                    flat.iter()
                        .filter_map(|f| w.extra.get(&f.name).map(|v| (f.name.clone(), v.clone())))
                        .collect()
                })
                .collect();
            (ctx, OptionsAt::of(req, written))
        });
        check_options(
            at.as_ref().map(|(ctx, at)| (*ctx, at)),
            &flat,
            &values,
            root,
            issues,
            unreadable,
        )?;
    }
    Ok(())
}

/// [`check_by_metadata`] without the database: the errors in the module options of `extra` that can
/// be found without it (`policy_input_errors` of `policy.set` and of the wizard), with paths
/// `root.…`.
pub(crate) fn option_input_errors(
    app: &crate::app::App,
    extra: &Map<String, Value>,
    root: &str,
) -> Vec<FieldError> {
    let mut issues = PolicyIssues::default();
    let mut unreadable = Vec::new();
    match check_by_metadata(app, None, extra, root, &mut issues, &mut unreadable) {
        Ok(()) => issues.errors,
        // Nothing is read without the database, so a failure is a defect of the metadata: report it
        // on the policy instead of losing it.
        Err(e) => vec![FieldError::new(root, e.to_string())],
    }
}

/// The context of an option check: the organization (for its settings), the first day of the
/// edition (the conditions of choice of an account option read both) and the values of the same
/// options in the editions already written ([`PolicyCheckRequest::written`]).
struct OptionsAt {
    org: Id,
    valid_from: NaiveDate,
    written: Vec<Row>,
}

impl OptionsAt {
    fn of(req: &PolicyCheckRequest<'_>, written: Vec<Row>) -> Self {
        OptionsAt {
            org: req.org,
            valid_from: req.valid_from,
            written,
        }
    }

    /// Whether an edition already written has this value for the option `name`.
    fn kept(&self, name: &str, value: Option<&Value>) -> bool {
        value.is_some_and(|v| self.written.iter().any(|w| w.get(name) == Some(v)))
    }
}

/// Checks the option values of one section against their metadata:
/// - the kind of each value, a list element by element (`FieldMeta::multiple`);
/// - the parts of a composite option: an object with only the declared parts, each checked by its
///   own metadata (`statements.editionOverride.1-м`);
/// - the limits of a number ([`crate::platform::policy::number_limits`]: `range`, `min`, `max` and
///   the greatest value from a setting of the program, `payroll.unionDuesPercent`);
/// - the conditions of choice of an account (`$leaf`: an account that entries are posted to has no
///   subaccounts, [`crate::meta::choice::validate_policy_options`]).
///
/// All errors are returned together (1001, paths `<prefix>.<name>`), one per field, from the first
/// check that rejects it.
///
/// Without the database (`base` is `None`), only the kinds and the parts of composite options are
/// checked ([`check_by_metadata`]).
fn check_options(
    base: Option<(&ReadCtx<'_>, &OptionsAt)>,
    fields: &[FieldMeta],
    values: &Row,
    prefix: &str,
    issues: &mut PolicyIssues,
    unreadable: &mut Vec<String>,
) -> Result<()> {
    let before = issues.errors.len();
    match base {
        Some((ctx, _)) => crate::validation::validate_values(
            ctx,
            fields,
            values,
            prefix,
            None,
            false,
            &mut issues.errors,
        )?,
        None => crate::validation::validate_kinds(fields, values, prefix, &mut issues.errors)?,
    }
    name_enum_values(fields, values, prefix, &mut issues.errors[before..]);
    // A field the kind check refused gets no second error.
    let refused = |errors: &[FieldError]| -> Vec<String> {
        errors
            .iter()
            .skip(before)
            .map(|e| e.field.clone())
            .collect()
    };
    let kind_refused = refused(&issues.errors);
    unreadable.extend(kind_refused.iter().cloned());
    let unrefused: Vec<FieldMeta> = fields
        .iter()
        .filter(|f| !kind_refused.contains(&format!("{prefix}.{}", f.name)))
        .cloned()
        .collect();
    let (refused, unrefused) = match base {
        Some((ctx, at)) => {
            let refused = check_with_base(ctx, at, unrefused.clone(), values, prefix, issues)?;
            let after_base = unrefused
                .into_iter()
                .filter(|f| !refused.contains(&format!("{prefix}.{}", f.name)))
                .collect();
            (refused, after_base)
        }
        None => (Vec::new(), unrefused),
    };
    for f in &unrefused {
        let path = format!("{prefix}.{}", f.name);
        if refused.contains(&path)
            || issues.errors.iter().skip(before).any(|e| e.field == path)
            || f.kind != crate::meta::FieldKind::Composite
        {
            continue;
        }
        if let Some(v) = values.get(&f.name).filter(|v| !v.is_null()) {
            let parts_before = issues.errors.len();
            match (f.multiple, v) {
                // A table on the form (a list of groups, `closing.doubtfulDebts.agingBuckets`):
                // check every row against the parts.
                (true, Value::Array(rows)) => {
                    for (i, row) in rows.iter().enumerate() {
                        check_parts(base, f, row, &format!("{path}[{i}]"), issues, unreadable)?;
                    }
                }
                _ => check_parts(base, f, v, &path, issues, unreadable)?,
            }
            // A composite value with a wrong part is not read by its module.
            if issues.errors.len() > parts_before {
                unreadable.push(path);
            }
        }
    }
    Ok(())
}

/// Rewords the error for a value outside an option's enumeration the way the core words such errors
/// ([`rpc_kit::shape::not_allowed_message`]): the label of the option and the allowed codes with
/// their labels
/// (`Сплата ЄСВ за себе: значення «weekly» не підходить. Допустимі значення: MONTHLY — …`).
fn name_enum_values(fields: &[FieldMeta], values: &Row, prefix: &str, errors: &mut [FieldError]) {
    for e in errors {
        if e.code.as_deref() != Some("NOT_ALLOWED_VALUE") {
            continue;
        }
        let Some(f) = fields
            .iter()
            .find(|f| format!("{prefix}.{}", f.name) == e.field)
        else {
            continue;
        };
        let Some(allowed) = &f.enum_values else {
            continue;
        };
        let ok = |v: &Value| {
            v.as_str()
                .is_some_and(|s| allowed.iter().any(|a| a.value == s))
        };
        // The value refused: an element of a list (`FieldMeta::multiple`) or the value itself.
        let value = match values.get(&f.name) {
            Some(Value::Array(items)) if f.multiple => items.iter().find(|v| !ok(v)),
            other => other,
        };
        let Some(value) = value else { continue };
        let list: Vec<(String, Option<String>)> = allowed
            .iter()
            .map(|a| {
                // An account label repeats its code («949 «Інші витрати…»»), so keep the name only,
                // dropping a dash after the code as well («901 — собівартість…»).
                let label = match a.label.strip_prefix(&format!("{} ", a.value)) {
                    Some(name) => name.trim_start_matches(['—', ' ']).trim(),
                    None => a.label.trim(),
                };
                let label = Some(label.to_string()).filter(|l| !l.is_empty() && *l != a.value);
                (a.value.clone(), label)
            })
            .collect();
        e.message = rpc_kit::shape::not_allowed_message(&f.label, value, &list);
    }
}

/// The checks of [`check_options`] that read the database, for the fields that the kind check did
/// not reject (`unrefused`): the limits of numbers, the conditions of choice and the values that an
/// edition already written has. Returns the fields they rejected.
fn check_with_base(
    ctx: &ReadCtx<'_>,
    at: &OptionsAt,
    unrefused: Vec<FieldMeta>,
    values: &Row,
    prefix: &str,
    issues: &mut PolicyIssues,
) -> Result<Vec<String>> {
    let before = issues.errors.len();
    let refused = |errors: &[FieldError]| -> Vec<String> {
        errors
            .iter()
            .skip(before)
            .map(|e| e.field.clone())
            .collect()
    };
    let app = ctx.app();
    let mut setting_max = |code: &str| -> Result<crate::platform::policy::SettingMax> {
        let def = app.setting_def(code).ok_or_else(|| {
            Error::internal(format!(
                "межа опції облікової політики — невідоме налаштування програми «{code}»"
            ))
        })?;
        let current = ctx.setting_value(&def, Some(&at.org))?;
        let max = current.value.as_i64().ok_or_else(|| {
            Error::internal(format!(
                "налаштування «{code}» — межа опції облікової політики — не ціле число: {}",
                current.value
            ))
        })?;
        Ok((max, def.label.to_string()))
    };
    let unrefused_all = unrefused.clone();
    issues.errors.extend(crate::platform::policy::number_limits(
        &unrefused,
        values,
        prefix,
        &mut setting_max,
    )?);
    let refused = refused(&issues.errors);
    let unrefused: Vec<FieldMeta> = unrefused
        .into_iter()
        .filter(|f| !refused.contains(&format!("{prefix}.{}", f.name)))
        .collect();
    let mut choice_warnings = Vec::new();
    crate::meta::choice::validate_policy_options(
        ctx,
        &unrefused,
        values,
        prefix,
        (at.org, at.valid_from),
        &mut issues.errors,
        &mut choice_warnings,
    )?;
    issues
        .warnings
        .append(crate::notice::Notices::made(choice_warnings));
    // A value that an edition already written has is not rejected by the metadata limits or a
    // condition of choice, because an earlier release did not run these checks (an account with
    // subaccounts, a number bound that no module checked): the record could not be saved again
    // without changing the stored data. It only raises a warning to fix the value. A bound that
    // comes from a setting of the program applies to every record, though, so narrowing the setting
    // rejects a value written earlier.
    let mut kept_errors = Vec::new();
    for e in issues.errors.drain(before..) {
        let f = unrefused_all
            .iter()
            .find(|f| format!("{prefix}.{}", f.name) == e.field);
        let of_setting = f.is_some_and(|f| {
            f.constraints
                .as_ref()
                .is_some_and(|c| c.max_setting.is_some())
                && e.code.as_deref() == Some("TOO_HIGH")
        });
        match f {
            Some(f) if !of_setting && at.kept(&f.name, values.get(&f.name)) => {
                issues.warnings.put(
                    crate::notice::Notice::new(
                        crate::notice::EngineRecordNotice::PolicyKeptValueInvalid,
                        format!(
                            "{} — значення з уже записаної редакції: запис його приймає, виправте",
                            e.message
                        ),
                    )
                    .at(e.field),
                );
            }
            Some(_) | None => kept_errors.push(e),
        }
    }
    issues.errors.extend(kept_errors);
    Ok(refused)
}

/// Checks the value of a composite option: an object with only its parts, each checked against its
/// metadata (path `<option>.<part>`); any other key is `UNKNOWN_FIELD`. A stored policy never holds
/// a composite value as a line of text: the option has always had parts.
fn check_parts(
    base: Option<(&ReadCtx<'_>, &OptionsAt)>,
    f: &FieldMeta,
    v: &Value,
    path: &str,
    issues: &mut PolicyIssues,
    unreadable: &mut Vec<String>,
) -> Result<()> {
    let Value::Object(parts) = v else {
        issues.errors.push(FieldError::new(
            path,
            format!("Поле «{}»: очікується набір значень", f.label),
        ));
        return Ok(());
    };
    for name in parts.keys() {
        if !f.parts.iter().any(|p| &p.name == name) {
            issues.errors.push(
                FieldError::new(
                    format!("{path}.{name}"),
                    format!(
                        "Облікова політика, параметр «{}»: невідомий ключ «{name}»",
                        f.label
                    ),
                )
                .with_code(crate::platform::meta::unknown_keys::UNKNOWN_FIELD),
            );
        }
    }
    // The previous release already checked the parts of a composite value, so none of them is
    // exempt as a kept value.
    let parts_at = base.map(|(ctx, at)| {
        (
            ctx,
            OptionsAt {
                written: Vec::new(),
                ..*at
            },
        )
    });
    check_options(
        parts_at.as_ref().map(|(ctx, at)| (*ctx, at)),
        &f.parts,
        parts,
        path,
        issues,
        unreadable,
    )
}

/// `{before, after}` of only the keys that differ (the accounting policy).
fn changed_keys(before: &Value, after: &Value) -> (Value, Value) {
    let (mut b, mut a) = (serde_json::Map::new(), serde_json::Map::new());
    let empty = serde_json::Map::new();
    // saturate: a policy is written as an object; another value has no keys to compare
    let bo = before.as_object().unwrap_or(&empty);
    // saturate: as above
    let ao = after.as_object().unwrap_or(&empty);
    for k in bo.keys().chain(ao.keys()) {
        if b.contains_key(k) || a.contains_key(k) {
            continue;
        }
        let (x, y) = (bo.get(k), ao.get(k));
        if x != y {
            // saturate: a key of one side only is `null` on the other (the journal shows it so)
            b.insert(k.clone(), x.cloned().unwrap_or(Value::Null));
            // saturate: as above
            a.insert(k.clone(), y.cloned().unwrap_or(Value::Null));
        }
    }
    (Value::Object(b), Value::Object(a))
}

/// Inventory valuation method. The type has no default: a new organization gets the default from
/// the option's metadata ([`AccountingPolicy::default`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum InventoryMethod {
    Fifo,
    Average,
}

/// Accounting policy. The module sections and the other declared keys are kept in a private record.
/// A section is read only by [`AccountingPolicy::section`], which applies its typed structure, the
/// defaults of its metadata and its rules (the `policy-readers` rule of `cargo xtask check-deps`
/// forbids reading by a string key), and written by [`AccountingPolicy::set_section`]. `policy.set`
/// rejects a key that is not declared ([`check_policy`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", default)]
#[schemars(rename = "Policy")]
pub struct AccountingPolicy {
    pub inventory_method: InventoryMethod,
    pub allow_negative_stock: bool,
    pub close79_monthly: bool,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

impl Default for AccountingPolicy {
    fn default() -> Self {
        AccountingPolicy {
            inventory_method: InventoryMethod::Fifo,
            allow_negative_stock: false,
            close79_monthly: false,
            extra: Map::new(),
        }
    }
}

impl AccountingPolicy {
    /// The typed view of a policy record: the defaults for what the record does not set.
    pub fn from_record(record: &Policy) -> Result<Self> {
        if record.record().is_empty() && record.valid_from.is_none() {
            return Ok(AccountingPolicy::default());
        }
        // One form for every key: `policy.set` writes only the nested form, so a flat key of a
        // module section (`"closing.deferredTax"`) in a stored record was written bypassing it. It
        // is rejected here, where every stored record is read, because the typed readers (which
        // read the nested form only) would silently read it as «not set».
        if let Some(flat) = record.record().keys().find(|k| k.contains('.')) {
            return Err(Error::internal(format!(
                "облікова політика з {} містить ключ «{flat}» у плоскій формі: запишіть політику заново (policy.set переносить його в розділ)",
                record
                    .valid_from
                    .map_or_else(|| "початку".to_string(), kernel::format_date_ua)
            )));
        }
        Ok(serde_json::from_value(Value::Object(
            record.record().clone(),
        ))?)
    }

    /// The checks of the typed record beyond what its types guarantee. The core options are an
    /// enumeration and two flags, so their types are the whole check and nothing is left here;
    /// module options are checked by their owners ([`PolicyChecks`]).
    pub fn validate(&self) -> Result<()> {
        Ok(())
    }

    /// Returns the section `T` of the policy. This is the only reader of a section: it takes the
    /// stored object under the section's key (the top-level keys for a flat section), gives every
    /// unset option its metadata default and checks the rules of the section. `policy.set` rejects
    /// what cannot be read, so an error here means a record written bypassing it.
    pub fn section<T: PolicySection>(&self) -> Result<T> {
        if T::FLAT {
            return read_section::<T>(Some(&self.extra));
        }
        match self.extra.get(T::KEY) {
            None | Some(Value::Null) => read_section::<T>(None),
            Some(Value::Object(o)) => read_section::<T>(Some(o)),
            Some(other) => Err(Error::field(
                format!("policy.{}", T::KEY),
                format!(
                    "Розділ «{}» облікової політики має бути набором параметрів, а не {other}",
                    T::KEY
                ),
            )),
        }
    }

    /// Writes the section `T` (for the wizard of a new organization, a template or an import): its
    /// options as `T` writes them, in the nested form of the record. Keys of the section that `T`
    /// does not know are kept.
    pub fn set_section<T: PolicySection>(&mut self, value: &T) {
        let row = crate::platform::policy::write_section(value);
        if T::FLAT {
            self.extra.extend(row);
            return;
        }
        let entry = self
            .extra
            .entry(T::KEY.to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        match entry {
            Value::Object(o) => o.extend(row),
            Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::String(_)
            | Value::Array(_) => {
                *entry = Value::Object(row);
            }
        }
    }

    /// Merges a section given as JSON (a template or the wizard's draft: `{"vat": {…}}`) into the
    /// record: the keys of `value` replace those of the section. `policy.set` normalizes a flat
    /// `module.name` key like any other.
    pub fn merge_json(&mut self, section: &str, value: Value) {
        match (self.extra.get_mut(section), value) {
            (Some(Value::Object(own)), Value::Object(new)) => own.extend(new),
            (_, v) => {
                self.extra.insert(section.to_string(), v);
            }
        }
    }

    /// The policy with every flat key of a module section (`"closing.deferredTax"`) moved into its
    /// section, the only form that `policy.set` writes and the readers read.
    pub fn normalized(&self, app: &crate::app::App) -> AccountingPolicy {
        let mut out = self.clone();
        let sections: Vec<String> = app
            .policy_options()
            .filter(|o| !o.flat)
            .map(|o| o.module.clone())
            .chain(app.policy_keys().filter_map(|k| k.section.clone()))
            .collect();
        normalize_flat_keys(&mut out.extra, &|s| sections.iter().any(|x| x == s));
        out
    }

    /// Replaces the values that the typed sections' options no longer allow
    /// (`PolicySection::RETIRED`) with their legal codes. Returns a notice for each replaced value,
    /// at its path (`engine.policy_value_retired`).
    pub fn retire(&mut self, app: &crate::app::App) -> Vec<Notice> {
        retire_extra(app, &mut self.extra)
            .into_iter()
            .map(|(prefix, r)| {
                Notice::new(
                    EnginePolicyNotice::PolicyValueRetired,
                    format!(
                        "Значення «{}» вилучено: {}. Записано «{}»",
                        r.from, r.why, r.to
                    ),
                )
                .at(format!("{prefix}.{}", r.path))
            })
            .collect()
    }

    /// The flat keys of module sections that the record still keeps (`"closing.deferredTax"`), from
    /// a policy written before the keys were normalized (used by the database integrity check).
    pub fn flat_module_keys(&self, app: &crate::app::App) -> Vec<String> {
        let normalized = self.normalized(app);
        self.extra
            .keys()
            .filter(|k| !normalized.extra.contains_key(*k))
            .cloned()
            .collect()
    }
}

/// The policy section «Податки» (`policy.tax.*`): tax calendar options that are the same for a
/// legal entity and a FOP.
pub const TAX_SECTION: &str = TaxOptions::KEY;

/// The title of [`TAX_SECTION`] on the policy form and in the order on the accounting policy.
pub const TAX_SECTION_LABEL: &str = "Податки";

/// The options of the section «Податки» (`policy.tax.*`), read by
/// `crate::calendar::PaymentCount::of_policy`.
#[derive(DocFields, PolicySection, Debug, Clone, PartialEq)]
#[policy(section = "tax")]
pub struct TaxOptions {
    /// The 10 days of payment count from the deadline of filing moved off a day off.
    #[field(
        label = "Строк сплати — від граничного строку подання декларації, перенесеного з вихідного",
        default_value(json!(false)),
        hint = "Для всіх строків сплати від граничного строку подання декларації: єдиний податок і ВЗ ФОП, податки з невиплаченого доходу (пп. 168.1.5 ПКУ), податок на виведений капітал, екоподаток і рентна плата. Типово — від неперенесеного дня, як календар ДПС (п. 57.1, 49.20 ПКУ)"
    )]
    // The term of payment of a tax is not an element of the accounting policy (Закон № 996-XIV
    // ст. 1): numbered, not printed.
    #[option(org_setting, amounts)]
    pub payment_due_from_moved_deadline: bool,
}

/// Section 16 of the order, «Податки». Its option sets the day from which the 10 days to pay after
/// the filing deadline of a return are counted (ПКУ п. 57.1 абз. 1, п. 49.20; the norm can be read
/// either way). It governs the payment terms of the single tax, of taxes on income accrued but not
/// paid (пп. 168.1.5), of the tax on withdrawn capital, of the environmental tax and of rent, so it
/// is the same for every organization. A tax payment term is not an element of the accounting
/// policy (Закон № 996-XIV ст. 1), so the clause is numbered but not printed, and the section has
/// no printed clause.
fn register_tax_section(app: &mut CoreBuilder<'_>) {
    app.policy(crate::app::Policy::section(
        PolicyOrderSection::new(TAX_SECTION, 16, TAX_SECTION_LABEL).printed(false),
    ));
    app.policy(crate::app::Policy::typed::<TaxOptions>(|_, f| {
        f.clause(1).norm("ПКУ", "п. 57.1 абз. 1, п. 49.20").into()
    }));
}

/// The policy section with the details of its approval (`policy.engine.*`).
pub const APPROVAL_SECTION: &str = OrderRequisites::KEY;

/// The title of [`APPROVAL_SECTION`] on the policy form (`moduleLabel` of its options).
pub const ORDER_REQUISITES_LABEL: &str = "Реквізити наказу";

/// The details of the order on the accounting policy (`policy.engine.*`): its number, date and
/// place, and the ground of a change during a year. They are not clauses of the order but details
/// of the order itself, so they form a separate group on the policy form, titled by what they are.
#[derive(DocFields, PolicySection, Debug, Clone, PartialEq)]
#[policy(section = "engine", label = "Реквізити наказу")]
pub struct OrderRequisites {
    #[field(
        label = "Наказ про облікову політику: номер",
        hint = "Порожньо — політика типова, не затверджена наказом (Закон № 996-XIV ст. 8 ч. 5; МР № 635 п. 1.3)"
    )]
    #[option(org_setting)]
    pub order_number: Option<String>,
    #[field(label = "Наказ про облікову політику: дата")]
    #[option(org_setting)]
    pub order_date: Option<NaiveDate>,
    /// The place where the order is drawn up. It is a detail of an administrative document under
    /// ДСТУ 4163:2020, a voluntary standard rather than a legal requirement (its text is not
    /// checked, unverified).
    #[field(
        label = "Наказ про облікову політику: місце складання",
        hint = "Населений пункт, у якому видано наказ: друкується в його заголовку"
    )]
    #[option(org_setting)]
    pub order_place: Option<String>,
    #[field(
        label = "Підстава зміни облікової політики",
        ctor = text,
        hint = "Для редакції не з 1 січня: зміна статутних вимог, вимог органу регулювання, НП(С)БО або достовірніше відображення подій (НП(С)БО 6 п. 9)"
    )]
    #[option(org_setting)]
    pub change_ground: Option<String>,
}

/// The details of the order on the accounting policy (`policy.engine.*`): its number, date and
/// place, and the ground of a change during a year.
pub const ORDER_NUMBER: &str = OrderRequisites::F.order_number.name();
pub const ORDER_DATE: &str = OrderRequisites::F.order_date.name();
pub const ORDER_PLACE: &str = OrderRequisites::F.order_place.name();
pub const CHANGE_GROUND: &str = OrderRequisites::F.change_ground.name();

/// The section of the accounting core's options in the order on the accounting policy and in
/// `meta.policyOptions`. Their values are the flat keys of the record (`policy.<name>`).
pub const CORE_SECTION: &str = "core";

/// The accounting core's options as clauses 1.1, 1.2 and 1.3 of the order, with the labels that the
/// policy form shows and hints citing the norms. The names are the keys of [`AccountingPolicy`],
/// and the defaults are those of [`AccountingPolicy::default`]. The norms are checked against the
/// primary sources in the redaction in force on 13.11.2026. Clause 1.2 is a control of the program,
/// not an element of the accounting policy (Закон № 996-XIV ст. 1; МР № 635 п. 1.3), so it is
/// numbered but not printed. Module options are clauses of the sections of their owners.
fn core_options() -> Vec<crate::platform::policy::NumberedOption> {
    vec![
        FieldMeta::enumeration(
            "inventoryMethod",
            "Оцінка запасів при вибутті",
            &[
                ("FIFO", "ФІФО"),
                ("AVERAGE", "Середньозважена собівартість"),
            ],
        )
        .required()
        .default_value(json!("FIFO"))
        .hint("Метод оцінки вибуття запасів (НП(С)БО 9 п. 16)")
        .clause(1)
        // The inventory valuation method: the wizard asks for it.
        .setup()
        // A new organization with production gets the weighted average (НП(С)БО 9 п. 16 allows the
        // choice), otherwise the default of the metadata.
        .default_by(crate::platform::policy::ProfileDefault(|p| {
            p.holds(crate::ProfileFlag::HasProduction)
                .then(|| json!("AVERAGE"))
        }))
        .norm_verified("НП(С)БО 9 «Запаси»", "п. 16", 2023, 1, 1)
        // НП(С)БО 9 gives two ways to compute the weighted average: п. 18, by the month, and п. 19,
        // «оцінка кожної операції з вибуття … на дату операції»; МР № 635 п. 2.1 names the
        // periodicity an element of the policy. The program uses the moving average of п. 19
        // (`mod-inventory` calculator `inventory.costing`), so the order states it with the method
        // (redaction of 01.01.2023)
        .value_note(
            "AVERAGE",
            "на дату кожної операції з вибуття запасів за п. 19 НП(С)БО 9",
        ),
        FieldMeta::boolean("allowNegativeStock", "Дозволити від'ємні залишки запасів")
            .default_value(json!(false))
            .hint("Діє лише на складах виду «Роздрібний» і в магазинах: на оптовому складі документ, що списує більше за залишок, не проводиться за будь-якої політики. Продавати можна лише товари, відображені в обліку (Закон № 265/95-ВР, ст. 3 п. 12)")
            .clause(2)
            // A negative balance is possible only in retail, so the option is meaningless to an
            // organization without it.
            .applies(crate::Visibility::flag(crate::ProfileFlag::HasRetail))
            // A control of the program, not an element of the policy: the cost written off comes
            // out the same once the receipt arrives (costing recalculates the issue).
            .class(OptionClass::OrgSetting)
            .amounts(false),
        FieldMeta::boolean("close79Monthly", "Закривати рахунок 79 щомісяця")
            .default_value(json!(false))
            .hint("Сальдо рахунку 79 переноситься на рахунок 44 щомісяця; інакше — під час закриття грудня")
            .clause(3)
            // «Сальдо рахунку при його закритті списується на рахунок 44»: the Instruction names no
            // period, so the enterprise sets it (a procedure of the accounting policy, Закон
            // № 996-XIV ст. 1). The income and expense accounts are closed to 79 «щорічне або
            // щомісячне» (клас 7), «у кінці звітного року або щомісяця» (клас 9); the program does
            // it monthly (redaction of 23.12.2025)
            .norm_verified("Інструкція № 291", "рахунок 79", 2025, 12, 23),
    ]
}

/// The typical accounting policy of a new organization and the details of its approval: whoever
/// creates an organization — the wizard, `catalog.save`, a demo template, an import — its policy is
/// recorded from the first day of accounting (`accountingStartDate`; without it — from the earliest
/// date), so the accountant sees it on «Облікова політика» and changes it before the first document
/// instead of the program silently using the defaults. The policy is an administrative document of
/// the enterprise (Закон № 996-XIV ст. 8 ч. 5; МР № 635 п. 1.3): the number and the date of the
/// order are details of the record (empty — «типова, не затверджена наказом»; no order is needed
/// before the first document). A version from a day other than 1 January of an organization that
/// has an earlier one is a change during the year (НП(С)БО 6 п. 9, пп. 10–14): allowed, with a
/// warning that names its ground (`changeGround`); a closed period is refused by `policy.set`
/// itself. Whether the control key of `stock` (`warehouse`, `item`) is on a warehouse of the kind
/// «Роздрібний» — the scope of `allowNegativeStock` ([`crate::AppBuilder::negative_scope`]).
fn retail_warehouse(
    ctx: &ReadCtx<'_>,
    _org: &Id,
    dims: &serde_json::Map<String, Value>,
) -> crate::Result<bool> {
    // A key without a warehouse (null in the ledger control, "" in the closing checks, which read
    // the dimension as text) is not a retail warehouse, so the control stays.
    let Some(text) = dims
        .get("warehouse")
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
    else {
        return Ok(false);
    };
    let id = Id::parse(text)
        .map_err(|_| Error::internal(format!("ключ залишку без складу: «{text}»")))?;
    Ok(match ctx.catalog_item_opt(&id)? {
        Some(w) => {
            w.data_draft::<crate::accounting::catalogs::WarehouseData>()
                .strict()?
                .kind
                == Some(crate::accounting::catalogs::WarehouseKind::Retail)
        }
        None => false,
    })
}

/// A derived flag of an organization's profile: some version of its accounting policy allows
/// negative stock (`allowNegativeStock`). Only then may a `stock` or `retail.stock` balance go
/// below zero, because the registers reject it otherwise (`unless_policy("allowNegativeStock")`).
/// So the signals of negative balances are shown only to such an organization; others never see
/// them (their count is always zero). Any version counts, not just today's: a balance that went
/// negative while the policy allowed it stays negative after the policy forbids it.
pub const NEGATIVE_STOCK_ALLOWED: &str = "negativeStockAllowed";

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    // Temporary: `allowNegativeStock` lifts the control of `stock` only on a retail warehouse. A
    // negative balance is possible only in retail; no norm allows it anywhere, and the only direct
    // ban concerns retail (Закон № 265/95-ВР ст. 3 п. 12)
    app.negative_scope(crate::accounting::stock::register::STOCK, retail_warehouse);
    // The derived flag of the profile [`NEGATIVE_STOCK_ALLOWED`].
    app.org_profile_hook(|ctx, org, profile| {
        // The flag of the accounting core (a field of the typed record) in any edition; an edition
        // that cannot be read is an error that names it, not «від'ємні залишки не дозволено».
        let mut allowed = false;
        for r in ctx.info_history(ACCOUNTING_POLICY, Some(&org.id), &[])? {
            let edition = crate::platform::policy::Policy::of_record(r.period, &r.value)?;
            // The flag the control of `stock` names (`unless_policy`, the option of the core).
            allowed |= edition.negative_allowed("allowNegativeStock")?;
        }
        profile.insert(NEGATIVE_STOCK_ALLOWED.into(), json!(allowed));
        Ok(())
    });
    // Section 1 of the order: the options of the accounting core (flat keys of the record) and the
    // form of accounting. The order names only what the law leaves to the enterprise (МР № 635
    // п. 1.3, recommendations: methods with more than one variant in the normative acts; a method
    // that the law fixes in one way is not a clause). So a fixed clause is a method for which the
    // law gives a choice and the program supports only one variant. The list of fixed clauses is
    // minimal and open.
    app.policy(crate::app::Policy::section(
        PolicyOrderSection::new(CORE_SECTION, 1, "Основні положення").flat(),
    ));
    for option in core_options() {
        app.policy(crate::app::Policy::clause_in(CORE_SECTION, option));
    }
    // 1.6: the non-operating monetary items of the exchange differences (a top-level key)
    crate::accounting::fx::revaluation::register_policy(app);
    app.policy(crate::app::Policy::statement(
        CORE_SECTION,
        4,
        "accountingForm",
        "Бухгалтерський облік вести за журнально-ордерною формою із застосуванням комп'ютерної програми; регістри бухгалтерського обліку складати за формами журналів, відомостей і Головної книги",
        // Закон № 996-XIV ст. 8 ч. 5 абз. 3: the enterprise itself chooses the form of accounting
        // (checked against the redaction of 01.04.2026); the program keeps the registers of наказ
        // Мінфіну від 29.12.2000 № 356
        Some(Basis::verified(
            "Закон № 996-XIV",
            "ст. 8 ч. 5 абз. 3",
            2026,
            4,
            1,
        )),
    ));
    // Clause 1.5: Інструкція № 291 allows income (клас 7: «щорічне або щомісячне віднесення суми
    // чистого доходу на рахунок 79») and expenses (клас 9: «у кінці звітного року або щомісяця») to
    // be closed to 79 yearly or monthly. The program closes them every month (a month closing step
    // before `close_79`), so this is a fixed clause, and 1.3 covers only 79 → 44. The text follows
    // the redaction of 23.12.2025.
    app.policy(crate::app::Policy::statement(
        CORE_SECTION,
        5,
        "incomeExpenseClosing",
        "Сальдо рахунків обліку доходів (клас 7) і витрат (клас 9) списувати на рахунок 79 «Фінансові результати» щомісяця",
        Some(Basis::verified(
            "Інструкція № 291",
            "клас 7, клас 9",
            2025,
            12,
            23,
        )),
    ));
    // The details of the order itself are not its clauses, so they form a separate group on the
    // policy form, titled by what they are rather than by the module
    app.policy(crate::app::Policy::typed::<OrderRequisites>(|_, f| {
        f.into()
    }));
    app.contribute_arc::<PolicyChecks>(Arc::new(|ctx, req, issues| {
        // A change during a year (НП(С)БО 6 п. 9, пп. 10–14; МР № 635 пп. 3.2–3.3) is allowed, with
        // a warning about its ground. It counts as a change only if the policy was already applied:
        // there is an earlier version and a posted operation of the organization before the new
        // date (the typical policy is edited freely until the first document; the opening balances
        // post against 00 the day before the start and are not operations).
        if changes_during_year(ctx, &req.org, req.valid_from)? {
            let ground = req
                .policy
                .section::<OrderRequisites>()?
                .change_ground
                .is_some_and(|v| !v.trim().is_empty());
            let from = kernel::format_date_ua(req.valid_from);
            issues.notice(
                if ground {
                    Notice::new(
                        EnginePolicyNotice::PolicyChangedDuringYear,
                        format!(
                            "Облікову політику змінено з {from} — не з початку року (НП(С)БО 6 п. 9): зміну і її вплив розкривають у примітках до звітності"
                        ),
                    )
                } else {
                    Notice::new(
                        EnginePolicyNotice::PolicyChangeGroundMissing,
                        format!(
                            "Облікову політику змінено з {from} — не з початку року: вкажіть підставу зміни (НП(С)БО 6 п. 9)"
                        ),
                    )
                }
                .at(format!("policy.{APPROVAL_SECTION}.{CHANGE_GROUND}")),
            );
        }
        Ok(())
    }));
    register_tax_section(app);
    // The policy sections for the accounts of goods and services and of settlements (17, 18).
    crate::accounting::stock::accounts::register(app);
    crate::accounting::settlements::accounts::register(app);
    // The typical policy of a new organization: a core extension on the organization card.
    crate::platform::extension::register::<
        crate::accounting::extensions::organization::TypicalPolicyOfNew,
    >(app.app());
}

/// A new organization gets the typical policy from the first day of the month its accounting
/// starts, on the event `Created` of
/// [`crate::accounting::extensions::organization::TypicalPolicyOfNew`].
pub(crate) fn record_for_new(ctx: &mut WriteCtx<'_>, org: &CatalogItem) -> Result<()> {
    use chrono::Datelike;
    // Закон № 996-XIV поширюється на юридичних осіб (ст. 2 ч. 1, unverified): a ФОП keeps
    // the records of the Tax Code, not an accounting policy (as the wizard does)
    if crate::accounting::catalogs::OrgKind::of(org)? != crate::accounting::catalogs::OrgKind::Legal
    {
        return Ok(());
    }
    // The first day of accounting; if unknown, start from the earliest date, so that the typical
    // version never shadows an earlier one that the accountant sets.
    let start = match org.data.get_date("accountingStartDate")? {
        Some(d) => d,
        // saturate: the first day of the earliest year (a constant date, always valid)
        None => NaiveDate::from_ymd_opt(kernel::MIN_YEAR, 1, 1).unwrap_or(NaiveDate::MIN),
    };
    // saturate: the first day of the month of a valid date is valid
    let from = NaiveDate::from_ymd_opt(start.year(), start.month(), 1).unwrap_or(start);
    record_typical_policy(ctx, &org.id, from)
}

/// Whether an edition from `valid_from` changes, during a year, a policy already applied (НП(С)БО 6
/// п. 9, пп. 10–14; МР № 635 пп. 3.2–3.3): it does not start on 1 January, and the organization has
/// an earlier version and a posted operation before that date (the typical policy is edited freely
/// until the first document; the opening balances post against 00 the day before the start and are
/// not operations). `policy.set` then warns, and the order asks for the ground of the change.
pub(crate) fn changes_during_year(
    ctx: &dyn crate::posting::PostingReads,
    org: &Id,
    valid_from: NaiveDate,
) -> Result<bool> {
    use chrono::Datelike;
    if valid_from.month() == 1 && valid_from.day() == 1 {
        return Ok(false);
    }
    // The core reads its own tables, read-only (`own_tables().core()`).
    Ok(ctx.own_tables().core().prepare_cached("SELECT EXISTS(SELECT 1 FROM pri_core_info_records WHERE register = ?1 AND org_id = ?2 AND period < ?3)
            AND EXISTS(SELECT 1 FROM pri_core_documents d WHERE d.org_id = ?2 AND d.date < ?3
                         AND d.status = ?5 AND d.deletion_mark = 0
                         AND NOT EXISTS (SELECT 1 FROM led_core_gl_entries g WHERE g.recorder_id = d.id
                                           AND (g.dr_account = ?4 OR g.cr_account = ?4)))")?
        .query_row(rusqlite::params![
            ACCOUNTING_POLICY,
            org,
            valid_from,
            crate::accounting::docs::OPENING_ACCOUNT,
            crate::DocStatus::Posted.sql()
        ],
        |r| r.get(0),
    )?)
}

/// Records the typical policy of a new organization from `from` (the first day of a month), unless
/// it already has a policy. It skips module checks and recalculation, because the organization has
/// no documents yet.
fn record_typical_policy(ctx: &mut WriteCtx<'_>, org: &Id, from: NaiveDate) -> Result<()> {
    let recorded: bool = ctx
        .conn()
        .prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM pri_core_info_records WHERE register = ?1 AND org_id = ?2)",
        )?
        .query_row(rusqlite::params![ACCOUNTING_POLICY, org], |r| r.get(0))?;
    if recorded {
        return Ok(());
    }
    ctx.set_core_info(
        ACCOUNTING_POLICY,
        Some(org),
        from,
        &[],
        serde_json::to_value(AccountingPolicy::default())?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The only reader of a section takes the stored nested object, with the defaults of its
    /// metadata for what is not set.
    #[test]
    fn a_section_reads_with_the_defaults_of_its_metadata() {
        let p: AccountingPolicy = serde_json::from_value(json!({
            "tax": {"paymentDueFromMovedDeadline": true},
            "engine": {"orderNumber": "12-ОП", "orderDate": "2026-01-02"}
        }))
        .unwrap();
        assert!(
            p.section::<TaxOptions>()
                .unwrap()
                .payment_due_from_moved_deadline
        );
        let r = p.section::<OrderRequisites>().unwrap();
        assert_eq!(r.order_number.as_deref(), Some("12-ОП"));
        assert_eq!(r.order_date, NaiveDate::from_ymd_opt(2026, 1, 2));
        assert_eq!(r.change_ground, None);
        // unset: the default of the metadata
        let empty = AccountingPolicy::default();
        assert!(
            !empty
                .section::<TaxOptions>()
                .unwrap()
                .payment_due_from_moved_deadline
        );
        // A value of another kind is refused by `policy.set` (the metadata of the option).
    }

    #[test]
    fn a_section_writes_in_the_nested_form() {
        let mut p = AccountingPolicy::default();
        p.set_section(&TaxOptions {
            payment_due_from_moved_deadline: true,
        });
        let stored = serde_json::to_value(&p).unwrap();
        let section = stored[TaxOptions::KEY].as_object().unwrap();
        assert_eq!(section.len(), 1, "{stored}");
        assert_eq!(
            section[TaxOptions::F.payment_due_from_moved_deadline.name()],
            Value::Bool(true)
        );
    }

    /// A stored record keeps the nested form only: a flat key is refused where it is read.
    #[test]
    fn a_stored_flat_key_is_refused() {
        let record = Policy {
            valid_from: NaiveDate::from_ymd_opt(2026, 1, 1),
            value: json!({"closing.deferredTax": true})
                .as_object()
                .unwrap()
                .clone(),
        };
        let e = AccountingPolicy::from_record(&record)
            .unwrap_err()
            .to_string();
        assert!(e.contains("closing.deferredTax"), "{e}");
    }

    #[test]
    fn policy_serde_defaults() {
        let p: AccountingPolicy = serde_json::from_value(json!({
            "inventoryMethod": "AVERAGE", "allowNegativeStock": true,
            "assets": {"mnmaMethod": "50_50"}
        }))
        .unwrap();
        assert_eq!(p.inventory_method, InventoryMethod::Average);
        assert!(p.allow_negative_stock);
        assert!(!p.close79_monthly);
        let v = serde_json::to_value(AccountingPolicy::default()).unwrap();
        assert_eq!(
            v,
            json!({"inventoryMethod":"FIFO","allowNegativeStock":false,"close79Monthly":false})
        );
        assert!(
            serde_json::from_value::<AccountingPolicy>(json!({"inventoryMethod": "lifo"})).is_err()
        );
    }
}
