//! `clippy-bools`: the compiler does not notice when two `bool` parameters of one function are
//! swapped (`add(side, debt: bool, dr: bool, …)` in `engine::accounting`; `hourly: bool` for a pay
//! system), so a closed enum names each choice. The rule measures what clippy
//! `fn_params_excessive_bools` with `max-fn-params-bools = 1` (clippy.toml) and
//! `struct_excessive_bools` (more than 3 `bool` fields) measure: in the product crates, a function
//! with two or more `bool` parameters, or a struct with more than three `bool` fields, is a
//! violation. The clippy lints are switched on (`deny`) for a crate when the crate is converted;
//! until then this rule is their report and, where the crate is clean, their gate.
//!
//! **A declared exception** is the clippy attribute itself on the item, with its reason:
//! `#[expect(clippy::struct_excessive_bools, reason = "…")]` on a struct (independent yes/no
//! attributes of a stored card, read by name, not a state in disguise) or
//! `#[expect(clippy::fn_params_excessive_bools, reason = "…")]` on a function. Clippy checks that
//! the lint still fires there, and this rule skips the item. A struct counts only its fields of the
//! type `bool` itself, as clippy does (an `Option<bool>` box of a form is not a flag); a function
//! counts `Option<bool>` parameters too. An attribute without a non-empty `reason` declares
//! nothing.

use super::{Gate, Pending, Rule, Violation, Z2, close_of, signatures, structs, type_is};
use crate::lexer::{Tok, Token};
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "clippy-bools",
    guarantee: "T-ROLE, T-PAY",
    about: "A function with two or more bool parameters, or a struct with more than three bool \
            fields (clippy fn_params_excessive_bools with max-fn-params-bools = 1, \
            struct_excessive_bools) — a closed enum. The product crates.",
    run,
    gate: Gate::AllBut(PENDING),
};

const PENDING: &[Pending] = &[Pending::zone(
    "engine/crates/engine/src/platform/analytics/",
    Z2,
)];

/// clippy `max-struct-bools` (its default).
const MAX_STRUCT_BOOLS: usize = 3;

/// The clippy lint that a struct with too many `bool` fields triggers.
const STRUCT_LINT: &str = "struct_excessive_bools";
/// The clippy lint that a function with too many `bool` parameters triggers.
const FN_LINT: &str = "fn_params_excessive_bools";

/// The lines of the items (`struct` / `fn`) that carry `#[expect(clippy::<lint>, reason =
/// "<non-empty>")]` (or `allow` with a reason) for the lint.
fn declared(toks: &[Token], lint: &str) -> Vec<u32> {
    let keyword = if lint == STRUCT_LINT { "struct" } else { "fn" };
    let mut out = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        if !t.is_punct('#') || !toks.get(i + 1).is_some_and(|t| t.is_punct('[')) {
            continue;
        }
        let end = close_of(toks, i + 1);
        let body = &toks[i + 2..end.min(toks.len())];
        let expects = body
            .first()
            .is_some_and(|t| t.is_ident("expect") || t.is_ident("allow"));
        let names_lint = body.windows(4).any(|w| {
            w[0].is_ident("clippy")
                && w[1].is_punct(':')
                && w[2].is_punct(':')
                && w[3].is_ident(lint)
        });
        let reason = body.windows(3).any(|w| {
            w[0].is_ident("reason")
                && w[1].is_punct('=')
                && matches!(&w[2].tok, Tok::Str(r) if !r.trim().is_empty())
        });
        if !(expects && names_lint && reason) {
            continue;
        }
        if let Some(item) = toks[end..].iter().find(|t| t.is_ident(keyword)) {
            out.push(item.line);
        }
    }
    out
}

pub fn run(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    for (_, u) in super::units(input, super::is_product) {
        let toks = &u.code;
        let declared_fns = declared(toks, FN_LINT);
        let declared_structs = declared(toks, STRUCT_LINT);
        for s in signatures(toks) {
            if declared_fns.contains(&s.line) {
                continue;
            }
            let bools: Vec<&str> = s
                .params
                .iter()
                .filter(|p| type_is(toks, p.ty.clone(), &["bool"]))
                .map(|p| p.name.as_str())
                .collect();
            if bools.len() >= 2 {
                out.push(Violation::new(
                    &u.path,
                    s.line,
                    format!("fn {}({}: bool)", s.name, bools.join(", ")),
                ));
            }
        }
        for s in structs(toks) {
            if declared_structs.contains(&s.line) {
                continue;
            }
            let n = s
                .fields
                .iter()
                // clippy `struct_excessive_bools` counts the fields of the type `bool` itself
                .filter(|f| toks[f.ty.clone()].len() == 1 && type_is(toks, f.ty.clone(), &["bool"]))
                .count();
            if n > MAX_STRUCT_BOOLS {
                out.push(Violation::new(
                    &u.path,
                    s.line,
                    format!("struct {}: {n} bool fields", s.name),
                ));
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::fake::found;

    #[test]
    fn bool_parameters_and_fields() {
        let src = "fn add(side: Side, debt: bool, dr: bool) {}
            fn one(flag: bool, n: u8) {}
            struct Flags { a: bool, b: bool, c: bool, d: bool }
            struct Few { a: bool, b: bool, c: bool }
            struct Graphs { a: bool, b: bool, c: Option<bool>, d: Option<bool> }";
        assert_eq!(
            found(run, "mod-x", "modules/x/backend/src/a.rs", src),
            vec!["1 fn add(debt, dr: bool)", "3 struct Flags: 4 bool fields"]
        );
    }

    #[test]
    fn the_attribute_of_clippy_with_a_reason_declares_an_exception() {
        let src = "#[expect(clippy::struct_excessive_bools, reason = \"the flags of a card\")]
            pub struct Card { a: bool, b: bool, c: bool, d: bool }
            #[expect(clippy::struct_excessive_bools)]
            struct NoReason { a: bool, b: bool, c: bool, d: bool }
            #[expect(clippy::fn_params_excessive_bools, reason = \"\")]
            fn empty(a: bool, b: bool) {}
            #[expect(clippy::fn_params_excessive_bools, reason = \"the bits of a form\")]
            pub(crate) fn bits(a: bool, b: bool) {}";
        assert_eq!(
            found(run, "mod-x", "modules/x/backend/src/a.rs", src),
            vec!["4 struct NoReason: 4 bool fields", "6 fn empty(a, b: bool)"]
        );
    }
}
