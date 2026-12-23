//! `no-replace`: no SQL of the product replaces a row. `INSERT OR REPLACE` and `REPLACE INTO`
//! delete the conflicting row and insert another one. With `recursive_triggers=ON`
//! (`store::profile`) that delete hits the guard triggers of the declarations (a row that is never
//! deleted, a sealed row); without recursive triggers it would bypass them. A change of a row is an
//! `UPDATE` or an upsert `ON CONFLICT … DO UPDATE`, which the guards treat as an update. The check
//! counts, in the production code of every scanned crate, SQL string literals with `OR REPLACE` or
//! a statement `REPLACE INTO`, any case. The list is empty and stays so (a ban). Key: file, count
//! of literals.

use crate::lexer::Tok;
use crate::ratchet::{Findings, count};
use crate::workspace::Input;

/// Whether the SQL text replaces rows.
pub(crate) fn replaces(sql: &str) -> bool {
    let words: Vec<String> = sql
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    words
        .windows(2)
        .any(|w| (w[0] == "or" && w[1] == "replace") || (w[0] == "replace" && w[1] == "into"))
}

pub fn run(input: &Input) -> Result<Findings, String> {
    let mut out = Findings::new();
    for units in input.sources.values() {
        for u in units {
            for t in &u.code {
                if let Tok::Str(s) = &t.tok
                    && replaces(s)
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
    fn a_replace_is_found() {
        assert!(replaces("INSERT OR REPLACE INTO t(a) VALUES (1)"));
        assert!(replaces("replace into t values (1)"));
        assert!(!replaces(
            "INSERT INTO t(a) VALUES (1) ON CONFLICT(a) DO UPDATE SET b = excluded.b"
        ));
        assert!(!replaces("SELECT replace(name, 'a', 'b') FROM t"));
        let input = fake::input(
            vec![fake::krate("engine")],
            &[
                (
                    "engine",
                    "a.rs",
                    "fn f() { c.execute(\"INSERT OR REPLACE INTO t VALUES (1)\"); }",
                ),
                (
                    "engine",
                    "b.rs",
                    "fn f() { c.execute(\"SELECT replace(a, 'x', 'y') FROM t\"); }",
                ),
            ],
        );
        let found = run(&input).unwrap();
        assert_eq!(
            found.keys().collect::<Vec<_>>(),
            ["engine/crates/engine/src/a.rs"]
        );
    }
}
