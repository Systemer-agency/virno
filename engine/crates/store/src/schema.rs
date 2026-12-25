//! The text of a schema, and the schema of a release (the frozen base schema of the epoch and the
//! generated simple migrations).
//!
//! * **The dump** ([`Snapshot::of`], [`Snapshot::text`]): every object of `sqlite_master` by name,
//!   a table as the list of its elements in order (a column with its type, constraints and default;
//!   a table constraint; `WITHOUT ROWID`), an index or a trigger as its normalized text. Comments,
//!   spacing and `IF NOT EXISTS` are not part of the schema.
//! * **The snapshot of a release** ([`Snapshot::parse`]): the dump of a fresh database as the
//!   release of the epoch created it, committed to the repository (`engine/schema/e9.txt`,
//!   `server/src/catalog/catalog.txt`). The base migration of an owner ([`crate::Migration::base`])
//!   creates its tables and indexes **from the snapshot**, not from the current declarations: a
//!   fresh database is the snapshot plus every migration after it, the same path an updated old
//!   database takes, so a later `ALTER TABLE … ADD` meets the same table in both. Until the epoch
//!   is released, the snapshot is regenerated from the declarations ([`Snapshot::declared`]) and a
//!   test keeps the two equal; after the release ([`Freeze`]) it is frozen, and a declaration
//!   changed without a migration makes «схема = оголошення» fail.
//! * **A simple change is generated** ([`changes`]): a new table, a new column at the end of a
//!   table, a new, changed or removed index. The DDL follows from the difference between the schema
//!   before a migration and the declarations of the tables it names, so no SQL is written by hand.
//!   Its text is generated once and kept ([`crate::Migration::generated`], [`generated_text`]),
//!   because a migration replays the past: regenerated from later declarations, it would add a
//!   column that a later data migration renames into. Anything else (a changed column, a new
//!   constraint on an existing table, a removed column or table) is [`NotSimple`] and needs a
//!   migration written by hand that converts the data. Guard triggers are never part of a
//!   migration: the database opening routine sets them from the declarations.

use std::collections::BTreeMap;

use rusqlite::Connection;

use crate::table::Table;

/// The kind of a schema object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Table,
    Index,
    Trigger,
}

impl Kind {
    /// The word for the kind in the dump.
    pub const fn word(self) -> &'static str {
        match self {
            Kind::Table => "table",
            Kind::Index => "index",
            Kind::Trigger => "trigger",
        }
    }

    fn of_word(word: &str) -> Option<Kind> {
        match word {
            "table" => Some(Kind::Table),
            "index" => Some(Kind::Index),
            "trigger" => Some(Kind::Trigger),
            _ => None,
        }
    }
}

/// An object of the schema: a table with its elements, an index or a trigger with its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Object {
    pub kind: Kind,
    pub name: String,
    /// The table that an index or a trigger belongs to; for a table, the table itself.
    pub table: String,
    /// The elements of a table, in order; for an index or a trigger, its single normalized text.
    pub lines: Vec<String>,
}

/// `sql` without its comments (`-- …` to the end of the line, `/* … */`), string literals kept.
fn strip_comments(sql: &str) -> String {
    let mut out = String::new();
    let mut chars = sql.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' | '"' => {
                out.push(c);
                for n in chars.by_ref() {
                    out.push(n);
                    if n == c {
                        break;
                    }
                }
            }
            '-' if chars.peek() == Some(&'-') => {
                for n in chars.by_ref() {
                    if n == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut star = false;
                for n in chars.by_ref() {
                    if star && n == '/' {
                        break;
                    }
                    star = n == '*';
                }
                out.push(' ');
            }
            c => out.push(c),
        }
    }
    out
}

/// The words that `IF NOT EXISTS` follows.
const CREATES: [&str; 6] = [
    "CREATE TABLE ",
    "CREATE INDEX ",
    "CREATE UNIQUE INDEX ",
    "CREATE TRIGGER ",
    "CREATE VIEW ",
    "CREATE VIRTUAL TABLE ",
];

/// One line of normalized text: the spacing collapsed (outside string literals), no space after
/// `(` nor before `)` and `,`, without the `IF NOT EXISTS` of the statement and a final `;`. Only
/// what SQLite takes for a space is spacing: any other space of Unicode is a letter of a name.
pub fn normalize(sql: &str) -> String {
    let sql = strip_comments(sql);
    let mut out = String::new();
    let mut chars = sql.chars().peekable();
    let mut space = false;
    while let Some(c) = chars.next() {
        match c {
            '\'' | '"' => {
                if space && !out.is_empty() && !out.ends_with('(') {
                    out.push(' ');
                }
                space = false;
                out.push(c);
                for n in chars.by_ref() {
                    out.push(n);
                    if n == c {
                        break;
                    }
                }
            }
            c if c.is_ascii_whitespace() => space = true,
            ')' => {
                space = false;
                out.push(c);
            }
            // One space after a comma, none before it.
            ',' => {
                space = true;
                out.push(c);
            }
            c => {
                if space && !out.is_empty() && !out.ends_with('(') {
                    out.push(' ');
                }
                space = false;
                out.push(c);
            }
        }
    }
    let out = out.trim_end_matches([';', ' ']);
    CREATES
        .iter()
        .find_map(|create| {
            let rest = out.strip_prefix(create)?.strip_prefix("IF NOT EXISTS ")?;
            Some(format!("{create}{rest}"))
        })
        .unwrap_or_else(|| out.to_string())
}

/// The virtual tables of the schema, by name, as normalized text. [`Snapshot`] keeps only the
/// elements between the parentheses, which do not tell an ordinary table from a virtual one, nor
/// one module of virtual tables from another.
pub fn virtual_tables(conn: &Connection) -> rusqlite::Result<BTreeMap<String, String>> {
    let mut stmt = conn.prepare(
        "SELECT name, sql FROM sqlite_master
          WHERE type = 'table' AND substr(sql, 1, length(?1)) = ?1",
    )?;
    let rows = stmt.query_map(["CREATE VIRTUAL TABLE "], |r| {
        Ok((r.get::<_, String>(0)?, normalize(&r.get::<_, String>(1)?)))
    })?;
    rows.collect()
}

/// Splits the body of `CREATE TABLE … (…)` into elements at the commas outside parentheses and
/// literals, and normalizes each one. A suffix after the body (`WITHOUT ROWID`) is the last
/// element; a column that reads like a suffix keeps the parentheses, so the two never compare
/// equal.
pub fn table_elements(sql: &str) -> Vec<String> {
    let sql = strip_comments(sql);
    let (Some(open), Some(close)) = (sql.find('('), sql.rfind(')')) else {
        return vec![normalize(&sql)];
    };
    let body = sql.get(open + 1..close).unwrap_or_default();
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut part = String::new();
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' | '"' => {
                part.push(c);
                for n in chars.by_ref() {
                    part.push(n);
                    if n == c {
                        break;
                    }
                }
            }
            '(' => {
                depth += 1;
                part.push(c);
            }
            ')' => {
                depth -= 1;
                part.push(c);
            }
            ',' if depth == 0 => out.push(normalize(&std::mem::take(&mut part))),
            c => part.push(c),
        }
    }
    out.push(normalize(&part));
    for column in out.iter_mut().filter(|e| is_suffix(e)) {
        *column = format!("({column})");
    }
    let suffix = normalize(sql.get(close + 1..).unwrap_or_default());
    if !suffix.is_empty() {
        out.push(suffix);
    }
    out
}

/// Whether an element of a table is its suffix (`WITHOUT ROWID`, `STRICT`).
fn is_suffix(element: &str) -> bool {
    element.starts_with("WITHOUT ROWID") || element.starts_with("STRICT")
}

/// Whether an element of a table is a constraint of the table, not a column.
fn is_constraint(element: &str) -> bool {
    [
        "PRIMARY KEY",
        "UNIQUE",
        "CHECK",
        "FOREIGN KEY",
        "CONSTRAINT",
    ]
    .iter()
    .any(|w| element.starts_with(w))
}

/// The table an index or a trigger is on: the word after ` ON `.
fn table_of(text: &str) -> String {
    text.split(" ON ")
        .nth(1)
        .map(|rest| {
            rest.chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect()
        })
        .unwrap_or_default()
}

/// The schema of a database or of a release: a list of objects sorted by kind and name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshot {
    objects: Vec<Object>,
}

impl Snapshot {
    fn sorted(mut objects: Vec<Object>) -> Snapshot {
        objects.sort_by(|a, b| (a.kind, &a.name).cmp(&(b.kind, &b.name)));
        Snapshot { objects }
    }

    /// Reads the schema `conn` holds. The automatic indexes of `UNIQUE` and `PRIMARY KEY` are
    /// elements of their tables, not separate objects.
    pub fn of(conn: &Connection) -> rusqlite::Result<Snapshot> {
        let mut stmt = conn.prepare(
            "SELECT type, name, tbl_name, sql FROM sqlite_master
              WHERE sql IS NOT NULL AND lower(substr(name, 1, 7)) <> 'sqlite_'",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        let mut objects = Vec::new();
        for row in rows {
            let (kind, name, table, sql) = row?;
            let (kind, lines) = match kind.as_str() {
                "table" => (Kind::Table, table_elements(&sql)),
                "index" => (Kind::Index, vec![normalize(&sql)]),
                _ => (Kind::Trigger, vec![normalize(&sql)]),
            };
            objects.push(Object {
                kind,
                name,
                table,
                lines,
            });
        }
        Ok(Snapshot::sorted(objects))
    }

    /// The schema that the declarations `tables` generate: their tables, indexes and triggers
    /// ([`Table::triggers`]). The DDL runs in an in-memory scratch database and is read back, so
    /// the text is exactly what SQLite stores.
    pub fn declared(tables: &[Table]) -> rusqlite::Result<Snapshot> {
        let conn = crate::profile::scratch()?;
        for t in tables.iter().filter(|t| t.has_columns()) {
            for sql in t.ddl() {
                conn.execute_batch(&sql)?;
            }
        }
        for t in tables.iter().filter(|t| t.has_columns()) {
            for trigger in t.triggers() {
                conn.execute_batch(&trigger.sql)?;
            }
        }
        Snapshot::of(&conn)
    }

    /// Reads a dump back ([`Snapshot::text`]). Comment lines (`#`) and blank lines are skipped.
    pub fn parse(text: &str) -> Snapshot {
        let mut objects: Vec<Object> = Vec::new();
        let mut in_table = false;
        for line in text.lines() {
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(element) = line.strip_prefix("  ") {
                if in_table && let Some(t) = objects.last_mut() {
                    t.lines.push(element.to_string());
                }
            } else if let Some(name) = line.strip_prefix("table ") {
                in_table = true;
                objects.push(Object {
                    kind: Kind::Table,
                    name: name.to_string(),
                    table: name.to_string(),
                    lines: Vec::new(),
                });
            } else if let Some((head, text)) = line.split_once(": ")
                && let Some((word, name)) = head.split_once(' ')
                && let Some(kind) = Kind::of_word(word)
            {
                in_table = false;
                objects.push(Object {
                    kind,
                    name: name.to_string(),
                    table: table_of(text),
                    lines: vec![text.to_string()],
                });
            }
        }
        Snapshot::sorted(objects)
    }

    /// The text of the schema: an object per block, the elements of a table indented.
    pub fn text(&self) -> String {
        let mut out = String::new();
        for o in &self.objects {
            match o.kind {
                Kind::Table => {
                    out.push_str(&format!("table {}\n", o.name));
                    for l in &o.lines {
                        out.push_str(&format!("  {l}\n"));
                    }
                }
                Kind::Index | Kind::Trigger => {
                    for l in &o.lines {
                        out.push_str(&format!("{} {}: {l}\n", o.kind.word(), o.name));
                    }
                }
            }
        }
        out
    }

    /// Every object, sorted by kind and name.
    pub fn objects(&self) -> &[Object] {
        &self.objects
    }

    /// The object `name` of the kind `kind`.
    pub fn get(&self, kind: Kind, name: &str) -> Option<&Object> {
        self.objects
            .iter()
            .find(|o| o.kind == kind && o.name == name)
    }

    /// The snapshot without its triggers (they are set by the frame of the opening, never by a
    /// migration).
    pub fn without_triggers(&self) -> Snapshot {
        Snapshot {
            objects: self
                .objects
                .iter()
                .filter(|o| o.kind != Kind::Trigger)
                .cloned()
                .collect(),
        }
    }

    /// Only the objects of the tables in `names`.
    pub fn of_tables(&self, names: &[&str]) -> Snapshot {
        Snapshot {
            objects: self
                .objects
                .iter()
                .filter(|o| names.contains(&o.table.as_str()))
                .cloned()
                .collect(),
        }
    }

    /// The tables `names` only, without the indexes and the triggers.
    pub fn tables_named(&self, names: &[&str]) -> Snapshot {
        Snapshot {
            objects: self
                .objects
                .iter()
                .filter(|o| o.kind == Kind::Table && names.contains(&o.name.as_str()))
                .cloned()
                .collect(),
        }
    }

    /// The DDL of the table `name` as the snapshot holds it: `CREATE TABLE`, then each of its
    /// indexes. `None` if the snapshot has no such table.
    pub fn ddl_of(&self, name: &str) -> Option<Vec<String>> {
        let table = self.get(Kind::Table, name)?;
        let (suffix, body): (Vec<&String>, Vec<&String>) =
            table.lines.iter().partition(|l| is_suffix(l));
        let body: Vec<&str> = body.iter().map(|l| l.as_str()).collect();
        let suffix: Vec<&str> = suffix.iter().map(|l| l.as_str()).collect();
        let mut out = vec![format!(
            "CREATE TABLE {name} ({}){}",
            body.join(", "),
            if suffix.is_empty() {
                String::new()
            } else {
                format!(" {}", suffix.join(" "))
            }
        )];
        out.extend(
            self.objects
                .iter()
                .filter(|o| o.kind == Kind::Index && o.table == name)
                .flat_map(|o| o.lines.iter().cloned()),
        );
        Some(out)
    }

    /// The difference to `new`, object by object. An object that is in only one of the two is
    /// listed as `+ <kind> <name>` or `- <kind> <name>`. For a table in both, the list has
    /// `~ table <name>`, the elements only in the old one (`  - …`) and only in the new one
    /// (`  + …`), and `  order` if the common elements changed their order. An index or a trigger
    /// with a different text is shown as `-` and `+` of its line. An empty result means the schema
    /// is the same.
    pub fn difference(&self, new: &Snapshot) -> String {
        // The objects are sorted by the word for the kind, then by name: this is the order of the
        // change lists between epochs (`e7-to-e8.txt`, `e8-to-e9.txt`).
        let map = |s: &Snapshot| -> BTreeMap<(&'static str, String), (Kind, Vec<String>)> {
            s.objects
                .iter()
                .map(|o| ((o.kind.word(), o.name.clone()), (o.kind, o.lines.clone())))
                .collect()
        };
        let old = map(self);
        let new = map(new);
        let mut out = String::new();
        let mut keys: Vec<&(&'static str, String)> = old.keys().chain(new.keys()).collect();
        keys.sort();
        keys.dedup();
        for key in keys {
            let (kind_word, name) = key;
            let kind = &old
                .get(key)
                .or(new.get(key))
                .map_or(Kind::Table, |(k, _)| *k);
            let (old_lines, new_lines) = (old.get(key).map(|v| &v.1), new.get(key).map(|v| &v.1));
            match (old_lines, new_lines) {
                (Some(_), None) => out.push_str(&format!("- {kind_word} {name}\n")),
                (None, Some(lines)) => {
                    out.push_str(&format!("+ {kind_word} {name}\n"));
                    if *kind != Kind::Table {
                        for l in lines {
                            out.push_str(&format!("  {l}\n"));
                        }
                    }
                }
                (Some(a), Some(b)) if a != b => {
                    out.push_str(&format!("~ {kind_word} {name}\n"));
                    if *kind == Kind::Table {
                        for l in a.iter().filter(|l| !b.contains(l)) {
                            out.push_str(&format!("  - {l}\n"));
                        }
                        for l in b.iter().filter(|l| !a.contains(l)) {
                            out.push_str(&format!("  + {l}\n"));
                        }
                        let common_a: Vec<&String> = a.iter().filter(|l| b.contains(l)).collect();
                        let common_b: Vec<&String> = b.iter().filter(|l| a.contains(l)).collect();
                        if common_a != common_b {
                            out.push_str("  order\n");
                        }
                    } else {
                        for l in a {
                            out.push_str(&format!("  - {l}\n"));
                        }
                        for l in b {
                            out.push_str(&format!("  + {l}\n"));
                        }
                    }
                }
                _ => {}
            }
        }
        out
    }
}

/// The release that froze the format of an epoch: from then on the snapshots of the epoch do not
/// change, and every schema change is a migration. Stored as one line in the epoch's freeze file
/// (`engine/schema/e<N>.freeze`):
/// `<tag> <SHA-256 of the snapshot of the bases> <SHA-256 of the first schema of the catalog>`,
/// with hex hashes of the texts as committed. If there is no line, the epoch is not frozen yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Freeze<'a> {
    /// The release tag (`v0.23.0`): databases are upgraded from this release and the ones after it.
    pub tag: &'a str,
    /// SHA-256 of the database snapshot (`e<N>.txt`).
    pub bases: &'a str,
    /// The SHA-256 of the first schema of the catalog (`catalog.txt`).
    pub catalog: &'a str,
}

impl<'a> Freeze<'a> {
    /// Parses the freeze recorded in the file `text`: the first line that is neither blank nor a
    /// comment (`#`), or `None` if there is no such line. A line that is not a tag and two hashes,
    /// or a second line, is an error.
    pub fn parse(text: &'a str) -> Result<Option<Freeze<'a>>, String> {
        let mut lines = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'));
        let Some(line) = lines.next() else {
            return Ok(None);
        };
        if let Some(extra) = lines.next() {
            return Err(format!("заморожування — один рядок, а є ще «{extra}»"));
        }
        let hash = |h: &str| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit());
        match line.split_whitespace().collect::<Vec<_>>()[..] {
            [tag, bases, catalog] if hash(bases) && hash(catalog) => Ok(Some(Freeze {
                tag,
                bases,
                catalog,
            })),
            _ => Err(format!(
                "рядок заморожування «{line}» — не «<тег> <SHA-256 знімка баз> <SHA-256 знімка \
                 каталогу>»"
            )),
        }
    }
}

/// A difference between the declarations and the schema before a migration that is not a simple
/// change: it needs a hand-written migration that converts the data.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{table}: {reason} — це не проста зміна, потрібна міграція, написана вручну")]
pub struct NotSimple {
    pub table: String,
    pub reason: String,
}

/// The simple DDL that brings the tables `tables` of the schema `before` up to their declarations:
/// a missing table with its indexes; columns added at the end of a table
/// (`ALTER TABLE … ADD COLUMN`); a new, changed (dropped and created again) or removed index. An
/// empty result means the tables already match their declarations. Any other difference is
/// [`NotSimple`].
pub fn changes(before: &Snapshot, tables: &[Table]) -> Result<Vec<String>, NotSimple> {
    let mut out = Vec::new();
    for t in tables.iter().filter(|t| t.has_columns()) {
        let name = t.name();
        let not_simple = |reason: String| NotSimple {
            table: name.to_string(),
            reason,
        };
        let Some(old) = before.get(Kind::Table, name) else {
            out.extend(t.ddl());
            continue;
        };
        let new = table_elements(&t.create_table(false));
        let split = |lines: &[String]| -> (Vec<String>, Vec<String>) {
            lines
                .iter()
                .cloned()
                .partition(|l| !is_constraint(l) && !is_suffix(l))
        };
        let (old_columns, old_rest) = split(&old.lines);
        let (new_columns, new_rest) = split(&new);
        if old_rest != new_rest {
            return Err(not_simple(format!(
                "змінено обмеження таблиці ({} → {})",
                old_rest.join(", "),
                new_rest.join(", ")
            )));
        }
        if new_columns.len() < old_columns.len()
            || new_columns.get(..old_columns.len()) != Some(&old_columns[..])
        {
            return Err(not_simple(format!(
                "стовпці змінено, вилучено чи переставлено ({} → {}); новий стовпець — лише в кінці",
                old_columns.join(", "),
                new_columns.join(", ")
            )));
        }
        for column in new_columns.iter().skip(old_columns.len()) {
            let upper = column.to_uppercase();
            if upper.contains("PRIMARY KEY") || upper.contains(" UNIQUE") {
                return Err(not_simple(format!(
                    "новий стовпець «{column}» з ключем чи UNIQUE (ключ — окремим індексом)"
                )));
            }
            if upper.contains("NOT NULL") && !upper.contains("DEFAULT") {
                return Err(not_simple(format!(
                    // sql-text: not SQL — the message of a change that is not simple names the column of the snapshot
                    "новий стовпець «{column}» NOT NULL без типового значення"
                )));
            }
            if upper.contains("DEFAULT (") {
                return Err(not_simple(format!(
                    "новий стовпець «{column}» з типовим значенням-виразом"
                )));
            }
            out.push(format!("ALTER TABLE {name} ADD COLUMN {column}"));
        }
        let held: Vec<&Object> = before
            .objects
            .iter()
            .filter(|o| o.kind == Kind::Index && o.table == name)
            .collect();
        let declared: Vec<(String, String)> = t
            .indexes()
            .iter()
            .map(|ix| (t.index(ix.what()), t.create_index(ix, false)))
            .collect();
        for o in &held {
            if !declared.iter().any(|(n, _)| *n == o.name) {
                out.push(format!("DROP INDEX {}", o.name));
            }
        }
        for (ix, sql) in &declared {
            match held.iter().find(|o| o.name == *ix) {
                None => out.push(sql.clone()),
                Some(o) if o.lines.first().map(String::as_str) != Some(normalize(sql).as_str()) => {
                    out.push(format!("DROP INDEX {ix}"));
                    out.push(sql.clone());
                }
                Some(_) => {}
            }
        }
    }
    Ok(out)
}

/// The header line of one generated migration's text in its file.
fn header(id: &str) -> String {
    format!("-- migration {id}")
}

/// The text of the generated migration `id` in `file` (the statements under `-- migration <id>`
/// up to the next header), `None` when it was not generated yet.
pub fn generated_text(file: &str, id: &str) -> Option<String> {
    let head = header(id);
    let mut lines = file.lines();
    lines.by_ref().find(|l| l.trim_end() == head)?;
    let body: Vec<&str> = lines
        .take_while(|l| !l.starts_with("-- migration "))
        .collect();
    Some(body.join("\n").trim().to_string())
}

/// The block of a generated migration as it is appended to its file.
pub fn generated_block(id: &str, statements: &[String]) -> String {
    let mut out = format!("{}\n", header(id));
    for s in statements {
        out.push_str(&format!("{s};\n"));
    }
    out
}

/// A generated migration whose text is not in its file yet, with the text generated now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Missing {
    pub id: &'static str,
    /// The file that holds its text, relative to `ce/`.
    pub path: &'static str,
    /// The block to append to the file ([`generated_block`]).
    pub block: String,
}

/// Why the texts of the generated migrations could not be generated.
#[derive(Debug, thiserror::Error)]
pub enum GenerateError {
    #[error("міграція {id}: {source}")]
    Sqlite {
        id: &'static str,
        #[source]
        source: rusqlite::Error,
    },
    #[error("міграція {id}: {source}")]
    NotSimple {
        id: &'static str,
        #[source]
        source: NotSimple,
    },
}

/// The generated migrations among `migrations` (given in the order they are applied) whose text is
/// not in their file. Each is generated from the schema that the preceding migrations build in an
/// in-memory scratch database (the base schema of the snapshot, the stored texts, and any missing
/// earlier text, generated first). The schema test appends them to their files (`SCHEMA_UPDATE=1`)
/// or names them.
pub fn missing_generated(migrations: &[crate::Migration]) -> Result<Vec<Missing>, GenerateError> {
    let mut out = Vec::new();
    let sqlite = |id: &'static str| move |source| GenerateError::Sqlite { id, source };
    let conn = crate::profile::scratch().map_err(sqlite("—"))?;
    for m in migrations {
        let id = m.id;
        match m.ddl {
            crate::Ddl::Generated { file, path } if generated_text(file, id).is_none() => {
                let before = Snapshot::of(&conn).map_err(sqlite(id))?;
                let tables = m.touches.schema().unwrap_or(&[]);
                let statements = changes(&before, tables)
                    .map_err(|source| GenerateError::NotSimple { id, source })?;
                for s in &statements {
                    conn.execute_batch(s).map_err(sqlite(id))?;
                }
                out.push(Missing {
                    id,
                    path,
                    block: generated_block(id, &statements),
                });
            }
            crate::Ddl::Sql | crate::Ddl::Snapshot { .. } | crate::Ddl::Generated { .. } => {
                conn.execute_batch(&m.sql_text()).map_err(sqlite(id))?
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
