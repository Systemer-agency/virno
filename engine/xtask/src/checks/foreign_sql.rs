//! `foreign-sql`: raw SQL of one module on the tables of **another** module. A module reads another
//! module's data through a `Cap`, a port, a point or the API of the core, and never writes it. The
//! write guard of the platform and `raw-sql` see only the core tables, and D03 of `build` only the
//! DDL of the migrations, so without this check nothing would catch a `DELETE FROM payroll_…` in
//! another module.
//!
//! **Whose table**: the rule of `build` (D03 of `engine/src/platform/declare/d03_tables.rs`). The
//! owner is the second segment of the name `<tier>_<owner>_<entity>`: `core` for the core, a module
//! code, `regforms` or `server` ([`owner_of`]); a crate's own owner is
//! `rules::table_names::crate_owner`. Every table a module creates must have the module's code as
//! its owner, as D03 requires of `build` ([`check_owners`]); otherwise the check fails and names
//! the table.
//!
//! **What counts**: string literals of the production code (outside `#[cfg(test)]`) of the modules,
//! the platform crates (`print`, `regforms`, `report-builder`), the channels and the shared leaves
//! (`mcp-protocol`), the engine and the server. In a literal, `INSERT [OR …] INTO t`,
//! `REPLACE INTO t`, `UPDATE [OR …] t` and `DELETE FROM t` are writes; `FROM t` (also
//! `FROM a x, b y`) and `JOIN t` are reads; a quoted name in a query of the schema
//! (`sqlite_master`, `sqlite_schema`, `pragma_table_info`) is also a read, since it asks whether
//! another module's table exists. `main.t`, `"t"`, `` `t` ``, `[t]` name `t`; the names a `WITH`
//! defines, SQL comments and `'…'` texts are not tables. Kinds:
//! - `write` / `read`: a table of another module (the owner is in the key);
//! - `core-write` / `core-read`: in a module or a platform crate, a core table that `raw-sql` does
//!   not count (it counts those of the write guard, which are not repeated here).
//!
//! Key: `<kind> <file> -> <owner>`, count of table references. The rewrite only lowers counts;
//! growth needs `FOREIGN_SQL_ALLOW_GROWTH='why'`.

use std::collections::BTreeSet;

use crate::checks::raw_sql;
use crate::lexer::{self, Tok};
use crate::ratchet::{Findings, count};
use crate::workspace::{
    Input, Ownership, is_channel_crate, is_module_crate, is_platform_crate, is_shared_leaf,
};

/// The environment variable that lets `--write-allowlists` raise a count (its value says why).
pub const GROWTH_ENV: &str = "FOREIGN_SQL_ALLOW_GROWTH";

/// The core's module code in `ownership.json` (and in the prefix `engine_`).
const CORE: &str = "engine";

/// Whether the crate's production code is scanned.
pub fn is_scanned(krate: &str) -> bool {
    is_module_crate(krate)
        || is_platform_crate(krate)
        || is_channel_crate(krate)
        || is_shared_leaf(krate)
        || matches!(krate, "engine" | "server" | "channel")
}

/// Whether a table of the core outside the list of `raw-sql` is a finding in the crate: in the
/// modules and the crates of the platform, the scope of `raw-sql`.
fn counts_core(krate: &str) -> bool {
    is_module_crate(krate) || is_platform_crate(krate)
}

// ---------------------------------------------------------------------------------------------
// SQL text

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sql {
    /// An unquoted word (`SELECT`, `pri_vat_erpn_log_entries`, `1`).
    Word(String),
    /// A quoted identifier: `"t"`, `` `t` ``, `[t]`.
    Quoted(String),
    /// A text `'…'`.
    Text(String),
    Punct(char),
}

pub(crate) fn sql_tokens(sql: &str) -> Vec<Sql> {
    let c: Vec<char> = sql.chars().collect();
    let n = c.len();
    let mut out = Vec::new();
    let mut i = 0;
    let until = |from: usize, end: char| {
        let mut j = from;
        while j < n && c[j] != end {
            j += 1;
        }
        j
    };
    while i < n {
        let ch = c[i];
        if ch == '-' && c.get(i + 1) == Some(&'-') {
            i = until(i, '\n');
        } else if ch == '/' && c.get(i + 1) == Some(&'*') {
            let mut j = i + 2;
            while j < n && !(c[j] == '*' && c.get(j + 1) == Some(&'/')) {
                j += 1;
            }
            i = j + 2;
        } else if ch == '\'' {
            // '' inside a text is a quote
            let mut j = i + 1;
            let mut text = String::new();
            while j < n {
                if c[j] == '\'' {
                    if c.get(j + 1) == Some(&'\'') {
                        text.push('\'');
                        j += 2;
                        continue;
                    }
                    break;
                }
                text.push(c[j]);
                j += 1;
            }
            out.push(Sql::Text(text));
            i = j + 1;
        } else if matches!(ch, '"' | '`' | '[') {
            let end = match ch {
                '[' => ']',
                q => q,
            };
            let j = until(i + 1, end);
            out.push(Sql::Quoted(c[i + 1..j.min(n)].iter().collect()));
            i = j + 1;
        } else if ch.is_ascii_alphanumeric() || ch == '_' {
            let mut j = i;
            while j < n && (c[j].is_ascii_alphanumeric() || c[j] == '_') {
                j += 1;
            }
            out.push(Sql::Word(c[i..j].iter().collect()));
            i = j;
        } else {
            if !ch.is_whitespace() {
                out.push(Sql::Punct(ch));
            }
            i += 1;
        }
    }
    out
}

pub(crate) fn is_kw(t: Option<&Sql>, kw: &str) -> bool {
    matches!(t, Some(Sql::Word(w)) if w.eq_ignore_ascii_case(kw))
}

fn is_punct(t: Option<&Sql>, p: char) -> bool {
    t == Some(&Sql::Punct(p))
}

/// The table name at `toks[i]` (`t`, `"t"`, `main.t`) and the index after it.
pub(crate) fn name_at(toks: &[Sql], i: usize) -> Option<(String, usize)> {
    let first = match toks.get(i)? {
        Sql::Word(w) | Sql::Quoted(w) => w,
        Sql::Text(_) | Sql::Punct(_) => return None,
    };
    if first.eq_ignore_ascii_case("main")
        && is_punct(toks.get(i + 1), '.')
        && let Some(Sql::Word(t) | Sql::Quoted(t)) = toks.get(i + 2)
    {
        return Some((t.to_ascii_lowercase(), i + 3));
    }
    Some((first.to_ascii_lowercase(), i + 1))
}

/// Words that end a table in `FROM a x, b y` rather than give it an alias.
pub(crate) const NOT_ALIAS: &[&str] = &[
    "where",
    "join",
    "left",
    "right",
    "full",
    "inner",
    "outer",
    "cross",
    "natural",
    "on",
    "using",
    "group",
    "order",
    "limit",
    "offset",
    "having",
    "window",
    "union",
    "except",
    "intersect",
    "returning",
    "set",
    "values",
    "select",
    "indexed",
    "not",
    "and",
    "or",
];

/// The names of the common table expressions of SQL text (`WITH c AS (…)`).
pub(crate) fn cte_names_of(sql: &str) -> BTreeSet<String> {
    cte_names(&sql_tokens(sql))
}

/// The names a `WITH` defines in the text: `name AS (`, `name(cols) AS (`, with
/// `[NOT] MATERIALIZED`.
fn cte_names(toks: &[Sql]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for i in 0..toks.len() {
        let Some((name, mut j)) = name_at(toks, i) else {
            continue;
        };
        if is_punct(toks.get(j), '(') {
            let mut depth = 0usize;
            while let Some(t) = toks.get(j) {
                match t {
                    Sql::Punct('(') => depth += 1,
                    Sql::Punct(')') => {
                        depth -= 1;
                        if depth == 0 {
                            j += 1;
                            break;
                        }
                    }
                    Sql::Word(_) | Sql::Quoted(_) | Sql::Text(_) | Sql::Punct(_) => {}
                }
                j += 1;
            }
        }
        if !is_kw(toks.get(j), "as") {
            continue;
        }
        j += 1;
        if is_kw(toks.get(j), "not") {
            j += 1;
        }
        if is_kw(toks.get(j), "materialized") {
            j += 1;
        }
        if is_punct(toks.get(j), '(') {
            out.insert(name);
        }
    }
    out
}

/// How a literal touches a table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Access {
    Write,
    Read,
    /// A name in a query of the schema: whether the table is there.
    Schema,
}

impl Access {
    fn verb(self) -> &'static str {
        match self {
            Access::Write => "WRITE",
            Access::Read => "READ",
            Access::Schema => "SCHEMA",
        }
    }
}

/// The first words of a statement. A literal whose first word is not one of them is text, not SQL
/// («without VAT (exempt from VAT)» on a print form), or a fragment of a query (a blind spot).
const STATEMENTS: &[&str] = &[
    "select", "insert", "update", "delete", "replace", "with", "create", "alter", "drop", "pragma",
    "values", "explain",
];

/// Whether the text is SQL: its first word (after `(`, comments) starts a statement.
pub fn is_sql(toks: &[Sql]) -> bool {
    match toks.iter().find(|t| !matches!(t, Sql::Punct('('))) {
        Some(Sql::Word(w)) => STATEMENTS.iter().any(|s| w.eq_ignore_ascii_case(s)),
        Some(Sql::Quoted(_) | Sql::Text(_) | Sql::Punct(_)) | None => false,
    }
}

/// The tables a SQL text touches, in the order of the text (none when it is not SQL).
pub fn table_refs(sql: &str) -> Vec<(Access, String)> {
    let toks = sql_tokens(sql);
    if !is_sql(&toks) {
        return Vec::new();
    }
    let ctes = cte_names(&toks);
    let mut out: Vec<(Access, String)> = Vec::new();
    let push = |out: &mut Vec<(Access, String)>, a: Access, name: String| {
        if !ctes.contains(&name) {
            out.push((a, name));
        }
    };
    let mut i = 0;
    while i < toks.len() {
        let Sql::Word(w) = &toks[i] else {
            i += 1;
            continue;
        };
        let w = w.to_ascii_lowercase();
        let mut next = i + 1;
        match w.as_str() {
            "insert" | "replace" | "update" => {
                let mut j = i + 1;
                if w != "replace" && is_kw(toks.get(j), "or") {
                    j += 2;
                }
                let target = if w == "update" {
                    j
                } else if is_kw(toks.get(j), "into") {
                    j + 1
                } else {
                    usize::MAX
                };
                // `DO UPDATE SET`, `AFTER UPDATE OF c ON t`, `UPDATE ON t` of a trigger
                let keyword_after = matches!(toks.get(target), Some(Sql::Word(k))
                    if ["set", "of", "on"].iter().any(|x| k.eq_ignore_ascii_case(x)));
                if !keyword_after && let Some((t, after)) = name_at(&toks, target) {
                    push(&mut out, Access::Write, t);
                    next = after;
                }
            }
            "delete" if is_kw(toks.get(i + 1), "from") => {
                if let Some((t, after)) = name_at(&toks, i + 2) {
                    push(&mut out, Access::Write, t);
                    next = after;
                }
            }
            "join" => {
                if let Some((t, after)) = name_at(&toks, i + 1) {
                    push(&mut out, Access::Read, t);
                    next = after;
                }
            }
            "from" => {
                let mut j = i + 1;
                while let Some((t, after)) = name_at(&toks, j) {
                    push(&mut out, Access::Read, t);
                    j = after;
                    if is_kw(toks.get(j), "as") {
                        j += 1;
                    }
                    if let Some(Sql::Word(a)) = toks.get(j)
                        && !NOT_ALIAS.iter().any(|k| a.eq_ignore_ascii_case(k))
                    {
                        j += 1;
                    }
                    if !is_punct(toks.get(j), ',') {
                        break;
                    }
                    j += 1;
                }
                next = j.max(i + 1);
            }
            _ => {}
        }
        i = next;
    }
    let schema = toks.iter().any(|t| {
        matches!(t, Sql::Word(w) if ["sqlite_master", "sqlite_schema", "sqlite_temp_master",
            "pragma_table_info", "pragma_table_xinfo"].iter().any(|s| w.eq_ignore_ascii_case(s)))
    });
    if schema {
        for t in &toks {
            if let Sql::Text(name) = t {
                out.push((Access::Schema, name.to_ascii_lowercase()));
            }
        }
    }
    out
}

/// The tables that a DDL text creates: `CREATE [TEMP] TABLE [IF NOT EXISTS] t`,
/// `ALTER TABLE … RENAME TO t` (a temporary table is not a table of the database and is left out).
pub fn created_tables(sql: &str) -> Vec<String> {
    let toks = sql_tokens(sql);
    let mut out = Vec::new();
    for i in 0..toks.len() {
        if is_kw(toks.get(i), "create") {
            if is_kw(toks.get(i + 1), "temp") || is_kw(toks.get(i + 1), "temporary") {
                continue;
            }
            if !is_kw(toks.get(i + 1), "table") {
                continue;
            }
            let mut j = i + 2;
            if is_kw(toks.get(j), "if") && is_kw(toks.get(j + 1), "not") {
                j += 3;
            }
            if let Some((t, _)) = name_at(&toks, j) {
                out.push(t);
            }
        } else if is_kw(toks.get(i), "rename")
            && is_kw(toks.get(i + 1), "to")
            && toks[..i]
                .iter()
                .rev()
                .take(4)
                .any(|t| is_kw(Some(t), "table"))
            && let Some((t, _)) = name_at(&toks, i + 2)
        {
            out.push(t);
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Owners

/// Who owns a table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Owner {
    Core,
    /// A module code, `regforms`, `server`.
    Module(String),
}

/// The owner of a table by its name (the second segment of `<tier>_<owner>_<entity>`);
/// `None` for a name off the rule (the rule `table-names` reports it).
pub fn owner_of(table: &str) -> Option<Owner> {
    let (_, owner, _) = crate::table::Table::parse(table)?;
    Some(if owner == crate::table::CORE {
        Owner::Core
    } else {
        Owner::Module(owner.to_string())
    })
}

/// The tables a crate's production code creates.
fn crate_ddl(input: &Input, krate: &str) -> Vec<(String, String, u32)> {
    let mut out = Vec::new();
    for u in input.units(krate) {
        for t in &u.code {
            if let Tok::Str(s) = &t.tok {
                for table in created_tables(&lexer::unescape(s)) {
                    out.push((table, u.path.clone(), t.line));
                }
            }
        }
    }
    out
}

/// D03 of `build` as this check applies it: every table a module creates has the module's code as
/// its owner; otherwise the owners this check assigns would differ from those of the build.
pub fn check_owners(input: &Input, ownership: &Ownership) -> Result<(), String> {
    let mut drift = Vec::new();
    for (code, krate) in &ownership.module_crate {
        if code == CORE || !is_scanned(krate) {
            continue;
        }
        for (table, path, line) in crate_ddl(input, krate) {
            let owner = owner_of(&table);
            if owner != Some(Owner::Module(code.clone())) {
                drift.push(format!(
                    "{path}:{line} the module «{code}» creates «{table}», whose name gives it to {}",
                    match owner {
                        Some(Owner::Core) => "the core".to_string(),
                        Some(Owner::Module(m)) => format!("«{m}»"),
                        None => "nobody (not <tier>_<owner>_<entity>)".to_string(),
                    }
                ));
            }
        }
    }
    if drift.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "the owners of the tables differ from the migrations (D03 of build): {}",
            drift.join("; ")
        ))
    }
}

// ---------------------------------------------------------------------------------------------
// The check

/// One reference of raw SQL to a table that is not the crate's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ref {
    pub krate: String,
    pub path: String,
    pub line: u32,
    pub kind: &'static str,
    pub access: Access,
    pub table: String,
    /// The owning module (`engine` for the core).
    pub owner: String,
}

/// Every reference in the scanned crates to a table of another module (or to a core table outside
/// `raw-sql`), ordered by crate, file and line.
pub fn foreign_refs(input: &Input) -> Result<Vec<Ref>, String> {
    let ownership = input.ownership.as_ref().map_err(Clone::clone)?;
    check_owners(input, ownership)?;
    let mut out = Vec::new();
    for c in input.crates.iter().filter(|c| is_scanned(&c.name)) {
        let own = crate::rules::table_names::crate_owner(&c.name, Some(ownership));
        let own = own.as_deref();
        for u in input.units(&c.name) {
            for t in &u.code {
                let Tok::Str(text) = &t.tok else { continue };
                for (access, table) in table_refs(&lexer::unescape(text)) {
                    let kind = match (owner_of(&table), access) {
                        (None, _) => continue,
                        (Some(Owner::Core), _)
                            if own == Some(crate::table::CORE)
                                || !counts_core(&c.name)
                                || raw_sql::CORE_TABLES.contains(&table.as_str()) =>
                        {
                            continue;
                        }
                        (Some(Owner::Core), Access::Write) => "core-write",
                        (Some(Owner::Core), Access::Read | Access::Schema) => "core-read",
                        (Some(Owner::Module(m)), _) if own == Some(m.as_str()) => continue,
                        (Some(Owner::Module(_)), Access::Write) => "write",
                        (Some(Owner::Module(_)), Access::Read | Access::Schema) => "read",
                    };
                    let owner = match owner_of(&table) {
                        Some(Owner::Module(m)) => m,
                        Some(Owner::Core) | None => CORE.to_string(),
                    };
                    out.push(Ref {
                        krate: c.name.clone(),
                        path: u.path.clone(),
                        line: t.line,
                        kind,
                        access,
                        table,
                        owner,
                    });
                }
            }
        }
    }
    Ok(out)
}

pub fn run(input: &Input) -> Result<Findings, String> {
    let mut out = Findings::new();
    for r in foreign_refs(input)? {
        count(
            &mut out,
            format!("{} {} -> {}", r.kind, r.path, r.owner),
            format!("{}:{} {} {}", r.path, r.line, r.access.verb(), r.table),
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::fake::{input, krate};

    fn refs(sql: &str) -> Vec<String> {
        table_refs(sql)
            .into_iter()
            .map(|(a, t)| format!("{} {t}", a.verb()))
            .collect()
    }

    #[test]
    fn writes_and_reads_of_a_text() {
        assert_eq!(
            refs("INSERT INTO vat_log(a) SELECT x FROM payroll_runs r JOIN hr_staff s ON 1"),
            ["WRITE vat_log", "READ payroll_runs", "READ hr_staff"]
        );
        assert_eq!(
            refs("insert or replace into \"main\".\"vat_log\" values (1)"),
            ["WRITE vat_log"]
        );
        assert_eq!(refs("REPLACE INTO `vat_log` VALUES (1)"), ["WRITE vat_log"]);
        assert_eq!(
            refs("UPDATE OR IGNORE main.vat_log SET a = 1"),
            ["WRITE vat_log"]
        );
        assert_eq!(refs("DELETE FROM [vat_log] WHERE 1"), ["WRITE vat_log"]);
        // Comma joins, aliases with and without AS.
        assert_eq!(
            refs("SELECT 1 FROM a_x AS x, b_y y, c_z WHERE x.v IN (1, 2) ORDER BY a, b"),
            ["READ a_x", "READ b_y", "READ c_z"]
        );
        // An upsert and a trigger name no table after UPDATE.
        assert_eq!(
            refs("INSERT INTO t1 VALUES (1) ON CONFLICT(id) DO UPDATE SET v = excluded.v"),
            ["WRITE t1"]
        );
        assert_eq!(
            refs("CREATE TRIGGER x AFTER UPDATE OF v ON t1 BEGIN DELETE FROM t2; END"),
            ["WRITE t2"]
        );
        // A REPLACE() of text is no write.
        assert_eq!(refs("SELECT replace(a, 'x', 'y') FROM t1"), ["READ t1"]);
    }

    #[test]
    fn names_of_with_texts_and_comments_are_not_tables() {
        assert_eq!(
            refs(
                "WITH RECURSIVE vat_rows(n) AS (SELECT 1), b AS MATERIALIZED (SELECT 2) \
                 SELECT * FROM vat_rows JOIN b JOIN vat_log"
            ),
            ["READ vat_log"]
        );
        assert_eq!(
            refs("SELECT 'DELETE FROM vat_log' FROM t1 -- FROM vat_x\n /* JOIN vat_y */"),
            ["READ t1"]
        );
        assert!(refs("Документи з vat_log").is_empty());
    }

    /// A literal is SQL when its first word starts a statement: the English text of a print form
    /// is not, and neither is a fragment glued into a query (a blind spot, README «Limits»).
    #[test]
    fn a_text_or_a_fragment_is_not_sql() {
        assert!(refs("without VAT (exempt from VAT, art. 197)").is_empty());
        assert!(refs(" FROM vat_log v JOIN vat_x x ON 1").is_empty());
        assert_eq!(refs("  (SELECT 1 FROM vat_log)"), ["READ vat_log"]);
        assert_eq!(refs("-- the log\nselect 1 from vat_log"), ["READ vat_log"]);
    }

    #[test]
    fn a_query_of_the_schema_names_its_tables_in_texts() {
        assert_eq!(
            refs(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'regforms_x')"
            ),
            ["READ sqlite_master", "SCHEMA table", "SCHEMA regforms_x"]
        );
        assert_eq!(
            refs("SELECT name FROM pragma_table_info('vat_log')"),
            ["READ pragma_table_info", "SCHEMA vat_log"]
        );
    }

    #[test]
    fn created_tables_of_a_ddl() {
        assert_eq!(
            created_tables(
                "CREATE TABLE IF NOT EXISTS \"pri_core_closing_periods\" (id TEXT);\n\
                 CREATE TEMP TABLE scratch (x);\n\
                 CREATE INDEX i ON pri_core_documents(id);\n\
                 ALTER TABLE old_t RENAME TO new_t; ALTER TABLE t RENAME COLUMN a TO b;\n\
                 -- CREATE TABLE commented (x)"
            ),
            ["pri_core_closing_periods", "new_t"]
        );
    }

    #[test]
    fn the_owner_is_the_second_segment_of_the_name() {
        let m = |s: &str| Some(Owner::Module(s.to_string()));
        assert_eq!(owner_of("pri_core_closing_periods"), Some(Owner::Core));
        assert_eq!(owner_of("pri_closing_tax_losses"), m("closing"));
        assert_eq!(owner_of("pri_statements_runs"), m("statements"));
        assert_eq!(owner_of("sys_server_journal"), m("server"));
        // A name off the rule has no owner (the rule `table-names` reports it).
        assert_eq!(owner_of("closing_stmt_runs"), None);
        assert_eq!(owner_of("hr_staff"), None);
    }

    const OWNERSHIP: &str = r#"{
        "modules": [
            {"code": "engine", "crate": "engine"},
            {"code": "regforms", "crate": "regforms"},
            {"code": "vat", "crate": "mod-vat"},
            {"code": "payroll", "crate": "mod-payroll"},
            {"code": "fuel", "crate": "mod-fuel"},
            {"code": "statements", "crate": "mod-statements"},
            {"code": "closing", "crate": "mod-closing"}
        ]
    }"#;

    const ENGINE_DDL: (&str, &str, &str) = (
        "engine",
        "schema.rs",
        "pub const M: &str = \"CREATE TABLE pri_core_documents (id TEXT); \
         CREATE TABLE pri_core_closing_periods (id TEXT);\";",
    );

    fn tree(files: &[(&str, &str, &str)]) -> Input {
        let mut names: Vec<&str> = files.iter().map(|f| f.0).collect();
        names.extend(["engine", "mod-payroll"]);
        names.sort();
        names.dedup();
        let mut all = files.to_vec();
        all.push(ENGINE_DDL);
        let mut input = input(names.into_iter().map(krate).collect(), &all);
        input.ownership = crate::workspace::Ownership::parse(OWNERSHIP);
        input
    }

    fn found(files: &[(&str, &str, &str)]) -> Vec<String> {
        run(&tree(files))
            .unwrap()
            .into_iter()
            .map(|(k, f)| format!("{k} {}", f.count.unwrap_or(0)))
            .collect()
    }

    /// A write from mod-fuel into a payroll table is found; the module's own table, a core table
    /// covered by `raw-sql` and an unknown name are not.
    #[test]
    fn a_write_into_a_table_of_another_module_is_found() {
        assert_eq!(
            found(&[
                (
                    "mod-fuel",
                    "q.rs",
                    "fn f() {\n let a = \"DELETE FROM pri_payroll_accruals WHERE 1\";\n\
                     let b = \"INSERT INTO pri_fuel_norms VALUES (1)\";\n\
                     let c = \"DELETE FROM pri_core_documents\";\n\
                     let d = \"SELECT * FROM unknown_t\";\n}\n\
                     #[cfg(test)] mod tests { const Q: &str = \"DELETE FROM payroll_x\"; }\n",
                ),
                (
                    "mod-payroll",
                    "own.rs",
                    "const Q: &str = \"UPDATE pri_payroll_accruals SET a = 1\";",
                ),
            ]),
            ["write modules/fuel/backend/src/q.rs -> payroll 1"]
        );
    }

    #[test]
    fn reads_and_tables_of_the_core_outside_raw_sql_are_their_own_kinds() {
        let input = tree(&[
            (
                "mod-closing",
                "q.rs",
                "const A: &str = \"SELECT 1 FROM pri_core_closing_periods JOIN pri_vat_log ON 1\";\n\
                 const B: &str = \"SELECT 1 FROM sqlite_master WHERE name = 'pri_regforms_journal'\";\n\
                 const C: &str = \"UPDATE pri_core_closing_periods SET x = 1\";",
            ),
            (
                "mod-vat",
                "s.rs",
                "const Q: &str = \"UPDATE pri_regforms_journal SET d = ?1\";",
            ),
        ]);
        let f = run(&input).unwrap();
        let keys: Vec<String> = f
            .iter()
            .map(|(k, v)| format!("{k} {}", v.count.unwrap_or(0)))
            .collect();
        assert_eq!(
            keys,
            [
                "core-read modules/closing/backend/src/q.rs -> engine 1",
                "core-write modules/closing/backend/src/q.rs -> engine 1",
                "read modules/closing/backend/src/q.rs -> regforms 1",
                "read modules/closing/backend/src/q.rs -> vat 1",
                "write modules/vat/backend/src/s.rs -> regforms 1",
            ]
        );
        assert_eq!(
            f["read modules/closing/backend/src/q.rs -> regforms"].at,
            ["modules/closing/backend/src/q.rs:2 SCHEMA pri_regforms_journal"]
        );
    }

    /// The owner is read from the name, never from a prefix of a manifest (an area,
    /// the old `closing_stmt_` of the statements inside `closing_`).
    #[test]
    fn the_owner_of_a_table_is_read_from_its_name() {
        assert_eq!(
            found(&[
                (
                    "mod-payroll",
                    "lib.rs",
                    "const Q: &str = \"SELECT * FROM pri_payroll_staff JOIN pri_assets_cards\";",
                ),
                (
                    "mod-statements",
                    "lib.rs",
                    "const M: &str = \"CREATE TABLE pri_statements_runs (id TEXT)\";\n\
                     const Q: &str = \"SELECT * FROM pri_statements_runs JOIN pri_closing_tax_losses\";",
                ),
                (
                    "mod-closing",
                    "q.rs",
                    "const Q: &str = \"DELETE FROM pri_statements_runs; DELETE FROM pri_payroll_staff; \
                     DELETE FROM pri_closing_tax_losses\";",
                ),
            ]),
            [
                "read modules/payroll/backend/src/lib.rs -> assets 1",
                "read modules/statements/backend/src/lib.rs -> closing 1",
                "write modules/closing/backend/src/q.rs -> payroll 1",
                "write modules/closing/backend/src/q.rs -> statements 1",
            ]
        );
    }

    /// The engine, the server and the channels are scanned for the tables of the modules; the
    /// tables of the core are theirs.
    #[test]
    fn the_core_and_the_server_do_not_touch_the_tables_of_the_modules() {
        assert_eq!(
            found(&[
                (
                    "engine",
                    "x.rs",
                    "const Q: &str = \"SELECT * FROM pri_vat_log JOIN pri_core_closing_periods\";",
                ),
                (
                    "server",
                    "demo.rs",
                    "const Q: &str = \"SELECT state FROM pri_payroll_runs, pri_core_documents, sys_server_journal\";",
                ),
                (
                    "channel-mcp",
                    "s.rs",
                    "const Q: &str = \"SELECT * FROM pri_core_closing_periods\";",
                ),
            ]),
            [
                "read engine/crates/engine/src/x.rs -> vat 1",
                "read engine/crates/server/src/demo.rs -> payroll 1",
            ]
        );
    }

    /// A table a module creates under another owner fails the check instead of hiding the table.
    #[test]
    fn a_table_of_a_module_under_another_owner_fails_the_check() {
        let input = tree(&[(
            "mod-statements",
            "schema.rs",
            "const M: &str = \"CREATE TABLE pri_closing_runs (id TEXT); CREATE TABLE stmt_x (id TEXT)\";",
        )]);
        let err = run(&input).unwrap_err();
        for want in [
            "the module «statements» creates «pri_closing_runs», whose name gives it to «closing»",
            "the module «statements» creates «stmt_x», whose name gives it to nobody",
        ] {
            assert!(err.contains(want), "{want}\n{err}");
        }
    }

    #[test]
    fn missing_ownership_is_an_error() {
        let mut input = tree(&[]);
        input.ownership = Err("no ownership.json".into());
        assert!(run(&input).is_err());
    }

    /// On the real tree, the names of the tables that modules create show those modules as their
    /// owners (the same as D03 of `build`).
    #[test]
    fn the_owners_of_the_tree_agree_with_its_migrations() {
        let input = crate::workspace::load(&crate::workspace::backend_root()).unwrap();
        let ownership = input.ownership.as_ref().unwrap();
        check_owners(&input, ownership).unwrap();
    }
}
