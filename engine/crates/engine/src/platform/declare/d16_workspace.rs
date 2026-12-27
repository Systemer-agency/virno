//! D16 and the parts of D02, D03, D05, D06 and D12 about the workplaces of the sections: the
//! «Створити» actions (`Menu::action`) and the «Потребує уваги» signals (`m.signals`,
//! `m.deadline_signal`, the signal of the core).
//!
//! * **D16**: a signal says what it counts (`explain`, not its label repeated), what to do about
//!   it (`task`, not its label repeated), who sees it (`subjects`) and where (a place); a module has at most [`MAX_ACTIONS`] actions in a section.
//! * **D02**: the code of a signal is unique; an object has one action in a section.
//! * **D03**: the code of a signal is in the namespace of its module.
//! * **D05**: the section, the object of an action (a document type, a processor, a report, a
//!   catalog) and the source of a group of deadlines exist; a new document is not of a system type;
//!   `preset` names a field of the header and a value among its `enumValues`; the norms are
//!   declared, the permissions of `subjects` are in the catalog; an action of a module does not name
//!   an object of the core.
//! * **D06**: an object, a section or a source of deadlines of another module is a finding.
//! * **D12**: so are two actions or two signals with one `order` in one section, because the order
//!   of the page would depend on the order of the modules.
//!
//! Every finding is an error of `build`: the kind is new and has no old declarations.

use std::collections::{BTreeMap, BTreeSet};

use super::spaces::{Spaces, list};
use super::{CORE_MODULES, Check, Finding, Mode, finding};
use crate::app::AppBuilder;
use crate::platform::meta::workspace::{ActionObject, Actions, SectionRef};
use crate::platform::review::ReviewRegistry;
use crate::platform::review::signal::{Counter, Places};

/// A finding about the declaration of a workplace fails `build`.
pub(crate) const MODE: Mode = Mode::Error;

/// The most actions «Створити» one module declares in one section (the five keys of the page;
/// the rest is in the index and in the menu Ins).
pub(crate) const MAX_ACTIONS: usize = 5;

fn of(check: Check, module: &str, subject: String, body: String) -> Finding {
    finding(check, MODE, module, subject, body)
}

/// The owner of the section `code`, or `None` if there is no such section.
fn section_owner<'a>(b: &'a AppBuilder, code: &str) -> Option<&'a str> {
    if !b.sections.contains_key(code) {
        return None;
    }
    // `Menu::section` records the owner of every section; a section without one is the core's
    match b
        .slot_ref::<crate::platform::access::catalog::SectionOwners>()
        .and_then(|o| o.0.get(code))
    {
        Some(owner) => Some(owner.as_str()),
        None => Some(super::ENGINE),
    }
}

/// The problems with the section `s` that `module` names; `what` is the subject in the text.
fn section_problems(
    b: &AppBuilder,
    module: &str,
    s: &SectionRef,
    subject: &str,
    what: &str,
    out: &mut Vec<Finding>,
) {
    match section_owner(b, s.code()) {
        None => out.push(of(
            Check::D05,
            module,
            format!("{subject}:section"),
            format!("{what}: розділу «{}» немає в меню", s.code()),
        )),
        Some(owner) if s.is_own() && owner != module => out.push(of(
            Check::D06,
            module,
            format!("{subject}:section"),
            format!(
                "{what}: розділ «{}» — не розділ модуля «{module}» (його власник — «{owner}»); \
                 розділ ядра називають типом Section",
                s.code()
            ),
        )),
        Some(_) => {}
    }
}

pub(crate) fn check(b: &AppBuilder, spaces: &Spaces, out: &mut Vec<Finding>) {
    actions(b, out);
    signals(b, spaces, out);
}

/// The owner of the object of an action and whether the object is a system document type; `None` if
/// the object is not in the build.
fn object_owner(b: &AppBuilder, o: &ActionObject) -> Option<(String, bool)> {
    match o {
        ActionObject::NewDocument(c) => b
            .documents
            .get(c)
            .map(|e| (e.meta.module.clone(), e.meta.is_system())),
        ActionObject::Processor(c) => b.processors.get(c).map(|p| (p.module.clone(), false)),
        ActionObject::Report(c) => b.reports.get(c).map(|e| (e.meta.module.clone(), false)),
        ActionObject::Catalog(c) => b.catalogs.get(c).map(|e| (e.meta.module.clone(), false)),
    }
}

fn actions(b: &AppBuilder, out: &mut Vec<Finding>) {
    let Some(declared) = b.slot_ref::<Actions>() else {
        return;
    };
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    let mut orders: BTreeMap<(String, u32), String> = BTreeMap::new();
    let mut per_module: BTreeMap<(String, String), usize> = BTreeMap::new();
    for a in &declared.0 {
        let module = a.module.as_str();
        let section = a.section.code();
        let what = format!("дія «Створити» ({}) у розділі «{section}»", a.object.text());
        let subject = format!("action:{section}:{}", a.object.code());
        section_problems(b, module, &a.section, &subject, &what, out);
        match object_owner(b, &a.object) {
            None => out.push(of(
                Check::D05,
                module,
                format!("{subject}:object"),
                format!("{what}: такого об'єкта в застосунку немає"),
            )),
            Some((owner, system)) => {
                if owner != module {
                    let core = CORE_MODULES.contains(&owner.as_str());
                    out.push(of(
                        if core { Check::D05 } else { Check::D06 },
                        module,
                        format!("{subject}:object"),
                        if core {
                            format!("{what}: об'єкт ядра — дію над ним оголошує ядро")
                        } else {
                            format!("{what}: об'єкт модуля «{owner}» — лише свої об'єкти")
                        },
                    ));
                }
                if system {
                    out.push(of(
                        Check::D05,
                        module,
                        format!("{subject}:object"),
                        format!("{what}: документ цього типу створює програма, не людина"),
                    ));
                }
            }
        }
        preset_problems(b, a, &subject, &what, out);
        if a.label.as_deref().is_some_and(|l| l.trim().is_empty())
            || a.hint.as_deref().is_some_and(|h| h.trim().is_empty())
        {
            out.push(of(
                Check::D16,
                module,
                format!("{subject}:text"),
                format!("{what}: порожня назва чи підпис"),
            ));
        }
        if !seen.insert((section.to_string(), a.object.code().to_string())) {
            out.push(of(
                Check::D02,
                module,
                format!("{subject}:twice"),
                format!("{what}: дію над тим самим об'єктом оголошено в розділі двічі"),
            ));
        }
        if let Some(first) = orders.insert((section.to_string(), a.order), module.to_string()) {
            out.push(of(
                Check::D12,
                module,
                format!("{subject}:order"),
                format!(
                    "{what}: місце {} у розділі вже має дія модуля «{first}» — порядок сторінки \
                     залежав би від порядку модулів",
                    a.order
                ),
            ));
        }
        let n = per_module
            .entry((section.to_string(), module.to_string()))
            .or_default();
        *n += 1;
        if *n == MAX_ACTIONS + 1 {
            out.push(of(
                Check::D16,
                module,
                format!("action:{section}:count"),
                format!(
                    "розділ «{section}»: модуль оголошує понад {MAX_ACTIONS} дій «Створити» — \
                     решта лишається в покажчику розділу"
                ),
            ));
        }
    }
}

/// `preset` of an action: only of a new document, a field of its header, a value among its
/// `enumValues` (when it has them).
fn preset_problems(
    b: &AppBuilder,
    a: &crate::platform::meta::workspace::Action,
    subject: &str,
    what: &str,
    out: &mut Vec<Finding>,
) {
    if a.preset.is_empty() {
        return;
    }
    let module = a.module.as_str();
    let ActionObject::NewDocument(code) = &a.object else {
        out.push(of(
            Check::D05,
            module,
            format!("{subject}:preset"),
            format!("{what}: значення шапки (preset) — лише для нового документа"),
        ));
        return;
    };
    let Some(entry) = b.documents.get(code) else {
        return;
    };
    for (name, value) in &a.preset {
        let Some(field) = entry.meta.header_field(name) else {
            out.push(of(
                Check::D05,
                module,
                format!("{subject}:preset:{name}"),
                format!("{what}: у шапці документа немає поля «{name}»"),
            ));
            continue;
        };
        if let Some(values) = &field.enum_values {
            let listed = value
                .as_str()
                .is_some_and(|given| values.iter().any(|v| v.value == given));
            if !listed {
                let known: Vec<&str> = values.iter().map(|v| v.value.as_str()).collect();
                out.push(of(
                    Check::D05,
                    module,
                    format!("{subject}:preset:{name}"),
                    format!(
                        "{what}: значення «{value}» поля «{name}» — не з переліку ({})",
                        known.join(", ")
                    ),
                ));
            }
        }
    }
}

fn signals(b: &AppBuilder, spaces: &Spaces, out: &mut Vec<Finding>) {
    let Some(registry) = b.slot_ref::<ReviewRegistry>() else {
        return;
    };
    let of_tests = |module: &str| b.manifests.iter().any(|m| m.code == module && m.of_tests);
    let catalog = b
        .slot_ref::<crate::platform::access::catalog::Built>()
        .map(|c| std::sync::Arc::clone(&c.0));
    let norm_declared = |code: &str| b.hooks.norm_defs.iter().any(|d| d.code == code);
    let mut codes: BTreeMap<&str, &str> = BTreeMap::new();
    // (section, order) → the signal that took it; a signal shown in every section with journals
    // takes its place in every section
    let mut orders: BTreeMap<(String, u32), String> = BTreeMap::new();
    let mut everywhere: BTreeMap<u32, String> = BTreeMap::new();
    for e in &registry.signals {
        let m = &e.meta;
        let module = m.owner.as_str();
        let code = m.code.as_str();
        let subject = format!("signal:{code}");
        let what = format!("сигнал «{code}»");
        if m.label.trim().is_empty() {
            out.push(of(
                Check::D16,
                module,
                format!("{subject}:label"),
                format!("{what}: немає назви"),
            ));
        }
        if m.explain.trim().is_empty() {
            out.push(of(
                Check::D16,
                module,
                format!("{subject}:explain"),
                format!("{what}: не сказано, що він рахує (explain)"),
            ));
        } else if m.explain.trim() == m.label.trim() {
            out.push(of(
                Check::D16,
                module,
                format!("{subject}:explain"),
                format!("{what}: пояснення повторює назву"),
            ));
        }
        if m.task.trim().is_empty() {
            out.push(of(
                Check::D16,
                module,
                format!("{subject}:task"),
                format!("{what}: не сказано, що зробити (task)"),
            ));
        } else if m.task.trim() == m.label.trim() {
            out.push(of(
                Check::D16,
                module,
                format!("{subject}:task"),
                format!("{what}: справа повторює назву"),
            ));
        }
        // rights: the signal's own, or those of a group's deadline source
        match &e.counter {
            Counter::Deadlines { source, .. } => {
                match registry.deadlines.iter().find(|d| &d.meta.code == source) {
                    None => out.push(of(
                        Check::D05,
                        module,
                        format!("{subject}:source"),
                        format!("{what}: джерела строків «{source}» немає"),
                    )),
                    Some(d) if d.meta.owner() != module => out.push(of(
                        Check::D06,
                        module,
                        format!("{subject}:source"),
                        format!(
                            "{what}: джерело строків «{source}» — модуля «{}»: групу строків \
                             оголошує власник джерела",
                            d.meta.owner()
                        ),
                    )),
                    Some(_) => {}
                }
            }
            Counter::Source(_) | Counter::Unposted => {
                if m.subjects.is_empty() {
                    out.push(of(
                        Check::D16,
                        module,
                        format!("{subject}:subjects"),
                        format!("{what}: не названо, хто його бачить (subjects)"),
                    ));
                }
            }
        }
        if let Some(catalog) = &catalog {
            for p in m.subjects.perms() {
                if catalog.index(&p.code()).is_none() {
                    out.push(of(
                        Check::D05,
                        module,
                        format!("{subject}:subjects"),
                        format!("{what}: права «{}» немає в каталозі прав", p.code()),
                    ));
                }
            }
        }
        if let Some(first) = codes.insert(code, module) {
            out.push(of(
                Check::D02,
                module,
                format!("{subject}:twice"),
                format!("{what}: код оголошено двічі: модулями «{first}» і «{module}»"),
            ));
        }
        if !of_tests(module) {
            let own: Option<BTreeSet<String>> =
                if module.is_empty() || CORE_MODULES.contains(&module) {
                    Some([module.to_string()].into_iter().collect())
                } else {
                    spaces.own_of(module).cloned()
                };
            if let Some(own) = own
                && !super::d03_objects::inside(code, &own)
            {
                out.push(of(
                    Check::D03,
                    module,
                    format!("{subject}:namespace"),
                    format!(
                        "{what}: код поза простором модуля ({}): «<простір>.<назва>»",
                        list(Some(&own))
                    ),
                ));
            }
        }
        for n in m.norms {
            if !norm_declared(n.code) {
                out.push(of(
                    Check::D05,
                    module,
                    format!("{subject}:norm"),
                    format!("{what}: норму «{}» не оголошує жоден модуль", n.code),
                ));
            }
        }
        match &m.places {
            Places::Sections(places) if places.is_empty() => out.push(of(
                Check::D16,
                module,
                format!("{subject}:place"),
                format!("{what}: не названо жодного розділу (place)"),
            )),
            Places::Sections(places) => {
                for (s, order) in places {
                    section_problems(b, module, s, &subject, &what, out);
                    let key = (s.code().to_string(), *order);
                    let taken = orders
                        .insert(key, code.to_string())
                        .or_else(|| everywhere.get(order).cloned());
                    if let Some(first) = taken {
                        out.push(of(
                            Check::D12,
                            module,
                            format!("{subject}:order"),
                            format!(
                                "{what}: місце {order} у розділі «{}» вже має сигнал «{first}»",
                                s.code()
                            ),
                        ));
                    }
                }
            }
            Places::Journals(order) => {
                let taken = everywhere.insert(*order, code.to_string()).or_else(|| {
                    orders
                        .iter()
                        .find(|((_, o), _)| o == order)
                        .map(|(_, c)| c.clone())
                });
                if let Some(first) = taken {
                    out.push(of(
                        Check::D12,
                        module,
                        format!("{subject}:order"),
                        format!("{what}: місце {order} у розділах уже має сигнал «{first}»"),
                    ));
                }
            }
        }
    }
}
