//! `silent-fallbacks-calc`: in the calculation zone (`engine/src/accounting` and the folders
//! `documents/`, `closing/`, `domain/`, `regforms/` of `mod-*`) an absent value does not become a
//! zero. Counted are `.unwrap_or(0)` / `.unwrap_or(X::ZERO)` / `.unwrap_or(dec!(0))` /
//! `.unwrap_or(X::default())`, `.unwrap_or_default()`, `.unwrap_or_else(|| <zero>)`,
//! `.map_or(<zero>, …)` and a match arm `Err(_) => <empty>` (the patterns of `silent-fallbacks`,
//! which counts them everywhere in a ratchet). A value that is not entered, missing or failed is a
//! type (`Entered`, `Sourced`, `AverageResult`, `Result`), not a number. A place marked
//! `// saturate: <why>` (a justified saturation, declared at the place) is not counted.

use super::{Gate, Pending, Rule, Violation, ident, is_path_sep};
use crate::checks::silent_fallbacks::{justified, places};
use crate::lexer::{Tok, Token};
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "silent-fallbacks-calc",
    guarantee: "T-KNOWN",
    about: "In the zone of the calculations (engine/src/accounting, mod-*/…/{documents,closing,\
            domain,regforms}/), an absence turned into a zero: unwrap_or(0 / X::ZERO / \
            dec!(0) / X::default()), unwrap_or_default(), unwrap_or_else(|| zero), \
            map_or(zero, …), Err(_) => empty; `// saturate: why` declares a justified one.",
    run,
    gate: Gate::AllBut(PENDING),
};

const PENDING: &[Pending] = &[];

/// A file in the calculation zone.
pub fn in_calc_zone(path: &str) -> bool {
    if path.starts_with("engine/crates/engine/src/accounting/") {
        return true;
    }
    path.starts_with("modules/")
        && path
            .split('/')
            .any(|seg| matches!(seg, "documents" | "closing" | "domain" | "regforms"))
}

/// A zero value at `toks[i..]`: `0`, `0.0`, `X::ZERO`, `dec!(0)`, `X::default()`.
fn zero_at(toks: &[Token], i: usize) -> bool {
    match toks.get(i).map(|t| &t.tok) {
        Some(Tok::Num(n)) => {
            let digits: String = n
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '_')
                .collect();
            !digits.is_empty() && digits.chars().all(|c| matches!(c, '0' | '.' | '_'))
        }
        Some(Tok::Ident(w)) if w == "dec" => {
            toks.get(i + 1).is_some_and(|t| t.is_punct('!')) && zero_at(toks, i + 3)
        }
        Some(Tok::Ident(_)) => {
            let mut k = i;
            while toks.get(k).and_then(Token::ident).is_some() && is_path_sep(toks, k + 1) {
                k += 3;
            }
            k > i
                && (ident(toks.get(k)) == "ZERO"
                    || ident(toks.get(k)) == "default"
                        && toks.get(k + 1).is_some_and(|t| t.is_punct('('))
                        && toks.get(k + 2).is_some_and(|t| t.is_punct(')')))
        }
        _ => false,
    }
}

/// The zero fallbacks of a file: `(line, what)`.
pub fn zero_fallbacks(toks: &[Token]) -> Vec<(u32, &'static str)> {
    let mut out = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        let dot = i > 0 && toks[i - 1].is_punct('.');
        let call = toks.get(i + 1).is_some_and(|p| p.is_punct('('));
        if !dot || !call {
            continue;
        }
        let what = match ident(Some(t)) {
            "unwrap_or" if zero_at(toks, i + 2) => Some("unwrap_or(zero)"),
            "map_or" if zero_at(toks, i + 2) => Some("map_or(zero, …)"),
            "unwrap_or_default" => Some("unwrap_or_default()"),
            "unwrap_or_else"
                if toks.get(i + 2).is_some_and(|p| p.is_punct('|'))
                    && toks.get(i + 3).is_some_and(|p| p.is_punct('|'))
                    && zero_at(toks, i + 4) =>
            {
                Some("unwrap_or_else(|| zero)")
            }
            _ => None,
        };
        if let Some(what) = what {
            out.push((t.line, what));
        }
    }
    for (line, what) in places(toks) {
        if what == "Err(_) => empty" {
            out.push((line, what));
        }
    }
    out.sort();
    out
}

pub fn run(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    for (_, u) in super::units(input, super::is_engine_or_module) {
        if !in_calc_zone(&u.path) {
            continue;
        }
        for (line, what) in zero_fallbacks(&u.code) {
            if !justified(&u.text, line) {
                out.push(Violation::new(&u.path, line, what));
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
    fn zeros_for_an_absence_in_a_calculation() {
        let src = "fn f(x: Option<Amount>, r: Result<Qty, E>) {
            let a = x.unwrap_or(Amount::ZERO);
            let b = x.unwrap_or_default();
            let c = y.map_or(0, |v| v.days);
            let d = z.unwrap_or_else(|| dec!(0));
            let e = match r { Ok(q) => q, Err(_) => Qty::ZERO };
            let f = name.unwrap_or(\"—\");
            // saturate: a missing row is an empty month by the norm
            let g = x.unwrap_or(Amount::ZERO);
        }";
        assert_eq!(
            found(run, "mod-x", "modules/x/backend/src/documents/a.rs", src),
            vec![
                "2 unwrap_or(zero)",
                "3 unwrap_or_default()",
                "4 map_or(zero, …)",
                "5 unwrap_or_else(|| zero)",
                "6 Err(_) => empty"
            ]
        );
        assert!(found(run, "mod-x", "modules/x/backend/src/queries/a.rs", src).is_empty());
    }
}
