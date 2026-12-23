//! `vat-formula`: the VAT of an amount is calculated by the one rule of `kernel::vat`,
//! `GrossAmount::split_vat` / `NetAmount::with_vat` with a rate and a named rounding, not by a
//! formula written again over a sum: `/ 6`, `* 20 / 120`, `/ 1.2` (as a number, `dec!(…)`,
//! `Decimal::from(…)` or `Decimal::new(12, 1)`). Owner places: `kernel/src/values/vat.rs` and
//! `kernel/src/number.rs`. In the gate everywhere.

use super::{Gate, Rule, Violation, ident, is_path_sep};
use crate::lexer::{Tok, Token};
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "vat-formula",
    guarantee: "T-MONEY",
    about: "The VAT formula written over a sum (`/ 6`, `* 20 / 120`, `/ 1.2`) outside kernel::vat \
            — GrossAmount::split_vat / NetAmount::with_vat. The product crates.",
    run,
    gate: Gate::Everywhere,
};

const OWNERS: &[&str] = &[
    "engine/crates/kernel/src/values/vat.rs",
    "engine/crates/kernel/src/number.rs",
];

/// The divisors of the formula: `6` (`gross / 6` at 20 %), `1.2`, `120`.
fn divisor(n: &str) -> bool {
    let digits: String = n
        .trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '_')
        .replace('_', "");
    matches!(
        digits.as_str(),
        "6" | "1.2" | "120" | "6.0" | "120.0" | "1.20"
    )
}

/// Whether a divisor of the VAT formula follows the `/` at `toks[i]`.
fn formula_after(toks: &[Token], i: usize) -> bool {
    match toks.get(i + 1).map(|t| &t.tok) {
        Some(Tok::Num(n)) => divisor(n),
        Some(Tok::Ident(w)) if w == "dec" => {
            toks.get(i + 2).is_some_and(|t| t.is_punct('!'))
                && matches!(toks.get(i + 4).map(|t| &t.tok), Some(Tok::Num(n)) if divisor(n))
        }
        Some(Tok::Ident(w)) if w == "Decimal" && is_path_sep(toks, i + 2) => {
            let f = ident(toks.get(i + 4));
            let n = toks.get(i + 6).map(|t| &t.tok);
            match (f, n) {
                ("from", Some(Tok::Num(n))) => divisor(n),
                ("new", Some(Tok::Num(n))) => {
                    n == "12"
                        && matches!(toks.get(i + 8).map(|t| &t.tok), Some(Tok::Num(s)) if s == "1")
                }
                _ => false,
            }
        }
        _ => false,
    }
}

pub fn run(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    for (_, u) in super::units(input, super::is_product) {
        if OWNERS.contains(&u.path.as_str()) {
            continue;
        }
        for (i, t) in u.code.iter().enumerate() {
            if t.is_punct('/') && formula_after(&u.code, i) {
                out.push(Violation::new(
                    &u.path,
                    t.line,
                    "the VAT formula over a sum",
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
    fn the_formula_is_found_in_its_forms() {
        let src = "fn f(a: Decimal) {
            let x = a / 6;
            let y = a * dec!(20) / dec!(120);
            let z = a / Decimal::from(6);
            let w = a / Decimal::new(12, 1);
            let ok = a / 12;
            let months = days / 30;
        }";
        assert_eq!(
            found(run, "mod-x", "modules/x/backend/src/a.rs", src),
            vec![
                "2 the VAT formula over a sum",
                "3 the VAT formula over a sum",
                "4 the VAT formula over a sum",
                "5 the VAT formula over a sum"
            ]
        );
        assert!(found(run, "kernel", "engine/crates/kernel/src/number.rs", src).is_empty());
    }
}
