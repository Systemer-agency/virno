//! `cost-address-groups`: where the accountant says where an expense goes, the form has **one**
//! platform field, the cost address `engine::analytics::CostAddress` (the account, the values of
//! its subconto and the types of analytics R by their code), not a group «рахунок · стаття ·
//! підрозділ · продукція» of separate fields that a module splits up by itself per side of an
//! entry. A struct of the product crates that has an account field (`Account`, `Option<Account>` or
//! a module enum of accounts (`IssueAccount`, `ConsumerAccount`: one word ending in `Account`, not
//! a `Ref<BankAccount>`)) and, in the same struct, a reference to an expense item or a division
//! (`Ref<ExpenseItem>`, `Ref<Division>`, `Option` of them) is such a group: a violation.
//!
//! Not a group: an expense item alone on the account of a rule (the bank fee on 92, the write-down
//! on 946; the account is not the accountant's); a division next to a cost address (the personnel
//! division of an employee, the division of a requisition: the card or the document gives this
//! value of an entry side on top of its address); the account of a settlement. The owner places are
//! the catalogs whose own account is a default of the item, not an address: the expense item and
//! the division (`OWNER_STRUCTS`). Any other account that is not where an expense goes is declared
//! at its place, with `// not-a-cost-address: <why>` on the line of the field or in the comments
//! right above it (the account of a settlement, the account of a rule next to a default division).

use super::{Gate, Rule, Violation, structs, type_words};
use crate::checks::silent_fallbacks::marked;
use crate::workspace::Input;

/// The declaration placed on an account that is not where an expense goes.
pub const NOT_AN_ADDRESS: &str = "// not-a-cost-address:";

pub const RULE: Rule = Rule {
    name: "cost-address-groups",
    guarantee: "one cost address",
    about: "A group «account · expense item · division» of separate fields in one struct — a \
            field of an account (Account, Option<Account>, an enum *Account of a module) beside a \
            Ref<ExpenseItem> or Ref<Division> — instead of the one field CostAddress of the \
            platform (management-accounting spec §6.1). The product crates.",
    run,
    gate: Gate::Everywhere,
};

/// Structs whose own account is a default of a catalog item, not where an expense goes: the data of
/// an expense item (its account, its parent group) and of a division (its typical expense account,
/// its parent).
const OWNER_STRUCTS: &[&str] = &["ExpenseItemData", "DivisionData"];

/// The type of a field (its words, `Option` dropped) names an account the accountant chooses.
fn is_account(words: &[&str]) -> bool {
    match words {
        [w] => *w == "Account" || (w.ends_with("Account") && w.len() > "Account".len()),
        [.., last] => *last == "Account" && words[..words.len() - 1].iter().all(|w| is_path(w)),
        [] => false,
    }
}

/// A segment of a path before the type (`engine::Account`): a module, lowercase.
fn is_path(w: &str) -> bool {
    w.chars().next().is_some_and(char::is_lowercase)
}

/// The type is a reference to an item of expenses or a division.
fn is_item_or_division(words: &[&str]) -> bool {
    matches!(words, [.., "Ref", "ExpenseItem" | "Division"])
}

pub fn run(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    for (_, u) in super::units(input, super::is_product) {
        let toks = &u.code;
        for s in structs(toks) {
            if OWNER_STRUCTS.contains(&s.name.as_str()) {
                continue;
            }
            let typed: Vec<(&super::Typed, Vec<&str>)> = s
                .fields
                .iter()
                .map(|f| {
                    let mut w = type_words(toks, f.ty.clone());
                    if w.first() == Some(&"Option") {
                        w.remove(0);
                    }
                    (f, w)
                })
                .collect();
            let account = typed.iter().find(|(f, w)| {
                is_account(w) && !marked(&u.text, f.line, |l| l.contains(NOT_AN_ADDRESS))
            });
            let analytics = typed.iter().find(|(_, w)| is_item_or_division(w));
            if let (Some((a, _)), Some((b, _))) = (account, analytics) {
                out.push(Violation::new(
                    &u.path,
                    a.line,
                    format!("{}: {} beside {} — CostAddress", s.name, a.name, b.name),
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
    fn a_group_of_separate_fields_is_found() {
        let src = "pub struct Line {
            pub account: Option<Account>,
            pub expense_item: Option<Ref<ExpenseItem>>,
        }
        pub struct Consumer {
            pub account: ConsumerAccount,
            pub consumer_division: Option<Ref<Division>>,
        }
        pub struct Fee {
            pub fee_expense_item: Option<Ref<ExpenseItem>>,
            pub bank_account: Ref<BankAccount>,
        }
        pub struct Issue {
            pub expense: CostAddress,
            pub division: Ref<Division>,
        }
        pub struct ExpenseItemData {
            pub account: Option<Account>,
            pub parent: Option<Ref<ExpenseItem>>,
        }
        pub struct Path {
            pub account: engine::Account,
            pub division: Ref<Division>,
        }
        pub struct Loan {
            // not-a-cost-address: the account of the settlement
            pub account: Option<Account>,
            pub interest_expense_item: Option<Ref<ExpenseItem>>,
        }";
        assert_eq!(
            found(run, "mod-x", "modules/x/backend/src/a.rs", src),
            vec![
                "2 Line: account beside expense_item — CostAddress",
                "6 Consumer: account beside consumer_division — CostAddress",
                "22 Path: account beside division — CostAddress",
            ]
        );
    }
}
