//! `vat-accounts`: the VAT subaccounts, 641 (ПДВ у розрахунках з бюджетом), 643 (податкові
//! зобов'язання), 644 (податковий кредит) and their sub-subaccounts, are named only by
//! `engine::accounting::vat`, which gives each VAT entry its role (a closed enum with an exhaustive
//! `match`). A module that writes «641» by hand makes a VAT entry without a role, and the return,
//! «Контроль ПДВ» and the reconciliation miss it (for example, `other("644") || other("377")`
//! misses Дт 641 Кт 372). Every string literal `641…`, `643…`, `644…` of 3–4 digits outside
//! `engine/src/accounting/vat/`, the chart of accounts and the demo is a violation. Applies to the
//! product crates.

use super::{Gate, Pending, Rule, Violation, str_lit};
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "vat-accounts",
    guarantee: "T-ROLE",
    about: "A literal 641, 643, 644 (or a subaccount of them) outside engine::accounting::vat and \
            the demo — the role of the entry of VAT. The product crates.",
    run,
    gate: Gate::AllBut(PENDING),
};

const PENDING: &[Pending] = &[
    // mod-cash, mod-fop and mod-payroll read the account of a tax from its card
    // (`core_catalogs::TaxSettlement`), so the rule is in the gate there.
];

/// The owners: the VAT part of the core, which gives each VAT entry its role, and the chart of
/// accounts, which makes the constants of 641, 643, 644 (`acc::TAXES`, `acc::TAX_LIABILITIES`,
/// `acc::TAX_CREDIT`) by which the rest of the code names them.
const OWNERS: &[&str] = &[
    "engine/crates/engine/src/accounting/vat/",
    "engine/crates/engine/src/accounting/chart/",
];

/// 641, 643, 644 and their subaccounts (`6441`).
pub fn is_vat_account(s: &str) -> bool {
    (3..=4).contains(&s.len())
        && s.bytes().all(|b| b.is_ascii_digit())
        && (s.starts_with("641") || s.starts_with("643") || s.starts_with("644"))
}

pub fn run(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    for (_, u) in super::units(input, super::is_product) {
        if OWNERS.iter().any(|o| u.path.starts_with(o)) || super::is_demo(&u.path) {
            continue;
        }
        let attr = super::in_attribute(&u.code);
        for (i, t) in u.code.iter().enumerate() {
            if let Some(s) = str_lit(Some(t))
                && is_vat_account(s)
                && !attr[i]
            {
                out.push(Violation::new(&u.path, t.line, format!("\"{s}\"")));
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
    fn the_subaccounts_of_vat_outside_their_owner() {
        let src = r#"fn f() {
            let a = "641"; let b = "6442"; let c = "64"; let d = "6410"; let e = "631";
            let f = "64100";
        }"#;
        assert_eq!(
            found(run, "mod-x", "modules/x/backend/src/a.rs", src),
            vec!["2 \"641\"", "2 \"6442\"", "2 \"6410\""]
        );
        assert!(
            found(
                run,
                "engine",
                "engine/crates/engine/src/accounting/vat/roles.rs",
                src
            )
            .is_empty()
        );
    }
}
