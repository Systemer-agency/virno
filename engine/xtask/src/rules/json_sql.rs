//! `json-sql`: no product query reads a JSON column with an SQL JSON function. The value of a field
//! of a document or a card is read by its key (`#[field(key)]`, form A: an expression of the key
//! generator and its index) or by its projection (form B: a derived table). A JSON function over a
//! column reads the body of every row that its condition leaves, which is the scan that the keys
//! exist to remove. Zero tolerance: no allowlist; the places that are still being converted are
//! pending by name.
//!
//! **Found** in the production code (outside `#[cfg(test)]`) of the product crates, except the
//! generator layer (`engine/crates/store/`, where `store::keys` writes the expression of a key, and
//! `engine/crates/engine/src/platform/sql.rs`, which defines the helpers):
//! - in a string literal, an SQL JSON function (`json_extract`, `json_each`, `json_tree`,
//!   `json_set`, `json_remove`, `json_insert`, `json_replace`, `json_type`, `json_array_length`) or
//!   the operator `->>` whose first argument is not a parameter (`?N`); `json_each(?1)` over a list
//!   that the query passes is free;
//! - a call to a helper of `platform::sql` that reads a JSON column (`json_at`, `json_rows`,
//!   `json_field`, `json_rows_have`, `json_object_at!`, `SqlParams::order_by_field`).
//!
//! A JSON function over a value that the query itself passes through a template placeholder
//! (`json_each({ph})`) is declared at its place: `// json-sql: <why>`.

use super::{Gate, Pending, Rule, Violation};
use crate::lexer::Tok;
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "json-sql",
    guarantee: "M4",
    about: "A JSON function of SQL over a column (json_extract, json_each, json_tree, json_set, \
            json_remove, json_insert, json_replace, json_type, json_array_length, ->>) in a \
            literal, or a call of a helper of platform::sql that reads a JSON column (json_at, \
            json_rows, json_field, json_rows_have, json_object_at!, order_by_field), in the product code outside \
            the generators (engine/crates/store, engine/src/platform/sql.rs) — the key of the field \
            (#[field(key)]) or its projection. Over a parameter (?N) it is free.",
    run,
    gate: Gate::AllBut(PENDING),
};

/// The zone of the query layer (its relations are being rewritten; the report builder reads
/// through them): converted there to the generator of the keys, by name.
const QUERY_LAYER: &str = "the query layer: its relations (Relation::Docs, Raw::Json) and the \
                     report builder read the bodies by JSON until they are rewritten, the keys of \
                     the generator come with it";

/// The folder of the query layer is a zone of another package, not a file of a planned
/// change: `Pending::zone`.
const PENDING: &[Pending] = &[Pending::zone(
    "engine/crates/engine/src/platform/ledger/query/",
    QUERY_LAYER,
)];

/// The JSON functions of SQL that read a JSON value.
const FUNCTIONS: &[&str] = &[
    "json_extract",
    "json_each",
    "json_tree",
    "json_set",
    "json_remove",
    "json_insert",
    "json_replace",
    "json_type",
    "json_array_length",
];

/// The helpers of `platform::sql` that read a JSON column.
const HELPERS: &[&str] = &[
    "json_at",
    "json_rows",
    "json_field",
    "json_rows_have",
    "json_object_at",
    "order_by_field",
];

/// The declaration of a JSON function over a value of the query: `// json-sql: <why>`.
pub const DECLARED: &str = "// json-sql:";

/// Whether the file is the layer of the generators.
fn in_generators(path: &str) -> bool {
    path.starts_with("engine/crates/store/") || path == "engine/crates/engine/src/platform/sql.rs"
}

/// The JSON functions over a column in the text of a literal: their names.
pub fn in_literal(text: &str) -> Vec<&'static str> {
    let t = crate::lexer::unescape(text).to_lowercase();
    let b = t.as_bytes();
    let ident = |c: u8| c == b'_' || c.is_ascii_alphanumeric();
    let mut out = Vec::new();
    for f in FUNCTIONS {
        for (at, _) in t.match_indices(f) {
            if at > 0 && ident(b[at - 1]) || b.get(at + f.len()).is_some_and(|&c| ident(c)) {
                continue;
            }
            let rest = t[at + f.len()..].trim_start();
            let Some(arg) = rest.strip_prefix('(') else {
                continue;
            };
            if !arg.trim_start().starts_with('?') {
                out.push(*f);
            }
        }
    }
    for (at, _) in t.match_indices("->>") {
        // The operator over a parameter (`?1 ->> '$.x'`) is free.
        if !t[..at]
            .trim_end()
            .rsplit(' ')
            .next()
            .is_some_and(|w| w.starts_with('?'))
        {
            out.push("->>");
        }
    }
    out
}

pub fn run(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    for (krate, u) in super::units(input, crate::checks::sqlite_dialect::scanned_crate) {
        let _ = krate;
        if in_generators(&u.path) {
            continue;
        }
        let declared = |line: u32| {
            crate::checks::silent_fallbacks::marked(&u.text, line, |l| {
                l.split_once(DECLARED)
                    .is_some_and(|(_, why)| !why.trim().is_empty())
            })
        };
        for (i, t) in u.code.iter().enumerate() {
            let found: Vec<String> = match &t.tok {
                Tok::Str(s) => in_literal(s)
                    .into_iter()
                    .map(|f| format!("{f}(…) over a column"))
                    .collect(),
                Tok::Ident(w) if HELPERS.contains(&w.as_str()) => {
                    let next = u.code.get(i + 1);
                    let prev = |k: usize| i.checked_sub(k).and_then(|j| u.code.get(j));
                    // `p.json_field(…)`, `sql::json_at(…)`, `json_object_at!(…)` are the helpers,
                    // not a function of the file with the same name (`nbu_file::json_rows`).
                    let method = prev(1).is_some_and(|t| t.is_punct('.'))
                        && next.is_some_and(|n| n.is_punct('('));
                    let path = prev(1).is_some_and(|t| t.is_punct(':'))
                        && prev(2).is_some_and(|t| t.is_punct(':'))
                        && super::ident(prev(3)) == "sql"
                        && next.is_some_and(|n| n.is_punct('('));
                    let mac = next.is_some_and(|n| n.is_punct('!'));
                    if method || path || mac {
                        vec![format!("sql::{w} over a JSON column")]
                    } else {
                        Vec::new()
                    }
                }
                _ => Vec::new(),
            };
            if found.is_empty() || declared(t.line) {
                continue;
            }
            for what in found {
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
    fn a_json_function_over_a_column_is_found_and_over_a_parameter_is_free() {
        assert_eq!(
            in_literal("SELECT json_extract(data, '$.x') FROM t"),
            ["json_extract"]
        );
        assert_eq!(
            in_literal("SELECT value FROM json_each(?1)"),
            Vec::<&str>::new()
        );
        assert_eq!(in_literal("WHERE body ->> '$.a' = ?2"), ["->>"]);
        assert_eq!(in_literal("WHERE ?3 ->> '$.a' = 1"), Vec::<&str>::new());
        assert_eq!(
            in_literal("SELECT my_json_extract_x FROM t"),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn the_helpers_over_a_column_and_a_declared_place() {
        let src = "
            fn a() { let s = \"SELECT json_extract(body, '$.x') FROM d\"; }
            fn b() { sql::json_at(\"data\", &p); json_rows(text); }
            // json-sql: the list of the ids the query passes
            fn c() { let s = \"SELECT value FROM json_each({ph})\"; }
            fn d() { let s = \"SELECT value FROM json_each(?1)\"; }
        ";
        assert_eq!(
            found(run, "engine", "engine/crates/engine/src/platform/x.rs", src),
            vec![
                "2 json_extract(…) over a column",
                "3 sql::json_at over a JSON column"
            ]
        );
        assert!(found(run, "store", "engine/crates/store/src/keys.rs", src).is_empty());
    }
}
