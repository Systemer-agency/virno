//! `register-resource-strings`: a register resource is read through its typed record
//! (`RegisterRecord`), not by a string name on a `RegRow` (`row.amount("…")`, `.qty("…")`,
//! `.int("…")`): a typo or a renamed resource then shows only when the code runs. A call to one of
//! them with one string literal argument is a violation (the writes of a movement,
//! `mv.amount(name, value)`, take two arguments and are not counted). Applies to the product
//! crates.

use super::{Gate, Pending, Rule, Violation, ident, str_lit};
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "register-resource-strings",
    guarantee: "T-KNOWN",
    about: "A read of a resource of a register by a string name: `.amount(\"…\")`, \
            `.qty(\"…\")`, `.int(\"…\")` with one literal argument — the typed RegisterRecord. \
            The product crates.",
    run,
    gate: Gate::AllBut(PENDING),
};

const PENDING: &[Pending] = &[];

pub fn run(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    for (_, u) in super::units(input, super::is_product) {
        let toks = &u.code;
        for (i, t) in toks.iter().enumerate() {
            let name = ident(Some(t));
            if !matches!(name, "amount" | "qty" | "int") {
                continue;
            }
            let read = i > 0
                && toks[i - 1].is_punct('.')
                && toks.get(i + 1).is_some_and(|p| p.is_punct('('))
                && toks.get(i + 3).is_some_and(|p| p.is_punct(')'));
            if let Some(res) = str_lit(toks.get(i + 2))
                && read
            {
                out.push(Violation::new(
                    &u.path,
                    t.line,
                    format!(".{name}(\"{res}\")"),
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
    fn string_reads_of_resources() {
        let src = r#"fn f(row: &RegRow, mv: RegMovement) {
            let a = row.amount("amount");
            let q = row.qty("qty") + row.int("days");
            let mv = mv.amount("amount", a);
            let typed = row.read::<Settlement>();
        }"#;
        assert_eq!(
            found(run, "mod-x", "modules/x/backend/src/a.rs", src),
            vec![
                "2 .amount(\"amount\")",
                "3 .qty(\"qty\")",
                "3 .int(\"days\")"
            ]
        );
    }
}
