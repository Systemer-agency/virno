//! `filing-home`: the fact that a report is «подано» has one home, the journal of submissions, and
//! one reader, `regforms::filing` (`FilingState` comes only from `filing_state`). A second reader
//! would be a second rule of «подано / вивантажено / строк минув»: for example, a screen that says
//! «не подано» about a declaration filed in its document, or a calendar mark that the grid does not
//! know. So:
//!
//! - the statuses of a row of the journal (`journal::Status::Accepted`, `Rejected`, `Exported`) are
//!   named only by the journal itself, the filing module, the export service and the two methods of
//!   the journal (`regforms.submission.list`, `.setStatus`);
//! - the table of marks `filed_marks` (`set_filed_mark`), a second home of this fact, must not come
//!   back.
//!
//! The gate is everywhere (no pending zone).

use super::{Gate, Rule, Violation, ident};
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "filing-home",
    guarantee: "T-PROV",
    about: "The statuses of the journal of submissions (Status::Accepted / Rejected / Exported) \
            named outside regforms::journal, regforms::filing, the export service and the \
            methods of the journal; the old marks filed_marks / set_filed_mark.",
    run,
    gate: Gate::Everywhere,
};

/// The owners of the journal statuses.
const OWNERS: &[&str] = &[
    "engine/crates/regforms/src/journal.rs",
    "engine/crates/regforms/src/filing.rs",
    "engine/crates/regforms/src/service.rs",
    "engine/crates/regforms/src/usecases/submission_list.rs",
    "engine/crates/regforms/src/usecases/submission_set_status.rs",
];

const STATUSES: &[&str] = &["Accepted", "Rejected", "Exported"];

/// The journal statuses that a unit names: `Status::Accepted` in a file that reads the journal
/// (`journal` among its identifiers, because the ЄРПН and the approvals have statuses of their
/// own).
pub fn violations(path: &str, code: &[crate::lexer::Token]) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    let reads_journal = code.iter().any(|t| t.is_ident("journal"));
    for (i, t) in code.iter().enumerate() {
        if t.is_ident("filed_marks") || t.is_ident("set_filed_mark") {
            out.push((
                t.line,
                "the old marks «подано» (filed_marks): the mark is a row of the journal, \
                 regforms::filing::mark"
                    .to_string(),
            ));
        }
        if OWNERS.contains(&path) || !reads_journal || !t.is_ident("Status") {
            continue;
        }
        let colons = code.get(i + 1).is_some_and(|c| c.is_punct(':'))
            && code.get(i + 2).is_some_and(|c| c.is_punct(':'));
        let variant = ident(code.get(i + 3));
        if colons && STATUSES.contains(&variant) {
            out.push((
                t.line,
                format!(
                    "Status::{variant} of the journal outside regforms::filing: read the state \
                     of the filing (FilingState, filing_state)"
                ),
            ));
        }
    }
    out
}

pub fn run(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    for (_, u) in super::units(input, super::is_product) {
        for (line, m) in violations(&u.path, &u.code) {
            out.push(Violation::new(&u.path, line, m));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(path: &str, src: &str) -> usize {
        violations(path, &crate::lexer::tokenize(src)).len()
    }

    #[test]
    fn a_status_of_the_journal_is_read_only_by_its_owners() {
        let src = "use regforms::journal; fn f(s: &journal::Submission) -> bool { \
                   s.status != regforms::journal::Status::Rejected }";
        assert_eq!(
            found("modules/localtax/backend/src/queries/calendar.rs", src),
            1
        );
        assert_eq!(found("engine/crates/regforms/src/filing.rs", src), 0);
        // The ЄРПН has a status of its own, which is not the journal's.
        assert_eq!(
            found(
                "modules/vat/backend/src/invoices/registers/erpn/mod.rs",
                "fn f() { ErpnStatus::Rejected; Status::Rejected; }"
            ),
            0
        );
        assert_eq!(
            found(
                "engine/crates/regforms/src/demo.rs",
                "fn f() { crate::journal::set_filed_mark(); }"
            ),
            1
        );
    }
}
