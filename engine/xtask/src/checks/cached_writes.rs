//! `cached-writes`: the platform never caches a write statement
//! (`engine/src/platform/write_guard.rs`). The cache of a connection is keyed by the SQL text, so a
//! statement that the authorizer allowed for the platform (`platform_write`) would be handed,
//! already prepared and never checked again, to any caller with the same text. A write is
//! `Connection::execute` or a `prepare` dropped inside the flag; `prepare_cached` is for `SELECT`.
//! The check counts calls of `prepare_cached(` in the production code of `engine` and `server`
//! whose first string literal is a write (`INSERT`, `UPDATE`, `DELETE`, `REPLACE`, any case), or
//! that name a constant holding such a text (one of the same crates, or the generated
//! `BookColumns::INSERT`). The platform has one exception of its own, not counted, and only once:
//! [`ROW_OF_THE_BOOKS`] (why it is safe there is explained there). The list is empty and stays so
//! (a ban). Key: file, count of statements.

use std::collections::BTreeSet;

use crate::lexer::{Tok, Token, skip_group};
use crate::ratchet::{Findings, count};
use crate::workspace::Input;

/// The crates of the platform that write the tables of the core.
const SCANNED: &[&str] = &["engine", "server"];

/// The file of the only cached write of the platform (`ledger::columns::insert_row`: a posting
/// repeats the insert of a row into the books for every entry, and no module code can take the
/// statement from the cache).
const ROW_OF_THE_BOOKS: &str = "engine/crates/engine/src/platform/ledger/columns.rs";

/// The constants of a write the source does not spell: the derive of `BookColumns` makes it.
const GENERATED: &str = "INSERT";

/// Whether the SQL text writes.
fn writes(sql: &str) -> bool {
    let first = sql
        .trim_start()
        .split(|c: char| !c.is_ascii_alphabetic())
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    matches!(first.as_str(), "INSERT" | "UPDATE" | "DELETE" | "REPLACE")
}

/// The first string literal of the arguments of the call whose `(` is at `toks[open]`.
fn first_literal(toks: &[Token], open: usize) -> Option<&str> {
    let end = skip_group(toks, open);
    toks.get(open + 1..end)?.iter().find_map(|t| match &t.tok {
        Tok::Str(s) => Some(s.as_str()),
        _ => None,
    })
}

/// The names of the constants in the scanned crates whose text is a write.
fn written_constants(input: &Input) -> BTreeSet<&str> {
    let mut out = BTreeSet::from([GENERATED]);
    let units = input
        .sources
        .iter()
        .filter(|(krate, _)| SCANNED.contains(&krate.as_str()))
        .flat_map(|(_, units)| units);
    for u in units {
        for (i, t) in u.code.iter().enumerate() {
            if !(t.is_ident("const") || t.is_ident("static")) {
                continue;
            }
            let Some(Tok::Ident(name)) = u.code.get(i + 1).map(|t| &t.tok) else {
                continue;
            };
            let text = u.code[i + 2..]
                .iter()
                .take_while(|t| !t.is_punct(';') && !t.is_punct('{'))
                .find_map(|t| match &t.tok {
                    Tok::Str(s) => Some(s.as_str()),
                    _ => None,
                });
            if text.is_some_and(writes) {
                out.insert(name);
            }
        }
    }
    out
}

/// Whether the arguments of the call whose `(` is at `toks[open]` name one of `constants`.
fn names_one(toks: &[Token], open: usize, constants: &BTreeSet<&str>) -> bool {
    let end = skip_group(toks, open);
    toks.get(open + 1..end).is_some_and(|args| {
        args.iter()
            .any(|t| matches!(&t.tok, Tok::Ident(name) if constants.contains(name.as_str())))
    })
}

pub fn run(input: &Input) -> Result<Findings, String> {
    let mut out = Findings::new();
    let constants = written_constants(input);
    let mut excepted = false;
    for (krate, units) in &input.sources {
        if !SCANNED.contains(&krate.as_str()) {
            continue;
        }
        for u in units {
            let toks = &u.code;
            for i in 0..toks.len() {
                if !toks[i].is_ident("prepare_cached")
                    || !toks.get(i + 1).is_some_and(|t| t.is_punct('('))
                {
                    continue;
                }
                let named = names_one(toks, i + 1, &constants);
                if named && u.path == ROW_OF_THE_BOOKS && !excepted {
                    excepted = true;
                    continue;
                }
                if named || first_literal(toks, i + 1).is_some_and(writes) {
                    count(&mut out, &u.path, format!("{}:{}", u.path, toks[i].line));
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
    fn a_cached_write_of_the_platform_is_found() {
        let code = r#"
fn w(conn: &Connection) {
    conn.prepare_cached("INSERT INTO sys_core_change_feed(at) VALUES (?1)")?.execute([1])?;
    conn.prepare_cached(
        "  delete from sys_core_presence WHERE x = ?1",
    )?;
    conn.prepare_cached("SELECT value FROM sys_core_base_meta WHERE key = ?1")?;
    conn.prepare("UPDATE sys_core_base_meta SET value = 1")?;
    conn.execute("UPDATE sys_core_base_meta SET value = 1", [])?;
    conn.prepare_cached(SQL)?;
}
#[cfg(test)]
mod tests { fn t() { conn.prepare_cached("DELETE FROM t").unwrap(); } }
"#;
        let input = fake::input(
            vec![fake::krate("engine"), fake::krate("mod-a")],
            &[
                ("engine", "feed.rs", code),
                (
                    "mod-a",
                    "own.rs",
                    "fn f() { c.prepare_cached(\"DELETE FROM a_x\"); }",
                ),
            ],
        );
        let found = run(&input).unwrap();
        assert_eq!(
            found.keys().collect::<Vec<_>>(),
            ["engine/crates/engine/src/feed.rs"]
        );
        assert_eq!(found["engine/crates/engine/src/feed.rs"].count, Some(2));
    }

    #[test]
    fn a_cached_write_behind_a_constant_is_found() {
        let row = r#"
fn insert_row<R: BookColumns>(conn: &Connection) { conn.prepare_cached(R::INSERT)?; }
"#;
        let two = r#"
fn insert_row<R: BookColumns>(conn: &Connection) { conn.prepare_cached(R::INSERT)?; }
fn other(conn: &Connection) { conn.prepare_cached(<Row<'_> as BookColumns>::INSERT)?; }
"#;
        let named = r#"
const LOCK: &str = "INSERT INTO sys_core_period_locks(org) VALUES (?1)";
const READ: &str = "SELECT 1";
fn w(conn: &Connection) { conn.prepare_cached(LOCK)?; conn.prepare_cached(READ)?; }
"#;
        let of = |files: &[(&str, &str, &str)]| {
            let found = run(&fake::input(vec![fake::krate("engine")], files)).unwrap();
            found
                .into_iter()
                .map(|(key, f)| (key, f.count))
                .collect::<Vec<_>>()
        };
        let columns = "platform/ledger/columns.rs";
        assert_eq!(of(&[("engine", columns, row)]), []);
        assert_eq!(
            of(&[("engine", columns, two), ("engine", "lock.rs", named)]),
            [
                ("engine/crates/engine/src/lock.rs".into(), Some(1)),
                (ROW_OF_THE_BOOKS.into(), Some(1)),
            ]
        );
        assert_eq!(
            of(&[("engine", "gl.rs", row)]),
            [("engine/crates/engine/src/gl.rs".into(), Some(1))]
        );
    }
}
