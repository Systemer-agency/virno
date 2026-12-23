//! `string-code-match`: a `match` over a string with two or more arms of UPPER_SNAKE codes
//! (`"CUSTOMER_PAYMENT" => …`) classifies by text: a new code falls into the `_` arm and nobody is
//! told, because `wildcard_enum_match_arm` guards only a `match` over an enum. The code is parsed
//! into an enum once (`from_code`, `FromStr`) and then matched exhaustively. A `match` (or
//! `matches!`) whose arms hold two or more string literals of the form `^[A-Z][A-Z0-9_]+$` is a
//! violation, except in the parser itself: a function named `from_code`, `from_str`, `parse*`,
//! `decode*`, `try_from`, `from_wire`, `of_code`. Applies to the product crates.

use super::{Gate, Pending, Rule, Violation, enclosing_fns, str_lit};
use crate::lexer::{Tok, Token};
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "string-code-match",
    guarantee: "T-ROLE",
    about: "A match (or matches!) over a string with two or more UPPER_SNAKE code arms outside \
            a parser (from_code, from_str, parse*, decode*, try_from, from_wire, of_code) — parse \
            into an enum, then an exhaustive match. The product crates.",
    run,
    gate: Gate::AllBut(PENDING),
};

const PENDING: &[Pending] = &[];

/// A code of an enum value on the wire: `UPPER_SNAKE`, two characters or more.
pub fn is_code(s: &str) -> bool {
    s.len() >= 2
        && s.starts_with(|c: char| c.is_ascii_uppercase())
        && s.chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

fn is_parser(name: &str) -> bool {
    matches!(
        name,
        "from_code" | "from_str" | "try_from" | "from_wire" | "of_code"
    ) || name.starts_with("parse")
        || name.starts_with("decode")
}

/// The code literals among the arm patterns of the match whose body opens at `toks[open]`.
fn arm_codes(toks: &[Token], open: usize) -> Vec<(u32, String)> {
    let close = super::close_of(toks, open);
    let mut out = Vec::new();
    let mut j = open + 1;
    // At the start of an arm: the pattern runs to `=>`.
    let mut in_pattern = true;
    let mut depth = 0i32;
    while j < close {
        let t = &toks[j];
        match &t.tok {
            Tok::Punct('(' | '[' | '{') => depth += 1,
            Tok::Punct(')' | ']' | '}') => {
                depth -= 1;
                // The block of an arm ends the arm (no comma after it).
                if depth == 0 && t.is_punct('}') && !in_pattern {
                    in_pattern = true;
                }
            }
            Tok::Punct('=') if depth == 0 && toks.get(j + 1).is_some_and(|n| n.is_punct('>')) => {
                in_pattern = false;
            }
            Tok::Punct(',') if depth == 0 && !in_pattern => in_pattern = true,
            Tok::Str(s) if in_pattern && depth == 0 && is_code(s) => out.push((t.line, s.clone())),
            _ => {}
        }
        j += 1;
    }
    out
}

pub fn run(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    for (_, u) in super::units(input, super::is_product) {
        let toks = &u.code;
        let fns = enclosing_fns(toks);
        for (i, t) in toks.iter().enumerate() {
            if fns[i].as_deref().is_some_and(is_parser) {
                continue;
            }
            let codes = if t.is_ident("match") {
                let mut j = i + 1;
                let mut d = 0i32;
                while let Some(u) = toks.get(j) {
                    match u.tok {
                        Tok::Punct('(' | '[') => d += 1,
                        Tok::Punct(')' | ']') => d -= 1,
                        Tok::Punct('{') if d == 0 => break,
                        Tok::Punct(';') => break,
                        _ => {}
                    }
                    j += 1;
                }
                if !toks.get(j).is_some_and(|u| u.is_punct('{')) {
                    continue;
                }
                arm_codes(toks, j)
            } else if t.is_ident("matches")
                && toks.get(i + 1).is_some_and(|u| u.is_punct('!'))
                && toks.get(i + 2).is_some_and(|u| u.is_punct('('))
            {
                let close = super::close_of(toks, i + 2);
                let args = super::split_commas(toks, i + 3, close);
                args.get(1)
                    .map(|r| {
                        toks[r.clone()]
                            .iter()
                            .filter_map(|t| {
                                str_lit(Some(t))
                                    .filter(|s| is_code(s))
                                    .map(|s| (t.line, s.to_string()))
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            } else {
                continue;
            };
            if codes.len() >= 2 {
                let names: Vec<&str> = codes.iter().map(|(_, s)| s.as_str()).take(3).collect();
                let more = if codes.len() > 3 { ", …" } else { "" };
                out.push(Violation::new(
                    &u.path,
                    t.line,
                    format!(
                        "{} over codes ({}{more})",
                        if t.is_ident("match") {
                            "match"
                        } else {
                            "matches!"
                        },
                        names.join(", ")
                    ),
                ));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::fake::found;

    #[test]
    fn a_match_over_codes_outside_the_parser() {
        let src = r#"
            fn classify(op: &str) -> Kind {
                match op {
                    "CUSTOMER_PAYMENT" | "SUPPLIER_REFUND" => Kind::Income,
                    "OTHER" => { Kind::Other }
                    s if s.is_empty() => Kind::None,
                    _ => Kind::Other,
                }
            }
            fn from_code(s: &str) -> Option<Op> {
                match s { "A_B" => Some(Op::A), "C_D" => Some(Op::C), _ => None }
            }
            fn one(s: &str) { match s { "ONLY" => {}, x => { let _ = match x { "a" => 1, "b" => 2, _ => 3 }; } } }
            fn m(s: &str) -> bool { matches!(s, "NEEDS_RECLOSE" | "FILED") }
        "#;
        assert_eq!(
            found(run, "mod-x", "modules/x/backend/src/a.rs", src),
            vec![
                "3 match over codes (CUSTOMER_PAYMENT, SUPPLIER_REFUND, OTHER)",
                "14 matches! over codes (NEEDS_RECLOSE, FILED)"
            ]
        );
    }
}
