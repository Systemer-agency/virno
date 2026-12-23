//! D03: a name is in the namespace of the module that registers it, as its manifest declares: the
//! code of the module ∪ the codes of its areas ∪ the extra prefixes of the kind.
//!
//! * **RPC methods** ([`RPC`], an error): the first segment of the name is the code, an area or an
//!   `owns_rpc_prefix` of the module. A manifest without prefixes does not «own everything»: the
//!   code is always a prefix. The core has no RPC part: its methods (`doc.*`, `catalog.*`,
//!   `meta.*`, `closing.*` …) are whatever is not under the prefix of a module. A dotted prefix of
//!   a module names a part of the core's space that the module owns (`doc.x` covers `doc.x.get` and
//!   `doc.x.list`; `meta.xRules` covers that method itself), so a module of another edition that
//!   serves what the core computes keeps the names the methods had in the core.
//! * **Sections of the policy** ([`POLICY`], an error): the section of an option or a clause is the
//!   code, an area or an `owns_policy_section` of the module that registers it (the registration
//!   records the module, [`policy`]: `PolicyOption.module` is the key of the section).
//! * **Rules** ([`RULES`], an error): the code is `<space>.<name>`, where the space is the module,
//!   its area or the code of its calculator (`inventory.costing.incremental_equals_full`); the
//!   core's are `engine.*`, including the rule of its calculator
//!   (`engine.settlement_split.incremental_equals_full`). There is no list of exceptions. A rule
//!   with a prefix outside the module is already an error of `build` (`integrity::Registry`).
//! * **Calculators, closing steps, steps of the wizard** ([`SOURCES`]): the code of a module's
//!   calculator (the `source` of its entries and movements), closing step and step of `org.create`
//!   is `<space>.<name>` (`inventory.costing`, `closing.profit_tax`, `assets.opening`); those of
//!   the core have no space (`settlement_split`, `organization`).
//! * **Seeders** ([`SEEDS`], an error): the name is `<code or area>.…`.
//! * For the tables of the migrations, see [`super::d03_tables`].

use super::ENGINE as CORE_MODULE;
use super::spaces::{Spaces, list, prefix_of};
use super::{CORE_MODULES, Check, Finding, Mode, PolicyOwner, State, finding};
use crate::app::AppBuilder;

/// An RPC method outside the namespace of its module is an error of `build`.
pub(crate) const RPC: Mode = Mode::Error;
/// A section of the policy outside the namespace is an error of `build`.
pub(crate) const POLICY: Mode = Mode::Error;
/// A rule without a prefix: an error of `build` (D03; no exception since epoch 8).
pub(crate) const RULES: Mode = Mode::Error;
/// A calculator, a closing step or a step of the wizard outside the namespace: an error of
/// `build`.
pub(crate) const SOURCES: Mode = Mode::Error;
/// A seeder outside the namespace: an error of `build`.
pub(crate) const SEEDS: Mode = Mode::Error;

/// Records the module that registers the policy option or clause `section.name`.
pub(crate) fn policy(b: &mut AppBuilder, section: &str, name: &str) {
    let module = b.current_module.clone();
    b.slot_mut::<State>().policy_owners.push(PolicyOwner {
        section: section.to_string(),
        name: name.to_string(),
        module,
    });
}

/// Whether the method `name` is in `prefix`, a part of the core's space that a module owns: with a
/// dotted prefix, that method itself or a method under it (see the module doc).
fn in_core_space(name: &str, prefix: &str) -> bool {
    prefix.contains('.')
        && name
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

pub(crate) fn check(b: &AppBuilder, spaces: &Spaces, out: &mut Vec<Finding>) {
    for r in b.rpc.iter() {
        if r.ext().module.is_empty() || r.ext().module == CORE_MODULE {
            continue;
        }
        let Some(prefixes) = spaces.rpc_of(&r.ext().module) else {
            continue;
        };
        let inside = prefix_of(r.name()).is_some_and(|p| prefixes.contains(p))
            || prefixes.iter().any(|p| in_core_space(r.name(), p));
        if !inside {
            out.push(finding(
                Check::D03,
                RPC,
                &r.ext().module,
                format!("method:{}", r.name()),
                format!(
                    "метод «{}» поза простором модуля ({})",
                    r.name(),
                    list(Some(prefixes))
                ),
            ));
        }
    }
    if let Some(state) = b.slot_ref::<State>() {
        let mut seen: Vec<(&str, &str)> = Vec::new();
        for PolicyOwner {
            section, module, ..
        } in &state.policy_owners
        {
            if module.is_empty() || seen.contains(&(module.as_str(), section.as_str())) {
                continue;
            }
            seen.push((module, section));
            let sections = spaces.policy_of(module);
            if !sections.is_some_and(|s| s.contains(section)) {
                out.push(finding(
                    Check::D03,
                    POLICY,
                    module,
                    format!("policy:{section}"),
                    format!(
                        "розділ політики «{section}» поза простором модуля ({})",
                        list(sections)
                    ),
                ));
            }
        }
    }
    for (rule, module) in &b.invariants {
        let code = rule.code();
        if prefix_of(code).is_some() || module.is_empty() {
            continue;
        }
        out.push(finding(
            Check::D03,
            RULES,
            module,
            format!("rule:{code}"),
            format!(
                "правило «{code}» поза простором модуля ({})",
                list(spaces.rules_of(module))
            ),
        ));
    }
    sources(b, spaces, out);
    for s in &b.seeders {
        let Some(module) = super::d02_unique::claimant(b, "seeder", &s.name) else {
            continue;
        };
        let own = spaces.own_of(module);
        let inside = prefix_of(&s.name).is_some_and(|p| own.is_some_and(|o| o.contains(p)));
        if !inside {
            out.push(finding(
                Check::D03,
                SEEDS,
                module,
                format!("seeder:{}", s.name),
                format!(
                    "початкове заповнення «{}» поза простором модуля ({})",
                    s.name,
                    list(own)
                ),
            ));
        }
    }
}

/// D03 for the calculators, closing steps and wizard steps of the modules: the code is
/// `<space>.<name>`, where the space is the code of the module or of its area.
fn sources(b: &AppBuilder, spaces: &Spaces, out: &mut Vec<Finding>) {
    let calculators = b
        .calculators
        .iter()
        .zip(&b.calculator_modules)
        .map(|(c, m)| ("calculator", "калькулятор", c.code(), m.as_str()));
    let steps = b
        .closing_steps
        .iter()
        .zip(&b.closing_step_modules)
        .map(|(s, m)| ("closing_step", "крок закриття", s.code(), m.as_str()));
    let setup = b.setup_step_modules.iter().map(|(c, m)| {
        (
            "setup_step",
            "крок майстра «Нова організація»",
            c.as_str(),
            m.as_str(),
        )
    });
    let of_tests = |module: &str| b.manifests.iter().any(|m| m.code == module && m.of_tests);
    for (key, label, code, module) in calculators.chain(steps).chain(setup) {
        if module.is_empty() || CORE_MODULES.contains(&module) || of_tests(module) {
            continue;
        }
        let Some(own) = spaces.own_of(module) else {
            continue;
        };
        if super::d03_objects::inside(code, own) {
            continue;
        }
        out.push(finding(
            Check::D03,
            SOURCES,
            module,
            format!("{key}:{code}"),
            format!(
                "{label} «{code}» поза простором модуля ({}): код — «<простір>.<назва>», простір — \
                 код модуля чи його області",
                list(Some(own))
            ),
        ));
    }
}
