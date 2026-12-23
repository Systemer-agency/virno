//! Generates the schema of a table from its declaration: `CREATE TABLE`, `CREATE INDEX` and the
//! guard triggers. This is the only place their text is written; the test «схема = оголошення»
//! compares `sqlite_master` with it.

use super::shape::{Check, Column, Constraint, DefaultValue, Index, Mutability, Reference};
use super::{Table, Tier};

/// A generated guard trigger: its name (`<table>__trg_<purpose>`) and its `CREATE TRIGGER`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trigger {
    pub name: String,
    pub sql: String,
}

/// `s` as a quoted SQL string.
pub(crate) fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// A Rust literal as `stringify!` gave it, as SQL: a string literal quoted, a number as is.
fn literal(lit: &str) -> String {
    match lit.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        Some(inner) => quote(&inner.replace("\\\"", "\"").replace("\\\\", "\\")),
        None => lit.to_string(),
    }
}

fn list(items: &[&str]) -> String {
    items.join(", ")
}

fn reference(r: &Reference) -> String {
    format!("REFERENCES {}({})", r.table, list(r.columns))
}

/// The `CHECK` condition of a column.
pub(crate) fn check_condition(column: &str, check: &Check) -> String {
    match check {
        Check::Codes(codes) => {
            let codes: Vec<String> = codes.iter().map(|c| quote(c)).collect();
            format!("{column} IN ({})", codes.join(", "))
        }
        Check::Expr(e) => (*e).to_string(),
    }
}

/// One column of `CREATE TABLE`.
fn column(c: &Column) -> String {
    let mut s = format!("{} {}", c.name, c.ty.sql());
    // The rowid alias accepts NULL, meaning «the next id»; every other key is NOT NULL.
    let rowid = c.is_pk() && c.ty == super::shape::Type::Integer;
    if !c.null && !rowid {
        s.push_str(" NOT NULL");
    }
    match c.key {
        super::shape::ColumnKey::None => {}
        super::shape::ColumnKey::Pk => s.push_str(" PRIMARY KEY"),
        super::shape::ColumnKey::PkAutoincrement => s.push_str(" PRIMARY KEY AUTOINCREMENT"),
    }
    if c.unique {
        s.push_str(" UNIQUE");
    }
    match c.default {
        // sql-text: the generator of the DDL composes the const declarations `table!` of the code (literals quoted by `literal`)
        Some(DefaultValue::Lit(l)) => s.push_str(&format!(" DEFAULT {}", literal(l))),
        // sql-text: the default expression of a column is a const declaration of the code
        Some(DefaultValue::Expr(e)) => s.push_str(&format!(" DEFAULT ({e})")),
        None => {}
    }
    if let Some(check) = &c.check {
        // sql-text: the check of a column is composed of the const declaration of the code
        s.push_str(&format!(" CHECK ({})", check_condition(c.name, check)));
    }
    if let Some(r) = &c.references {
        s.push(' ');
        // sql-text: the reference of a column names a declared table and its columns
        s.push_str(&reference(r));
    }
    s
}

impl Table {
    /// The declaration's `CREATE TABLE`. With `if_missing` it is `CREATE TABLE IF NOT EXISTS`, for
    /// the tables that opening a database creates (the derived data, the `store` ledgers).
    pub fn create_table(&self, if_missing: bool) -> String {
        let shape = self.shape;
        let mut lines: Vec<String> = shape.columns.iter().map(column).collect();
        if !shape.primary_key.is_empty() {
            lines.push(format!("PRIMARY KEY ({})", list(shape.primary_key)));
        }
        for c in shape.constraints {
            lines.push(match c {
                Constraint::Check(e) => format!("CHECK ({e})"),
                Constraint::Unique(cols) => format!("UNIQUE ({})", list(cols)),
                Constraint::ForeignKey { columns, to } => {
                    format!("FOREIGN KEY ({}) {}", list(columns), reference(to))
                }
            });
        }
        format!(
            "CREATE TABLE {}{} (\n    {}\n){}",
            if if_missing { "IF NOT EXISTS " } else { "" },
            self.name,
            lines.join(",\n    "),
            if shape.without_rowid {
                " WITHOUT ROWID"
            } else {
                ""
            }
        )
    }

    /// `CREATE INDEX` of one declared index.
    pub fn create_index(&self, ix: &Index, if_missing: bool) -> String {
        format!(
            "CREATE {}INDEX {}{} ON {}({}){}",
            if ix.unique { "UNIQUE " } else { "" },
            if if_missing { "IF NOT EXISTS " } else { "" },
            self.index(ix.what),
            self.name,
            list(ix.columns),
            ix.partial
                // sql-text: the condition of a partial index is a const declaration of the code
                .map(|w| format!(" WHERE {w}"))
                .unwrap_or_default()
        )
    }

    /// The DDL of the declaration: `CREATE TABLE`, then each `CREATE INDEX`. The guard triggers
    /// are not in it: the frame of the opening sets them ([`Table::guard_triggers`]).
    pub fn ddl(&self) -> Vec<String> {
        self.ddl_with(false)
    }

    /// [`Table::ddl`] with `IF NOT EXISTS`.
    pub fn ddl_if_missing(&self) -> Vec<String> {
        self.ddl_with(true)
    }

    fn ddl_with(&self, if_missing: bool) -> Vec<String> {
        assert!(
            self.has_columns(),
            "table {}: a declaration without columns has no DDL",
            self.name
        );
        let mut out = vec![self.create_table(if_missing)];
        out.extend(
            self.shape
                .indexes
                .iter()
                .map(|ix| self.create_index(ix, if_missing)),
        );
        if let Some(search) = self.text_search() {
            out.extend(search.ddl(if_missing));
        }
        out
    }

    /// The table's text search (`text_search: […]` of [`table!`](crate::table!)); `None` if the
    /// table has none.
    pub fn text_search(&self) -> Option<TextSearch> {
        if self.shape.text_search.is_empty() {
            return None;
        }
        // `table!` refuses a text search without a rowid alias when it compiles
        let rowid = self.shape.columns.iter().find(|c| c.is_rowid_alias())?;
        Some(TextSearch {
            table: self.name,
            rowid: rowid.name,
            columns: self.shape.text_search,
        })
    }

    /// `DROP TABLE IF EXISTS` for the table and its text search indexes: everything that
    /// [`Table::ddl`] creates anew (the derived data rebuilt when a database is opened).
    pub fn drop_sql(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .text_search()
            .map(|s| {
                s.indexes()
                    // sql-text: the names of the text search indexes of the declaration (`table!`)
                    .map(|ix| format!("DROP TABLE IF EXISTS {ix}"))
                    .collect()
            })
            .unwrap_or_default();
        // sql-text: the name of the declaration (`table!`)
        out.push(format!("DROP TABLE IF EXISTS {}", self.name));
        out
    }

    /// All the triggers the declaration generates: the guard triggers ([`Table::guard_triggers`])
    /// and those that maintain its text search indexes ([`TextSearch::triggers`]). These are what
    /// the trigger setup at database opening installs and «схема = оголошення» compares.
    pub fn triggers(&self) -> Vec<Trigger> {
        let mut out = self.guard_triggers();
        if let Some(search) = self.text_search() {
            out.extend(search.triggers());
        }
        out
    }

    /// The guard triggers of the mutability: one template per kind, only `RAISE` with
    /// the table's refusal. Empty for a free table.
    pub fn guard_triggers(&self) -> Vec<Trigger> {
        let shape = self.shape;
        // sql-text: the refusal of a guard is a const declaration of the code, quoted by `quote`
        let raise = format!("SELECT RAISE(ABORT, {});", quote(shape.refusal));
        let trigger = |purpose: &str, event: String, when: Option<String>| {
            let name = self.trigger(purpose);
            let when = when.map(|w| format!(" WHEN {w}")).unwrap_or_default();
            Trigger {
                sql: format!(
                    // sql-text: a trigger composed of the declared table, its event and condition (the declarations of the code)
                    "CREATE TRIGGER {name} BEFORE {event} ON {}{when} BEGIN {raise} END",
                    self.name
                ),
                name,
            }
        };
        let mut out = Vec::new();
        let mut may_change: Vec<&str> = Vec::new();
        let mut fixed = false;
        for m in shape.mutability {
            match m {
                Mutability::Free => {}
                Mutability::AppendOnly => {
                    out.push(trigger("no_update", "UPDATE".into(), None));
                    out.push(trigger("no_delete", "DELETE".into(), None));
                }
                Mutability::NoDelete => out.push(trigger("no_delete", "DELETE".into(), None)),
                Mutability::Mutable(cols) => {
                    fixed = true;
                    may_change.extend_from_slice(cols);
                }
                Mutability::SetOnce(col) => {
                    fixed = true;
                    may_change.push(col);
                    // A row is sealed once this column is set: none of its columns can change after
                    // that.
                    out.push(trigger(
                        "set_once",
                        "UPDATE".into(),
                        // sql-text: a column of a declared table
                        Some(format!("OLD.{col} IS NOT NULL")),
                    ));
                }
                Mutability::NoDeleteWhen { column, equals } => out.push(trigger(
                    "no_delete_when",
                    "DELETE".into(),
                    Some(format!("OLD.{column} = {}", quote(equals))),
                )),
            }
        }
        if fixed {
            let rest: Vec<&str> = shape
                .columns
                .iter()
                .map(|c| c.name)
                .filter(|c| !may_change.contains(c))
                .collect();
            if !rest.is_empty() {
                // sql-text: the columns of a declared table
                out.push(trigger("fixed", format!("UPDATE OF {}", list(&rest)), None));
            }
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    /// Whether the tier is one of the input tiers (`pri`, `led`); used in the messages of the
    /// generator.
    pub const fn is_input(&self) -> bool {
        matches!(self.tier, Tier::Primary | Tier::Ledger)
    }
}

/// A table's text search: two FTS5 indexes whose content is the table itself (external content;
/// `content_rowid` is its rowid alias, so a `VACUUM` does not renumber the rows the indexes point
/// to), kept up to date by three triggers on the table:
///
/// * `<table>__fts_substr`: the `trigram` tokenizer; a phrase of 3 or more characters finds every
///   row that contains it anywhere («банк» — «ПриватБанк»);
/// * `<table>__fts_words`: the `unicode61` tokenizer (letters and digits, the apostrophe inside a
///   word, diacritics kept: «й» is not «и») with prefix indexes of 1 and 2 characters; a word of
///   1–2 characters finds the rows that have a word starting with it.
///
/// The bm25 rank is never read, hence `columnsize=0`. The names of all objects of a text search
/// start with `<table>__fts_` (including the shadow tables of FTS5: `<index>_data`, `_idx`,
/// `_config`) or `<table>__trg_fts_` (the triggers).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextSearch {
    pub table: &'static str,
    pub rowid: &'static str,
    pub columns: &'static [&'static str],
}

impl TextSearch {
    /// The substring index (`trigram`).
    pub fn substrings(&self) -> String {
        format!("{}__fts_substr", self.table)
    }

    /// The index of words and their prefixes (`unicode61`).
    pub fn words(&self) -> String {
        format!("{}__fts_words", self.table)
    }

    /// Both indexes.
    pub fn indexes(&self) -> impl Iterator<Item = String> {
        [self.substrings(), self.words()].into_iter()
    }

    /// Whether `name` is an object of a text search (an index, its shadow table or a trigger):
    /// `<table>__fts_…` or `<table>__trg_fts_…` of a table of the rule.
    pub fn is_object(name: &str) -> bool {
        ["__fts_", "__trg_fts_"].iter().any(|marker| {
            name.split_once(marker)
                .is_some_and(|(table, rest)| Table::parse(table).is_some() && !rest.is_empty())
        })
    }

    /// `CREATE VIRTUAL TABLE` for both indexes (their triggers are in [`TextSearch::triggers`]).
    pub fn ddl(&self, if_missing: bool) -> Vec<String> {
        let cols = list(self.columns);
        let missing = if if_missing { "IF NOT EXISTS " } else { "" };
        let common = format!(
            "content={}, content_rowid={}, columnsize=0",
            quote(self.table),
            quote(self.rowid)
        );
        let (sub, words) = (self.substrings(), self.words());
        vec![
            format!(
                "CREATE VIRTUAL TABLE {missing}{sub} USING fts5({cols}, {common}, tokenize='trigram')"
            ),
            // The apostrophe is a letter of a word (`kernel::search`: «об'єкт» is one word). FTS5
            // unquotes the value of `tokenize` as a literal, and each argument inside it is another
            // literal (only `'…'`): `''''` is the apostrophe, doubled again in the outer literal.
            format!(
                "CREATE VIRTUAL TABLE {missing}{words} USING fts5({cols}, {common}, prefix='1 2', \
                 tokenize='unicode61 remove_diacritics 0 tokenchars ''''''''')"
            ),
        ]
    }

    /// The three triggers that keep both indexes in step with the table's rows (FTS5 external
    /// content: an insert, and a `'delete'` of the old values). They are installed together with
    /// the guard triggers when a database is opened ([`Table::triggers`]).
    pub fn triggers(&self) -> Vec<Trigger> {
        let cols = list(self.columns);
        let values = |row: &str| {
            self.columns
                .iter()
                .map(|c| format!("{row}.{c}"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let insert = |ix: &str| {
            format!(
                // sql-text: the generator of the text search triggers: the names and columns of the
                // declaration (`table!`)
                "INSERT INTO {ix}(rowid, {cols}) VALUES (new.{}, {});",
                self.rowid,
                values("new")
            )
        };
        let delete = |ix: &str| {
            format!(
                // sql-text: the generator of the text search triggers: the names and columns of the
                // declaration (`table!`)
                "INSERT INTO {ix}({ix}, rowid, {cols}) VALUES ('delete', old.{}, {});",
                self.rowid,
                values("old")
            )
        };
        let (sub, words) = (self.substrings(), self.words());
        let trigger = |event: &str, body: String| {
            let name = format!("{}__trg_fts_{}", self.table, event.to_ascii_lowercase());
            Trigger {
                sql: format!(
                    // sql-text: the generator of the text search triggers: the names of the
                    // declaration (`table!`), its event and the statements composed above
                    "CREATE TRIGGER {name} AFTER {event} ON {} BEGIN {body} END",
                    self.table
                ),
                name,
            }
        };
        vec![
            trigger("INSERT", format!("{} {}", insert(&sub), insert(&words))),
            trigger("DELETE", format!("{} {}", delete(&sub), delete(&words))),
            trigger(
                "UPDATE",
                format!(
                    "{} {} {} {}",
                    delete(&sub),
                    delete(&words),
                    insert(&sub),
                    insert(&words)
                ),
            ),
        ]
    }
}
