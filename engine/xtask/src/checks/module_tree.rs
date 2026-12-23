//! `module-tree`: every module has the same folders, so a reader finds each thing in the same place
//! in any module. For each `mod-*` crate except the application crates ([`APP_CRATES`]):
//!
//! * `folder <path>`: a folder of `src/` (or of an area) whose name is not one of [`FOLDERS`];
//! * `file <path>`: a file of `src/` other than `lib.rs` and `sections.rs`, or a file of an area
//!   other than `mod.rs`, whose name is not one of [`FOLDERS`] (`model.rs` stands for `model/`);
//! * `missing <crate>/src/<folder>`: a folder of [`REQUIRED`] that the module does not have.
//!
//! **An area** is a part of a big module with the same sub-layout ([`AREAS`]:
//! `mod-payroll/src/{hr,payroll}`, `mod-vat/src/{invoices,vat_return,sea,control}`). An area is a
//! design decision, not a violation: a new one is added here, in a reviewed change, like a layer of
//! `deps`.
//!
//! The check `layout` covers what goes in which folder (`impl DocumentType` in `documents/`,
//! `impl Command` in `usecases/`, …).
//!
//! **A declared exception** (no list of violations): a folder outside [`FOLDERS`] whose own
//! `mod.rs` has a line `//! module-tree: <why>` with a non-empty reason. The decision is written at
//! the place it is about (the module guide; as for `mod-payroll/src/payroll/{calc,explain}`), and
//! the folder is not reported.

use std::collections::BTreeSet;

use crate::ratchet::{Findings, flag};
use crate::workspace::Input;

/// The folders of a module, in the order of the module guide.
pub const FOLDERS: &[&str] = &[
    "model",
    "domain",
    "registers",
    "documents",
    "calculators",
    "closing",
    "reports",
    "regforms",
    "print",
    "queries",
    "rules",
    // The reviews of «Перевірка обліку» and the sources of the deadlines on the panel
    // (`impl Review`, `impl DeadlineSource`, one file per review).
    "review",
    "ports",
    // What the module adds to the objects of the core and of other modules (`impl Extension for`,
    // one file per target).
    "extensions",
    // An anti-corruption layer: the parsing of an external format (a bank statement, a Z-report of
    // a PRRO, the XML of an incoming tax invoice) into the model of the module.
    "import",
    "usecases",
    "setup",
];

/// The folders every module has: `model/` holds `MODULE`, `SECTION`, the catalogs and the
/// accounts.
pub const REQUIRED: &[&str] = &["model"];

/// Files of `src/` besides the folders.
pub const ROOT_FILES: &[&str] = &["lib.rs", "sections.rs"];

/// The areas of the big modules: folders of `src/` with the module sub-layout.
pub const AREAS: &[(&str, &[&str])] = &[
    // «Кадри» and «Зарплата» in one crate; whether to split it is open
    ("mod-payroll", &["hr", "payroll"]),
    // Bank statement import (1CClientBankExchange): a separate anti-corruption layer with parsing,
    // recognition, drafts and RPC methods.
    ("mod-cash", &["statement"]),
    // The tax invoices, the return, the electronic administration (СЕА ПДВ), the controls.
    ("mod-vat", &["invoices", "vat_return", "sea", "control"]),
];

/// The application crates (layer L5): they are not bounded contexts with documents and registers
/// and have their own layout.
pub const APP_CRATES: &[(&str, &str)] = &[
    (
        "mod-demo",
        "the demo scenarios and templates over the parts the modules write (module-guide.md §10а)",
    ),
    (
        "mod-migration",
        "the anti-corruption layer of the import from BAS: sheets, dictionaries, runs",
    ),
];

fn areas_of(krate: &str) -> &'static [&'static str] {
    AREAS
        .iter()
        .find(|(c, _)| *c == krate)
        .map(|(_, a)| *a)
        .unwrap_or(&[])
}

/// The line of a folder's `mod.rs` that declares the folder an exception, with its reason.
pub const DECLARATION: &str = "//! module-tree:";

/// The folder `<path>` declares itself an exception: its `mod.rs` has [`DECLARATION`] with a
/// non-empty reason.
fn declared(input: &Input, krate: &str, path: &str) -> bool {
    let mod_rs = format!("{path}/mod.rs");
    input.units(krate).iter().any(|u| {
        u.path == mod_rs
            && u.text.lines().any(|l| {
                l.trim_start()
                    .strip_prefix(DECLARATION)
                    .is_some_and(|why| !why.trim().is_empty())
            })
    })
}

fn is_folder_name(name: &str) -> bool {
    FOLDERS.contains(&name)
}

pub fn run(input: &Input) -> Result<Findings, String> {
    let mut out = Findings::new();
    for c in input.module_crates() {
        if APP_CRATES.iter().any(|(name, _)| *name == c.name) {
            continue;
        }
        let areas = areas_of(&c.name);
        let src = format!("{}/src", c.dir);
        // Collects the entries of `src/` and of each area as (parent, name, is a folder).
        let mut entries: BTreeSet<(String, String, bool)> = BTreeSet::new();
        for u in input.units(&c.name) {
            let Some(rel) = u.in_src(c) else { continue };
            let parts: Vec<&str> = rel.split('/').collect();
            let (parent, rest) = match parts.as_slice() {
                [area, rest @ ..] if areas.contains(area) && !rest.is_empty() => {
                    (format!("{src}/{area}"), rest)
                }
                _ => (src.clone(), parts.as_slice()),
            };
            match rest {
                [file] => entries.insert((parent, (*file).to_string(), false)),
                [dir, ..] => entries.insert((parent, (*dir).to_string(), true)),
                [] => false,
            };
        }
        for (parent, name, is_dir) in &entries {
            let at_root = *parent == src;
            let path = format!("{parent}/{name}");
            if *is_dir {
                if at_root && areas.contains(&name.as_str()) {
                    continue;
                }
                if !is_folder_name(name) && !declared(input, &c.name, &path) {
                    flag(&mut out, format!("folder {path}"), path.clone());
                }
                continue;
            }
            let free = if at_root {
                ROOT_FILES.contains(&name.as_str())
            } else {
                name == "mod.rs"
            };
            let stem = name.strip_suffix(".rs").unwrap_or(name);
            if !free && !is_folder_name(stem) {
                flag(&mut out, format!("file {path}"), path.clone());
            }
        }
        for req in REQUIRED {
            let has = entries
                .iter()
                .any(|(p, n, _)| *p == src && (n == req || *n == format!("{req}.rs")));
            if !has {
                let path = format!("{src}/{req}");
                flag(&mut out, format!("missing {path}"), path.clone());
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::fake::{input, krate};

    #[test]
    fn unknown_folders_and_files_and_missing_model_are_reported() {
        let input = input(
            vec![
                krate("mod-a"),
                krate("mod-b"),
                krate("mod-payroll"),
                krate("mod-demo"),
            ],
            &[
                ("mod-a", "lib.rs", ""),
                ("mod-a", "sections.rs", ""),
                ("mod-a", "model/mod.rs", ""),
                ("mod-a", "documents/sale/mod.rs", ""),
                ("mod-a", "extensions/vehicle.rs", ""),
                ("mod-a", "extension/vehicle.rs", ""),
                ("mod-a", "helpers/mod.rs", ""),
                ("mod-a", "util.rs", ""),
                ("mod-a", "domain.rs", ""),
                ("mod-b", "lib.rs", ""),
                ("mod-b", "documents/mod.rs", ""),
                ("mod-payroll", "lib.rs", ""),
                ("mod-payroll", "model/mod.rs", ""),
                ("mod-payroll", "hr/mod.rs", ""),
                ("mod-payroll", "hr/documents/hire/mod.rs", ""),
                ("mod-payroll", "hr/extensions/employee.rs", ""),
                ("mod-payroll", "hr/invariants/mod.rs", ""),
                ("mod-payroll", "payroll/explain.rs", ""),
                ("mod-payroll", "payroll/calc/mod.rs", ""),
                (
                    "mod-payroll",
                    "payroll/explain/mod.rs",
                    "//! module-tree: decision T5\n",
                ),
                (
                    "mod-payroll",
                    "payroll/stat/mod.rs",
                    "//! module-tree:   \n",
                ),
                ("mod-demo", "lib.rs", ""),
                ("mod-demo", "scenario/mod.rs", ""),
            ],
        );
        let found = run(&input).unwrap();
        let keys: Vec<&str> = found.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            vec![
                "file modules/a/backend/src/util.rs",
                "file modules/payroll/backend/src/payroll/explain.rs",
                "folder modules/a/backend/src/extension",
                "folder modules/a/backend/src/helpers",
                "folder modules/payroll/backend/src/hr/invariants",
                "folder modules/payroll/backend/src/payroll/calc",
                "folder modules/payroll/backend/src/payroll/stat",
                "missing modules/b/backend/src/model",
            ]
        );
    }
}
