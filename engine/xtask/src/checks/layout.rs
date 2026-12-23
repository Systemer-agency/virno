//! `layout`: the standard module layout of the architecture for every `mod-*` and for the report
//! builder (`report-builder`, a platform crate registered as a module: its reports in `reports`,
//! its use cases in `usecases/`, only the registration in its `lib.rs`):
//!
//! * `lib-lines <lib.rs> N`: `lib.rs` (only the registration) over [`LIB_MAX_LINES`] lines;
//! * `file-lines <file> N`: any file over [`FILE_MAX_LINES`] lines (data files are allowlisted with
//!   a reason);
//! * `<Trait> <file> N`: `impl <Trait> for` outside its folder, where a document type belongs in
//!   `documents/`, a closing step in `closing/`, a report in `reports/`, a print form in
//!   `documents/`, `reports/` or `print/`, a calculator in `calculators/`, a use case (`UseCase`,
//!   `ReadUseCase`) in `usecases/`, a catalog type in `model/`, a step of the setup wizard in
//!   `setup/`, a rule of the books (`Invariant`) in `rules/`, `invariants/` or `registers/`, and an
//!   extension of an object of the core or of another module (`Extension`) in `extensions/` (one
//!   file per target). The folder may be nested in an area of a big module
//!   (`src/payroll/documents/…`); a file `x.rs` counts as the folder `x`. `#[cfg(test)]` fakes are
//!   not counted.
//!
//! The core (`engine`) has its own layout (layers and areas, the engine guide «Шари ядра»), so only
//! one of these rules applies to it: an extension of the core (`impl Extension for`) lives in a
//! folder `extensions/` of an area (`src/accounting/extensions/organization.rs`), as in a module,
//! so the coupling surface of the core is visible from the path too.

use crate::lexer::Token;
use crate::ratchet::{Findings, count, set_count};
use crate::workspace::Input;

pub const LIB_MAX_LINES: usize = 150;

/// The platform crate that follows the module layout.
pub const REPORT_BUILDER: &str = "report-builder";
/// The core: only the placement of [`ENGINE_RULES`] applies to it.
pub const ENGINE: &str = "engine";
/// The traits whose placement rules also apply to the core.
pub const ENGINE_RULES: &[&str] = &["Extension"];
pub const FILE_MAX_LINES: usize = 1500;

/// Trait → the folders its implementations belong to.
pub const PLACEMENT: &[(&str, &[&str])] = &[
    ("DocumentType", &["documents"]),
    ("ClosingStep", &["closing"]),
    ("Report", &["reports"]),
    ("PrintForm", &["documents", "reports", "print"]),
    ("Calculator", &["calculators"]),
    // A method's type states its effect: a read, a write or a trial run.
    ("Query", &["usecases"]),
    ("Command", &["usecases"]),
    ("Trial", &["usecases"]),
    ("CatalogType", &["model"]),
    ("SetupStep", &["setup"]),
    // Rules of the books go in `rules/`, in `invariants/` (the older name, which module-tree lists)
    // or in the file of the register the rule guards (per the module guide, a register is one file
    // with its movement, mirror and rules).
    ("Invariant", &["rules", "invariants", "registers"]),
    // What a module adds to a foreign object: all in one folder, its coupling surface seen from the
    // path.
    ("Extension", &["extensions"]),
];

/// The module path of a file of `src/`: the folders and the file itself (`x.rs` is the module
/// `x`).
fn module_path(rel: &str) -> Vec<&str> {
    rel.split('/')
        .map(|p| p.strip_suffix(".rs").unwrap_or(p))
        .collect()
}

/// Counts every `impl <trait_name> for` in the unit that is outside the folders of the trait.
fn misplaced(out: &mut Findings, u: &crate::workspace::Unit, dirs: &[&str], trait_name: &str) {
    let Some((_, folders)) = PLACEMENT.iter().find(|(t, _)| *t == trait_name) else {
        return;
    };
    if dirs.iter().any(|d| folders.contains(d)) {
        return;
    }
    for line in impl_lines(&u.code, trait_name) {
        count(
            out,
            format!("{trait_name} {}", u.path),
            format!("{}:{line} impl {trait_name}", u.path),
        );
    }
}

/// Lines of the `impl <trait_name> for` headers (also `impl<T> engine::Trait for`).
pub fn impl_lines(toks: &[Token], trait_name: &str) -> Vec<u32> {
    let mut out = Vec::new();
    for k in 0..toks.len().saturating_sub(1) {
        if !(toks[k].is_ident(trait_name) && toks[k + 1].is_ident("for")) {
            continue;
        }
        // Back over the path `a::b::Trait`.
        let mut s = k;
        while s >= 2 && toks[s - 1].is_punct(':') && toks[s - 2].is_punct(':') {
            s -= 2;
            if s >= 1 && toks[s - 1].ident().is_some() {
                s -= 1;
            }
        }
        let before = s.checked_sub(1).map(|b| &toks[b]);
        if before.is_some_and(|t| t.is_ident("impl") || t.is_punct('>') || t.is_punct('!')) {
            out.push(toks[k].line);
        }
    }
    out
}

pub fn run(input: &Input) -> Result<Findings, String> {
    let mut out = Findings::new();
    for c in input.module_crates().chain(input.krate(REPORT_BUILDER)) {
        for u in input.units(&c.name) {
            let Some(rel) = u.in_src(c) else { continue };
            if rel == "lib.rs" && u.lines > LIB_MAX_LINES {
                set_count(
                    &mut out,
                    format!("lib-lines {}", u.path),
                    u.lines as u64,
                    u.path.clone(),
                );
            }
            if u.lines > FILE_MAX_LINES {
                set_count(
                    &mut out,
                    format!("file-lines {}", u.path),
                    u.lines as u64,
                    u.path.clone(),
                );
            }
            let dirs = module_path(rel);
            for (trait_name, _) in PLACEMENT {
                misplaced(&mut out, u, &dirs, trait_name);
            }
        }
    }
    // The core: only the rules of `ENGINE_RULES`.
    if let Some(c) = input.krate(ENGINE) {
        for u in input.units(&c.name) {
            let Some(rel) = u.in_src(c) else { continue };
            let dirs = module_path(rel);
            for trait_name in ENGINE_RULES {
                misplaced(&mut out, u, &dirs, trait_name);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::fake::{input, krate};
    use crate::lexer::tokenize;

    #[test]
    fn impl_headers_are_found() {
        let toks = tokenize(
            "impl DocumentType for Sale {}\n\
             impl engine::DocumentType for Return {}\n\
             impl<T: Send> ::engine::document::DocumentType for Wrap<T> {}\n\
             fn f<T: DocumentType>() {}\n\
             // impl DocumentType for Commented {}\n\
             struct S { kind: DocumentType }\n",
        );
        assert_eq!(impl_lines(&toks, "DocumentType"), vec![1, 2, 3]);
    }

    #[test]
    fn misplaced_impls_and_long_files_are_reported() {
        let long_lib = "// line\n".repeat(LIB_MAX_LINES + 1);
        let huge = "// line\n".repeat(FILE_MAX_LINES + 1);
        let input = input(
            vec![krate("mod-a")],
            &[
                ("mod-a", "lib.rs", &long_lib),
                (
                    "mod-a",
                    "docs/sale.rs",
                    "impl DocumentType for Sale {}\nimpl PrintForm for SaleForm {}\n",
                ),
                (
                    "mod-a",
                    "documents/sale/mod.rs",
                    "impl DocumentType for Sale {}\n",
                ),
                (
                    "mod-a",
                    "documents/sale/print/waybill.rs",
                    "impl PrintForm for Waybill {}\n",
                ),
                (
                    "mod-a",
                    "payroll/closing/accrual.rs",
                    "impl ClosingStep for Accrual {}\n",
                ),
                (
                    "mod-a",
                    "steps.rs",
                    "impl ClosingStep for A {}\nimpl ClosingStep for B {}\n",
                ),
                (
                    "mod-a",
                    "calc.rs",
                    "#[cfg(test)]\nmod tests { impl Calculator for Fake {} }\n",
                ),
                ("mod-a", "data.rs", &huge),
                ("mod-a", "api/balance.rs", "impl Query for Balance {}\n"),
                ("mod-a", "usecases/x_get.rs", "impl Query for XGet {}\n"),
                ("mod-a", "rules/cap.rs", "impl Invariant for Cap {}\n"),
                ("mod-a", "invariants.rs", "impl Invariant for Old {}\n"),
                ("mod-a", "queries/x.rs", "impl Invariant for Lost {}\n"),
                (
                    "mod-a",
                    "extensions/vehicle.rs",
                    "impl Extension for TransportTax {}\n",
                ),
                (
                    "mod-a",
                    "payroll/extensions/employee.rs",
                    "impl engine::extension::Extension for Payroll {}\n",
                ),
                (
                    "mod-a",
                    "model/catalogs/vehicle.rs",
                    "impl Extension for Stray {}\nimpl<C> Extension for Generic<C> {}\n",
                ),
            ],
        );
        let found = run(&input).unwrap();
        let summary: Vec<(String, Option<u64>)> =
            found.iter().map(|(k, f)| (k.clone(), f.count)).collect();
        assert_eq!(
            summary,
            vec![
                (
                    "ClosingStep modules/a/backend/src/steps.rs".to_string(),
                    Some(2)
                ),
                (
                    "DocumentType modules/a/backend/src/docs/sale.rs".to_string(),
                    Some(1)
                ),
                (
                    "Extension modules/a/backend/src/model/catalogs/vehicle.rs".to_string(),
                    Some(2)
                ),
                (
                    "Invariant modules/a/backend/src/queries/x.rs".to_string(),
                    Some(1)
                ),
                (
                    "PrintForm modules/a/backend/src/docs/sale.rs".to_string(),
                    Some(1)
                ),
                (
                    "Query modules/a/backend/src/api/balance.rs".to_string(),
                    Some(1)
                ),
                (
                    "file-lines modules/a/backend/src/data.rs".to_string(),
                    Some(FILE_MAX_LINES as u64 + 1)
                ),
                (
                    "lib-lines modules/a/backend/src/lib.rs".to_string(),
                    Some(LIB_MAX_LINES as u64 + 1)
                ),
            ]
        );
    }

    /// The report builder follows the layout of a module; the other crates of the platform do not.
    #[test]
    fn the_report_builder_has_the_layout_of_a_module() {
        let long_lib = "// line\n".repeat(LIB_MAX_LINES + 1);
        let input = input(
            vec![krate(REPORT_BUILDER), krate("print")],
            &[
                (
                    REPORT_BUILDER,
                    "reports.rs",
                    "impl Report for CustomReport {}\n",
                ),
                (REPORT_BUILDER, "run.rs", "impl Report for Stray {}\n"),
                (
                    REPORT_BUILDER,
                    "usecases/validate.rs",
                    "impl Query for Validate {}\n",
                ),
                (REPORT_BUILDER, "lib.rs", &long_lib),
                ("print", "generic.rs", "impl Report for NotAModule {}\n"),
            ],
        );
        let keys: Vec<String> = run(&input).unwrap().into_keys().collect();
        assert_eq!(
            keys,
            [
                "Report ../ee/crates/report-builder/src/run.rs",
                "lib-lines ../ee/crates/report-builder/src/lib.rs",
            ]
        );
    }
    /// The core follows only the placement rule for its extensions (`impl Extension for` in a
    /// folder `extensions/`); its document types, use cases and long files follow its own layout.
    #[test]
    fn the_core_places_only_its_extensions() {
        let long_lib = "// line\n".repeat(LIB_MAX_LINES + 1);
        let input = input(
            vec![krate(ENGINE)],
            &[
                (ENGINE, "lib.rs", &long_lib),
                (
                    ENGINE,
                    "accounting/extensions/organization.rs",
                    "impl Extension for TaxStatusOfCard {}\n",
                ),
                (
                    ENGINE,
                    "accounting/tax_profile/card.rs",
                    "impl Extension for Stray {}\n",
                ),
                (
                    ENGINE,
                    "accounting/docs/opening.rs",
                    "impl DocumentType for Opening {}\n",
                ),
                (
                    ENGINE,
                    "platform/extension/mod.rs",
                    "/// impl Extension for Doc {}\nimpl<K> Target for Of<K> {}\n",
                ),
            ],
        );
        let keys: Vec<String> = run(&input).unwrap().into_keys().collect();
        assert_eq!(
            keys,
            ["Extension engine/crates/engine/src/accounting/tax_profile/card.rs"]
        );
    }
}
