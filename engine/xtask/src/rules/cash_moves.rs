//! `cash-moves`: a movement of the register `cash` is built only by the core constructor that takes
//! the nature of the money (`engine::cash::CashMove`, `Holder::cash_movement`). A module may not
//! fill the fields of `CashRecord` (`engine-seal`, `cash_record_forged.rs`), but the compiler still
//! allows two raw paths: a movement named by the register code (`RegMovement::receipt("cash")`,
//! `expense`, `new`) and a record rebuilt from a movement (`CashRecord::from_movement`). Outside
//! `engine/src/accounting/cash/` the product code uses neither, because the money would move
//! without its record in `money_nature`, and the income book of a single tax payer would not see it
//! (the core rule `engine.cash_has_nature` stops such a document on write). Zero tolerance, the
//! product crates.

use super::{Gate, Rule, Violation, str_lit};
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "cash-moves",
    guarantee: "T-ROLE",
    about: "A movement of `cash` outside engine::accounting::cash only by CashMove / \
            Holder::cash_movement with its nature: no RegMovement::receipt/expense/new(\"cash\"), \
            no CashRecord::from_movement. The product crates.",
    run,
    gate: Gate::Everywhere,
};

const OWNER: &str = "engine/crates/engine/src/accounting/cash/";

pub fn run(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    for (_, u) in super::units(input, super::is_product) {
        if u.path.starts_with(OWNER) {
            continue;
        }
        let toks = &u.code;
        for (i, t) in toks.iter().enumerate() {
            let path_to = |name: &str| {
                toks.get(i + 1).is_some_and(|a| a.is_punct(':'))
                    && toks.get(i + 2).is_some_and(|a| a.is_punct(':'))
                    && toks.get(i + 3).is_some_and(|a| a.is_ident(name))
            };
            if t.is_ident("RegMovement")
                && ["receipt", "expense", "new"].iter().any(|m| path_to(m))
                && toks.get(i + 4).is_some_and(|a| a.is_punct('('))
                && str_lit(toks.get(i + 5)) == Some("cash")
            {
                out.push(Violation::new(&u.path, t.line, "RegMovement(\"cash\")"));
            }
            if t.is_ident("CashRecord") && path_to("from_movement") {
                out.push(Violation::new(&u.path, t.line, "CashRecord::from_movement"));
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
    fn a_raw_movement_of_cash_outside_its_owner() {
        let src = r#"fn f() {
            let a = RegMovement::receipt("cash");
            let b = RegMovement::expense("stock");
            let c = CashRecord::from_movement(m);
            let d = CashRecord::from_reg_row(r);
        }"#;
        assert_eq!(
            found(run, "mod-x", "modules/x/backend/src/a.rs", src),
            vec!["2 RegMovement(\"cash\")", "4 CashRecord::from_movement"]
        );
        assert!(
            found(
                run,
                "engine",
                "engine/crates/engine/src/accounting/cash/register.rs",
                src
            )
            .is_empty()
        );
    }
}
