//! The coupling metric: every module builds with only the core and its requirements
//! (`server::modules::requires`: the providers of its required ports, transitively), and every
//! module can be removed from the server together with the modules that require it
//! (`Composition::without`). The platform crates (`print`, `regforms`, `report-builder`) build with
//! the core alone and stay when any `mod-*` is removed.
//!
//! This holds for every composition of [`compositions`]: the open build (the Community edition,
//! `edition_community::EDITION`) and the open build with `mod-template`, a regulated module of
//! another edition. The template is only an example and gives way: when a module of the edition
//! keeps the account of the template (as a module just made from it does), only one of the two can
//! be in a build, and the metric holds for the open build alone.
//!
//! The check is strict: a module that does not build this way fails the test with the errors of its
//! build. Fuel builds without payroll because the driver is chosen by «працює на дату» through a
//! predicate that the core names over its card `employee` (`engine::people::EMPLOYED_ON`): payroll
//! provides it, and without payroll the condition is not applied.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::as_conversions,
    clippy::wildcard_enum_match_arm,
    clippy::string_slice,
    clippy::let_underscore_must_use,
    reason = "test code: a failed step stops the test with its message; the rules guard \
              the production code"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};

use engine::{App, AppBuilder};
use server::Composition;
use server::modules::{CORE, Entry, dependents, requires};

/// The compositions the metric applies to, with their names for the messages.
fn compositions() -> Vec<(&'static str, Composition)> {
    let open = Composition::of(&edition_community::EDITION);
    let mut all = vec![("open", open.clone())];
    match keeps_the_account_of_the_template(&open) {
        Some(register) => eprintln!(
            "`open + mod-template` is left out: `{register}` of the edition keeps the account of \
             the template"
        ),
        None => all.push((
            "open + mod-template",
            open.with_module("mod-template", &mod_template::TemplateModule),
        )),
    }
    all
}

/// The register of the composition whose mirror keeps an account that the template's mirror also
/// keeps: one account is kept by one register, so a build with both is rejected.
fn keeps_the_account_of_the_template(c: &Composition) -> Option<&'static str> {
    let template = mod_template::registers::template_balance::mirror();
    let accounts: BTreeSet<&str> = template
        .groups
        .iter()
        .flat_map(|g| g.accounts.iter().copied())
        .collect();
    full(c)
        .mirrors()
        .iter()
        .find(|m| {
            m.has_typed_side()
                && m.groups
                    .iter()
                    .flat_map(|g| g.accounts.iter())
                    .any(|a| accounts.contains(a))
        })
        .map(|m| m.register)
}

/// The build of a builder: its errors, or the message of a panic during the registration or the
/// build.
fn build_errors(make: impl FnOnce() -> AppBuilder) -> Option<String> {
    match catch_unwind(AssertUnwindSafe(|| make().build())) {
        Ok(Ok(_)) => None,
        Ok(Err(e)) => Some(e.to_string()),
        Err(p) => Some(format!(
            "panic: {}",
            p.downcast_ref::<String>()
                .cloned()
                .or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_string()))
                .unwrap_or_default()
        )),
    }
}

fn full(c: &Composition) -> App {
    c.modules_builder()
        .expect("a composition")
        .build()
        .expect("the full set builds")
}

fn entries(c: &Composition) -> Vec<Entry> {
    c.entries().expect("a composition")
}

fn modules(c: &Composition) -> Vec<Entry> {
    entries(c)
        .into_iter()
        .filter(|e| e.code() != CORE)
        .collect()
}

/// The platform crates: registered as modules, but every module may depend on them.
fn platform(c: &Composition) -> Vec<Entry> {
    modules(c)
        .into_iter()
        .filter(|e| !e.krate.starts_with("mod-"))
        .collect()
}

/// Fails with the errors of every build that failed.
fn strict(what: &str, failed: BTreeMap<String, String>) {
    let all: Vec<String> = failed
        .iter()
        .map(|(c, e)| format!("`{c}`: {}", e.chars().take(1500).collect::<String>()))
        .collect();
    assert!(
        all.is_empty(),
        "{what} (declare the requirement in the manifest, or reach the other module through a \
         port, a point or a predicate of the core):\n{}",
        all.join("\n\n")
    );
}

#[test]
fn the_table_names_the_crate_of_each_module() {
    let mut codes = BTreeSet::new();
    let edition = compositions().pop().expect("an edition").1;
    for e in &entries(&edition) {
        assert!(codes.insert(e.code()), "module `{}` twice", e.code());
        let krate = e
            .module()
            .type_path()
            .split("::")
            .next()
            .unwrap_or_default();
        assert_eq!(
            krate,
            e.krate.replace('-', "_"),
            "the crate of `{}`",
            e.code()
        );
    }
    assert_eq!(
        entries(&edition).first().map(Entry::code),
        Some(CORE),
        "the core first"
    );
}

#[test]
fn every_module_builds_with_the_core_and_its_requires() {
    let mut failed = BTreeMap::new();
    for (name, c) in compositions() {
        let full = full(&c);
        let all = entries(&c);
        for m in modules(&c) {
            let requires = requires(&full, m.code());
            let set: Vec<&Entry> = all
                .iter()
                .filter(|e| e.code() == CORE || e.code() == m.code() || requires.contains(e.code()))
                .collect();
            if let Some(e) = build_errors(|| server::modules::builder_of(set)) {
                failed.insert(
                    format!("{name}: {}", m.code()),
                    format!("requires {requires:?}: {e}"),
                );
            }
        }
    }
    strict(
        "a module does not build with the core and its requires alone",
        failed,
    );
}

#[test]
fn every_module_comes_off_with_its_dependents() {
    let mut failed = BTreeMap::new();
    for (name, c) in compositions() {
        for m in modules(&c) {
            let code = m.code();
            // Assembles the server with its checks (`build_app`): the dispatcher's feature table
            // and the number prefixes must hold without the module too.
            if let Err(e) = c.clone().without(&[code]).build_app(None) {
                failed.insert(format!("{name}: {code}"), e.to_string());
            }
        }
    }
    strict(
        "the server does not build without a module and its dependents",
        failed,
    );
}

#[test]
fn the_platform_builds_with_the_core_alone_and_stays_without_any_module() {
    for (name, c) in compositions() {
        let codes: BTreeSet<&str> = platform(&c).iter().map(Entry::code).collect();
        assert_eq!(
            codes,
            BTreeSet::from(["print", "regforms"]),
            "{name}: the crates of the platform"
        );
        let all = entries(&c);
        let core_and_platform = all
            .iter()
            .filter(|e| e.code() == CORE || codes.contains(e.code()));
        assert_eq!(
            build_errors(|| server::modules::builder_of(core_and_platform)),
            None,
            "{name}: the core and the platform without any `mod-*`"
        );
        let full = full(&c);
        for p in platform(&c) {
            let requires = requires(&full, p.code());
            assert!(
                requires.iter().all(|r| codes.contains(r)),
                "{name}: `{}` requires a module: {requires:?}",
                p.code()
            );
        }
        // So removing any `mod-*` (with its dependents) never removes a platform crate.
        for m in modules(&c).iter().filter(|e| e.krate.starts_with("mod-")) {
            let dependents = dependents(&full, m.code());
            assert!(
                dependents.iter().all(|d| !codes.contains(d)),
                "{name}: `{}` comes off with the platform: {dependents:?}",
                m.code()
            );
        }
    }
}

#[test]
fn requirements_follow_the_required_ports() {
    let full = full(&Composition::of(&edition_community::EDITION));
    // Retail, production and consignment require the costing of inventory.
    for code in ["retail", "production", "consignment"] {
        assert!(
            requires(&full, code).contains("inventory"),
            "{code} requires inventory"
        );
    }
    assert!(dependents(&full, "inventory").contains("retail"));
    assert!(
        Composition::of(&edition_community::EDITION)
            .without(&[CORE])
            .app_builder()
            .is_err()
    );
    assert!(
        Composition::of(&edition_community::EDITION)
            .without(&["no_such_module"])
            .app_builder()
            .is_err()
    );
    let without = Composition::of(&edition_community::EDITION)
        .without(&["retail"])
        .build_app(None)
        .expect("the server without retail builds");
    assert!(without.modules().iter().all(|m| m.code != "retail"));
}
