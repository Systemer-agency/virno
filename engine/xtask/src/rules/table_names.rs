//! `table-names`: every table of a database and of the catalog is a `table!{tier, owner, entity}`
//! declaration named `<tier>_<owner>_<entity>`, and the SQL names only declared tables. Zero
//! tolerance, no list of exceptions. Covers the production code (outside `#[cfg(test)]`, under
//! `src/`) of the scanned crates.
//!
//! * **Declarations** ([`declarations`]): a name is declared once, and its owner is the owner of
//!   the declaring crate: `core` for `engine` and `store`, `server` for the catalog, the module
//!   code for a module crate and `regforms` (`ownership.json`).
//! * **The SQL**, a string literal that is a statement (`foreign_sql::is_sql`): every table that it
//!   reads, writes or names in a query of the schema (`foreign_sql::table_refs`) and every table
//!   that it creates is declared; an index is named `<table>__ix_<what>` and a trigger
//!   `<table>__trg_<purpose>` after the table it is on ([`objects`]). The tables of SQLite
//!   (`sqlite_*`) and the table-valued functions (`pragma_*`, `json_each`, `json_tree`) are not
//!   database tables.
//!
//! * **A column by the entity** ([`entity_qualifiers`]): `documents.body` in a literal of the
//!   production code, where `documents` is the entity of a declared table (`pri_core_documents`)
//!   and `body` its column (the base schema `engine/schema/e9.txt`), is a qualifier by a name that
//!   the database does not have. It occurs in a fragment of SQL (`WHEN documents.type IN`, a JSON
//!   path over `documents.body`) that is not a statement of its own and fails with «no such column:
//!   documents.type» of `doc.list`. A method or a key (`settings.list`, `accounts.from`) names no
//!   column and passes.
//!
//! The build also checks (D03) that a module declares only tables of its own owner and that its
//! migrations create only its declared tables. The test of the schema (`golden-tests`,
//! `schema_names`) compares `sqlite_master` of a fresh database with the declarations.

use std::collections::{BTreeMap, BTreeSet};

use super::{Gate, Rule, Violation};
use crate::checks::foreign_sql::{self, is_kw, name_at, sql_tokens};
use crate::lexer::{self, Tok, Token};
use crate::table::{Object, Table, object_table};
use crate::workspace::{Input, Ownership};

pub const RULE: Rule = Rule {
    name: "table-names",
    guarantee: "T-DECL",
    about: "Every table is a declaration table!{tier, owner, entity} (<tier>_<owner>_<entity>, \
            the owner of its crate), declared once; the SQL of the production code names only \
            declared tables, an index is <table>__ix_…, a trigger <table>__trg_…",
    run,
    gate: Gate::Everywhere,
};

/// A declaration `table!{tier, owner, entity}` of the source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declared {
    /// `<tier>_<owner>_<entity>`.
    pub name: String,
    pub owner: String,
    /// The constant it initializes (`GL_ENTRIES`), when there is one.
    pub ident: Option<String>,
    pub krate: String,
    pub path: String,
    pub line: u32,
}

/// The owner of the tables that a crate declares; `None` means the crate has no tables.
pub fn crate_owner(krate: &str, ownership: Option<&Ownership>) -> Option<String> {
    match krate {
        "engine" | "store" => Some(crate::table::CORE.to_string()),
        "server" => Some("server".to_string()),
        other => ownership
            .and_then(|o| o.module_of(other))
            .map(str::to_string),
    }
}

/// The declarations in tokens: `table ! { tier : T , owner : o , entity : e [,] }`.
pub(crate) fn declarations_in(
    toks: &[Token],
) -> Vec<(String, String, String, Option<String>, u32)> {
    let mut out = Vec::new();
    for i in 0..toks.len() {
        if !(toks[i].is_ident("table")
            && toks.get(i + 1).is_some_and(|t| t.is_punct('!'))
            && toks.get(i + 2).is_some_and(|t| t.is_punct('{')))
        {
            continue;
        }
        let at = |j: usize| toks.get(i + 3 + j).and_then(Token::ident);
        let punct = |j: usize, c: char| toks.get(i + 3 + j).is_some_and(|t| t.is_punct(c));
        // The guard for older versions: `table! { guard_of_older_versions, owner: o }`.
        if let (Some("guard_of_older_versions"), Some("owner"), Some(owner)) = (at(0), at(2), at(4))
            && punct(1, ',')
            && punct(3, ':')
        {
            let ident = toks[i.saturating_sub(12)..i]
                .iter()
                .rposition(|t| t.is_ident("const"))
                .and_then(|p| toks[i.saturating_sub(12) + p + 1].ident())
                .map(str::to_string);
            out.push((
                crate::table::GUARD_NAME.to_string(),
                owner.to_string(),
                String::new(),
                ident,
                toks[i].line,
            ));
            continue;
        }
        let (Some("tier"), Some(tier), Some("owner"), Some(owner), Some("entity"), Some(entity)) =
            (at(0), at(2), at(4), at(6), at(8), at(10))
        else {
            continue;
        };
        if !(punct(1, ':') && punct(3, ',') && punct(5, ':') && punct(7, ',') && punct(9, ':')) {
            continue;
        }
        let prefix = match tier {
            "Primary" => "pri",
            "Ledger" => "led",
            "Derived" => "drv",
            "System" => "sys",
            _ => continue,
        };
        // The constant: `const NAME: Table = [path::]table!{…}`.
        let ident = toks[i.saturating_sub(12)..i]
            .iter()
            .rposition(|t| t.is_ident("const"))
            .and_then(|p| toks[i.saturating_sub(12) + p + 1].ident())
            .map(str::to_string);
        out.push((
            format!("{prefix}_{owner}_{entity}"),
            owner.to_string(),
            entity.to_string(),
            ident,
            toks[i].line,
        ));
    }
    out
}

/// Every declaration in the production code of the scanned crates, ordered by crate and file.
pub fn declarations(input: &Input) -> Vec<Declared> {
    let mut out = Vec::new();
    for (krate, units) in &input.sources {
        for u in units {
            for (name, owner, _, ident, line) in declarations_in(&u.code) {
                out.push(Declared {
                    name,
                    owner,
                    ident,
                    krate: krate.clone(),
                    path: u.path.clone(),
                    line,
                });
            }
        }
    }
    out
}

/// The indexes and triggers a statement creates: `(kind, name, table)`.
pub fn objects(sql: &str) -> Vec<(Object, String, String)> {
    let toks = sql_tokens(sql);
    let mut out = Vec::new();
    for i in 0..toks.len() {
        if !is_kw(toks.get(i), "create") {
            continue;
        }
        let mut j = i + 1;
        while is_kw(toks.get(j), "unique")
            || is_kw(toks.get(j), "temp")
            || is_kw(toks.get(j), "temporary")
        {
            j += 1;
        }
        let kind = if is_kw(toks.get(j), "index") {
            Object::Index
        } else if is_kw(toks.get(j), "trigger") {
            Object::Trigger
        } else {
            continue;
        };
        j += 1;
        if is_kw(toks.get(j), "if") {
            j += 3;
        }
        let Some((name, mut k)) = name_at(&toks, j) else {
            continue;
        };
        while k < toks.len() && !is_kw(toks.get(k), "on") && !is_kw(toks.get(k), "begin") {
            k += 1;
        }
        if is_kw(toks.get(k), "on")
            && let Some((table, _)) = name_at(&toks, k + 1)
        {
            out.push((kind, name, table));
        }
    }
    out
}

/// Not a database table: the schema of SQLite and the table-valued functions.
fn is_builtin(table: &str) -> bool {
    // A placeholder of `format!` (`"{name}"`) and a type of the schema (`type IN ('table', …)`).
    table.contains('{')
        || matches!(table, "table" | "index" | "view" | "trigger")
        || table.starts_with("sqlite_")
        || table.starts_with("pragma_")
        || matches!(table, "json_each" | "json_tree" | "generate_series")
}

/// The SQL of a literal: the whole text if it starts a statement. Otherwise, for a piece of
/// `concat!` that continues a statement of the piece before (`"); CREATE TABLE …"`, the base
/// migration of the core around `generation_sql!()`), the text from the first statement after a
/// `;`. `None` if no statement starts in it.
pub fn statements_of(text: &str) -> Option<&str> {
    if foreign_sql::is_sql(&sql_tokens(text)) {
        return Some(text);
    }
    text.match_indices(';')
        .map(|(i, _)| &text[i + 1..])
        .find(|rest| foreign_sql::is_sql(&sql_tokens(rest)))
}

/// What occupies a table position in SQL text ([`table_slots`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Slot {
    /// A name (lower case, `main.` dropped).
    Name(String),
    /// A placeholder of `format!` by its argument: `{}` (the next one) or `{N}`.
    Arg(usize),
    /// A placeholder by a name (`{table}`): an expression the rule does not read.
    Named,
}

/// The keywords a table name follows.
const POSITIONS: &[&str] = &["FROM", "JOIN", "INTO", "UPDATE", "TABLE", "REFERENCES"];

/// SQL words that follow a keyword of [`POSITIONS`] or `ON` and are not a table: `DO UPDATE SET`,
/// `INSERT INTO … SELECT`, `DROP TABLE IF EXISTS`, `CREATE TEMP TABLE`, `ON CONFLICT (…)`,
/// `AFTER UPDATE OF col ON t`.
const NOT_A_TABLE: &[&str] = &[
    "set",
    "select",
    "values",
    "default",
    "where",
    "with",
    "recursive",
    "if",
    "not",
    "exists",
    "only",
    "temp",
    "temporary",
    "as",
    "on",
    "using",
    "lateral",
    "natural",
    "conflict",
    "of",
];

/// Every table position in SQL text: the word after `FROM`, `JOIN`, `INTO`, `UPDATE`, `TABLE`,
/// `REFERENCES` (skipping `IF [NOT] EXISTS`), the argument of `table_info(…)`, the table of an
/// `ON t(` (an index) or `ON t BEGIN|FOR|WHEN` (a trigger). In a statement the keywords may be in
/// any case. In a fragment that is not a statement (`" FROM documents d JOIN …"`) they count only
/// in capitals, as the SQL of the code is written; a lower-case word is prose
/// (`"copy from users"`).
pub fn table_slots(text: &str) -> Vec<Slot> {
    let toks = sql_tokens(text);
    let any_case = statements_of(text).is_some();
    // The placeholders of `format!`, numbered as `format!` numbers them.
    let mut args: BTreeMap<usize, Slot> = BTreeMap::new();
    let mut next = 0;
    for (i, t) in toks.iter().enumerate() {
        if !matches!(t, foreign_sql::Sql::Punct('{')) {
            continue;
        }
        let slot = match (toks.get(i + 1), toks.get(i + 2)) {
            (Some(foreign_sql::Sql::Punct('}')), _) => {
                next += 1;
                Slot::Arg(next - 1)
            }
            (Some(foreign_sql::Sql::Word(w)), _) if w.bytes().all(|b| b.is_ascii_digit()) => {
                Slot::Arg(w.parse().unwrap_or(usize::MAX))
            }
            (Some(foreign_sql::Sql::Punct(':')), _) => {
                next += 1;
                Slot::Arg(next - 1)
            }
            _ => Slot::Named,
        };
        args.insert(i, slot);
    }
    let keyword = |t: Option<&foreign_sql::Sql>, kw: &str| match t {
        Some(foreign_sql::Sql::Word(w)) => {
            if any_case {
                w.eq_ignore_ascii_case(kw)
            } else {
                w == kw
            }
        }
        _ => false,
    };
    let at = |j: usize| -> Option<Slot> {
        if let Some(slot) = args.get(&j) {
            return Some(slot.clone());
        }
        let (name, after) = name_at(&toks, j)?;
        if NOT_A_TABLE.contains(&name.as_str())
            || name.bytes().next().is_some_and(|b| b.is_ascii_digit())
            || matches!(toks.get(after), Some(foreign_sql::Sql::Punct('.')))
        {
            return None;
        }
        Some(Slot::Name(name))
    };
    let mut out = Vec::new();
    for i in 0..toks.len() {
        if POSITIONS.iter().any(|kw| keyword(toks.get(i), kw)) {
            let mut j = i + 1;
            // `IF [NOT] EXISTS`, `TEMP`
            while matches!(toks.get(j), Some(foreign_sql::Sql::Word(w))
                if ["if", "not", "exists"].contains(&w.to_ascii_lowercase().as_str()))
            {
                j += 1;
            }
            if let Some(slot) = at(j) {
                out.push(slot);
            }
        } else if matches!(toks.get(i), Some(foreign_sql::Sql::Word(w)) if w.eq_ignore_ascii_case("table_info"))
            && matches!(toks.get(i + 1), Some(foreign_sql::Sql::Punct('(')))
        {
            match toks.get(i + 2) {
                Some(foreign_sql::Sql::Text(t)) => out.push(Slot::Name(t.to_ascii_lowercase())),
                _ => {
                    if let Some(slot) = at(i + 2) {
                        out.push(slot);
                    }
                }
            }
        } else if keyword(toks.get(i), "ON")
            && let Some(slot) = at(i + 1)
        {
            let after = name_at(&toks, i + 1).map_or(i + 2, |(_, a)| a);
            let object = matches!(toks.get(after), Some(foreign_sql::Sql::Punct('(')))
                || matches!(toks.get(after), Some(foreign_sql::Sql::Word(w))
                    if ["begin", "for", "when"].contains(&w.to_ascii_lowercase().as_str()));
            if object {
                out.push(slot);
            }
        }
    }
    out
}

/// The arguments of a macro call after its format string at `toks[k]` (`format!("…", a, "b")`):
/// each a literal (its text) or not (`None`).
fn format_args(toks: &[Token], k: usize) -> Vec<Option<String>> {
    let mut out = Vec::new();
    if !toks.get(k + 1).is_some_and(|t| t.is_punct(',')) {
        return out;
    }
    let mut j = k + 2;
    let mut arg: Vec<&Token> = Vec::new();
    let mut depth = 0usize;
    while let Some(t) = toks.get(j) {
        match &t.tok {
            Tok::Punct('(' | '[' | '{') => depth += 1,
            Tok::Punct(')' | ']' | '}') if depth == 0 => break,
            Tok::Punct(')' | ']' | '}') => depth -= 1,
            Tok::Punct(',') if depth == 0 => {
                out.push(literal_of(&arg));
                arg.clear();
                j += 1;
                continue;
            }
            _ => {}
        }
        arg.push(t);
        j += 1;
    }
    if !arg.is_empty() {
        out.push(literal_of(&arg));
    }
    out
}

fn literal_of(arg: &[&Token]) -> Option<String> {
    match arg {
        [t] => match &t.tok {
            Tok::Str(s) => Some(lexer::unescape(s)),
            _ => None,
        },
        _ => None,
    }
}

pub fn check(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    let ownership = input.ownership.as_ref().ok();
    let decls = declarations(input);
    let mut first: BTreeMap<&str, &Declared> = BTreeMap::new();
    for d in &decls {
        if let Some(f) = first.get(d.name.as_str()) {
            out.push(Violation::new(
                &d.path,
                d.line,
                format!("«{}» declared twice (first: {}:{})", d.name, f.path, f.line),
            ));
            continue;
        }
        first.insert(&d.name, d);
        match crate_owner(&d.krate, ownership) {
            Some(o) if o == d.owner => {}
            Some(o) => out.push(Violation::new(
                &d.path,
                d.line,
                format!(
                    "«{}»: the tables of the crate {} have the owner «{o}»",
                    d.name, d.krate
                ),
            )),
            None => out.push(Violation::new(
                &d.path,
                d.line,
                format!("«{}»: the crate {} owns no tables", d.name, d.krate),
            )),
        }
        // The guard for older versions is the only name that does not follow the rule
        // (`store::table`).
        if d.name != crate::table::GUARD_NAME && Table::parse(&d.name).is_none() {
            out.push(Violation::new(
                &d.path,
                d.line,
                format!("«{}» is not <tier>_<owner>_<entity>", d.name),
            ));
        }
    }
    let names: BTreeSet<&str> = first.keys().copied().collect();
    for units in input.sources.values() {
        for u in units {
            // The names of the common table expressions of the file (`WITH c AS (…)`): a fragment
            // in another literal may read them.
            let mut ctes: BTreeSet<String> = BTreeSet::new();
            for t in &u.code {
                if let Tok::Str(s) = &t.tok {
                    ctes.extend(foreign_sql::cte_names_of(&lexer::unescape(s)));
                }
            }
            for (k, t) in u.code.iter().enumerate() {
                let Tok::Str(s) = &t.tok else { continue };
                // Every table position of the literal, whether it is a statement or a fragment.
                let text = lexer::unescape(s);
                let mut args: Option<Vec<Option<String>>> = None;
                let mut seen_slots = BTreeSet::new();
                for slot in table_slots(&text) {
                    let (table, how) = match slot {
                        Slot::Name(n) => (n, ""),
                        Slot::Arg(i) => {
                            let a = args.get_or_insert_with(|| format_args(&u.code, k));
                            match a.get(i).cloned().flatten() {
                                Some(lit) => (
                                    lit.trim().to_ascii_lowercase(),
                                    " (an argument of the format)",
                                ),
                                None => continue,
                            }
                        }
                        Slot::Named => continue,
                    };
                    if is_builtin(&table)
                        || ctes.contains(&table)
                        || names.contains(table.as_str())
                        || !seen_slots.insert(table.clone())
                    {
                        continue;
                    }
                    out.push(Violation::new(
                        &u.path,
                        t.line,
                        format!("the SQL names «{table}»{how}, which no table! declares"),
                    ));
                }
                let text = lexer::unescape(s);
                let Some(sql) = statements_of(&text) else {
                    continue;
                };
                let sql = sql.to_string();
                let mut seen = BTreeSet::new();
                let refs = foreign_sql::table_refs(&sql).into_iter().map(|(_, t)| t);
                for table in refs.chain(foreign_sql::created_tables(&sql)) {
                    if is_builtin(&table)
                        || names.contains(table.as_str())
                        || !seen.insert(table.clone())
                    {
                        continue;
                    }
                    out.push(Violation::new(
                        &u.path,
                        t.line,
                        format!("the SQL names «{table}», which no table! declares"),
                    ));
                }
                for (kind, object, table) in objects(&sql) {
                    if object_table(&object, kind).map(|(t, _)| t) != Some(table.as_str()) {
                        let rule = match kind {
                            Object::Index => "__ix_",
                            Object::Trigger => "__trg_",
                        };
                        out.push(Violation::new(
                            &u.path,
                            t.line,
                            format!("«{object}» on «{table}» is not <table>{rule}<what>"),
                        ));
                    }
                }
            }
        }
    }
    // A name found both by the statement and by its table position is one violation.
    let mut once = BTreeSet::new();
    out.retain(|v| once.insert((v.path.clone(), v.line, v.what.clone())));
    out
}

/// The base schema the qualifiers are checked against (relative to `ce/`).
pub const SCHEMA: &str = "engine/crates/engine/schema/e9.txt";

/// The columns of every table in a schema dump (`table <name>` and its indented elements; a table
/// constraint is not a column).
pub fn columns_of(dump: &str) -> BTreeMap<String, BTreeSet<String>> {
    const CONSTRAINTS: &[&str] = &[
        "PRIMARY",
        "UNIQUE",
        "FOREIGN",
        "CHECK",
        "CONSTRAINT",
        "WITHOUT",
    ];
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut table: Option<String> = None;
    for line in dump.lines() {
        if let Some(name) = line.strip_prefix("table ") {
            table = Some(name.trim().to_string());
            out.entry(name.trim().to_string()).or_default();
        } else if let Some(element) = line.strip_prefix("  ") {
            let Some(t) = &table else { continue };
            let word = element.split_whitespace().next().unwrap_or("");
            if !word.is_empty() && !CONSTRAINTS.contains(&word) {
                out.entry(t.clone()).or_default().insert(word.to_string());
            }
        } else {
            table = None;
        }
    }
    out
}

/// `<entity>.<column>` of `text`: the entity of a declared table (not its full name) before a
/// column of that table, not itself a field (`x.documents.body`). `(qualifier, table)`.
pub fn entity_qualifiers(
    text: &str,
    entities: &BTreeMap<&str, Vec<&str>>,
    columns: &BTreeMap<String, BTreeSet<String>>,
) -> Vec<(String, String)> {
    let b = text.as_bytes();
    let word = |c: u8| c == b'_' || c.is_ascii_alphanumeric();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if !word(b[i]) {
            i += 1;
            continue;
        }
        let s = i;
        while i < b.len() && word(b[i]) {
            i += 1;
        }
        let w = &text[s..i];
        if (s > 0 && b[s - 1] == b'.') || i >= b.len() || b[i] != b'.' {
            continue;
        }
        let Some(tables) = entities.get(w) else {
            continue;
        };
        let c0 = i + 1;
        let mut c1 = c0;
        while c1 < b.len() && word(b[c1]) {
            c1 += 1;
        }
        let column = &text[c0..c1];
        if column.is_empty() || b.get(c1) == Some(&b'(') {
            continue;
        }
        if let Some(t) = tables
            .iter()
            .find(|t| columns.get(**t).is_some_and(|cs| cs.contains(column)))
        {
            out.push((format!("{w}.{column}"), t.to_string()));
        }
    }
    out
}

/// The qualifiers by the entity in the literals of the production code ([`entity_qualifiers`]).
pub fn check_qualifiers(
    input: &Input,
    columns: &BTreeMap<String, BTreeSet<String>>,
) -> Vec<Violation> {
    let decls = declarations(input);
    let mut entities: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for d in &decls {
        if let Some((_, _, entity)) = Table::parse(&d.name)
            && entity != d.name
        {
            entities.entry(entity).or_default().push(&d.name);
        }
    }
    let mut out = Vec::new();
    for units in input.sources.values() {
        for u in units {
            for t in &u.code {
                let Tok::Str(s) = &t.tok else { continue };
                let text = lexer::unescape(s);
                for (q, table) in entity_qualifiers(&text, &entities, columns) {
                    out.push(Violation::new(
                        &u.path,
                        t.line,
                        format!(
                            "«{q}» qualifies a column by the entity: the table is «{table}» \
                             (the base schema has no table of that name)"
                        ),
                    ));
                }
            }
        }
    }
    out
}

fn run(input: &Input) -> Vec<Violation> {
    let mut out = check(input);
    let path = crate::workspace::backend_root().join(SCHEMA);
    match std::fs::read_to_string(&path) {
        Ok(dump) => out.extend(check_qualifiers(input, &columns_of(&dump))),
        Err(e) => out.push(Violation::new(
            SCHEMA,
            1,
            format!("the base schema is not read ({e}): the qualifiers are not checked"),
        )),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::units;

    fn input(files: &[(&str, &str, &str)]) -> Input {
        let mut i = Input::default();
        for (krate, path, text) in files {
            i.sources
                .entry(krate.to_string())
                .or_default()
                .extend(units(vec![(path.to_string(), text.to_string())]));
        }
        i.ownership = Ok(Ownership {
            module_crate: [("vat".to_string(), "mod-vat".to_string())].into(),
            ..Ownership::default()
        });
        i
    }

    fn found(files: &[(&str, &str, &str)]) -> Vec<String> {
        check(&input(files)).into_iter().map(|v| v.what).collect()
    }

    const ENGINE: (&str, &str, &str) = (
        "engine",
        "engine/crates/engine/src/tables.rs",
        "pub const DOCS: Table = table! { tier: Primary, owner: core, entity: documents };\n\
         const M: &str = \"CREATE TABLE pri_core_documents (id TEXT); \
         CREATE INDEX pri_core_documents__ix_id ON pri_core_documents(id);\";\n\
         fn f() { q(\"SELECT * FROM pri_core_documents d, sqlite_master m, pragma_table_info('pri_core_documents')\"); }\n",
    );

    #[test]
    fn declared_tables_and_objects_by_the_rule_pass() {
        assert_eq!(found(&[ENGINE]), Vec::<String>::new());
        let d = declarations(&input(&[ENGINE]));
        assert_eq!(d[0].name, "pri_core_documents");
        assert_eq!(d[0].ident.as_deref(), Some("DOCS"));
    }

    #[test]
    fn an_undeclared_table_and_objects_off_the_rule_are_found() {
        let bad = (
            "mod-vat",
            "modules/vat/backend/src/schema.rs",
            "const M: &str = \"CREATE TABLE vat_things (id TEXT); \
             CREATE INDEX docs_id ON pri_core_documents(id); \
             CREATE TRIGGER pri_core_documents__trg_x BEFORE DELETE ON vat_things BEGIN SELECT 1; END;\";\n\
             fn g() { q(\"DELETE FROM gl_entries WHERE 1\"); }\n\
             #[cfg(test)] mod tests { const T: &str = \"CREATE TABLE t (x)\"; }\n",
        );
        let f = found(&[ENGINE, bad]);
        for want in [
            "the SQL names «vat_things», which no table! declares",
            "the SQL names «gl_entries», which no table! declares",
            "«docs_id» on «pri_core_documents» is not <table>__ix_<what>",
            "«pri_core_documents__trg_x» on «vat_things» is not <table>__trg_<what>",
        ] {
            assert!(f.iter().any(|x| x == want), "{want}: {f:?}");
        }
        assert!(!f.iter().any(|x| x.contains("«t»")), "{f:?}");
    }

    /// A fragment of SQL that qualifies a column by the entity of a table (`doc.list`).
    #[test]
    fn a_column_qualified_by_the_entity_is_found_a_method_is_not() {
        let code = (
            "engine",
            "engine/crates/engine/src/party.rs",
            "fn f() { json_field(\"documents.body\", \"$.header\"); \
             sql!(\"WHEN documents.type IN ({}) THEN {}\"); \
             call(\"settings.list\"); call(\"regforms.documents.export\"); \
             sql!(\"pri_core_documents.type = 1\"); }\n",
        );
        let columns = columns_of(
            "table pri_core_documents\n  id TEXT PRIMARY KEY\n  type TEXT\n  body TEXT\n  \
             PRIMARY KEY (id)\ntable pri_core_settings\n  code TEXT\n",
        );
        let found: Vec<String> = check_qualifiers(&input(&[ENGINE, code]), &columns)
            .into_iter()
            .map(|v| v.what)
            .collect();
        assert_eq!(
            found,
            [
                "«documents.body» qualifies a column by the entity: the table is \
                 «pri_core_documents» (the base schema has no table of that name)",
                "«documents.type» qualifies a column by the entity: the table is \
                 «pri_core_documents» (the base schema has no table of that name)",
            ]
        );
    }

    /// Every form in which SQL of the code names a table is checked, including a fragment,
    /// `REFERENCES`, `ALTER`, `DROP`, `PRAGMA table_info` and an argument of `format!`. A qualifier
    /// such as `documents.type` is checked by [`check_qualifiers`]; `table_exists` takes a `Table`,
    /// so the compiler checks it.
    #[test]
    fn every_form_of_a_table_in_sql_is_checked() {
        let forms: &[(&str, &str)] = &[
            ("t01", "\"SELECT * FROM t01\""),
            ("t02", "\"select * from t02\""),
            ("t03", "concat!(\"x = 1;\", \"); DELETE FROM t03\")"),
            ("t04", "\"SELECT name FROM pragma_table_info('t04')\""),
            ("t05", "\"SELECT 1 FROM pri_core_documents, t05\""),
            ("t06", "r#\"UPDATE t06 SET a = 1\"#"),
            ("t07", "\"CREATE INDEX t07_x ON t07(x)\""),
            ("t08", "\" FROM t08 d JOIN pri_core_documents g ON 1\""),
            ("t09", "\" JOIN t09 g ON g.id = d.id\""),
            (
                "t10",
                "\"CREATE TABLE pri_core_documents (a TEXT REFERENCES t10(id))\"",
            ),
            ("t11", "\"ALTER TABLE t11 ADD COLUMN y TEXT\""),
            ("t12", "\"DROP TABLE IF EXISTS t12\""),
            ("t13", "\"PRAGMA table_info(t13)\""),
            ("t14", "format!(\"SELECT 1 FROM {}\", \"t14\")"),
            ("t15", "format!(\"DELETE FROM {1} WHERE {0}\", c, \"t15\")"),
            ("t16", "\"INSERT OR REPLACE INTO t16(a) VALUES (1)\""),
        ];
        let mut src = String::new();
        for (i, (_, form)) in forms.iter().enumerate() {
            src.push_str(&format!("fn f{i}() {{ q({form}); }}\n"));
        }
        let code = ("engine", "engine/crates/engine/src/forms.rs", src.as_str());
        let f = found(&[ENGINE, code]);
        for (table, form) in forms {
            assert!(
                f.iter()
                    .any(|x| x.starts_with(&format!("the SQL names «{table}»"))),
                "{form}: {f:?}"
            );
        }
        // Prose, a join condition, a placeholder by a name, a common table expression: no table.
        let fine = "fn g() { q(\"copy from users and into the cache\"); \
                    q(\"INSERT INTO pri_core_documents(a) VALUES (1) ON CONFLICT(a) DO NOTHING\"); \
                    q(\"CREATE TRIGGER pri_core_documents__trg_x AFTER UPDATE OF a ON pri_core_documents BEGIN SELECT 1; END\"); \
                    q(\"JOIN pri_core_documents d ON d.id = x.id\"); \
                    q(format!(\"SELECT 1 FROM {table}\")); \
                    q(\"WITH c(n) AS (SELECT 1) SELECT n FROM c\"); q(\" FROM c\"); \
                    q(\"INSERT INTO pri_core_documents(a) VALUES (1) ON CONFLICT DO UPDATE SET a = 2\"); }\n";
        let f = found(&[ENGINE, ("engine", "engine/crates/engine/src/fine.rs", fine)]);
        assert_eq!(f, Vec::<String>::new());
    }

    /// The base migration of the core is a raw text in `concat!` that begins with a comment
    /// containing an apostrophe. The rule still checks it, so old names in it (such as those of the
    /// DDL of the roles) do not go unseen.
    #[test]
    fn a_raw_ddl_in_concat_led_by_a_comment_is_checked() {
        let bad = (
            "engine",
            "engine/crates/engine/src/platform/schema.rs",
            "const M: &[Migration] = &[Migration::new(BASE, concat!(r#\"\n\
             -- the roles of the base: the base's own ones\n\
             CREATE TABLE access_roles (id TEXT);\n\
             INSERT INTO t(k, v) VALUES ('g', \"#, generation_sql!(), r#\");\n\
             -- the users' roles\n\
             CREATE TABLE access_user_roles (id TEXT);\"#))];\n",
        );
        let f = found(&[ENGINE, bad]);
        for table in ["access_roles", "access_user_roles"] {
            let want = format!("the SQL names «{table}», which no table! declares");
            assert!(f.contains(&want), "{want}: {f:?}");
        }
    }

    /// The guard for older versions is declared like a table, by its own form, with the owner of
    /// its crate; its SQL names a declared table.
    #[test]
    fn the_guard_for_older_versions_is_a_declared_table() {
        let server = (
            "server",
            "engine/crates/server/src/catalog/schema.rs",
            "pub const GUARD: Table = store::table! { guard_of_older_versions, owner: server };\n\
             const M: &str = \"CREATE TABLE IF NOT EXISTS _migrations (id TEXT PRIMARY KEY)\";\n",
        );
        assert_eq!(found(&[ENGINE, server]), Vec::<String>::new());
        let d = declarations(&input(&[ENGINE, server]));
        assert!(
            d.iter()
                .any(|d| d.name == "_migrations" && d.owner == "server"),
            "{d:?}"
        );
    }

    #[test]
    fn a_declaration_has_the_owner_of_its_crate_and_is_declared_once() {
        let vat = (
            "mod-vat",
            "modules/vat/backend/src/tables.rs",
            "const A: Table = engine::table! { tier: Primary, owner: vat, entity: statuses };\n\
             const B: Table = engine::table! { tier: Primary, owner: core, entity: things };\n\
             const C: Table = engine::table! { tier: Primary, owner: vat, entity: statuses };\n",
        );
        let kernel = (
            "kernel",
            "engine/crates/kernel/src/x.rs",
            "const K: Table = table! { tier: System, owner: core, entity: things };\n",
        );
        let f = found(&[ENGINE, vat, kernel]);
        for want in [
            "«pri_core_things»: the tables of the crate mod-vat have the owner «vat»",
            "«pri_vat_statuses» declared twice (first: modules/vat/backend/src/tables.rs:1)",
            "«sys_core_things»: the crate kernel owns no tables",
        ] {
            assert!(f.iter().any(|x| x.starts_with(want)), "{want}: {f:?}");
        }
    }
}
