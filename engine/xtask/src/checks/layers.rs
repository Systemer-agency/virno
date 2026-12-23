//! `layers`: inside `engine`, the platform layer does not know the accounting layer. Files under
//! `engine/src/platform/**` (and `platform.rs`) must not name `crate::accounting`, whether by
//! `crate::`, by enough `super::` to reach the crate root or through a root alias that points into
//! accounting.
//!
//! The aliases come from `ce/engine/xtask/layers.txt` (`alias = target`) and from the
//! `pub use accounting::…` re-exports of `engine/src/lib.rs`, so a new alias is picked up without
//! editing the list.

use std::collections::BTreeSet;

use crate::lexer::{self, ItemClass, Tok, Token};
use crate::ratchet::{Findings, count};
use crate::workspace::Input;

/// The layer that `platform` must not reference.
const FORBIDDEN_LAYER: &str = "accounting";

pub fn run(input: &Input) -> Result<Findings, String> {
    let mut out = Findings::new();
    let Some(engine) = input.krate("engine") else {
        return Ok(out);
    };
    let units = input.units("engine");
    let mut forbidden: BTreeSet<String> = BTreeSet::from([FORBIDDEN_LAYER.to_string()]);
    for a in &input.aliases {
        if first_segment(&a.target) == FORBIDDEN_LAYER {
            forbidden.insert(a.name.clone());
        }
    }
    if let Some(lib) = units.iter().find(|u| u.in_src(engine) == Some("lib.rs")) {
        forbidden.extend(lib_aliases(&lib.code));
    }
    for u in units {
        let Some(rel) = u.in_src(engine) else {
            continue;
        };
        if !(rel == "platform.rs" || rel.starts_with("platform/")) {
            continue;
        }
        let depth = module_depth(rel);
        for (name, line) in root_refs(&u.code, depth) {
            if forbidden.contains(&name) {
                count(
                    &mut out,
                    u.path.clone(),
                    format!("{}:{line} crate::{name}", u.path),
                );
            }
        }
    }
    Ok(out)
}

fn first_segment(path: &str) -> &str {
    path.split("::")
        .map(str::trim)
        .find(|s| !s.is_empty() && *s != "crate" && *s != "self")
        .unwrap_or("")
}

/// How many `super::` lead from the file's module to the crate root.
fn module_depth(rel: &str) -> usize {
    let segments: Vec<&str> = rel.split('/').collect();
    if segments.last() == Some(&"mod.rs") {
        segments.len() - 1
    } else {
        segments.len()
    }
}

/// The root names of `lib.rs` that re-export something under `accounting`.
fn lib_aliases(toks: &[Token]) -> Vec<String> {
    let mut out = Vec::new();
    for item in lexer::items(toks) {
        if lexer::classify(toks, item.clone()) != ItemClass::ReExport {
            continue;
        }
        let Some(use_at) = (item.start..item.end).find(|&k| toks[k].is_ident("use")) else {
            continue;
        };
        let mut bindings = Vec::new();
        use_tree(toks, use_at + 1, item.end, &[], &mut bindings);
        for (bound, path) in bindings {
            let first = path
                .iter()
                .find(|s| *s != "crate" && *s != "self")
                .map(String::as_str);
            if first == Some(FORBIDDEN_LAYER) && bound != "_" {
                out.push(bound);
            }
        }
    }
    out
}

/// The bindings of a `use` tree at `toks[i]`: (bound name, full path). Returns the index after
/// the tree.
pub(crate) fn use_tree(
    toks: &[Token],
    mut i: usize,
    end: usize,
    prefix: &[String],
    out: &mut Vec<(String, Vec<String>)>,
) -> usize {
    let mut path = prefix.to_vec();
    while i < end {
        match &toks[i].tok {
            Tok::Punct(':') => i += 1,
            Tok::Punct('*') => return i + 1,
            Tok::Punct('{') => {
                i += 1;
                while i < end && !toks[i].is_punct('}') {
                    if toks[i].is_punct(',') {
                        i += 1;
                        continue;
                    }
                    i = use_tree(toks, i, end, &path, out).max(i + 1);
                }
                return i + 1;
            }
            Tok::Ident(name) => {
                let name = name.clone();
                i += 1;
                if toks.get(i).is_some_and(|t| t.is_punct(':'))
                    && toks.get(i + 1).is_some_and(|t| t.is_punct(':'))
                {
                    path.push(name);
                    i += 2;
                    continue;
                }
                if toks.get(i).is_some_and(|t| t.is_ident("as")) {
                    if let Some(alias) = toks.get(i + 1).and_then(Token::ident) {
                        path.push(name);
                        out.push((alias.to_string(), path));
                    }
                    return i + 2;
                }
                if name == "self" {
                    if let Some(last) = path.last().cloned() {
                        out.push((last, path));
                    }
                } else {
                    path.push(name.clone());
                    out.push((name, path));
                }
                return i;
            }
            _ => return i + 1,
        }
    }
    i
}

/// The first segments after the crate root of every root path in the tokens: `crate::x`,
/// `$crate::x`, `crate::{x, y}`, and `super::…::x` with `depth` supers.
fn root_refs(toks: &[Token], depth: usize) -> Vec<(String, u32)> {
    let path_sep = |k: usize| {
        toks.get(k).is_some_and(|t| t.is_punct(':'))
            && toks.get(k + 1).is_some_and(|t| t.is_punct(':'))
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        let after_root = if toks[i].is_ident("crate") && path_sep(i + 1) {
            Some(i + 3)
        } else if toks[i].is_ident("super") && !(i >= 2 && path_sep(i - 2)) {
            let mut j = i;
            let mut supers = 0;
            while toks.get(j).is_some_and(|t| t.is_ident("super")) && path_sep(j + 1) {
                supers += 1;
                j += 3;
            }
            (supers == depth && depth > 0).then_some(j)
        } else {
            None
        };
        let Some(j) = after_root else {
            i += 1;
            continue;
        };
        let line = toks[i].line;
        match toks.get(j).map(|t| &t.tok) {
            Some(Tok::Ident(name)) => out.push((name.clone(), line)),
            Some(Tok::Punct('{')) => {
                let end = lexer::skip_group(toks, j);
                let mut depth_in = 0usize;
                let mut expect_name = true;
                for t in &toks[j + 1..end.saturating_sub(1)] {
                    match &t.tok {
                        Tok::Punct('{') => depth_in += 1,
                        Tok::Punct('}') => depth_in = depth_in.saturating_sub(1),
                        Tok::Punct(',') if depth_in == 0 => expect_name = true,
                        Tok::Ident(name) if depth_in == 0 && expect_name => {
                            out.push((name.clone(), t.line));
                            expect_name = false;
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        i = j;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::fake::{input, krate};
    use crate::workspace::Alias;

    fn tree() -> Vec<(&'static str, &'static str, &'static str)> {
        vec![
            (
                "engine",
                "lib.rs",
                "pub mod platform;\npub mod accounting;\n\
                 pub use accounting::catalogs as core_catalogs;\n\
                 pub use accounting::{registers::{self as core_registers}, params};\n\
                 pub use platform::meta;\n",
            ),
            (
                "engine",
                "platform/meta/fields.rs",
                "use crate::meta::FieldMeta;\n\
                 use crate::accounting::chart;\n\
                 use crate::{platform::x, core_catalogs::Item};\n\
                 fn f() { super::super::super::params::get(); super::super::meta::x(); }\n\
                 // crate::accounting in a comment\n\
                 const S: &str = \"crate::accounting\";\n\
                 #[cfg(test)] mod tests { use crate::accounting::testing; }\n",
            ),
            (
                "engine",
                "platform/mod.rs",
                "pub mod meta;\nuse super::legacy_alias::X;\n",
            ),
            (
                "engine",
                "accounting/chart.rs",
                "use crate::platform::meta;\n",
            ),
            ("engine", "gl.rs", "use crate::accounting::chart;\n"),
        ]
    }

    #[test]
    fn platform_references_to_accounting_are_counted() {
        let mut input = input(vec![krate("engine")], &tree());
        input.aliases = vec![Alias {
            name: "legacy_alias".into(),
            target: "accounting::legacy".into(),
        }];
        let found = run(&input).unwrap();
        let fields = &found["engine/crates/engine/src/platform/meta/fields.rs"];
        assert_eq!(fields.count, Some(3), "{:?}", fields.at);
        assert_eq!(
            fields.at,
            vec![
                "engine/crates/engine/src/platform/meta/fields.rs:2 crate::accounting",
                "engine/crates/engine/src/platform/meta/fields.rs:3 crate::core_catalogs",
                "engine/crates/engine/src/platform/meta/fields.rs:4 crate::params",
            ]
        );
        assert_eq!(
            found["engine/crates/engine/src/platform/mod.rs"].count,
            Some(1),
            "alias from layers.txt through super:: at depth 1"
        );
        assert_eq!(found.len(), 2, "accounting/ and root files are not checked");
    }

    #[test]
    fn no_platform_folder_means_nothing_to_check() {
        let input = input(
            vec![krate("engine")],
            &[("engine", "gl.rs", "use crate::accounting::x;")],
        );
        assert!(run(&input).unwrap().is_empty());
    }

    #[test]
    fn use_trees_give_bindings() {
        let toks = lexer::tokenize("a::{b::{self, c as d}, e::*, f}");
        let mut out = Vec::new();
        use_tree(&toks, 0, toks.len(), &[], &mut out);
        let bound: Vec<&str> = out.iter().map(|(b, _)| b.as_str()).collect();
        assert_eq!(bound, vec!["b", "d", "f"]);
        assert_eq!(out[1].1, vec!["a", "b", "c"]);
    }
}
