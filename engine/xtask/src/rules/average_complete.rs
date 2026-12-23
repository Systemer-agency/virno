//! `average-complete` («`Average` без `Complete`»): the average earnings are read outside their
//! module only as a complete result, `AverageResult::Complete(average)`. A figure with unknown
//! months (`missing` beside the value, months before the start of accounting) therefore never
//! becomes the daily average of a vacation reserve or a severance pay without being handled. A file
//! outside `mod-payroll/src/payroll/calc/average/` is a violation if it names the struct `Average`,
//! calls `daily_exact` or reads `.missing` of an average, and never names `Complete`.
//!
//! `InventoryMethod::Average` and the like (a variant after `::`) are other names.

use super::{Gate, Pending, Rule, Violation, Z4, ident, is_path_sep};
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "average-complete",
    guarantee: "T-KNOWN",
    about: "Outside mod-payroll payroll/calc/average/: the struct Average, daily_exact(…) or the \
            .missing of an average in a file that never names Complete — the average is read as \
            AverageResult::Complete.",
    run,
    gate: Gate::AllBut(PENDING),
};

const PENDING: &[Pending] = &[Pending::zone("modules/payroll/backend/", Z4)];

const OWNER: &str = "modules/payroll/backend/src/payroll/calc/average/";

pub fn run(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    for (krate, u) in super::units(input, super::is_product) {
        if u.path.starts_with(OWNER) {
            continue;
        }
        // The struct is of mod-payroll: only its code and the code that names it sees it
        // (`InventoryMethod::Average` of the engine is another name).
        let sees_payroll = krate == "mod-payroll" || u.code.iter().any(|t| t.is_ident("payroll"));
        if !sees_payroll {
            continue;
        }
        let toks = &u.code;
        if toks.iter().any(|t| t.is_ident("Complete")) {
            continue;
        }
        // A file about average earnings: it names the module or the type.
        let about_average = toks
            .iter()
            .any(|t| t.is_ident("average") || t.is_ident("Average"));
        if !about_average {
            continue;
        }
        for (i, t) in toks.iter().enumerate() {
            let after_path = i >= 2 && is_path_sep(toks, i - 2);
            let what = match ident(Some(t)) {
                // The struct, not a variant of another enum (`InventoryMethod::Average`) and not
                // the module path (`average::Average` counts: the last segment is the type).
                "Average"
                    if !after_path
                        || ident(toks.get(i.wrapping_sub(3))).eq_ignore_ascii_case("average") =>
                {
                    Some("the struct Average without Complete")
                }
                "daily_exact" if toks.get(i + 1).is_some_and(|p| p.is_punct('(')) => {
                    Some("daily_exact(…) without Complete")
                }
                "missing"
                    if i >= 2
                        && toks[i - 1].is_punct('.')
                        && ident(toks.get(i - 2)).to_lowercase().contains("av") =>
                {
                    Some(".missing of an average beside its value")
                }
                _ => None,
            };
            if let Some(what) = what {
                out.push(Violation::new(&u.path, t.line, what));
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
    fn an_average_read_without_complete() {
        let src = "use crate::payroll::calc::average::{Average, AverageMonth};\n\
                   fn f(avg: &Average) -> D { if avg.missing.is_empty() {} avg.daily_exact() }\n\
                   fn g(m: InventoryMethod) -> bool { m == InventoryMethod::Average }";
        assert_eq!(
            found(
                run,
                "mod-payroll",
                "modules/payroll/backend/src/payroll/print/common.rs",
                src
            ),
            vec![
                "1 the struct Average without Complete",
                "2 the struct Average without Complete",
                "2 .missing of an average beside its value",
                "2 daily_exact(…) without Complete"
            ]
        );
        let ok = "fn f(r: AverageResult) { if let AverageResult::Complete(avg) = r { avg.daily_exact(); } }";
        assert!(found(run, "mod-payroll", "modules/payroll/backend/src/x.rs", ok).is_empty());
        assert!(
            found(
                run,
                "mod-payroll",
                "modules/payroll/backend/src/payroll/calc/average/model.rs",
                src
            )
            .is_empty()
        );
        let inventory = "fn g(m: InventoryMethod) -> bool { m == InventoryMethod::Average }";
        assert!(
            found(
                run,
                "mod-inventory",
                "modules/inventory/backend/src/a.rs",
                inventory
            )
            .is_empty()
        );
        let declared = "pub enum InventoryMethod { Fifo, Average, }";
        assert!(
            found(
                run,
                "engine",
                "engine/crates/engine/src/accounting/policy.rs",
                declared
            )
            .is_empty()
        );
    }
}
