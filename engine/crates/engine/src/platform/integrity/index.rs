//! The registry of the rules, built once by `AppBuilder::build`: the rules in order with their
//! metadata (owner filled), the checks of the declarations, the index «register / account group →
//! rules» (a recorder is checked only by the rules whose registers or accounts it has) and the
//! stamp of the rule set ([`super::RuleSetStamp`]).

use std::collections::HashMap;
use std::sync::Arc;

use sha2::{Digest, Sha256};

use super::meta::{ANY_ACCOUNT, Gate, RuleMeta};
use super::{Invariant, InvariantKind, RecorderData};
use crate::platform::ledger::accounts::Chart;

/// The module of the accounting core: its rules are core rules, which block whatever document the
/// commit touched.
pub const CORE_MODULE: &str = "engine";

/// The registered rules of the books with their metadata and the index.
#[derive(Default)]
pub struct Registry {
    rules: Vec<Arc<dyn Invariant>>,
    metas: Vec<RuleMeta>,
    /// Register → document rules that read it.
    by_register: HashMap<String, Vec<usize>>,
    /// Account group → document rules that read its entries.
    by_account: Vec<(String, usize)>,
    /// Document rules that read the entries of any account.
    any_account: Vec<usize>,
    /// Document rules that do not declare what they read: they run for every recorder.
    always: Vec<usize>,
    /// Rules the write API checks itself ([`Invariant::write_time`]): never evaluated.
    write_time: Vec<usize>,
    /// SHA-256 of the sorted stamp entries (`code@since`).
    hash: String,
    /// A document rule blocks before the commit.
    commit_rules: bool,
    /// A rule judges the documents themselves ([`Invariant::judges_documents`]).
    documents_judged: bool,
}

impl Registry {
    /// Builds the registry from the rules and their modules, in registration order. Problems in the
    /// declarations go to `errors`, and the build fails:
    /// * the metadata names a rule other than the rule itself (`meta().code`, `label`);
    /// * a dotted code whose prefix is neither the registering module nor a prefix of its manifest
    ///   (`rule_prefixes(module, prefix)`: the codes of its calculators);
    /// * the owner declared by the rule is not that module;
    /// * a rule with a blocking outcome reports through a gate of the other kind (a state rule at
    ///   the commit, although the commit runs only document rules).
    pub(crate) fn build(
        rules: &[(Arc<dyn Invariant>, String)],
        legal_paths: &[(String, Vec<String>, String)],
        rule_prefixes: &dyn Fn(&str, &str) -> bool,
        errors: &mut Vec<String>,
    ) -> Self {
        let mut reg = Registry::default();
        for (rule, module) in rules {
            let mut meta = rule.meta();
            // The documents other modules declared as legal operations of the rule.
            for (_, docs, _) in legal_paths.iter().filter(|(c, _, _)| *c == meta.code) {
                for d in docs {
                    if !meta.legal_paths.contains(d) {
                        meta.legal_paths.push(d.clone());
                    }
                }
            }
            if meta.code != rule.code() || meta.label != rule.label() {
                errors.push(format!(
                    "invariant `{}`: its metadata describes `{}` («{}»)",
                    rule.code(),
                    meta.code,
                    meta.label
                ));
            }
            if meta.citation.is_empty() {
                meta.citation = rule.norm().to_string();
            }
            if !meta.owner.is_empty() && meta.owner != *module {
                errors.push(format!(
                    "invariant `{}`: declared owner `{}`, registered by module `{module}`",
                    meta.code, meta.owner
                ));
            }
            meta.owner = module.clone();
            if let Some(prefix) = meta.code_module()
                && prefix != module
                && !rule_prefixes(module, prefix)
            {
                errors.push(format!(
                    "invariant `{}`: the prefix of the code must be the module that registers it (`{module}.…`)",
                    meta.code
                ));
            }
            if meta.kind == InvariantKind::State && meta.gate == Gate::Commit {
                errors.push(format!(
                    "invariant `{}`: a state rule cannot have the gate COMMIT (the commit runs the document rules of the touched recorders)",
                    meta.code
                ));
            }
            let i = reg.rules.len();
            if rule.write_time() {
                reg.write_time.push(i);
            } else if meta.kind == InvariantKind::Document {
                if meta.registers.is_empty() && meta.accounts.is_empty() {
                    reg.always.push(i);
                }
                for r in &meta.registers {
                    reg.by_register.entry(r.clone()).or_default().push(i);
                }
                for a in &meta.accounts {
                    if a == ANY_ACCOUNT {
                        reg.any_account.push(i);
                    } else {
                        reg.by_account.push((a.clone(), i));
                    }
                }
            }
            reg.rules.push(rule.clone());
            reg.metas.push(meta);
        }
        let mut entries: Vec<String> = reg.metas.iter().map(RuleMeta::stamp_entry).collect();
        entries.sort();
        reg.hash = hex::encode(Sha256::digest(entries.join("\n").as_bytes()));
        reg.documents_judged = reg.rules.iter().enumerate().any(|(i, r)| {
            !reg.write_time.contains(&i)
                && reg.metas[i].kind == InvariantKind::Document
                && r.judges_documents()
        });
        reg.commit_rules = reg.metas.iter().enumerate().any(|(i, m)| {
            !reg.write_time.contains(&i)
                && m.kind == InvariantKind::Document
                && m.gate == Gate::Commit
                && m.outcome.blocks()
        });
        reg
    }

    pub fn len(&self) -> usize {
        self.rules.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    pub fn rule(&self, i: usize) -> &Arc<dyn Invariant> {
        &self.rules[i]
    }

    pub fn meta(&self, i: usize) -> &RuleMeta {
        &self.metas[i]
    }

    /// The metadata of every rule, in registration order.
    pub fn metas(&self) -> &[RuleMeta] {
        &self.metas
    }

    /// The index of a rule by its code.
    pub fn position(&self, code: &str) -> Option<usize> {
        self.metas.iter().position(|m| m.code == code)
    }

    /// SHA-256 (hex) of the rule set: the sorted `code@since` of every rule.
    pub fn hash(&self) -> &str {
        &self.hash
    }

    /// Whether a rule may block before the commit (the differential check keeps the state of a
    /// recorder before its first write only then).
    pub fn has_commit_rules(&self) -> bool {
        self.commit_rules
    }

    /// Whether a document rule judges the documents themselves
    /// ([`Invariant::judges_documents`]): the commit keeps the documents as they were before the
    /// transaction, and the rules run on recorders without rows.
    pub fn judges_documents(&self) -> bool {
        self.documents_judged
    }

    /// Whether the write API checks the rule itself ([`Invariant::write_time`]).
    pub fn is_write_time(&self, i: usize) -> bool {
        self.write_time.contains(&i)
    }

    /// The rules the write API checks itself, in registration order.
    pub(crate) fn write_time_rules(&self) -> &[usize] {
        &self.write_time
    }

    /// The document rules to run on a recorder, in registration order: those that read one of
    /// its registers, the accounts of one of its entries (with sub-accounts) or any account
    /// (when it has entries), and those without a declaration.
    pub(crate) fn candidates(&self, chart: &Chart, data: &RecorderData) -> Vec<usize> {
        let mut hit = vec![false; self.rules.len()];
        for &i in &self.always {
            hit[i] = true;
        }
        for m in &data.movements {
            if let Some(list) = self.by_register.get(&m.register) {
                for &i in list {
                    hit[i] = true;
                }
            }
        }
        if !data.entries.is_empty() {
            for &i in &self.any_account {
                hit[i] = true;
            }
            if self.by_account.iter().any(|(_, i)| !hit[*i]) {
                for e in &data.entries {
                    for account in [&e.entry.dr, &e.entry.cr] {
                        if account.is_empty() {
                            continue;
                        }
                        for (group, i) in &self.by_account {
                            if !hit[*i]
                                && (account.starts_with(group.as_str())
                                    || chart.is_under(account, group))
                            {
                                hit[*i] = true;
                            }
                        }
                    }
                }
            }
        }
        hit.iter()
            .enumerate()
            .filter_map(|(i, h)| h.then_some(i))
            .collect()
    }
}
