//! `cur-amount-fields`: an amount in a currency is a `CurAmount` (an amount with its currency),
//! never a hryvnia `Amount` under a name with `cur` (such as `Position.debt_cur`), because the
//! compiler lets hryvnias and currency add up without a word. In the product crates, a struct field
//! or a function parameter named `*_cur`, `cur_*` or `cur` of the type `Amount` (or
//! `Option<Amount>`) is a violation; the fix is `CurAmount` / `Option<CurAmount>`.

use super::{Gate, Pending, Rule, Violation, Z2, signatures, structs, type_is};
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "cur-amount-fields",
    guarantee: "T-MONEY",
    about: "A field or a parameter named *_cur / cur_* / cur of the type Amount (or \
            Option<Amount>) — CurAmount. The product crates.",
    run,
    gate: Gate::AllBut(PENDING),
};

const PENDING: &[Pending] = &[
    // The second step of the platform zone is `ledger/gl.rs`; the rest of the platform is in the
    // gate (`integrity/mirror.rs` `Side.cur` is `SideCur`).
    Pending::zone("engine/crates/engine/src/platform/ledger/", Z2),
];

/// Whether `name` names a currency amount.
pub fn is_cur_name(name: &str) -> bool {
    name == "cur" || name.ends_with("_cur") || name.starts_with("cur_")
}

pub fn run(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    for (_, u) in super::units(input, super::is_product) {
        let toks = &u.code;
        for s in structs(toks) {
            for f in &s.fields {
                if is_cur_name(&f.name) && type_is(toks, f.ty.clone(), &["Amount"]) {
                    out.push(Violation::new(
                        &u.path,
                        f.line,
                        format!("field {}.{}: Amount", s.name, f.name),
                    ));
                }
            }
        }
        for s in signatures(toks) {
            for p in &s.params {
                if is_cur_name(&p.name) && type_is(toks, p.ty.clone(), &["Amount"]) {
                    out.push(Violation::new(
                        &u.path,
                        p.line,
                        format!("fn {}({}: Amount)", s.name, p.name),
                    ));
                }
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
    fn a_currency_amount_as_hryvnias() {
        let src = "pub struct Position {
            pub debt: Amount,
            pub debt_cur: Amount,
            cur_rest: Option<kernel::Amount>,
            pub paid_cur: Option<CurAmount>,
        }
        fn settle(amount: Amount, amount_cur: Amount, cur: &CurAmount) {}";
        assert_eq!(
            found(run, "mod-x", "modules/x/backend/src/a.rs", src),
            vec![
                "3 field Position.debt_cur: Amount",
                "4 field Position.cur_rest: Amount",
                "7 fn settle(amount_cur: Amount)"
            ]
        );
    }
}
