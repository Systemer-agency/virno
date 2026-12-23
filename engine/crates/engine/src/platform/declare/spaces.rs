//! The namespaces of the modules: for each kind, `code` ∪ the codes of its areas ∪ the extra
//! prefixes of that kind that its manifest declares. They tell whose a name is, which decides the
//! mode of an unresolved reference (D05), the namespace of a registration (D03) and the owner of a
//! target (D06). The owner of a table comes from its declaration (D03 of the tables).

use std::collections::BTreeSet;

use super::ENGINE as CORE_MODULE;
use super::{CORE_MODULES, Mode};
use crate::app::AppBuilder;

/// The prefixes of the modules of the application being built, by kind.
pub(crate) struct Spaces {
    /// `(module, RPC prefixes)`: its code, its areas, `owns_rpc_prefix`. The core has none: its
    /// methods are whatever is not under a module's prefix (D03).
    rpc: Vec<(String, BTreeSet<String>)>,
    /// The first segments of the methods the core (or the root of the composition) registered.
    core_rpc: BTreeSet<String>,
    /// `(module, rule prefixes)`: its code, its areas, the codes of its
    /// calculators.
    rules: Vec<(String, BTreeSet<String>)>,
    /// `(module, prefixes of the codes of its calculation rules, seeders)`: its code and areas.
    own: Vec<(String, BTreeSet<String>)>,
    /// `(module, policy sections)`: its code, its areas, `owns_policy_section`.
    policy: Vec<(String, BTreeSet<String>)>,
}

/// The first segment of a dotted name (`vat` of `vat.erpn.import`); `None` without a dot.
pub(crate) fn prefix_of(name: &str) -> Option<&str> {
    name.split_once('.').map(|(p, _)| p)
}

impl Spaces {
    pub(crate) fn of(b: &AppBuilder) -> Self {
        let mut rpc = Vec::new();
        let mut rules = Vec::new();
        let mut own = Vec::new();
        let mut policy = Vec::new();
        for m in &b.manifests {
            let base: BTreeSet<String> = std::iter::once(m.code.to_string())
                .chain(m.areas.iter().map(|(c, _)| c.clone()))
                .collect();
            if m.code != CORE_MODULE {
                let mut r = base.clone();
                r.extend(m.rpc_prefixes.iter().cloned());
                rpc.push((m.code.to_string(), r));
            }
            let mut ru = base.clone();
            ru.extend(m.rule_prefixes.iter().cloned());
            for (c, module) in b.calculators.iter().zip(&b.calculator_modules) {
                if *module == m.code {
                    ru.insert(c.code().to_string());
                }
            }
            rules.push((m.code.to_string(), ru));
            let mut p = base.clone();
            p.extend(m.policy_sections.iter().cloned());
            policy.push((m.code.to_string(), p));
            own.push((m.code.to_string(), base));
        }
        let mut spaces = Spaces {
            rpc,
            core_rpc: BTreeSet::new(),
            rules,
            own,
            policy,
        };
        let core_rpc: BTreeSet<String> = b
            .rpc
            .iter()
            .filter(|r| r.ext().module.is_empty() || r.ext().module == CORE_MODULE)
            .filter_map(|r| prefix_of(r.name()))
            .filter(|p| spaces.module_rpc_owners(p).is_empty())
            .map(str::to_string)
            .collect();
        spaces.core_rpc = core_rpc;
        spaces
    }

    fn module_rpc_owners(&self, prefix: &str) -> Vec<String> {
        self.rpc
            .iter()
            .filter(|(_, ps)| ps.contains(prefix))
            .map(|(m, _)| m.clone())
            .collect()
    }

    /// The RPC prefixes of `module` (empty for the core).
    pub(crate) fn rpc_of(&self, module: &str) -> Option<&BTreeSet<String>> {
        self.rpc.iter().find(|(m, _)| m == module).map(|(_, p)| p)
    }

    /// The modules whose RPC namespace holds `method`: the module with its prefix, otherwise the
    /// core if the core registers methods under that prefix. Empty if nobody in this build does.
    pub(crate) fn rpc_owners(&self, method: &str) -> Vec<String> {
        let Some(p) = prefix_of(method) else {
            return Vec::new();
        };
        let owners = self.module_rpc_owners(p);
        if owners.is_empty() && self.core_rpc.contains(p) {
            return vec![CORE_MODULE.to_string()];
        }
        owners
    }

    /// The modules whose rule namespace holds the prefix of `code`. Empty for a code without a
    /// prefix, or if nobody in this build holds it.
    pub(crate) fn rule_owners(&self, code: &str) -> Vec<String> {
        let Some(p) = prefix_of(code) else {
            return Vec::new();
        };
        self.rules
            .iter()
            .filter(|(_, ps)| ps.contains(p))
            .map(|(m, _)| m.clone())
            .collect()
    }

    /// The rule prefixes of `module`.
    pub(crate) fn rules_of(&self, module: &str) -> Option<&BTreeSet<String>> {
        self.rules.iter().find(|(m, _)| m == module).map(|(_, p)| p)
    }

    /// The modules whose own namespace (code and areas) holds the prefix of `code` (calculation
    /// rules, seeders).
    pub(crate) fn own_owners(&self, code: &str) -> Vec<String> {
        let Some(p) = prefix_of(code) else {
            return Vec::new();
        };
        self.own
            .iter()
            .filter(|(_, ps)| ps.contains(p))
            .map(|(m, _)| m.clone())
            .collect()
    }

    /// The code and areas of `module`.
    pub(crate) fn own_of(&self, module: &str) -> Option<&BTreeSet<String>> {
        self.own.iter().find(|(m, _)| m == module).map(|(_, p)| p)
    }

    /// The policy sections of `module`.
    pub(crate) fn policy_of(&self, module: &str) -> Option<&BTreeSet<String>> {
        self.policy
            .iter()
            .find(|(m, _)| m == module)
            .map(|(_, p)| p)
    }
}

/// The mode of an unresolved reference of `module`, decided by the owners of its target (D05):
/// [`Mode::Error`] if the target is the module's own or the core's, [`Mode::Report`] if it is under
/// the prefix of another module or of nobody in this build (a build without that module: the tests
/// of a module build it alone).
pub(crate) fn mode_for(module: &str, owners: &[String]) -> Mode {
    if owners
        .iter()
        .any(|o| o == module || CORE_MODULES.contains(&o.as_str()))
    {
        Mode::Error
    } else {
        Mode::Report
    }
}

/// Whether `owner` is foreign to `module` and not the core (D06).
pub(crate) fn is_foreign(module: &str, owner: &str) -> bool {
    !owner.is_empty() && owner != module && !module.is_empty() && !CORE_MODULES.contains(&owner)
}

/// `a, b, c` of a set of prefixes.
pub(crate) fn list(prefixes: Option<&BTreeSet<String>>) -> String {
    match prefixes {
        Some(ps) => ps.iter().cloned().collect::<Vec<_>>().join(", "),
        None => String::new(),
    }
}
