//! `writer-sql`: a table is written only by the module of its writer. It generalizes
//! `ledger-writes` to every group of the core and to the tables of the modules: the writer of a
//! table comes from its declaration `table!` (`writer: <Group>` of `store::table::Writer`; for a
//! table of a module, its owner), and this check maps each group to the files of its writer
//! ([`GROUPS`]). Counted: in the production code of every scanned crate, a string literal of SQL
//! that writes a declared table (`INSERT [OR …] INTO`, `REPLACE INTO`, `UPDATE`, `DELETE FROM`, any
//! case, `main.`/`temp.` qualified) outside the files of its writer. A group without files here is
//! a finding too (a new group of `Writer` names its files in [`GROUPS`]). No list of exceptions:
//! the allowlist is empty and stays so (a ban).
//!
//! Migrations are excluded: the text of a migration is the history of the schema and is judged by
//! its `Touches` (the migration framework), so the files of the migrations ([`MIGRATIONS`]) write
//! the rows they seed. **Honest limits:** inside a crate this is a lint, not the compiler; SQL
//! composed with `format!` of a constant name is not seen (the check `sql-format` keeps such texts
//! in its own list).

use std::collections::BTreeMap;

use crate::lexer::{Tok, Token};
use crate::ratchet::{Findings, count};
use crate::workspace::Input;

/// The files of the writer of each core group (`store::table::Writer`), relative to `ce/`; a path
/// ending with `/` is a directory.
pub(crate) const GROUPS: &[(&str, &[&str])] = &[
    ("Ledger", &["engine/crates/engine/src/platform/ledger/"]),
    (
        "Analytics",
        &["engine/crates/engine/src/platform/analytics/"],
    ),
    ("Explain", &["engine/crates/engine/src/platform/explain/"]),
    (
        "Integrity",
        &["engine/crates/engine/src/platform/integrity/"],
    ),
    (
        "Documents",
        &["engine/crates/engine/src/platform/document/"],
    ),
    ("Catalog", &["engine/crates/engine/src/platform/catalog.rs"]),
    (
        "Info",
        &["engine/crates/engine/src/platform/ledger/info.rs"],
    ),
    (
        "Norms",
        &["engine/crates/engine/src/platform/ledger/norms.rs"],
    ),
    (
        "Reference",
        &["engine/crates/engine/src/platform/reference/"],
    ),
    (
        "Chart",
        &["engine/crates/engine/src/platform/ledger/accounts.rs"],
    ),
    (
        "Access",
        &[
            "engine/crates/engine/src/platform/access/",
            "engine/crates/engine/src/platform/users.rs",
        ],
    ),
    ("Audit", &["engine/crates/engine/src/platform/audit/"]),
    (
        "Attachments",
        &["engine/crates/engine/src/platform/attachments.rs"],
    ),
    (
        "Closing",
        &[
            "engine/crates/engine/src/accounting/closing/",
            "engine/crates/engine/src/platform/integrity/period_lock.rs",
        ],
    ),
    ("Reports", &["engine/crates/engine/src/platform/report/"]),
    (
        "Settings",
        &[
            "engine/crates/engine/src/platform/settings.rs",
            "engine/crates/engine/src/platform/prefs.rs",
        ],
    ),
    (
        "Derived",
        &[
            // The seal of the writer and the totals.
            "engine/crates/engine/src/platform/ledger/",
            // Builders of the core's derived data.
            "engine/crates/engine/src/platform/storage/",
            // The store of remembered verdicts, the only writer of their tables.
            "engine/crates/engine/src/platform/verdict/store.rs",
        ],
    ),
    (
        "Service",
        &[
            "engine/crates/engine/src/platform/base_meta.rs",
            // The modules a database has seen and their versions (`sys_core_modules`,
            // `sys_core_module_versions`: the authorship of a write), written by the code that
            // opens the database.
            "engine/crates/engine/src/platform/modules_seen.rs",
            // The framework of migrations and seeders: its ledger of seeders.
            "engine/crates/engine/src/platform/app/",
            "engine/crates/engine/src/platform/change_feed.rs",
            // The rows of the long operations: their start, step and end.
            "engine/crates/engine/src/platform/steps/",
            "engine/crates/engine/src/platform/api/rpc/replay.rs",
            "engine/crates/engine/src/platform/ledger/writer/",
            "engine/crates/server/src/auth",
        ],
    ),
];

/// The files of the migrations: their texts seed rows of the tables they create.
const MIGRATIONS: &[&str] = &["engine/crates/engine/src/platform/schema.rs"];

/// The table name prefix of `tier` (`table!` `tier:`).
fn tier_prefix(tier: &str) -> Option<&'static str> {
    match tier {
        "Primary" => Some("pri"),
        "Ledger" => Some("led"),
        "Derived" => Some("drv"),
        "System" => Some("sys"),
        _ => None,
    }
}

/// The writer of a declared table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Writer {
    /// A group of the core (`writer: <Group>`).
    Group(String),
    /// A table of a module or of the catalog; the value is its owner, whose crate alone writes it.
    Owner(String),
}

/// The declarations `table! { tier: …, owner: …, entity: …, …, writer: … }` of the tokens: the
/// name of each table and its writer.
pub(crate) fn declarations(code: &[Token]) -> Vec<(String, Writer)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 2 < code.len() {
        if !(code[i].is_ident("table") && code[i + 1].is_punct('!') && code[i + 2].is_punct('{')) {
            i += 1;
            continue;
        }
        // The pairs `key: value` at the top level of the body.
        let mut depth = 0usize;
        let mut j = i + 2;
        let mut fields: BTreeMap<String, String> = BTreeMap::new();
        while j < code.len() {
            match &code[j].tok {
                Tok::Punct('{' | '(' | '[') => depth += 1,
                Tok::Punct('}' | ')' | ']') => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                Tok::Ident(key)
                    if depth == 1
                        && code.get(j + 1).is_some_and(|t| t.is_punct(':'))
                        && !code.get(j + 2).is_some_and(|t| t.is_punct(':')) =>
                {
                    if let Some(Tok::Ident(value)) = code.get(j + 2).map(|t| &t.tok) {
                        fields.entry(key.clone()).or_insert_with(|| value.clone());
                    }
                }
                _ => {}
            }
            j += 1;
        }
        if let (Some(prefix), Some(owner), Some(entity)) = (
            fields.get("tier").and_then(|t| tier_prefix(t)),
            fields.get("owner"),
            fields.get("entity"),
        ) {
            let writer = match (owner.as_str(), fields.get("writer")) {
                ("core", Some(group)) => Writer::Group(group.clone()),
                (_, Some(group)) if group != "Owner" => Writer::Group(group.clone()),
                _ => Writer::Owner(owner.clone()),
            };
            out.push((format!("{prefix}_{owner}_{entity}"), writer));
        }
        i = j;
    }
    out
}

/// The tables a text of SQL writes.
pub(crate) fn written(sql: &str) -> Vec<String> {
    let words: Vec<String> = sql
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let mut out = Vec::new();
    for (i, w) in words.iter().enumerate() {
        let at = match w.as_str() {
            "into" | "update" => i + 1,
            "from" if i > 0 && words[i - 1] == "delete" => i + 1,
            _ => continue,
        };
        let at = match words.get(at).map(String::as_str) {
            Some("main" | "temp") => at + 1,
            _ => at,
        };
        if let Some(t) = words.get(at) {
            out.push(t.clone());
        }
    }
    out
}

/// The crate directory of `owner`, the owner of a module's table.
fn owner_crate(owner: &str) -> String {
    let name = owner.replace('_', "-");
    match name.as_str() {
        "server" | "regforms" | "report-builder" => {
            format!("{}/", crate::workspace::crate_dir(&name))
        }
        _ => format!("modules/{name}/backend/"),
    }
}

/// Whether `path` is one of the files `files` (a directory matches by its prefix).
fn within(path: &str, files: &[&str]) -> bool {
    files.iter().any(|f| path.starts_with(f))
}

pub fn run(input: &Input) -> Result<Findings, String> {
    let mut tables: BTreeMap<String, Writer> = BTreeMap::new();
    for units in input.sources.values() {
        for u in units {
            tables.extend(declarations(&u.code));
        }
    }
    let groups: BTreeMap<&str, &[&str]> = GROUPS.iter().copied().collect();
    let mut out = Findings::new();
    for (name, writer) in &tables {
        if let Writer::Group(g) = writer
            && !groups.contains_key(g.as_str())
        {
            count(
                &mut out,
                "engine/xtask/src/checks/writer_sql.rs",
                format!("{name}: the group `{g}` has no files of its writer in GROUPS"),
            );
        }
    }
    for units in input.sources.values() {
        for u in units {
            if within(&u.path, MIGRATIONS) {
                continue;
            }
            for t in &u.code {
                let Tok::Str(s) = &t.tok else { continue };
                for table in written(s) {
                    let allowed = match tables.get(&table) {
                        None => continue,
                        Some(Writer::Group(g)) => match groups.get(g.as_str()) {
                            Some(files) => within(&u.path, files),
                            None => continue,
                        },
                        Some(Writer::Owner(owner)) => u.path.starts_with(&owner_crate(owner)),
                    };
                    if !allowed {
                        count(
                            &mut out,
                            &u.path,
                            format!("{}:{} writes {table}", u.path, t.line),
                        );
                    }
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
    use crate::lexer;

    #[test]
    fn the_declarations_give_the_name_and_the_writer() {
        let code = lexer::tokenize(
            "pub const A: Table = table! { tier: Primary, owner: core, entity: roles, \
             columns: { id: Text [pk], kind: Text [check(\"kind IN ('a')\")] }, \
             indexes: [ix(\"k\", &[\"kind\"])], writer: Access, }; \
             pub const B: Table = table! { tier: Ledger, owner: vat, entity: erpn, columns: { id: Text } };",
        );
        assert_eq!(
            declarations(&code),
            [
                (
                    "pri_core_roles".to_string(),
                    Writer::Group("Access".to_string())
                ),
                ("led_vat_erpn".to_string(), Writer::Owner("vat".to_string())),
            ]
        );
    }

    #[test]
    fn the_written_tables_of_a_text() {
        assert_eq!(
            written("INSERT OR REPLACE INTO main.pri_core_info_records(a) SELECT a FROM x"),
            ["pri_core_info_records"]
        );
        assert_eq!(
            written("update pri_core_users set a = 1; delete from sys_core_base_meta"),
            ["pri_core_users", "sys_core_base_meta"]
        );
        assert!(written("SELECT a FROM pri_core_users").is_empty());
        // A guard trigger names its table after `ON`, not after `UPDATE`.
        assert!(
            !written("CREATE TRIGGER t BEFORE UPDATE OF a ON pri_core_users BEGIN SELECT 1; END")
                .contains(&"pri_core_users".to_string())
        );
    }

    #[test]
    fn a_write_outside_the_writer_of_the_table_is_found() {
        let input = fake::input(
            vec![fake::krate("engine"), fake::krate("mod-vat")],
            &[
                (
                    "engine",
                    "platform/storage/tables.rs",
                    "const R: Table = table! { tier: Primary, owner: core, entity: roles, writer: Access };",
                ),
                (
                    "mod-vat",
                    "schema.rs",
                    "const E: Table = table! { tier: Ledger, owner: vat, entity: erpn };",
                ),
                (
                    "engine",
                    "platform/access/store.rs",
                    "fn f() { c.execute(\"DELETE FROM pri_core_roles\"); }",
                ),
                (
                    "engine",
                    "accounting/x.rs",
                    "fn f() { c.execute(\"UPDATE pri_core_roles SET a = 1\"); \
                     c.execute(\"INSERT INTO led_vat_erpn VALUES (1)\"); }",
                ),
                (
                    "mod-vat",
                    "erpn.rs",
                    "fn f() { c.execute(\"INSERT INTO led_vat_erpn VALUES (1)\"); }",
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
