//! `timeline-readers`: where entries are written (`documents/`, `closing/`, `regforms/`, `calc/`),
//! a dated fact is read on the date of the operation through its timeline (`Timeline::on` →
//! `OnDate`, `ProfileOn`), not from its copy in a card. Such facts are the department, the account
//! of the expenses and the system of pay of an employee (their history is the employment), and the
//! tax system, the VAT status and the group of the single tax of an organization or a counterparty
//! (their history is the tax status). A read of such a field of a card (`.division`,
//! `.expense_account`, `.expense_item`, `.hourly`, `.tax_system`, `.vat_payer`,
//! `.single_tax_group`, `.ep_group`: a field access, not a call) in a file under those folders of
//! `mod-*` or `engine/src/accounting` is a violation, like the copies that `diia-regime` finds (the
//! model for this rule). The date of hiring (`.hire_date` of whatever holds it, `EmployeeData`
//! included) is the first version of the employment, so it is read from the timeline too. This
//! applies not only where entries are written: the start of the relationship with a specialist
//! decides the limits and the checks of Дія Сіті (otherwise the limit could ask for the income
//! «before the start of the books» of people hired after it), so `.hire_date` is also a violation
//! under `diia/` ([`HIRE_DATE_FOLDERS`]).

use super::{Gate, Rule, Violation, ident};
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "timeline-readers",
    guarantee: "T-DATED",
    about: "In documents/, closing/, regforms/, calc/ of mod-* and engine::accounting, a read of \
            the copy of a dated fact from a card (.division, .expense_account, .expense_item, \
            .hourly, .tax_system, .vat_payer, .single_tax_group, .ep_group) — Timeline::on / \
            ProfileOn; .hire_date — there and in diia/ (limits and checks of Дія Сіті).",
    run,
    gate: Gate::Everywhere,
};

/// The fields of an employee card that copy the employment.
const EMPLOYEE_FIELDS: &[&str] = &["division", "expense_account", "expense_item", "hourly"];
/// The hiring date: whatever holds it (`EmployeeData`, a query row) holds a copy.
const HIRE_DATE: &str = "hire_date";
/// The copies of the tax status in the card of an organization or a counterparty.
const STATUS_FIELDS: &[&str] = &["tax_system", "vat_payer", "single_tax_group", "ep_group"];

/// Receivers that are an employee card (`employee.division`, `emp.hourly`). `card` is not one of
/// them: a card of a fixed asset or a vehicle keeps attributes without a history, so its division
/// is not a dated fact.
const EMPLOYEE_WORDS: &[&str] = &["employee", "emp", "worker", "staff", "person"];
/// Receivers that are the card of an organization or a counterparty.
const STATUS_WORDS: &[&str] = &[
    "org",
    "organization",
    "counterparty",
    "cp",
    "seller",
    "buyer",
    "party",
    "company",
    "supplier",
    "customer",
    "principal",
    "agent",
];

/// The folders where the date of hiring decides more than the books: the limits and the checks of
/// Дія Сіті.
const HIRE_DATE_FOLDERS: &[&str] = &["diia"];

/// The documents that write timeline versions (their own fields are the source).
const SOURCES: &[&str] = &["/tax_status/", "/fop_tax_status/", "/hiring/", "/transfer/"];

/// Whether the receiver of the field at `toks[i]` (`a.b.field` → `b`, `a`) mentions one of the
/// words.
fn receiver_is(toks: &[crate::lexer::Token], i: usize, words: &[&str]) -> bool {
    let mut k = i;
    let mut seen = 0;
    while k >= 2 && toks[k - 1].is_punct('.') && seen < 3 {
        let r = ident(toks.get(k - 2)).to_lowercase();
        if r.split('_').any(|p| words.contains(&p)) {
            return true;
        }
        k -= 2;
        seen += 1;
    }
    false
}

/// A file where the books are made.
pub fn books_made_in(path: &str) -> bool {
    let in_scope =
        path.starts_with("modules/") || path.starts_with("engine/crates/engine/src/accounting/");
    in_scope
        && path
            .split('/')
            .any(|seg| matches!(seg, "documents" | "closing" | "regforms" | "calc"))
}

pub fn run(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    for (_, u) in super::units(input, super::is_engine_or_module) {
        let books = books_made_in(&u.path);
        let in_scope = u.path.starts_with("modules/")
            || u.path.starts_with("engine/crates/engine/src/accounting/");
        let hire_date_checked = books
            || (in_scope
                && u.path
                    .split('/')
                    .any(|seg| HIRE_DATE_FOLDERS.contains(&seg)));
        if !hire_date_checked {
            continue;
        }
        if SOURCES.iter().any(|s| u.path.contains(s)) {
            continue;
        }
        let toks = &u.code;
        for (i, t) in toks.iter().enumerate() {
            let field = ident(Some(t));
            let any_receiver = field == HIRE_DATE;
            if !any_receiver && !books {
                continue;
            }
            let words = if EMPLOYEE_FIELDS.contains(&field) || any_receiver {
                EMPLOYEE_WORDS
            } else if STATUS_FIELDS.contains(&field) {
                STATUS_WORDS
            } else {
                continue;
            };
            let access = i > 0
                && toks[i - 1].is_punct('.')
                && !toks.get(i + 1).is_some_and(|p| p.is_punct('('));
            if access && (any_receiver || receiver_is(toks, i, words)) {
                out.push(Violation::new(
                    &u.path,
                    t.line,
                    format!(".{field} read from a card"),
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
    fn a_dated_fact_read_from_a_card() {
        let src = r#"fn post(e: &Employee, org: &Organization) {
            let d = employee.division;
            if org.vat_payer && emp.hourly && doc.division.is_some() {}
            let s = Status { vat_payer: true, tax_system: x };
            let a = card.division;
            let t = profile.on(date).tax_system();
            let h = data.hire_date;
            let f = employment.on(date).hire_date();
        }"#;
        assert_eq!(
            found(run, "mod-x", "modules/x/backend/src/documents/a.rs", src),
            vec![
                "2 .division read from a card",
                "3 .vat_payer read from a card",
                "3 .hourly read from a card",
                "7 .hire_date read from a card"
            ]
        );
        assert!(found(run, "mod-x", "modules/x/backend/src/queries/a.rs", src).is_empty());
        // Under diia/ only the date of hiring is checked.
        assert_eq!(
            found(
                run,
                "mod-x",
                "modules/x/backend/src/payroll/diia/limit.rs",
                src
            ),
            vec!["7 .hire_date read from a card"]
        );
        assert_eq!(
            found(run, "mod-x", "modules/x/backend/src/payroll/calc/a.rs", src).len(),
            4
        );
    }
}
