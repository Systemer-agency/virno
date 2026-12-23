//! `ledger-writes`: only the writer of the books (`engine/src/platform/ledger/`, opened by a token
//! `LedgerCap`) writes the rows of the books (`led_core_*`). Outside the crate `engine` the
//! compiler enforces this (no module can reach the writer or a connection); inside it a raw
//! statement is an SQL literal, so this check is the second line of defense. It counts, in the
//! production code of every crate, string literals that write a table of the books
//! (`led_core_gl_entries`, `led_core_reg_movements`, `led_core_costing_requests`)
//! (`INSERT [OR …] INTO`, `UPDATE`, `DELETE FROM`, `REPLACE INTO`, any case) outside
//! `engine/crates/engine/src/platform/ledger/`. The list is empty and stays so (a ban). Key: file,
//! count of literals.

use crate::lexer::Tok;
use crate::ratchet::{Findings, count};
use crate::workspace::Input;

/// The directory of the writer of the books.
const WRITER: &str = "engine/crates/engine/src/platform/ledger/";

/// The tables of the books that the writer of the books owns. The other `led_core_*` tables
/// (findings, rule sets, analytics sets) have writers of other groups, listed in
/// `store::table::Writer`.
const BOOKS: &[&str] = &[
    "led_core_gl_entries",
    "led_core_reg_movements",
    "led_core_costing_requests",
];

/// Whether the SQL text writes a table of the books.
pub(crate) fn writes_books(sql: &str) -> bool {
    let words: Vec<String> = sql
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    words.iter().enumerate().any(|(i, w)| {
        let target = match w.as_str() {
            "into" => words.get(i + 1),
            "update" => words.get(i + 1),
            "from" if i > 0 && words[i - 1] == "delete" => words.get(i + 1),
            _ => None,
        };
        target.is_some_and(|t| BOOKS.contains(&t.as_str()))
    })
}

pub fn run(input: &Input) -> Result<Findings, String> {
    let mut out = Findings::new();
    for units in input.sources.values() {
        for u in units {
            if u.path.starts_with(WRITER) {
                continue;
            }
            for t in &u.code {
                if let Tok::Str(s) = &t.tok
                    && writes_books(s)
                {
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
    fn a_write_of_the_books_outside_the_writer_is_found() {
        assert!(writes_books(
            "INSERT INTO led_core_gl_entries(a) VALUES (1)"
        ));
        assert!(writes_books(
            "insert or replace into led_core_reg_movements VALUES (1)"
        ));
        assert!(writes_books(
            "  DELETE FROM led_core_costing_requests WHERE x = 1"
        ));
        assert!(writes_books("UPDATE led_core_gl_entries SET a = 1"));
        assert!(!writes_books("SELECT a FROM led_core_gl_entries"));
        assert!(!writes_books(
            "INSERT INTO pri_vat_erpn_statuses SELECT * FROM led_core_gl_entries"
        ));
        let input = fake::input(
            vec![fake::krate("engine"), fake::krate("mod-a")],
            &[
                (
                    "engine",
                    "platform/ledger/gl.rs",
                    "fn f() { c.execute(\"DELETE FROM led_core_gl_entries\"); }",
                ),
                (
                    "engine",
                    "accounting/x.rs",
                    "fn f() { c.execute(\"DELETE FROM led_core_gl_entries\"); }",
                ),
                (
                    "mod-a",
                    "own.rs",
                    "fn f() { c.execute(\"SELECT 1 FROM led_core_gl_entries\"); }",
                ),
            ],
        );
        let found = run(&input).unwrap();
        assert_eq!(
            found.keys().collect::<Vec<_>>(),
            ["engine/crates/engine/src/accounting/x.rs"]
        );
    }
}
