//! D15 and the parts of D02, D03, D05 and D06 about «Перевірка обліку»: the declaration of a review
//! is complete, its codes are unique and in the namespace of its module, and what it names exists
//! and does not belong to another module.
//!
//! * **D15**: `looks_for` is not empty and does not just repeat the label; `subjects` is not empty;
//!   [`MarkRule::Dates`] has its basis. `mark` and `identity` have no default: a review without
//!   them does not compile (`ReviewMeta::new`).
//! * **D02**: the code of a review is unique among the reviews **and the rules of the books**, the
//!   code of a source of deadlines among the sources; the versions of a threshold are for a
//!   declared key.
//! * **D03**: the code of a review, of a source of deadlines and of a threshold is in the namespace
//!   of the module (the core's codes are in the space `engine`).
//! * **D05**: a declared threshold has versions; the switch `in_force` and the norms are declared
//!   norms; the permissions of `subjects` are in the catalog of permissions; a version of a
//!   threshold is well formed (a value in its unit, a basis other than `NORM`, a reference, no
//!   overlap), see `threshold.rs`.
//! * **D06**: a threshold or a norm of another module other than the core is a finding.
//!
//! Every finding is an error of `build`: the kind is new and has no old declarations.

use std::collections::{BTreeMap, BTreeSet};

use super::spaces::{Spaces, list};
use super::{CORE_MODULES, Check, Finding, Mode, finding};
use crate::app::AppBuilder;
use crate::platform::review::{MarkRule, ReviewRegistry};

/// A finding about the declaration of a review fails `build`.
pub(crate) const MODE: Mode = Mode::Error;

/// A finding with the text `D15 [m] перевірка обліку «code»: …`.
fn of(check: Check, module: &str, code: &str, what: &str, body: String) -> Finding {
    finding(
        check,
        MODE,
        module,
        format!("review:{code}:{what}"),
        format!("перевірка обліку «{code}»: {body}"),
    )
}

pub(crate) fn check(b: &AppBuilder, spaces: &Spaces, out: &mut Vec<Finding>) {
    let Some(registry) = b.slot_ref::<ReviewRegistry>() else {
        return;
    };
    let of_tests = |module: &str| b.manifests.iter().any(|m| m.code == module && m.of_tests);
    let rules: BTreeSet<String> = b
        .invariants
        .iter()
        .map(|(r, _)| r.code().to_string())
        .collect();
    let norm_owner = |code: &str| -> Option<&str> {
        b.hooks
            .norm_defs
            .iter()
            .position(|d| d.code == code)
            .and_then(|i| b.hooks.norm_owners.get(i))
            .map(String::as_str)
    };
    let catalog = b
        .slot_ref::<crate::platform::access::catalog::Built>()
        .map(|c| std::sync::Arc::clone(&c.0));
    let namespace = |module: &str, code: &str, kind: &str, out: &mut Vec<Finding>| {
        if of_tests(module) {
            return;
        }
        let own: BTreeSet<String> = if module.is_empty() || CORE_MODULES.contains(&module) {
            [module.to_string()].into_iter().collect()
        } else {
            match spaces.own_of(module) {
                Some(own) => own.clone(),
                None => return,
            }
        };
        if !super::d03_objects::inside(code, &own) {
            out.push(of(
                Check::D03,
                module,
                code,
                "namespace",
                format!(
                    "{kind} поза простором модуля ({}): код — «<простір>.<назва>»",
                    list(Some(&own))
                ),
            ));
        }
    };
    let mut seen: BTreeMap<&str, &str> = BTreeMap::new();
    let mut read: BTreeSet<&str> = BTreeSet::new();
    for e in &registry.reviews {
        let m = &e.meta;
        let module = m.owner.as_str();
        // D15
        if m.label.trim().is_empty() {
            out.push(of(
                Check::D15,
                module,
                &m.code,
                "label",
                "немає назви".into(),
            ));
        }
        if m.looks_for.trim().is_empty() {
            out.push(of(
                Check::D15,
                module,
                &m.code,
                "looks_for",
                "не сказано, що вона шукає (looks_for)".into(),
            ));
        } else if m.looks_for.trim() == m.label.trim() {
            out.push(of(
                Check::D15,
                module,
                &m.code,
                "looks_for",
                "опис того, що вона шукає, повторює назву".into(),
            ));
        }
        if m.subjects.is_empty() {
            out.push(of(
                Check::D15,
                module,
                &m.code,
                "subjects",
                "не названо, хто бачить її зауваження (subjects)".into(),
            ));
        }
        // A rule that a review shows instead of `engine.rules` (`ReviewMeta::shows_rule`) must be a
        // rule of the books that belongs to the same module.
        if let Some(rule) = &m.shows {
            let owner = b
                .invariants
                .iter()
                .find(|(r, _)| r.code() == rule.as_str())
                .map(|(_, o)| o.as_str());
            if owner != Some(module) {
                out.push(of(
                    Check::D15,
                    module,
                    &m.code,
                    "shows_rule",
                    format!(
                        "показує правило «{rule}», а такого правила цілісності модуля «{module}» немає"
                    ),
                ));
            }
        }
        if let MarkRule::Dates { basis } = m.mark_rule()
            && basis.trim().is_empty()
        {
            out.push(of(
                Check::D15,
                module,
                &m.code,
                "mark",
                "позначка «лише дати» без підстави".into(),
            ));
        }
        // D02
        if let Some(first) = seen.insert(m.code.as_str(), module) {
            out.push(of(
                Check::D02,
                module,
                &m.code,
                "twice",
                format!("код оголошено двічі: модулями «{first}» і «{module}»"),
            ));
        }
        if rules.contains(&m.code) {
            out.push(of(
                Check::D02,
                module,
                &m.code,
                "rule",
                "код уже має правило цілісності обліку: огляд і правила — один простір кодів"
                    .into(),
            ));
        }
        // D03
        namespace(module, &m.code, "код перевірки", out);
        // D05, D06: thresholds
        for t in m.thresholds {
            read.insert(t.code);
            namespace(module, t.code, "код порога", out);
            match registry.thresholds.get(t.code) {
                None => out.push(of(
                    Check::D05,
                    module,
                    &m.code,
                    "threshold",
                    format!("поріг «{}» не має жодної версії у файлі порогів", t.code),
                )),
                Some(v) if v.module != module && !CORE_MODULES.contains(&v.module.as_str()) => {
                    out.push(of(
                        Check::D06,
                        module,
                        &m.code,
                        "threshold",
                        format!(
                            "поріг «{}» — модуля «{}»: спільне число — норма ядра",
                            t.code, v.module
                        ),
                    ));
                }
                Some(_) => {}
            }
        }
        // D05, D06: norms and the switch
        let named = m.norms.iter().chain(m.in_force.iter());
        for n in named {
            match norm_owner(n.code) {
                None => out.push(of(
                    Check::D05,
                    module,
                    &m.code,
                    "norm",
                    format!("норму «{}» не оголошує жоден модуль", n.code),
                )),
                Some(owner) if owner != module && !CORE_MODULES.contains(&owner) => {
                    out.push(of(
                        Check::D06,
                        module,
                        &m.code,
                        "norm",
                        format!(
                            "норма «{}» — модуля «{owner}»: спільне число — норма ядра",
                            n.code
                        ),
                    ));
                }
                Some(_) => {}
            }
        }
        // D05: the permissions of the subjects
        if let Some(catalog) = &catalog {
            for p in m.subjects.perms() {
                let code = p.code();
                if catalog.index(&code).is_none() {
                    out.push(of(
                        Check::D05,
                        module,
                        &m.code,
                        "subjects",
                        format!("права «{code}» немає в каталозі прав"),
                    ));
                }
            }
        }
    }
    // The sources of the deadlines.
    let mut sources: BTreeMap<&str, &str> = BTreeMap::new();
    for d in &registry.deadlines {
        let m = &d.meta;
        let module = m.owner.as_str();
        if let Some(first) = sources.insert(m.code.as_str(), module) {
            out.push(of(
                Check::D02,
                module,
                &m.code,
                "twice",
                format!("джерело строків оголошено двічі: модулями «{first}» і «{module}»"),
            ));
        }
        namespace(module, &m.code, "код джерела строків", out);
        if m.subjects.is_empty() {
            out.push(of(
                Check::D15,
                module,
                &m.code,
                "subjects",
                "не названо, хто бачить строки джерела (subjects)".into(),
            ));
        }
        for n in m.norms.iter().chain(m.in_force.iter()) {
            if norm_owner(n.code).is_none() {
                out.push(of(
                    Check::D05,
                    module,
                    &m.code,
                    "norm",
                    format!("норму «{}» не оголошує жоден модуль", n.code),
                ));
            }
        }
    }
    // The versions of the thresholds: for a declared key, well formed, read by a review.
    for (code, v) in &registry.thresholds {
        match &v.def {
            None => out.push(of(
                Check::D02,
                &v.module,
                code,
                "threshold",
                format!(
                    "файл `{}` дає версії порога, якого не оголошує жодна перевірка",
                    v.file
                ),
            )),
            Some(def) => {
                for p in crate::platform::review::threshold_problems(def, &v.versions) {
                    out.push(of(
                        Check::D05,
                        &v.module,
                        code,
                        "version",
                        format!("поріг «{code}» у файлі `{}`: {p}", v.file),
                    ));
                }
            }
        }
        if !read.contains(code.as_str()) && v.def.is_some() {
            out.push(of(
                Check::D05,
                &v.module,
                code,
                "unread",
                format!("поріг «{code}» не читає жодна перевірка"),
            ));
        }
    }
}
