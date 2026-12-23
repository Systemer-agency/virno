//! `seal-cases`: the closed surface of the engine is shown by code that does not compile, a
//! `compile_fail` case of `engine-seal` (`tests/seal_ui/<case>.rs` with the `.stderr` of the error
//! that the compiler gives). Two kinds of violations:
//!
//! - a case without its `.stderr` (or a `.stderr` without its case), because `trybuild` would
//!   accept any error; in the gate everywhere;
//! - a planned case that is not there yet: each closes a path of the plan (a `GlEntry` on 641 / 643
//!   / 644 in a module, the source `fx_settlement` written outside its calculator, `write_info`
//!   that deletes the record of another recorder, a step run without `Applicable`, `daily_exact` of
//!   an `AverageResult::Incomplete`, `Account::new` from a module) and is reported until the
//!   concept that closes the path adds it («з концепцією, що закриває шлях»). Then the pending
//!   place is stale and the case is in the gate.

use super::{Gate, Pending, Rule, Violation};
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "seal-cases",
    guarantee: "T-ROLE, T-STATE, T-APPLIES, T-KNOWN",
    about: "A compile_fail case of engine-seal without its .stderr (or the reverse), and a \
            planned case of the plan not added yet (reported until the concept that closes its \
            path adds it).",
    run,
    gate: Gate::AllBut(PENDING),
};

const DIR: &str = "engine/crates/engine-seal/tests/seal_ui/";

/// The planned cases: `(file name, what does not compile)`; their pending places name the
/// concept that adds each.
pub const PLANNED: &[(&str, &str)] = &[
    (
        "gl_entry_on_vat_account.rs",
        "a GlEntry on 641 / 643 / 644 written by a module (the role of VAT)",
    ),
    (
        "fx_settlement_outside_calculator.rs",
        "the source fx_settlement written outside its calculator",
    ),
    (
        "write_info_deletes_foreign_record.rs",
        "write_info that deletes the record of another recorder",
    ),
    (
        "step_not_applicable.rs",
        "a step run without its Applicable proof",
    ),
    (
        "daily_exact_of_incomplete.rs",
        "daily_exact of an AverageResult::Incomplete",
    ),
    (
        "account_new_from_module.rs",
        "Account::new called from a module (Account::parse / acc::*)",
    ),
];

const PENDING: &[Pending] = &[
    Pending::planned(
        "engine/crates/engine-seal/tests/seal_ui/gl_entry_on_vat_account.rs",
        "planned: a GL entry on a VAT account outside the VAT calculator",
    ),
    Pending::planned(
        "engine/crates/engine-seal/tests/seal_ui/fx_settlement_outside_calculator.rs",
        "planned: an FX settlement outside its calculator",
    ),
    Pending::planned(
        "engine/crates/engine-seal/tests/seal_ui/write_info_deletes_foreign_record.rs",
        "planned: a write of an information register that deletes a foreign record",
    ),
    Pending::planned(
        "engine/crates/engine-seal/tests/seal_ui/step_not_applicable.rs",
        "planned: a closing step that is not applicable",
    ),
    Pending::planned(
        "engine/crates/engine-seal/tests/seal_ui/daily_exact_of_incomplete.rs",
        "planned: the exact daily average of an incomplete base",
    ),
    Pending::planned(
        "engine/crates/engine-seal/tests/seal_ui/account_new_from_module.rs",
        // The typed ways are there (`Account::parse`, `acc::*`); `Account::new` stops being public
        // once its last call in a module is gone.
        "the zones of zero tolerance",
    ),
];

pub fn run(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    let has = |name: &str| input.seal_cases.iter().any(|c| c == name);
    for name in &input.seal_cases {
        if let Some(stem) = name.strip_suffix(".rs") {
            if !has(&format!("{stem}.stderr")) {
                out.push(Violation::new(
                    &format!("{DIR}{name}"),
                    1,
                    "a compile_fail case without its .stderr",
                ));
            }
        } else if let Some(stem) = name.strip_suffix(".stderr")
            && !has(&format!("{stem}.rs"))
        {
            out.push(Violation::new(
                &format!("{DIR}{name}"),
                1,
                "a .stderr without its case",
            ));
        }
    }
    for (name, what) in PLANNED {
        if !has(name) {
            out.push(Violation::new(
                &format!("{DIR}{name}"),
                0,
                format!("planned case: {what}"),
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cases_pair_with_their_errors_and_planned_cases_are_reported() {
        let input = Input {
            seal_cases: vec![
                "a.rs".into(),
                "a.stderr".into(),
                "b.rs".into(),
                "c.stderr".into(),
                "step_not_applicable.rs".into(),
                "step_not_applicable.stderr".into(),
            ],
            ..Input::default()
        };
        let got: Vec<String> = run(&input)
            .into_iter()
            .map(|v| format!("{} {}", v.path, v.what))
            .collect();
        assert!(got.contains(&format!(
            "{DIR}b.rs a compile_fail case without its .stderr"
        )));
        assert!(got.contains(&format!("{DIR}c.stderr a .stderr without its case")));
        assert_eq!(
            got.iter().filter(|g| g.contains("planned case")).count(),
            PLANNED.len() - 1
        );
        let out = super::super::evaluate(RULE.gate, run(&input));
        // The added case leaves its pending place stale: the concept removes the place together
        // with adding the case.
        assert_eq!(out.stale.len(), 1);
        assert_eq!(out.failed.len(), 2);
        assert_eq!(PLANNED.len(), PENDING.len());
    }
}
