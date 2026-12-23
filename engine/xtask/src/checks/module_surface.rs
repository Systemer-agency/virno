//! `module-surface`: the names of the registration API that a module sees (≈143 by a hand count).
//! The check does not shrink the surface, it only keeps it from growing unnoticed. Every name is
//! declared in place, `// surface: <why>` on the line of the item or in the comment lines right
//! above it (a declaration at its owner instead of a line of an allowlist), and the rule
//! `module-surface` (rules/module_surface.rs) fails on a name without one. This module is the
//! census: [`run`] gives every name (for `cargo xtask metrics`), [`undeclared`] those without their
//! declaration.
//!
//! Counted in the production code of `engine` (outside `#[cfg(test)]`):
//!
//! * `builder`: the `pub fn` of the inherent `impl … ModuleBuilder` blocks (the verbs);
//! * `handle`: the `pub fn` of the handles the verbs return ([`HANDLES`]);
//! * `manifest`: the `pub fn` of `impl Manifest`;
//! * `extension`: the items of the trait `Extension` (types, constants, hooks) and the `pub fn` of
//!   the types its hooks receive ([`EXTENSION_TYPES`]);
//! * `module`: the items of the trait `Module`;
//! * `point`: the points of contribution the core and the platform declare (`impl Point for`,
//!   `port!`; the same scan as the check `ports`).
//!
//! A type or a trait in the tables that the core does not define is an error of the check, because
//! the table would silently stop counting it. Key: `<group> <Type>::<name>` (`point <Point>`).

use std::collections::BTreeSet;

use crate::checks::ports;
use crate::lexer::{self, Tok, Token};
use crate::ratchet::{Findings, flag};
use crate::workspace::Input;

/// The marker that declares a name of the surface in place: `// surface: <why>`.
pub const SURFACE: &str = "// surface:";

/// Whether the item on `line` of `text` is declared [`SURFACE`] with a reason.
pub fn declared(text: &str, line: u32) -> bool {
    crate::checks::silent_fallbacks::marked(text, line, |l| {
        l.split_once(SURFACE)
            .is_some_and(|(_, why)| !why.trim().is_empty())
    })
}

/// The names of the surface without their declaration [`SURFACE`]: `(key, path, line)`.
pub fn undeclared(input: &Input) -> Result<Vec<(String, String, u32)>, String> {
    let mut out = Vec::new();
    for (key, f) in run(input)? {
        for at in &f.at {
            let (path, line) = at
                .rsplit_once(':')
                .and_then(|(p, l)| Some((p, l.parse::<u32>().ok()?)))
                .ok_or_else(|| format!("the place `{at}` of `{key}` has no line"))?;
            let text = input
                .sources
                .values()
                .chain(input.extra_sources.values())
                .flatten()
                .find(|u| u.path == path)
                .map(|u| u.text.as_str())
                .ok_or_else(|| format!("the place `{at}` of `{key}` is not a scanned file"))?;
            if !declared(text, line) {
                out.push((key.clone(), path.to_string(), line));
            }
        }
    }
    Ok(out)
}

/// The builder a module gets in `Module::register`.
pub const BUILDER: &str = "ModuleBuilder";

/// The handles of the objects a verb of the builder declares.
pub const HANDLES: &[&str] = &[
    "DocDecl",
    "TypedDocDecl",
    "CatDecl",
    "TypedCatDecl",
    "RegDecl",
    "RepDecl",
    "RuleDecl",
    "ExtDecl",
];

/// The types the hooks of an `Extension` get.
pub const EXTENSION_TYPES: &[&str] = &["ExtRow", "Checks", "States", "Values", "Moves"];

/// The traits whose items are the surface: the group and the trait.
pub const TRAITS: &[(&str, &str)] = &[("extension", "Extension"), ("module", "Module")];

/// The group of the `pub fn` of an inherent impl of `ty`, if counted.
fn group_of(ty: &str) -> Option<&'static str> {
    if ty == BUILDER {
        Some("builder")
    } else if HANDLES.contains(&ty) {
        Some("handle")
    } else if ty == "Manifest" {
        Some("manifest")
    } else if EXTENSION_TYPES.contains(&ty) {
        Some("extension")
    } else {
        None
    }
}

/// The index after the angle brackets that open at `toks[i]` (`<…>`, nested; `->` inside does
/// not close).
fn skip_angles(toks: &[Token], i: usize) -> usize {
    let mut depth = 0usize;
    let mut j = i;
    while let Some(t) = toks.get(j) {
        if t.is_punct('<') {
            depth += 1;
        } else if t.is_punct('>') && !(j > 0 && toks[j - 1].is_punct('-')) {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return j + 1;
            }
        }
        j += 1;
    }
    toks.len()
}

/// The self type of the inherent impl that starts at `toks[i]` (the identifier `impl`): the last
/// segment of its path, and the index of the opening brace of its body; `None` for a trait impl.
fn inherent_impl(toks: &[Token], i: usize) -> Option<(&str, usize)> {
    let mut j = i + 1;
    if toks.get(j).is_some_and(|t| t.is_punct('<')) {
        j = skip_angles(toks, j);
    }
    let mut last = None;
    while let Some(name) = toks.get(j).and_then(Token::ident) {
        last = Some(name);
        j += 1;
        if toks.get(j).is_some_and(|t| t.is_punct('<')) {
            j = skip_angles(toks, j);
        }
        if toks.get(j).is_some_and(|t| t.is_punct(':'))
            && toks.get(j + 1).is_some_and(|t| t.is_punct(':'))
        {
            j += 2;
            continue;
        }
        break;
    }
    let ty = last?;
    if toks.get(j).is_some_and(|t| t.is_ident("for")) {
        return None;
    }
    let open = (j..toks.len()).find(|&k| toks[k].is_punct('{') || toks[k].is_punct(';'))?;
    toks[open].is_punct('{').then_some((ty, open))
}

/// The items at the top level of the body that opens at `toks[open]`: `(keyword, name, line)`
/// for `fn`, `const`, `type`, with whether the item is `pub` (not `pub(…)`).
fn body_items(toks: &[Token], open: usize) -> Vec<(&str, &str, u32, bool)> {
    let close = lexer::skip_group(toks, open);
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut k = open + 1;
    while k + 1 < close {
        match &toks[k].tok {
            Tok::Punct('{' | '(' | '[') => depth += 1,
            Tok::Punct('}' | ')' | ']') => depth = depth.saturating_sub(1),
            Tok::Ident(w) if depth == 0 && matches!(w.as_str(), "fn" | "const" | "type") => {
                if let Some(name) = toks.get(k + 1).and_then(Token::ident) {
                    // `pub fn`, `pub const fn`, `pub async fn`; `pub(crate) fn` is not public
                    let mut b = k;
                    while b > open + 1
                        && toks[b - 1]
                            .ident()
                            .is_some_and(|q| matches!(q, "const" | "async" | "unsafe" | "extern"))
                    {
                        b -= 1;
                    }
                    let public = toks[b - 1].is_ident("pub");
                    // `const fn` is a function: counted at its `fn`
                    if !(w == "const" && name == "fn") {
                        out.push((w.as_str(), name, toks[k].line, public));
                    }
                }
            }
            _ => {}
        }
        k += 1;
    }
    out
}

pub fn run(input: &Input) -> Result<Findings, String> {
    let mut out = Findings::new();
    if input.krate("engine").is_none() {
        return Ok(out);
    }
    let mut seen_types: BTreeSet<&str> = BTreeSet::new();
    let mut seen_traits: BTreeSet<&str> = BTreeSet::new();
    for u in input.units("engine") {
        let toks = &u.code;
        for (i, t) in toks.iter().enumerate() {
            if t.is_ident("impl") {
                let Some((ty, open)) = inherent_impl(toks, i) else {
                    continue;
                };
                let Some(group) = group_of(ty) else {
                    continue;
                };
                seen_types.insert(group_types(ty));
                for (kw, name, line, public) in body_items(toks, open) {
                    if kw == "fn" && public {
                        flag(
                            &mut out,
                            format!("{group} {ty}::{name}"),
                            format!("{}:{line}", u.path),
                        );
                    }
                }
            } else if t.is_ident("trait") {
                let Some(name) = toks.get(i + 1).and_then(Token::ident) else {
                    continue;
                };
                let Some((group, tr)) = TRAITS.iter().find(|(_, tr)| *tr == name) else {
                    continue;
                };
                let Some(open) = (i..toks.len()).find(|&k| toks[k].is_punct('{')) else {
                    continue;
                };
                seen_traits.insert(tr);
                for (_, item, line, _) in body_items(toks, open) {
                    flag(
                        &mut out,
                        format!("{group} {tr}::{item}"),
                        format!("{}:{line}", u.path),
                    );
                }
            }
        }
    }
    let mut missing: Vec<String> = std::iter::once(BUILDER)
        .chain(["Manifest"])
        .chain(HANDLES.iter().copied())
        .chain(EXTENSION_TYPES.iter().copied())
        .filter(|ty| !seen_types.contains(ty))
        .map(|ty| format!("  type `{ty}`: no inherent impl in engine"))
        .collect();
    missing.extend(
        TRAITS
            .iter()
            .filter(|(_, tr)| !seen_traits.contains(tr))
            .map(|(_, tr)| format!("  trait `{tr}`: not defined in engine")),
    );
    if !missing.is_empty() {
        return Err(format!(
            "the tables of the check (ce/engine/xtask/src/checks/module_surface.rs) name what the \
             core no longer defines: the check would silently stop counting it\n{}",
            missing.join("\n")
        ));
    }
    for (name, decl) in ports::points(input)? {
        flag(&mut out, format!("point {name}"), decl.at);
    }
    Ok(out)
}

/// The name of a counted type as a `'static` str of the tables (for the check of staleness).
fn group_types(ty: &str) -> &'static str {
    std::iter::once(BUILDER)
        .chain(["Manifest"])
        .chain(HANDLES.iter().copied())
        .chain(EXTENSION_TYPES.iter().copied())
        .find(|t| *t == ty)
        .unwrap_or("")
}

/// The number of names by group (`builder`, `handle`, …), for `cargo xtask metrics`.
pub fn by_group(findings: &Findings) -> std::collections::BTreeMap<String, u64> {
    let mut out = std::collections::BTreeMap::new();
    for key in findings.keys() {
        let group = key.split_whitespace().next().unwrap_or("?").to_string();
        *out.entry(group).or_default() += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::fake::{input, krate};

    /// A fake core with every table type and trait, so that none is stale.
    fn core(extra: &str) -> String {
        let mut src = String::from(
            "pub trait Module { fn manifest(&self) -> Manifest; fn register(&self, m: &mut ModuleBuilder<'_>); }\n\
             pub trait Extension: Sized + 'static { type On: Target; const ANCHOR: Anchor = Anchor::End; fn fill(_r: &dyn PostingReads) -> Result<()> { Ok(()) } }\n\
             impl Manifest { pub fn new() -> Self { todo() } pub fn requires<P: ?Sized + Point<Arity = One>>(mut self) -> Self { self } fn private(&self) {} }\n",
        );
        for ty in HANDLES.iter().chain(EXTENSION_TYPES) {
            src.push_str(&format!("impl {ty} {{}}\n"));
        }
        src.push_str(extra);
        src
    }

    fn keys(f: &Findings) -> Vec<&str> {
        f.keys().map(String::as_str).collect()
    }

    #[test]
    fn the_public_names_of_the_builder_handles_manifest_and_extension_are_counted() {
        let core = core(
            "impl<'a> ModuleBuilder<'a> {\n\
             pub fn document<K: TypedDocument>(&mut self) -> DocDecl<'_> { let f = || { pub fn inner() {} }; todo() }\n\
             pub(crate) fn core_only(&mut self) {}\n\
             fn private(&self) {}\n\
             pub const fn id(&self) -> ModuleId { self.id }\n\
             }\n\
             impl crate::app::ModuleBuilder<'_> { pub fn demo(&mut self) {} }\n\
             impl<'m, K: TypedDocument> TypedDocDecl<'m, K> where K: Fn() -> u8 { pub fn based_on<B>(self) -> Self { self } }\n\
             impl<'s, E: Extension> ExtRow<'s, E> { pub fn write<T>(&mut self, f: FieldId<T>) {} }\n\
             impl Sealed for ModuleBuilder<'_> { fn sealed() {} }\n\
             impl Point for dyn Staffing { type Arity = Optional; }\n\
             port!(dyn CostingProvider, One, \"costing\");\n\
             #[cfg(test)] impl ModuleBuilder<'_> { pub fn test_only(&mut self) {} }\n",
        );
        let input = input(
            vec![krate("engine")],
            &[("engine", "app.rs", core.as_str())],
        );
        let found = run(&input).unwrap();
        assert_eq!(
            keys(&found),
            vec![
                "builder ModuleBuilder::demo",
                "builder ModuleBuilder::document",
                "builder ModuleBuilder::id",
                "extension ExtRow::write",
                "extension Extension::ANCHOR",
                "extension Extension::On",
                "extension Extension::fill",
                "handle TypedDocDecl::based_on",
                "manifest Manifest::new",
                "manifest Manifest::requires",
                "module Module::manifest",
                "module Module::register",
                "point CostingProvider",
                "point Staffing",
            ]
        );
        let groups = by_group(&found);
        assert_eq!(groups["builder"], 3);
        assert_eq!(groups["point"], 2);
        assert_eq!(
            found["builder ModuleBuilder::demo"].at,
            vec!["engine/crates/engine/src/app.rs:23"]
        );
    }

    #[test]
    fn a_type_of_the_tables_the_core_no_longer_defines_is_an_error() {
        let core = core("impl ModuleBuilder<'_> { pub fn id(&self) {} }\n")
            .replace("impl RuleDecl {}\n", "");
        let input = input(
            vec![krate("engine")],
            &[("engine", "app.rs", core.as_str())],
        );
        let err = run(&input).unwrap_err();
        assert!(
            err.contains("type `RuleDecl`: no inherent impl in engine"),
            "{err}"
        );
        // A workspace without the core has no surface.
        let none = crate::checks::fake::input(vec![krate("mod-a")], &[]);
        assert!(run(&none).unwrap().is_empty());
    }
}
