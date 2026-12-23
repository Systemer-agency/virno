//! `sqlite-dialect`: the SQLite constructions that PostgreSQL does not have, outside the dialect
//! layer (PostgreSQL is not being done now, but adding it later must be painless). The gauge only
//! falls: a change may lower it, and no change raises it.
//!
//! **The dialect layer** is not scanned: the crate `store` (the connection, `PRAGMA`, the format
//! epoch, running the migrations, copying a database, the schema catalog), the module
//! `engine/src/platform/sql.rs` (the helpers that build SQL fragments) and the schema texts (files
//! `schema.rs`). **Scanned:** the production code (outside `#[cfg(test)]`) of `engine`, `mod-*`,
//! `print`, `regforms`, `report-builder`, `server`, `channel`, `channel-*`, `mcp-protocol`.
//!
//! **What it counts** ([`KINDS`]), in string literals (in any case) and, for the calls of
//! `rusqlite`, in identifiers:
//! - `ifnull`: `IFNULL(…)`;
//! - (a JSON function over a column is covered by the rule `json-sql` of `cargo xtask rules`, with
//!   zero tolerance);
//! - `pragma`: `PRAGMA …`, the table functions `pragma_…(…)`, the calls `pragma_update`,
//!   `pragma_query_value`, `pragma_query`;
//! - `sqlite_master`: `sqlite_master`, `sqlite_schema`;
//! - `insert-or`: `INSERT OR REPLACE | IGNORE | …`;
//! - `last_insert_rowid`: `last_insert_rowid()` in SQL and the call of `rusqlite`;
//! - `vacuum-into`: `VACUUM INTO`.
//!
//! A construction that belongs to the connection itself (the authorizer that guards
//! `PRAGMA query_only`) is declared at its place, `// dialect: <why>` ([`DIALECT`]), and is not
//! counted.
//!
//! Key: `<kind> <file>`, the count of the places. A new place fails with a hint that names the
//! helper of the layer to use ([`hint`]).

use crate::lexer::{self, Tok};
use crate::ratchet::{self, Findings};
use crate::workspace::{Input, is_channel_crate, is_module_crate, is_shared_leaf};

/// Lets `--write-allowlists` raise a count or add a key.
pub const GROWTH_ENV: &str = "SQLITE_DIALECT_ALLOW_GROWTH";

/// The kinds of a key (the first word).
pub const KINDS: &[&str] = &[
    "ifnull",
    "pragma",
    "sqlite_master",
    "insert-or",
    "last_insert_rowid",
    "vacuum-into",
];

/// What to take instead, for the report of a new place.
pub fn hint(kind: &str) -> &'static str {
    match kind {
        "ifnull" => "write COALESCE(…): the same result in SQLite and PostgreSQL",
        "pragma" | "sqlite_master" | "vacuum-into" => {
            "go through the crate store (the connection, the catalog of the schema, \
             backup_into): the layer of the dialect"
        }
        "insert-or" => "write INSERT … ON CONFLICT (…) DO NOTHING / DO UPDATE SET …",
        "last_insert_rowid" => {
            "give the row an id of the engine (kernel::Id) or write INSERT … RETURNING id"
        }
        _ => "move it into the layer of the dialect (store, engine/src/platform/sql.rs)",
    }
}

/// Whether the crate is scanned.
pub fn scanned_crate(name: &str) -> bool {
    is_module_crate(name)
        || is_channel_crate(name)
        || is_shared_leaf(name)
        || matches!(
            name,
            "engine" | "print" | "regforms" | "report-builder" | "server" | "channel"
        )
}

/// Whether the file is the layer of the dialect.
pub fn in_layer(path: &str) -> bool {
    path == "engine/crates/engine/src/platform/sql.rs"
        || path.rsplit('/').next() == Some("schema.rs")
        || path.starts_with("engine/crates/store/")
}

fn word_at(text: &str, at: usize, len: usize) -> bool {
    let b = text.as_bytes();
    let ident = |c: u8| c == b'_' || c.is_ascii_alphanumeric();
    (at == 0 || !ident(b[at - 1])) && b.get(at + len).is_none_or(|&c| !ident(c))
}

/// The constructions found in the (lowercased) text of a string literal.
pub fn in_sql(text: &str) -> Vec<&'static str> {
    let t = lexer::unescape(text).to_lowercase();
    let mut out = Vec::new();
    let mut find = |needle: &str, kind: &'static str, whole: bool| {
        for (at, _) in t.match_indices(needle) {
            if !whole || word_at(&t, at, needle.len()) {
                out.push(kind);
            }
        }
    };
    find("ifnull", "ifnull", true);
    find("sqlite_master", "sqlite_master", true);
    find("sqlite_schema", "sqlite_master", true);
    find("last_insert_rowid", "last_insert_rowid", true);
    // `PRAGMA x` and the table functions `pragma_table_info(…)`
    for (at, _) in t.match_indices("pragma") {
        let b = t.as_bytes();
        let before = at == 0 || !(b[at - 1] == b'_' || b[at - 1].is_ascii_alphanumeric());
        let after = b.get(at + 6).is_none_or(|c| !c.is_ascii_alphanumeric());
        if before && after {
            out.push("pragma");
        }
    }
    let words: Vec<&str> = t.split_whitespace().collect();
    for w in words.windows(3) {
        if w[0] == "insert"
            && w[1] == "or"
            && matches!(w[2], "replace" | "ignore" | "abort" | "fail" | "rollback")
        {
            out.push("insert-or");
        }
    }
    for w in words.windows(2) {
        if w[0] == "vacuum" && w[1] == "into" {
            out.push("vacuum-into");
        }
    }
    out
}

/// The kind of a key (`ifnull engine/crates/x/src/a.rs` → `ifnull`), when it is one of [`KINDS`].
pub fn kind_of(key: &str) -> Option<&'static str> {
    let word = key.split(' ').next()?;
    KINDS.iter().copied().find(|k| *k == word)
}

/// The `rusqlite` calls that belong to the dialect.
fn in_ident(word: &str) -> Option<&'static str> {
    match word {
        "pragma_update" | "pragma_query_value" | "pragma_query" | "pragma_update_and_check" => {
            Some("pragma")
        }
        "last_insert_rowid" => Some("last_insert_rowid"),
        _ => None,
    }
}

/// The marker that declares a SQLite construction that belongs to the connection itself and has no
/// equivalent to put in the dialect layer (the authorizer of the connection that guards
/// `PRAGMA query_only`): `// dialect: <why>` on the line or in the comment lines right above it
/// (declared at its owner, not as a line of an allowlist).
pub const DIALECT: &str = "// dialect:";

/// Whether the construction on `line` of `text` is declared [`DIALECT`] with a reason.
pub fn declared(text: &str, line: u32) -> bool {
    crate::checks::silent_fallbacks::marked(text, line, |l| {
        l.split_once(DIALECT)
            .is_some_and(|(_, why)| !why.trim().is_empty())
    })
}

pub fn run(input: &Input) -> Result<Findings, String> {
    let mut out = Findings::new();
    for (krate, units) in &input.sources {
        if !scanned_crate(krate) {
            continue;
        }
        for u in units.iter().filter(|u| !in_layer(&u.path)) {
            for t in &u.code {
                let kinds = match &t.tok {
                    Tok::Str(s) => in_sql(s),
                    Tok::Ident(w) => in_ident(w).into_iter().collect(),
                    _ => Vec::new(),
                };
                // Checks the kinds first, because the declaration check scans the lines of the
                // file.
                if kinds.is_empty() || declared(&u.text, t.line) {
                    continue;
                }
                for kind in kinds {
                    ratchet::count(
                        &mut out,
                        format!("{kind} {}", u.path),
                        format!("{}:{} — {}", u.path, t.line, hint(kind)),
                    );
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::fake::{input, krate};

    #[test]
    fn a_construction_declared_at_its_place_with_a_reason() {
        let text =
            "// dialect: the authorizer of the connection\nlet a = 1;\n// dialect:\nlet b = 2;\n";
        assert!(super::declared(text, 2));
        assert!(!super::declared(text, 4), "no reason");
    }

    #[test]
    fn every_construction_is_counted() {
        assert_eq!(
            in_sql("SELECT IFNULL(a, 0), ifnull(b,1) FROM t"),
            ["ifnull", "ifnull"]
        );
        assert_eq!(
            in_sql("SELECT json_extract(d, '$.x') FROM t, json_each(t.rows) WHERE json_set(1)"),
            Vec::<&str>::new(),
            "a JSON function is the rule json-sql"
        );
        assert_eq!(in_sql("PRAGMA foreign_keys = ON"), ["pragma"]);
        assert_eq!(
            in_sql("SELECT name FROM pragma_table_info('t')"),
            ["pragma"]
        );
        assert_eq!(
            in_sql("SELECT name FROM sqlite_master WHERE type='table'"),
            ["sqlite_master"]
        );
        assert_eq!(in_sql("INSERT OR REPLACE INTO t VALUES (1)"), ["insert-or"]);
        assert_eq!(in_sql("insert  or\n ignore into t"), ["insert-or"]);
        assert_eq!(in_sql("SELECT last_insert_rowid()"), ["last_insert_rowid"]);
        assert_eq!(in_sql("VACUUM INTO ?1"), ["vacuum-into"]);
    }

    #[test]
    fn every_kind_has_its_own_hint() {
        let fallback = hint("?");
        for k in KINDS {
            assert_ne!(hint(k), fallback, "{k}");
            assert_eq!(kind_of(&format!("{k} engine/crates/a/src/b.rs")), Some(*k));
        }
        assert_eq!(kind_of("other engine/crates/a/src/b.rs"), None);
    }

    #[test]
    fn standard_sql_and_lookalikes_are_not() {
        for s in [
            "SELECT COALESCE(a, 0) FROM t",
            "INSERT INTO t (a) VALUES (?1) ON CONFLICT (a) DO NOTHING",
            "SELECT my_ifnull_col, json_text FROM t",
            "the order of a pragmatic or",
            "INSERT INTO t SELECT a FROM u WHERE x OR y",
        ] {
            assert!(in_sql(s).is_empty(), "{s}: {:?}", in_sql(s));
        }
    }

    #[test]
    fn the_layer_and_tests_are_not_scanned_and_a_place_names_its_helper() {
        let src = "fn f(c: &C) { c.execute(\"INSERT OR IGNORE INTO t VALUES (1)\"); c.last_insert_rowid(); }\n\
                   #[cfg(test)] mod t { fn g() { \"IFNULL(a, 0)\"; } }";
        let inp = input(
            vec![
                krate("mod-a"),
                krate("engine"),
                krate("store"),
                krate("kernel"),
            ],
            &[
                ("mod-a", "q.rs", src),
                ("mod-a", "model/schema.rs", "const S: &str = \"PRAGMA x\";"),
                (
                    "engine",
                    "platform/sql.rs",
                    "fn j() -> &str { \"json_extract(\" }",
                ),
                (
                    "engine",
                    "platform/queries.rs",
                    "fn j() -> &str { \"IFNULL(\" }",
                ),
                ("store", "lib.rs", "fn p() { \"PRAGMA user_version\"; }"),
                ("kernel", "lib.rs", "fn p() { \"IFNULL(\"; }"),
            ],
        );
        let f = run(&inp).unwrap();
        let keys: Vec<&str> = f.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "ifnull engine/crates/engine/src/platform/queries.rs",
                "insert-or modules/a/backend/src/q.rs",
                "last_insert_rowid modules/a/backend/src/q.rs",
            ]
        );
        assert!(f["insert-or modules/a/backend/src/q.rs"].at[0].contains("ON CONFLICT"));
    }
}
