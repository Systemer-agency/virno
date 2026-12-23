//! `engine-root`: keeps the root of `engine/src` from becoming a dumping ground again. It holds
//! `lib.rs`, the layer folders `platform/` and `accounting/`, and at most re-export files (only
//! `pub use`). `lib.rs` itself holds declarations (`pub use`, `mod`/`pub mod x;`, inline modules of
//! those (the prelude), attributes and comments); its other lines are counted.

use std::collections::BTreeSet;

use crate::lexer::{self, ItemClass, Token};
use crate::ratchet::{Findings, flag, set_count};
use crate::workspace::Input;

const LAYER_DIRS: &[&str] = &["platform", "accounting"];

pub fn run(input: &Input) -> Result<Findings, String> {
    let mut out = Findings::new();
    let Some(engine) = input.krate("engine") else {
        return Ok(out);
    };
    for u in input.units("engine") {
        let Some(rel) = u.in_src(engine) else {
            continue;
        };
        if let Some((dir, _)) = rel.split_once('/') {
            if !LAYER_DIRS.contains(&dir) {
                flag(
                    &mut out,
                    format!("{}/src/{dir}/", engine.dir),
                    u.path.clone(),
                );
            }
        } else if rel == "lib.rs" {
            // The whole file, tests included: lib.rs should hold no code at all.
            let lines = code_lines(&lexer::tokenize(&u.text), true);
            if lines > 0 {
                set_count(
                    &mut out,
                    format!("lib-lines {}", u.path),
                    lines,
                    u.path.clone(),
                );
            }
        } else if code_lines(&u.code, false) > 0 {
            flag(&mut out, u.path.clone(), u.path.clone());
        }
    }
    Ok(out)
}

/// The number of lines with tokens of items that are not declarations. `lib_rules`: `mod`
/// declarations and inline modules of declarations are allowed too (lib.rs); otherwise only
/// `pub use` (a re-export file).
pub fn code_lines(toks: &[Token], lib_rules: bool) -> u64 {
    let mut lines = BTreeSet::new();
    collect_code_lines(toks, 0..toks.len(), lib_rules, &mut lines);
    lines.len() as u64
}

fn collect_code_lines(
    toks: &[Token],
    range: std::ops::Range<usize>,
    lib_rules: bool,
    lines: &mut BTreeSet<u32>,
) {
    let slice = &toks[range.clone()];
    for item in lexer::items(slice) {
        let abs = range.start + item.start..range.start + item.end;
        match lexer::classify(toks, abs.clone()) {
            ItemClass::ReExport | ItemClass::Attr => {}
            ItemClass::ModDecl if lib_rules => {}
            ItemClass::InlineMod(body) if lib_rules => {
                collect_code_lines(toks, body, lib_rules, lines);
            }
            _ => lines.extend(toks[abs].iter().map(|t| t.line)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::fake::{input, krate};

    const LIB: &str = "//! Docs.\n\
        #![forbid(unsafe_code)]\n\
        pub mod app;\n\
        mod private;\n\
        #[doc(hidden)]\n\
        pub use app::{\n    App,\n    AppBuilder,\n};\n\
        pub mod prelude {\n    pub use crate::app::App;\n}\n\
        use std::fmt;\n\
        pub struct EngineModule;\n\
        impl EngineModule {\n    fn x() {}\n}\n\
        #[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {}\n}\n";

    #[test]
    fn lib_rs_counts_only_code_lines() {
        let toks = lexer::tokenize(LIB);
        // Use std::fmt (13), struct (14), impl (15-17), the body of mod tests (20-21).
        assert_eq!(code_lines(&toks, true), 1 + 1 + 3 + 2);
    }

    #[test]
    fn root_files_dirs_and_lib_are_reported() {
        let input = input(
            vec![krate("engine")],
            &[
                ("engine", "lib.rs", LIB),
                (
                    "engine",
                    "aliases.rs",
                    "//! Old paths.\npub use crate::accounting::catalogs::*;\n",
                ),
                ("engine", "gl.rs", "pub fn post() {}\n"),
                ("engine", "rb/mod.rs", "pub fn x() {}\n"),
                ("engine", "rb/catalog.rs", "pub fn y() {}\n"),
                ("engine", "platform/meta.rs", "pub fn z() {}\n"),
                ("engine", "accounting/chart.rs", "pub fn w() {}\n"),
            ],
        );
        let found = run(&input).unwrap();
        let keys: Vec<&str> = found.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            vec![
                "engine/crates/engine/src/gl.rs",
                "engine/crates/engine/src/rb/",
                "lib-lines engine/crates/engine/src/lib.rs"
            ]
        );
        assert_eq!(
            found["lib-lines engine/crates/engine/src/lib.rs"].count,
            Some(7)
        );
        assert_eq!(found["engine/crates/engine/src/rb/"].count, None);
    }
}
