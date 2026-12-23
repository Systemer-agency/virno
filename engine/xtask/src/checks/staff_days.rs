//! `staff-days`: the days a person is on a list in a month have one owner,
//! `mod-payroll/src/hr/queries/staff_days.rs`. The average number of staff of J0500111, the
//! category of an enterprise, № 1-підприємництво and № 1-ПВ are counted from them (Інструкція зі
//! статистики кількості працівників № 286, п. 2.6.1, 3.2, 3.3). For a day off, every such count
//! takes the state of the previous working day (п. 3.2.1, 3.3 абз. 3); a second count elsewhere is
//! a second rule that nobody checks against the norm (copies of it can count a rehired person
//! twice). Counted in the production code of `mod-payroll` outside that file: the identifier
//! `previous_working_day` and a definition `fn staff_days` / `fn listed_card` /
//! `fn non_staff_days`. The list is empty and stays so (a ban). Key: file, count.

use crate::lexer::Tok;
use crate::ratchet::{Findings, count};
use crate::workspace::Input;

/// The one owner of the days on the lists.
const OWNER: &str = "modules/payroll/backend/src/hr/queries/staff_days.rs";

/// The owner's functions, which must not have a second definition.
const OWNED: &[&str] = &["staff_days", "listed_card", "non_staff_days"];

pub fn run(input: &Input) -> Result<Findings, String> {
    let mut out = Findings::new();
    for (krate, units) in &input.sources {
        if krate != "mod-payroll" {
            continue;
        }
        for u in units.iter().filter(|u| u.path != OWNER) {
            for (i, t) in u.code.iter().enumerate() {
                let defines = t.is_ident("fn")
                    && u.code.get(i + 1).is_some_and(
                        |n| matches!(&n.tok, Tok::Ident(s) if OWNED.contains(&s.as_str())),
                    );
                if t.is_ident("previous_working_day") || defines {
                    count(&mut out, &u.path, format!("{}:{}", u.path, t.line));
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::fake;

    #[test]
    fn a_second_count_of_the_days_on_the_list_is_found() {
        let owner = "pub fn staff_days() {}\nfn previous_working_day() {}";
        let copy = "fn listed_card() {}\nfn f() { let w = previous_working_day(&cal, d); }\n#[cfg(test)]\nmod t { fn g() { previous_working_day(); } }";
        let input = fake::input(
            vec![fake::krate("mod-payroll"), fake::krate("mod-a")],
            &[
                ("mod-payroll", "hr/queries/staff_days.rs", owner),
                ("mod-payroll", "payroll/reports/stat/staff.rs", copy),
                ("mod-a", "stat.rs", copy),
            ],
        );
        let found = run(&input).unwrap();
        assert_eq!(
            found.keys().collect::<Vec<_>>(),
            ["modules/payroll/backend/src/payroll/reports/stat/staff.rs"]
        );
        assert_eq!(
            found["modules/payroll/backend/src/payroll/reports/stat/staff.rs"].count,
            Some(2)
        );
    }
}
