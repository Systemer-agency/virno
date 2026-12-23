//! `literal-codes`: a list of codes is one `enum` with `#[derive(CodeEnum)]`, and its codes are
//! written nowhere else. Zero tolerance, no list of exceptions. Covers the production code (outside
//! `#[cfg(test)]`, under `src/`) of the scanned crates.
//!
//! * **`one_of` of literals**: a list of strings as the values of LIVR `one_of` / `not_one_of`
//!   (`kind: {"one_of": ["GOODS", "SERVICE"]}` in `input!`, `json!`, the JSON text of a string). An
//!   input is written as `{"one_of": Enum}`, a schema built at run time as
//!   `usecase::one_of::<Enum>()`. A list of numbers is not a list of codes
//!   (`{"one_of": [3, 6, 9, 12]}`, the months of a quarter).
//! * **A JSON Schema of literals**: a list of strings as the `enum` of a schema that the program
//!   publishes (`json!({"enum": ["DRAFT", "POSTED"]})`, `#[schemars(extend("enum" = [...]))]`). The
//!   codes are `Enum::CODES`, and a type of codes is described by its own schema
//!   (`engine::labelled_codes!`, `#[schemars(with = "Enum")]`).
//! * **`IN ('…')` of the schema**: a list of texts in a `CHECK` of a `table!` declaration or of a
//!   statement that changes the schema (`CREATE`, `ALTER`). A closed list is declared as
//!   `codes(Enum)` on its column ([`store::table`](../../crates/store/src/table.rs)).
//! * **A code in a query**: an SQL statement (`SELECT`, `UPDATE`, `INSERT`, `DELETE`, `WITH`) that
//!   compares a list column with a literal: a column that `table!` declares as `codes(Enum)` (a
//!   closed list), in a table that the statement names (by its name or alias), with `=`, `==`,
//!   `<>`, `!=`, `IS [NOT]`, `[NOT] IN (…)`, `CASE col WHEN`, as in `status = 'POSTED'`,
//!   `kind IN ('A', 'P')`. The code is passed as a parameter: `DocStatus::Posted.sql()`. A fragment
//!   of SQL that is not a statement of its own (`" AND role <> 'ANNEX'"`) is judged with the tables
//!   that the statements of its function name. No other text is judged, so a short code (`'A'`,
//!   `'save'`) in another context is not a violation.
//!
//! A statement that changes the schema (`CREATE TRIGGER … WHEN NEW.status = 'POSTED'`, a partial
//! index) is schema text, not a query, and takes no parameters, so only its `IN ('…')` is judged.
//! The same holds for `CHECK` conditions on one code (`(status = 'NOT_SUBMITTED') = (… IS NULL)`),
//! whose text the schema baseline holds (`engine/schema/e9.txt`).

use std::collections::{BTreeMap, BTreeSet};

use super::{Gate, Rule, Violation};
use crate::checks::foreign_sql::{self, NOT_ALIAS, Sql, is_kw, name_at, sql_tokens};
use crate::lexer::{Tok, Token};
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "literal-codes",
    guarantee: "T-KNOWN",
    about: "A list of codes is one CodeEnum: no literal list of strings in one_of / not_one_of \
            ({\"one_of\": Enum}, usecase::one_of::<Enum>()) or in the enum of a JSON Schema \
            (Enum::CODES, labelled_codes!), no IN ('…') in the schema \
            (codes(Enum)), no column of a list compared with a literal in a query (the code is a \
            parameter, Enum::X.sql()). The production code of the scanned crates.",
    run,
    gate: Gate::Everywhere,
};

/// The code-list columns: table → column → the enum in `codes(Enum)` or `open_codes(Enum)`.
pub type ListColumns = BTreeMap<String, BTreeMap<String, String>>;

pub fn run(input: &Input) -> Vec<Violation> {
    let columns = list_columns(input);
    let mut out = Vec::new();
    for (_, u) in super::units(input, super::is_product) {
        let toks = &u.code;
        let blocks = table_blocks(toks);
        let in_block = |i: usize| blocks.iter().any(|r| r.contains(&i));
        for (line, what) in literal_one_of(toks) {
            out.push(Violation::new(&u.path, line, what));
        }
        let fns = super::enclosing_fns(toks);
        // The tables the statements of each function name: what a fragment of SQL is judged by.
        let mut fn_tables: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (i, t) in toks.iter().enumerate() {
            if let Tok::Str(s) = &t.tok
                && !in_block(i)
                && let Some(f) = &fns[i]
                && let Some(sql) = crate::rules::table_names::statements_of(&unescape(s))
            {
                let sql = sql.to_string();
                fn_tables
                    .entry(f.clone())
                    .or_default()
                    .extend(tables_of(&sql_tokens(&sql)).into_values());
            }
        }
        for (i, t) in toks.iter().enumerate() {
            let Tok::Str(s) = &t.tok else { continue };
            let text = unescape(s);
            if in_block(i) {
                for what in schema_lists(&text) {
                    out.push(Violation::new(&u.path, t.line, what));
                }
                continue;
            }
            for what in json_one_of(&text) {
                out.push(Violation::new(&u.path, t.line, what));
            }
            let st = sql_tokens(&text);
            if is_ddl(&st) {
                for what in schema_lists(&text) {
                    out.push(Violation::new(&u.path, t.line, what));
                }
                continue;
            }
            let statement = foreign_sql::is_sql(&st)
                || crate::rules::table_names::statements_of(&text).is_some();
            let tables = if statement {
                let sql = crate::rules::table_names::statements_of(&text).unwrap_or(&text);
                tables_of(&sql_tokens(sql))
            } else {
                // A fragment is judged with the tables of the statements of its function, each by
                // its name.
                fns[i]
                    .as_ref()
                    .and_then(|f| fn_tables.get(f))
                    .map(|ts| ts.iter().map(|t| (t.clone(), t.clone())).collect())
                    .unwrap_or_default()
            };
            if tables.is_empty() {
                continue;
            }
            for what in compared_codes(&st, &tables, &columns) {
                out.push(Violation::new(&u.path, t.line, what));
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// The text of a string literal as the program sees it, for the escapes JSON and SQL use: `\"` is
/// `"`, `\\` is `\`, `\n` and `\t` are whitespace, a line continuation `\` + newline is nothing.
fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('\n') => {
                while chars.peek().is_some_and(|c| c.is_whitespace()) {
                    chars.next();
                }
            }
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

// ---- the declarations ----

/// The token ranges of the declarations `table! { … }` of a unit (their bodies).
fn table_blocks(toks: &[Token]) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    for i in 0..toks.len() {
        if toks[i].is_ident("table")
            && toks.get(i + 1).is_some_and(|t| t.is_punct('!'))
            && toks.get(i + 2).is_some_and(|t| t.is_punct('{'))
        {
            out.push(i..super::close_of(toks, i + 2) + 1);
        }
    }
    out
}

/// Every column `name: Type [… codes(Enum) …]` in the declarations of the scanned crates, grouped
/// by table.
pub fn list_columns(input: &Input) -> ListColumns {
    let mut out = ListColumns::new();
    for (_, u) in super::units(input, |_| true) {
        let toks = &u.code;
        for block in table_blocks(toks) {
            let body = &toks[block.clone()];
            let Some((name, ..)) = crate::rules::table_names::declarations_in(body)
                .into_iter()
                .next()
            else {
                continue;
            };
            for (col, list) in codes_columns(body) {
                out.entry(name.clone()).or_default().insert(col, list);
            }
        }
    }
    out
}

/// `(column, enum)` for every `col : Type [ … codes ( Enum ) … ]` (or `open_codes ( Enum )`) in the
/// tokens of a declaration.
fn codes_columns(body: &[Token]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for j in 0..body.len() {
        // `col : Type [`
        let (Some(col), true, Some(_), true) = (
            body[j].ident(),
            body.get(j + 1).is_some_and(|t| t.is_punct(':')),
            body.get(j + 2).and_then(Token::ident),
            body.get(j + 3).is_some_and(|t| t.is_punct('[')),
        ) else {
            continue;
        };
        let close = super::close_of(body, j + 3);
        let mods = &body[j + 4..close.min(body.len())];
        if let Some(k) = (0..mods.len()).find(|&k| {
            (mods[k].is_ident("codes") || mods[k].is_ident("open_codes"))
                && mods.get(k + 1).is_some_and(|t| t.is_punct('('))
        }) {
            let end = super::close_of(mods, k + 1);
            let list: String = mods[k + 2..end.min(mods.len())]
                .iter()
                .filter_map(|t| match &t.tok {
                    Tok::Ident(s) => Some(s.as_str()),
                    Tok::Punct(':') => Some(":"),
                    _ => None,
                })
                .collect();
            out.push((col.to_string(), list));
        }
    }
    out
}

// ---- one_of ----

/// Finds `"one_of": [ "…"` (or `[[ "…"`) and the same for `not_one_of`; the key is a string or an
/// identifier.
fn literal_one_of(toks: &[Token]) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    for i in 0..toks.len() {
        let key = match &toks[i].tok {
            Tok::Str(s) | Tok::Ident(s) if s == "one_of" || s == "not_one_of" => s.as_str(),
            // A JSON Schema: `json!({"enum": […]})`, `#[schemars(extend("enum" = […]))]`.
            Tok::Str(s) if s == "enum" => s.as_str(),
            _ => continue,
        };
        let sep = toks
            .get(i + 1)
            .is_some_and(|t| t.is_punct(':') || (key == "enum" && t.is_punct('=')));
        if !sep || !toks.get(i + 2).is_some_and(|t| t.is_punct('[')) {
            continue;
        }
        let first = if toks.get(i + 3).is_some_and(|t| t.is_punct('[')) {
            i + 4
        } else {
            i + 3
        };
        if let Some(Tok::Str(code)) = toks.get(first).map(|t| &t.tok) {
            let what = if key == "enum" {
                format!(
                    "a literal list of codes in a JSON Schema enum («{code}», …): the codes of a \
                     CodeEnum (Enum::CODES, the schema of labelled_codes!)"
                )
            } else if key == "not_one_of" {
                // `input!` takes a list only as `{"one_of": Enum}`: the codes that it allows form a
                // narrower CodeEnum of their own (`WizardRate` ⊂ `Rate3`).
                format!(
                    "a literal list of codes in not_one_of («{code}», …): {{\"one_of\": Enum}} \
                     of a CodeEnum of the codes it allows (a narrower list beside the use case)"
                )
            } else {
                format!(
                    "a literal list of codes in {key} («{code}», …): {{\"{key}\": Enum}} of a \
                     CodeEnum"
                )
            };
            out.push((toks[i].line, what));
        }
    }
    out
}

/// The same in the JSON text of a string: `"one_of": ["…"`.
fn json_one_of(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for key in ["\"one_of\"", "\"not_one_of\"", "\"enum\""] {
        let mut from = 0;
        while let Some(at) = text[from..].find(key) {
            let rest = text[from + at + key.len()..].trim_start();
            from += at + key.len();
            let Some(rest) = rest.strip_prefix(':') else {
                continue;
            };
            let rest = rest.trim_start();
            let Some(rest) = rest.strip_prefix('[') else {
                continue;
            };
            let rest = rest.trim_start();
            let rest = rest.strip_prefix('[').map(str::trim_start).unwrap_or(rest);
            if rest.starts_with('"') {
                let name = key.trim_matches('"');
                out.push(format!(
                    "a literal list of codes in {name} of a JSON text: the codes of a CodeEnum"
                ));
            }
        }
    }
    out
}

// ---- the schema ----

fn is_ddl(st: &[Sql]) -> bool {
    match st.iter().find(|t| !matches!(t, Sql::Punct('('))) {
        Some(Sql::Word(w)) => ["create", "alter"]
            .iter()
            .any(|k| w.eq_ignore_ascii_case(k)),
        _ => false,
    }
}

/// `IN ('…'` of a text of the schema.
fn schema_lists(text: &str) -> Vec<String> {
    let st = sql_tokens(text);
    let mut out = Vec::new();
    for k in 0..st.len() {
        if is_kw(st.get(k), "in")
            && st.get(k + 1) == Some(&Sql::Punct('('))
            && let Some(Sql::Text(code)) = st.get(k + 2)
        {
            let col = match (k.checked_sub(1).and_then(|p| st.get(p)), k.checked_sub(2)) {
                (Some(Sql::Word(c)), _) => c.clone(),
                _ => String::from("…"),
            };
            out.push(format!(
                "IN ('{code}', …) of «{col}» in the schema: codes(Enum) of a closed CodeEnum"
            ));
        }
    }
    out
}

// ---- the queries ----

/// The tables a statement names: alias (or the name itself) → table.
fn tables_of(st: &[Sql]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for k in 0..st.len() {
        let after_list = st.get(k) == Some(&Sql::Punct(','))
            && st[..k]
                .iter()
                .rev()
                .find_map(|t| match t {
                    Sql::Word(w) => Some(w.to_ascii_lowercase()),
                    _ => None,
                })
                .is_some();
        let starts = ["from", "join", "update", "into"]
            .iter()
            .any(|kw| is_kw(st.get(k), kw));
        if !(starts || after_list) {
            continue;
        }
        let Some((name, next)) = name_at(st, k + 1) else {
            continue;
        };
        if !name.contains('_') {
            // A name without `_` is not a table but a keyword or a column after a comma: database
            // tables are named <tier>_<owner>_<entity>.
            continue;
        }
        out.insert(name.clone(), name.clone());
        let alias_at = if is_kw(st.get(next), "as") {
            next + 1
        } else {
            next
        };
        if let Some(Sql::Word(a)) = st.get(alias_at) {
            let a = a.to_ascii_lowercase();
            if !NOT_ALIAS.contains(&a.as_str()) && a != "as" {
                out.insert(a, name);
            }
        }
    }
    out
}

/// The column at `st[k]` (`col` or `q.col`): `(qualifier, column)`; `None` when the word is a
/// qualifier itself or a function.
fn column_at(st: &[Sql], k: usize) -> Option<(Option<String>, String)> {
    let Some(Sql::Word(col)) = st.get(k) else {
        return None;
    };
    if matches!(st.get(k + 1), Some(Sql::Punct('.' | '('))) {
        return None;
    }
    let q = match (
        k.checked_sub(2).map(|p| &st[p]),
        k.checked_sub(1).map(|p| &st[p]),
    ) {
        (Some(Sql::Word(q)), Some(Sql::Punct('.'))) => Some(q.to_ascii_lowercase()),
        _ => None,
    };
    Some((q, col.to_ascii_lowercase()))
}

/// The table and enum of a column of a list among `tables`, if it is one.
fn list_of<'a>(
    q: Option<&str>,
    col: &str,
    tables: &BTreeMap<String, String>,
    columns: &'a ListColumns,
) -> Option<(&'a str, &'a str)> {
    let candidates: Vec<&String> = match q {
        Some(q) => tables.get(q).into_iter().collect(),
        None => tables.values().collect(),
    };
    candidates.into_iter().find_map(|t| {
        columns
            .get_key_value(t.as_str())
            .and_then(|(t, cols)| cols.get(col).map(|e| (t.as_str(), e.as_str())))
    })
}

/// The comparison operator at `st[k]`: returns the index after it.
fn operator_at(st: &[Sql], k: usize) -> Option<usize> {
    match (st.get(k), st.get(k + 1)) {
        (Some(Sql::Punct('=')), Some(Sql::Punct('='))) => Some(k + 2),
        (Some(Sql::Punct('<')), Some(Sql::Punct('>'))) => Some(k + 2),
        (Some(Sql::Punct('!')), Some(Sql::Punct('='))) => Some(k + 2),
        (Some(Sql::Punct('=')), _) => Some(k + 1),
        _ if is_kw(st.get(k), "is") => Some(if is_kw(st.get(k + 1), "not") {
            k + 2
        } else {
            k + 1
        }),
        _ => None,
    }
}

fn compared_codes(
    st: &[Sql],
    tables: &BTreeMap<String, String>,
    columns: &ListColumns,
) -> Vec<String> {
    let mut out = Vec::new();
    let say = |q: &Option<String>, col: &str, code: &str, t: &str, e: &str| {
        let shown = match q {
            Some(q) => format!("{q}.{col}"),
            None => col.to_string(),
        };
        format!(
            "«{shown} … '{code}'» compares the column {t}.{col} of the list {e} with a literal: \
             the code is a parameter ({e}::….sql())"
        )
    };
    for k in 0..st.len() {
        // `col <op> 'code'`, `col [NOT] IN ('code', …)`
        if let Some((q, col)) = column_at(st, k)
            && let Some((t, e)) = list_of(q.as_deref(), &col, tables, columns)
        {
            if let Some(after) = operator_at(st, k + 1)
                && let Some(Sql::Text(code)) = st.get(after)
            {
                out.push(say(&q, &col, code, t, e));
            }
            let in_at = if is_kw(st.get(k + 1), "not") {
                k + 2
            } else {
                k + 1
            };
            if is_kw(st.get(in_at), "in")
                && st.get(in_at + 1) == Some(&Sql::Punct('('))
                && let Some(Sql::Text(code)) = st.get(in_at + 2)
            {
                out.push(say(&q, &col, code, t, e));
            }
            // `CASE col WHEN 'code'`
            if k > 0
                && is_kw(st.get(k - 1), "case")
                && is_kw(st.get(k + 1), "when")
                && let Some(Sql::Text(code)) = st.get(k + 2)
            {
                out.push(say(&q, &col, code, t, e));
            }
        }
        // `'code' <op> col`
        if let Some(Sql::Text(code)) = st.get(k)
            && let Some(after) = operator_at(st, k + 1)
            && let Some((q, col)) = column_at(st, after + usize::from(qualified(st, after)) * 2)
            && let Some((t, e)) = list_of(q.as_deref(), &col, tables, columns)
        {
            out.push(say(&q, &col, code, t, e));
        }
    }
    out
}

/// Whether `st[k]` starts `q.col`.
fn qualified(st: &[Sql], k: usize) -> bool {
    matches!(
        (st.get(k), st.get(k + 1), st.get(k + 2)),
        (
            Some(Sql::Word(_)),
            Some(Sql::Punct('.')),
            Some(Sql::Word(_))
        )
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::fake::{found, input};

    const SCHEMA: &str = r#"
        pub const DOCUMENTS: Table = table! {
            tier: Primary, owner: core, entity: documents,
            columns: {
                id: Text [pk],
                status: Text [codes(DocStatus)],
                kind: Text,
            },
            constraints: [check("kind IN ('a', 'b')")],
        };
    "#;

    fn violations(src: &str) -> Vec<String> {
        run(&input(&[
            ("engine", "engine/crates/engine/src/schema.rs", SCHEMA),
            ("engine", "engine/crates/engine/src/a.rs", src),
        ]))
        .into_iter()
        .map(|v| {
            format!(
                "{} {} {}",
                v.path.rsplit('/').next().unwrap_or(""),
                v.line,
                v.what
            )
        })
        .collect()
    }

    #[test]
    fn a_literal_one_of_in_an_input_and_in_json() {
        let src = r##"
            engine::input! { pub struct I { kind: {"one_of": ["GOODS", "SERVICE"]}, n: {"one_of": [3, 6]} } }
            fn rules() -> Value { json!({"not_one_of": [["X"]]}) }
            fn typed() -> Value { json!({"one_of": codes}) }
            const TEXT: &str = r#"{"x": {"one_of": ["A"]}}"#;
            engine::input! { pub struct J { status: {"one_of": DocStatus} } }
            fn schema() -> Value { json!({"enum": ["A", "B"], "e": {"enum": [1, 2]}, "f": {"enum": DocStatus::CODES}}) }
            struct S { #[schemars(extend("enum" = ["view", "edit"]))] mode: String }
        "##;
        let v = found(run, "mod-x", "modules/x/backend/src/a.rs", src);
        assert_eq!(v.len(), 5, "{v:?}");
        assert!(v[0].starts_with("2 a literal list of codes in one_of («GOODS»"));
        assert!(v[1].starts_with("3 a literal list of codes in not_one_of («X»"));
        assert!(v[2].starts_with("5 a literal list of codes in one_of of a JSON text"));
        assert!(v[3].starts_with("7 a literal list of codes in a JSON Schema enum («A»"));
        assert!(v[4].starts_with("8 a literal list of codes in a JSON Schema enum («view»"));
    }

    #[test]
    fn the_columns_of_the_lists_are_read_off_the_declarations() {
        let cols = list_columns(&input(&[(
            "engine",
            "engine/crates/engine/src/s.rs",
            SCHEMA,
        )]));
        assert_eq!(
            cols["pri_core_documents"].iter().collect::<Vec<_>>(),
            vec![(&"status".to_string(), &"DocStatus".to_string())]
        );
    }

    #[test]
    fn an_in_list_of_the_schema() {
        let v = violations("");
        assert_eq!(
            v,
            vec![
                "schema.rs 9 IN ('a', …) of «kind» in the schema: codes(Enum) of a closed CodeEnum"
            ]
        );
    }

    #[test]
    fn a_code_compared_in_a_query() {
        let src = r#"
            fn a(c: &Conn) {
                c.query("SELECT id FROM pri_core_documents d WHERE d.status = 'POSTED' AND kind = 'x'");
                c.query("UPDATE pri_core_documents SET status = 'DRAFT' WHERE status IN ('POSTED')");
                c.query("SELECT 1 FROM pri_core_documents WHERE 'POSTED' <> status");
                c.query("SELECT 1 FROM pri_core_documents WHERE status = ?1");
                c.query("SELECT 1 FROM pri_core_users WHERE status = 'X'");
            }
            fn b(c: &Conn) {
                let mut sql = String::from("SELECT id FROM pri_core_documents WHERE org_id = ?1");
                sql.push_str(" AND status <> 'DRAFT'");
            }
            fn c(c: &Conn) {
                c.execute("CREATE INDEX pri_core_documents__ix_p ON pri_core_documents(date) WHERE status = 'POSTED'");
                c.query(" AND status = 'POSTED'");
            }
        "#;
        let v: Vec<String> = violations(src)
            .into_iter()
            .filter(|v| v.starts_with("a.rs"))
            .map(|v| v.split(" compares").next().unwrap_or("").to_string())
            .collect();
        assert_eq!(
            v,
            vec![
                "a.rs 3 «d.status … 'POSTED'»",
                "a.rs 4 «status … 'DRAFT'»",
                "a.rs 4 «status … 'POSTED'»",
                "a.rs 5 «status … 'POSTED'»",
                "a.rs 11 «status … 'DRAFT'»",
            ]
        );
    }
}
