//! `norm-readers`: every declared typed key of a norm of the legislation has a reader outside its
//! description and the tests. A key is a `const` of the type `Norm<…>`, `NormSeries<…>`,
//! `NormSwitch`, `NormChoice<…>`, `NormList<…>` or `NormFamilyKey<…>` in the production code of
//! `engine` and `mod-*` (also a line of the macro `norms!` of the core); a reader is any other
//! mention of its name outside `#[cfg(test)]`, except `NAME.def()` (the list of the descriptions
//! registered with `m.norms(..)`). A norm that nothing reads is one the program declares and never
//! applies: either the calculation is missing (a gap in the accounting) or the norm is not needed.
//! Key: `<file> <NAME>` of a key without a reader; the list only shrinks.

use std::collections::BTreeMap;

use crate::lexer::Token;
use crate::ratchet::{Findings, flag};
use crate::workspace::{Input, is_module_crate};

/// The types of the typed keys.
const KEY_TYPES: &[&str] = &[
    "Norm",
    "NormSeries",
    "NormSwitch",
    "NormChoice",
    "NormList",
    "NormFamilyKey",
];

/// Whether the crate's production code is scanned.
pub fn is_counted(krate: &str) -> bool {
    is_module_crate(krate) || krate == "engine"
}

/// The type after `:` at `toks[colon]` is a key type (`Norm<`, `keys::Norm<`, `NormSwitch`).
fn key_type_after(toks: &[Token], colon: usize) -> bool {
    let mut j = colon + 1;
    // a path: `engine::norms::keys::Norm`
    while toks.get(j).is_some_and(|t| t.ident().is_some())
        && toks.get(j + 1).is_some_and(|t| t.is_punct(':'))
        && toks.get(j + 2).is_some_and(|t| t.is_punct(':'))
    {
        j += 3;
    }
    toks.get(j)
        .and_then(Token::ident)
        .is_some_and(|name| KEY_TYPES.contains(&name))
}

/// The keys a file declares: `(index of the name, name)`. `const NAME: Norm<…>` anywhere, and a
/// line `NAME: Norm<…> = …` inside `norms! { … }`.
fn declarations(toks: &[Token]) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let in_macro: Option<(usize, usize)> = (0..toks.len())
        .find(|&i| {
            toks[i].is_ident("norms")
                && toks.get(i + 1).is_some_and(|t| t.is_punct('!'))
                && toks.get(i + 2).is_some_and(|t| t.is_punct('{'))
        })
        .map(|i| (i + 2, crate::lexer::skip_group(toks, i + 2)));
    for i in 0..toks.len() {
        let Some(name) = toks[i].ident() else {
            continue;
        };
        let colon = toks.get(i + 1).is_some_and(|t| t.is_punct(':'))
            && !toks.get(i + 2).is_some_and(|t| t.is_punct(':'))
            && (i == 0 || !toks[i - 1].is_punct(':'));
        if !colon || !key_type_after(toks, i + 1) {
            continue;
        }
        let is_const = i > 0 && toks[i - 1].is_ident("const");
        let in_norms = in_macro.is_some_and(|(open, end)| i > open && i < end);
        if is_const || in_norms {
            out.push((i, name));
        }
    }
    out
}

/// Whether the mention of a name at `toks[i]` is `NAME.def()`.
fn is_description(toks: &[Token], i: usize) -> bool {
    toks.get(i + 1).is_some_and(|t| t.is_punct('.'))
        && toks.get(i + 2).is_some_and(|t| t.is_ident("def"))
        && toks.get(i + 3).is_some_and(|t| t.is_punct('('))
}

pub fn run(input: &Input) -> Result<Findings, String> {
    // Name → the declarations (file, line).
    let mut keys: BTreeMap<String, Vec<(String, u32)>> = BTreeMap::new();
    // name → readers
    let mut readers: BTreeMap<String, u64> = BTreeMap::new();
    let scanned = || {
        input
            .sources
            .iter()
            .filter(|(k, _)| is_counted(k))
            .flat_map(|(_, units)| units.iter())
    };
    for u in scanned() {
        for (i, name) in declarations(&u.code) {
            keys.entry(name.to_string())
                .or_default()
                .push((u.path.clone(), u.code[i].line));
        }
    }
    for u in scanned() {
        let declared: Vec<usize> = declarations(&u.code).iter().map(|(i, _)| *i).collect();
        for (i, t) in u.code.iter().enumerate() {
            let Some(name) = t.ident() else { continue };
            if !keys.contains_key(name) || declared.contains(&i) || is_description(&u.code, i) {
                continue;
            }
            *readers.entry(name.to_string()).or_default() += 1;
        }
    }
    let mut out = Findings::new();
    for (name, at) in &keys {
        if readers.get(name).copied().unwrap_or_default() > 0 {
            continue;
        }
        for (path, line) in at {
            flag(&mut out, format!("{path} {name}"), format!("{path}:{line}"));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::fake;

    #[test]
    fn a_key_without_a_reader_is_found() {
        let keys = r#"
pub const READ: Norm<Amount> = Norm::amount(def("a", "A", KA, None));
pub const ONLY_LISTED: engine::norms::keys::Norm<Days> = Norm::days(def("b", "B", KI, None));
pub const SWITCH: NormSwitch = NormSwitch::new(def("c", "C", KI, None));
pub const DEFS: &[NormDef] = &[READ.def(), ONLY_LISTED.def(), SWITCH.def()];
norms! {
    IN_MACRO: Norm<Amount> = amount("d", "D", KA, 2) in Payroll;
}
fn f(ctx: &C, d: Date) { let _ = READ.on(ctx, d); helper(IN_MACRO); }
#[cfg(test)]
mod tests { fn t() { let _ = SWITCH.in_force(ctx, d); } }
"#;
        let input = fake::input(vec![fake::krate("mod-a")], &[("mod-a", "keys.rs", keys)]);
        let found: Vec<String> = run(&input).unwrap().into_keys().collect();
        assert_eq!(
            found,
            vec![
                "modules/a/backend/src/keys.rs ONLY_LISTED",
                "modules/a/backend/src/keys.rs SWITCH"
            ]
        );
    }
}
