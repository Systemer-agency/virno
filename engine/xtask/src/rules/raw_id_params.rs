//! `raw-id-params`: a function of the engine or a module that takes two or more raw identifiers
//! (`Id`, `&Id`, `Option<Id>`, `Option<&Id>`) still compiles when they are swapped: the contract
//! for the document, the source for the target (`open_contracts(…, except, own)`,
//! `find_transfer(source, target)`). Each is a `Ref<T>` of its kind (`Ref<Contract>`,
//! `Option<AnyDocRef>`). Every such signature in `engine` and `mod-*` is a violation (the target is
//! zero in all the code).

use super::{Gate, Pending, Rule, Violation, Z2, signatures, type_is};
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "raw-id-params",
    guarantee: "T-REF",
    about: "A function of engine or mod-* with two or more raw Id parameters (Id, &Id, \
            Option<Id>, Option<&Id>) — Ref<T> of each kind.",
    run,
    gate: Gate::AllBut(PENDING),
};

const PENDING: &[Pending] = &[Pending::zone(
    "engine/crates/engine/src/platform/ledger/",
    Z2,
)];

pub fn run(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    for (_, u) in super::units(input, super::is_engine_or_module) {
        for s in signatures(&u.code) {
            let ids: Vec<&str> = s
                .params
                .iter()
                .filter(|p| type_is(&u.code, p.ty.clone(), &["Id"]))
                .map(|p| p.name.as_str())
                .collect();
            if ids.len() >= 2 {
                out.push(Violation::new(
                    &u.path,
                    s.line,
                    format!("fn {}({})", s.name, ids.join(", ")),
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
    fn two_raw_ids_in_a_signature() {
        let src = "
            fn open_contracts(&self, org: &Id, except: Option<&Id>, own: kernel::Id) {}
            fn one(org: Id, name: &str) {}
            fn typed(org: Ref<Organization>, cp: Ref<Counterparty>) {}
            pub(crate) fn pair(a: Option<Id>, b: &Id) -> Id { a }
        ";
        assert_eq!(
            found(run, "mod-x", "modules/x/backend/src/a.rs", src),
            vec!["2 fn open_contracts(org, except, own)", "5 fn pair(a, b)"]
        );
    }
}
