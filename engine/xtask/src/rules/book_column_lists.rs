//! `book-column-lists`: the columns of the book tables (the GL entries `led_core_gl_entries`, the
//! register movements `led_core_reg_movements` and the information records `pri_core_info_records`)
//! are declared once and derived from that declaration (the generated `ledger/columns.rs`, and the
//! triggers from it), because a hand-written copy of the column set drifts: it can miss `origin_*`
//! and `attrs`, for example in the period lock, the digest or the fingerprint. Outside the schema
//! declaration (`engine/src/platform/schema.rs`) and the generated list, a string literal that
//! lists the content columns of a book table is a violation: eight or more columns of the GL
//! entries or of the movements, or five of the information records with the name of their table.
//! Applies to the product crates.

use std::collections::BTreeSet;

use super::{Gate, Pending, Rule, Violation};
use crate::lexer::Tok;
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "book-column-lists",
    guarantee: "T-DECL",
    about: "A string literal listing the content columns of a book table (8+ of led_core_gl_entries or \
            led_core_reg_movements, 5+ of pri_core_info_records with its name) outside the schema \
            (engine/src/platform/schema.rs) and the generated ledger/columns.rs — derive them. \
            The product crates.",
    run,
    gate: Gate::AllBut(PENDING),
};

/// No place is pending: the core reads of whole rows use the `SELECT` generated from the
/// declaration and read a row by column position (`column_at`, also in the stock reads). The folds
/// of the monthly totals build their `SELECT` from the declaration of a family member
/// (`ledger/totals.rs`).
const PENDING: &[Pending] = &[];

const OWNERS: &[&str] = &[
    "engine/crates/engine/src/platform/schema.rs",
    "engine/crates/engine/src/platform/ledger/columns.rs",
];

const GL: &[&str] = &[
    "dr_account",
    "cr_account",
    "amount",
    "dr_sub1",
    "dr_sub2",
    "dr_sub3",
    "cr_sub1",
    "cr_sub2",
    "cr_sub3",
    "dr_qty",
    "cr_qty",
    "dr_currency",
    "dr_cur_amount",
    "cr_currency",
    "cr_cur_amount",
    "content",
    "origin_account",
    "origin_sub1",
    "origin_sub2",
    "origin_sub3",
];
const REG: &[&str] = &[
    "register", "sign", "d1", "d2", "d3", "d4", "d5", "d6", "r1", "r2", "r3", "r4", "attrs",
];
const INFO: &[&str] = &[
    "register",
    "org_id",
    "period",
    "d1",
    "d2",
    "d3",
    "value",
    "recorder_id",
];

/// The book table whose columns the SQL text lists, if any.
pub fn listed_table(sql: &str) -> Option<&'static str> {
    let words: BTreeSet<&str> = sql
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .collect();
    let count = |set: &[&str]| set.iter().filter(|c| words.contains(*c)).count();
    if count(GL) >= 8 {
        return Some("led_core_gl_entries");
    }
    if count(REG) >= 8 {
        return Some("led_core_reg_movements");
    }
    let info_named = words.iter().any(|w| w.ends_with("pri_core_info_records"));
    if info_named && count(INFO) >= 5 {
        return Some("pri_core_info_records");
    }
    None
}

pub fn run(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    for (_, u) in super::units(input, super::is_product) {
        if OWNERS.contains(&u.path.as_str()) {
            continue;
        }
        for t in &u.code {
            if let Tok::Str(s) = &t.tok
                && let Some(table) = listed_table(s)
            {
                out.push(Violation::new(
                    &u.path,
                    t.line,
                    format!("the columns of {table} by hand"),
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
    fn hand_written_column_sets() {
        let src = r#"
            const ENTRY_ROW: &str = "json_array('gl', line_no, org_id, date, seq, dr_account, cr_account, amount, dr_sub1, dr_sub2, dr_sub3, cr_sub1, cr_sub2, cr_sub3, content)";
            const MOVEMENT_ROW: &str = "json_array('reg', register, sign, d1, d2, d3, d4, d5, d6, r1, r2, r3, r4)";
            const ONE: &str = "SELECT amount FROM led_core_gl_entries WHERE dr_account = ?1";
            const INFO: &str = "DELETE FROM pri_core_info_records WHERE register = ?1 AND org_id = ?2 AND period = ?3 AND d1 IS ?4 AND d2 IS ?5";
        "#;
        assert_eq!(
            found(
                run,
                "engine",
                "engine/crates/engine/src/platform/ledger/digest.rs",
                src
            ),
            vec![
                "2 the columns of led_core_gl_entries by hand",
                "3 the columns of led_core_reg_movements by hand",
                "5 the columns of pri_core_info_records by hand"
            ]
        );
        assert!(
            found(
                run,
                "engine",
                "engine/crates/engine/src/platform/schema.rs",
                src
            )
            .is_empty()
        );
    }
}
