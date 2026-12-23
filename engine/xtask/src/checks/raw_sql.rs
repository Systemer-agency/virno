//! `raw-sql`: modules and the platform crates over the engine (`print`, `regforms`,
//! `report-builder`) do not read or write core engine tables with raw SQL; such queries become
//! `ReadCtx`/`WriteCtx` methods of the platform (in the report builder, plans of `ReadCtx::query`).
//! The check counts string literals in `<crate>/src` (outside `#[cfg(test)]`) where `FROM`, `JOIN`,
//! `INTO` or `UPDATE` (any case) is followed by a core table as a whole word. A crate's own
//! `<module>_*` tables are free.
//!
//! The list follows the platform's write guard (`engine/src/platform/write_guard.rs`,
//! `CORE_TABLES`: the tables only the write API writes): a table of the guard missing here is an
//! error of the check, so a table added to the guard cannot slip past it.

use crate::lexer::{self, Tok, Token};
use crate::ratchet::{Findings, count};
use crate::workspace::Input;

/// Engine and store tables that only the platform API may touch: every table of the write guard
/// ([`WRITE_GUARD`]), in its order, and the login sessions of the server.
pub const CORE_TABLES: &[&str] = &[
    "pri_core_documents",
    "pri_core_document_versions",
    "led_core_gl_entries",
    "led_core_reg_movements",
    "pri_core_info_records",
    "led_core_costing_requests",
    "pri_core_catalog_items",
    "pri_core_catalog_versions",
    "pri_core_period_locks",
    "pri_core_numbering",
    "pri_core_counters",
    "pri_core_accounts",
    "pri_core_norm_versions",
    "led_core_norm_usage",
    "pri_core_audit_entries",
    "pri_core_audit_operations",
    "pri_core_users",
    "pri_core_agent_tokens",
    "sys_core_api_requests",
    "led_core_integrity_findings",
    "led_core_integrity_rule_sets",
    "led_core_journal",
    "drv_core_gl_totals",
    "drv_core_gl_sub1_totals",
    "drv_core_gl_balances",
    "drv_core_gl_detail_balances",
    "drv_core_gl_corr_totals",
    "drv_core_gl_analytics_totals",
    "drv_core_accountable_balances",
    "drv_core_reg_totals",
    "pri_core_attachments",
    "pri_core_attachment_contents",
    "led_core_explanation_bodies",
    "led_core_doc_explanation_sets",
    "led_core_doc_explanations",
    "sys_core_change_feed",
    "sys_core_presence",
    "sys_core_base_meta",
    // The modules a database has seen (`engine::platform::modules_seen`).
    "sys_core_modules",
    // The versions of the modules that wrote into a database (the authorship of a write,
    // `engine::platform::ledger::writer::author`).
    "sys_core_module_versions",
    "pri_core_settings",
    "pri_core_access_roles",
    "pri_core_access_role_grants",
    "pri_core_access_role_includes",
    "pri_core_access_user_roles",
    "drv_core_closing_verdicts",
    "drv_core_document_verdicts",
    "sys_core_change_seq",
    "drv_core_change_marks",
    "drv_core_document_marks",
    "drv_core_catalog_owners",
    "drv_core_document_keys",
    "drv_core_document_refs",
    "drv_core_doc_counts",
    "drv_core_card_texts",
    // Not guarded (the server writes it itself), still no business of a module.
    "sys_core_auth_sessions",
];

/// The platform's write guard; all of its `CORE_TABLES` must be in [`CORE_TABLES`].
pub const WRITE_GUARD: &str = "engine/crates/engine/src/platform/write_guard.rs";

/// The tables of the constant `CORE_TABLES` in the tokens of a file (empty when the file has
/// no such constant): its string literals, and its constants `tables::NAME.name()` resolved by
/// `declared` (constant → table name; the guard lists the declarations).
pub fn guard_tables(
    toks: &[Token],
    declared: &std::collections::BTreeMap<String, String>,
) -> Vec<String> {
    let Some(start) = toks
        .windows(2)
        .position(|w| w[0].is_ident("CORE_TABLES") && w[1].is_punct(':'))
    else {
        return Vec::new();
    };
    let body: Vec<&Token> = toks[start..]
        .iter()
        .take_while(|t| !t.is_punct(';'))
        .collect();
    let mut out = Vec::new();
    for (i, t) in body.iter().enumerate() {
        match &t.tok {
            Tok::Str(s) => out.push(lexer::unescape(s)),
            Tok::Ident(id)
                if i >= 3
                    && body[i - 1].is_punct(':')
                    && body[i - 2].is_punct(':')
                    && body[i - 3].is_ident("tables") =>
            {
                out.push(
                    declared
                        .get(id)
                        .cloned()
                        .unwrap_or_else(|| format!("?{id}")),
                );
            }
            Tok::Ident(_) | Tok::Punct(_) | Tok::Num(_) | Tok::Other => {}
        }
    }
    out
}

/// The table constants of the core (`engine`, `store`) and their names.
fn core_constants(input: &Input) -> std::collections::BTreeMap<String, String> {
    crate::rules::table_names::declarations(input)
        .into_iter()
        .filter(|d| matches!(d.krate.as_str(), "engine" | "store"))
        .filter_map(|d| Some((d.ident?, d.name)))
        .collect()
}

/// Checks that [`CORE_TABLES`] covers the write guard: returns an error naming the tables it lacks,
/// or the guard if it cannot be read. Without an `engine` crate (a fake tree) there is nothing to
/// compare.
pub fn check_guard(input: &Input) -> Result<(), String> {
    if input.krate("engine").is_none() {
        return Ok(());
    }
    let unit = input
        .units("engine")
        .iter()
        .find(|u| u.path == WRITE_GUARD)
        .ok_or_else(|| {
            format!(
                "{WRITE_GUARD} not found: the write guard moved — point WRITE_GUARD in \
                 ce/engine/xtask/src/checks/raw_sql.rs at the file of its CORE_TABLES"
            )
        })?;
    let guarded = guard_tables(&unit.code, &core_constants(input));
    if guarded.is_empty() {
        return Err(format!(
            "{WRITE_GUARD}: no `CORE_TABLES` with table names — the list of the guard moved"
        ));
    }
    let missing: Vec<&str> = guarded
        .iter()
        .map(String::as_str)
        .filter(|t| !CORE_TABLES.contains(t))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    Err(format!(
        "the write guard ({WRITE_GUARD}) protects tables that CORE_TABLES of \
         ce/engine/xtask/src/checks/raw_sql.rs lacks: {} — add them",
        missing.join(", ")
    ))
}

const KEYWORDS: &[&str] = &["FROM", "JOIN", "INTO", "UPDATE"];

/// The `KEYWORD table` pairs of a SQL text that name a core table.
pub fn core_table_refs(sql: &str) -> Vec<String> {
    let words: Vec<(usize, usize)> = word_spans(sql);
    let mut out = Vec::new();
    let quote = |c: char| matches!(c, '"' | '`' | '[' | ']');
    for (n, pair) in words.windows(2).enumerate() {
        let (a, mut b) = (pair[0], pair[1]);
        let kw = &sql[a.0..a.1];
        // The schema of the database itself, as in `INTO main.led_core_reg_movements`.
        if sql[b.0..b.1].eq_ignore_ascii_case("main")
            && let Some(&c) = words.get(n + 2)
            && sql[b.1..c.0].chars().filter(|&ch| ch == '.').count() == 1
            && sql[b.1..c.0].chars().all(|ch| ch == '.' || quote(ch))
        {
            b = c;
        }
        let table = &sql[b.0..b.1];
        let gap = &sql[a.1..pair[1].0];
        let only_space = gap.chars().all(|c| c.is_whitespace() || quote(c));
        if only_space
            && KEYWORDS.iter().any(|k| k.eq_ignore_ascii_case(kw))
            && CORE_TABLES.iter().any(|t| t.eq_ignore_ascii_case(table))
        {
            out.push(format!("{} {}", kw.to_uppercase(), table.to_lowercase()));
        }
    }
    out
}

fn word_spans(s: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in s.char_indices() {
        let word = c.is_ascii_alphanumeric() || c == '_';
        match (word, start) {
            (true, None) => start = Some(i),
            (false, Some(st)) => {
                out.push((st, i));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(st) = start {
        out.push((st, s.len()));
    }
    out
}

pub fn run(input: &Input) -> Result<Findings, String> {
    check_guard(input)?;
    let mut out = Findings::new();
    for c in input.module_crates().chain(input.platform_crates()) {
        for u in input.units(&c.name) {
            for t in &u.code {
                let Tok::Str(text) = &t.tok else { continue };
                let refs = core_table_refs(&lexer::unescape(text));
                if !refs.is_empty() {
                    count(
                        &mut out,
                        u.path.clone(),
                        format!("{}:{} {}", u.path, t.line, refs.join(", ")),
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
    fn core_tables_after_sql_keywords_only() {
        assert_eq!(
            core_table_refs(
                "SELECT d.id FROM pri_core_documents d JOIN led_core_gl_entries g ON g.recorder = d.id"
            ),
            vec!["FROM pri_core_documents", "JOIN led_core_gl_entries"]
        );
        assert_eq!(
            core_table_refs("delete from \"pri_core_info_records\" where 1"),
            vec!["FROM pri_core_info_records"]
        );
        // A name qualified by the database's own schema means the same table.
        assert_eq!(
            core_table_refs("INSERT INTO main.led_core_reg_movements(x) VALUES (1)"),
            vec!["INTO led_core_reg_movements"]
        );
        assert_eq!(
            core_table_refs("delete from \"main\".\"pri_core_info_records\""),
            vec!["FROM pri_core_info_records"]
        );
        assert_eq!(
            core_table_refs("SELECT * FROM main.vat_documents_x"),
            Vec::<String>::new()
        );
        assert_eq!(
            core_table_refs("INSERT INTO vat_documents_x VALUES (?)"),
            Vec::<String>::new()
        );
        assert_eq!(
            core_table_refs("FROM documents_archive"),
            Vec::<String>::new()
        );
        assert_eq!(core_table_refs("Документи documents"), Vec::<String>::new());
        assert_eq!(
            core_table_refs("UPDATE pri_core_documents SET x = 1"),
            vec!["UPDATE pri_core_documents"]
        );
    }

    #[test]
    fn literals_of_module_code_are_counted_per_file() {
        let input = input(
            vec![krate("mod-a"), krate("engine")],
            &[
                (
                    "mod-a",
                    "q.rs",
                    "fn f() {\n let a = \"SELECT * FROM pri_core_documents WHERE id = ?\";\n\
                     let b = \"SELECT * FROM a_lines\";\n\
                     let c = \"SELECT * \\\n   FROM led_core_reg_movements\";\n}\n\
                     #[cfg(test)] mod tests { const Q: &str = \"DELETE FROM pri_core_documents\"; }\n",
                ),
                (
                    "engine",
                    "gl.rs",
                    "const Q: &str = \"SELECT * FROM led_core_gl_entries\";",
                ),
                (
                    "engine",
                    "platform/write_guard.rs",
                    "pub const CORE_TABLES: &[&str] = &[\"pri_core_documents\", \"led_core_gl_entries\"];",
                ),
            ],
        );
        let found = run(&input).unwrap();
        assert_eq!(found.len(), 1);
        let f = &found["modules/a/backend/src/q.rs"];
        assert_eq!(f.count, Some(2));
        assert_eq!(
            f.at,
            vec![
                "modules/a/backend/src/q.rs:2 FROM pri_core_documents",
                "modules/a/backend/src/q.rs:4 FROM led_core_reg_movements"
            ]
        );
    }

    /// The crates of the platform are scanned like the modules: the report builder that spelled
    /// a query of the core tables would be found (it has no SQLite either, checks/deps.rs).
    #[test]
    fn literals_of_the_platform_crates_are_counted() {
        let input = input(
            vec![krate("report-builder"), krate("print"), krate("server")],
            &[
                (
                    "report-builder",
                    "run.rs",
                    "const Q: &str = \"SELECT SUM(amount) FROM led_core_gl_entries\";",
                ),
                (
                    "print",
                    "xlsx.rs",
                    "const Q: &str = \"SELECT * FROM pri_core_documents\";",
                ),
                (
                    "server",
                    "api.rs",
                    "const Q: &str = \"SELECT * FROM pri_core_documents\";",
                ),
            ],
        );
        let found = run(&input).unwrap();
        assert_eq!(
            found.keys().map(String::as_str).collect::<Vec<_>>(),
            [
                "../ee/crates/report-builder/src/run.rs",
                "engine/crates/print/src/xlsx.rs"
            ]
        );
    }

    fn engine_with_guard(guard: &str) -> Input {
        input(
            vec![krate("engine")],
            &[("engine", "platform/write_guard.rs", guard)],
        )
    }

    #[test]
    fn the_tables_of_the_guard_are_read_from_its_constant() {
        let toks = lexer::strip_cfg_test(lexer::tokenize(
            "/// The tables: `CORE_TABLES`.\n\
             pub const CORE_TABLES: &[&str] = &[\n    \"pri_core_documents\",\n    // a comment\n    tables::BASE_META.name(),\n    tables::LOST.name(),\n];\n\
             const OTHER: &[&str] = &[\"x\"];\n",
        ));
        let declared = [("BASE_META".to_string(), "sys_core_base_meta".to_string())].into();
        assert_eq!(
            guard_tables(&toks, &declared),
            vec!["pri_core_documents", "sys_core_base_meta", "?LOST"]
        );
    }

    #[test]
    fn a_table_of_the_guard_missing_from_the_list_is_an_error() {
        let ok = engine_with_guard(
            "pub const CORE_TABLES: &[&str] = &[\"pri_core_documents\", \"sys_core_change_feed\"];",
        );
        assert!(run(&ok).is_ok());
        let drift = engine_with_guard(
            "pub const CORE_TABLES: &[&str] = &[\"pri_core_documents\", \"new_core_table\", \"other_one\"];",
        );
        let err = run(&drift).unwrap_err();
        assert!(err.contains("lacks: new_core_table, other_one"), "{err}");
    }

    #[test]
    fn an_engine_without_the_guard_is_an_error() {
        let moved = input(vec![krate("engine")], &[("engine", "lib.rs", "pub mod x;")]);
        assert!(run(&moved).unwrap_err().contains("write guard moved"));
        let renamed = engine_with_guard("pub const TABLES: &[&str] = &[\"pri_core_documents\"];");
        assert!(run(&renamed).unwrap_err().contains("no `CORE_TABLES`"));
    }

    #[test]
    fn the_list_covers_the_write_guard_of_the_tree() {
        let root = crate::workspace::backend_root();
        let read = |p: &str| std::fs::read_to_string(root.join(p)).unwrap();
        let tables = "engine/crates/engine/src/platform/storage/tables.rs";
        let input = input(
            vec![krate("engine")],
            &[
                ("engine", "platform/write_guard.rs", &read(WRITE_GUARD)),
                ("engine", "platform/storage/tables.rs", &read(tables)),
            ],
        );
        check_guard(&input).unwrap();
        let guard = input
            .units("engine")
            .iter()
            .find(|u| u.path == WRITE_GUARD)
            .unwrap();
        let guarded = guard_tables(&guard.code, &core_constants(&input));
        assert!(guarded.len() >= 31);
        assert!(!guarded.iter().any(|t| t.starts_with('?')), "{guarded:?}");
    }
}
