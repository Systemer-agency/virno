//! `connection-state`: everything that changes the state of an SQLite connection lives only in
//! `store::profile`: setting a pragma, registering an SQL function or a collation, installing an
//! authorizer, a hook or a handler, or changing a setting of the connection. A registration
//! elsewhere resets the connection's cache of prepared statements, and a pragma elsewhere creates
//! state that no profile knows of. The check counts, in the production code of every scanned crate
//! outside `engine/crates/store/src/profile.rs` and `engine/crates/store/src/perf.rs` (the
//! statement profiling that the profile installs), calls of the [`METHODS`] and string literals
//! that set a pragma (`PRAGMA name=…`). Reading a pragma (`PRAGMA table_info(…)`,
//! `PRAGMA query_only`) changes nothing and is not counted. The list is empty and stays so (a ban).
//! Key: file, count.

use crate::lexer::Tok;
use crate::ratchet::{Findings, count};
use crate::workspace::Input;

/// The files of the profile.
const PROFILE: [&str; 2] = [
    "engine/crates/store/src/profile.rs",
    "engine/crates/store/src/perf.rs",
];

/// The methods of `rusqlite::Connection` that change its state.
const METHODS: &[&str] = &[
    "pragma_update",
    "pragma_update_and_check",
    "create_scalar_function",
    "create_aggregate_function",
    "create_window_function",
    "remove_function",
    "create_collation",
    "collation_needed",
    "authorizer",
    "commit_hook",
    "rollback_hook",
    "update_hook",
    "wal_hook",
    "progress_handler",
    "trace_v2",
    "busy_timeout",
    "busy_handler",
    "set_db_config",
    "set_prepared_statement_cache_capacity",
];

/// Whether the SQL text sets a pragma: `PRAGMA name = value` or `PRAGMA name(value)` of a
/// setting (not `table_info`, `index_list` … that read).
pub(crate) fn sets_pragma(sql: &str) -> bool {
    let lower = sql.to_ascii_lowercase();
    let mut rest = lower.as_str();
    while let Some(at) = rest.find("pragma") {
        rest = &rest[at + "pragma".len()..];
        let after = rest.trim_start();
        let name_len = after
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'))
            .unwrap_or(after.len());
        if name_len > 0 && after[name_len..].trim_start().starts_with('=') {
            return true;
        }
    }
    false
}

pub fn run(input: &Input) -> Result<Findings, String> {
    let mut out = Findings::new();
    for units in input.sources.values() {
        for u in units.iter().filter(|u| !PROFILE.contains(&u.path.as_str())) {
            for (i, t) in u.code.iter().enumerate() {
                let call = i > 0
                    && u.code[i - 1].is_punct('.')
                    && u.code.get(i + 1).is_some_and(|n| n.is_punct('('))
                    && METHODS.iter().any(|m| t.is_ident(m));
                let pragma = matches!(&t.tok, Tok::Str(s) if sets_pragma(s));
                if call || pragma {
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
    fn a_state_change_outside_the_profile_is_found() {
        assert!(sets_pragma("PRAGMA query_only=ON"));
        assert!(sets_pragma("pragma foreign_keys = off;"));
        assert!(!sets_pragma("PRAGMA query_only"));
        assert!(!sets_pragma("SELECT name FROM pragma_table_info('t')"));
        assert!(!sets_pragma("PRAGMA table_info(t)"));
        let code = "fn f(c: &Connection) { c.pragma_update(None, \"query_only\", true); c.execute_batch(\"PRAGMA synchronous=OFF\"); let _: bool = c.pragma_query_value(None, \"query_only\", |r| r.get(0)); }\n#[cfg(test)]\nmod t { fn g(c: &Connection) { c.busy_timeout(D); } }";
        let input = fake::input(
            vec![fake::krate("store"), fake::krate("engine")],
            &[("store", "profile.rs", code), ("engine", "ctx.rs", code)],
        );
        let found = run(&input).unwrap();
        assert_eq!(
            found.keys().collect::<Vec<_>>(),
            ["engine/crates/engine/src/ctx.rs"]
        );
        assert_eq!(found["engine/crates/engine/src/ctx.rs"].count, Some(2));
    }
}
