//! «Схема = оголошення» ([`App::declaration_mismatches`]): a database schema is exactly what the
//! declarations (`table!`) generate. Every table has the text of `Table::create_table`, the indexes
//! of its declaration plus the search key indexes (`storage::key_indexes`), and only the guard
//! triggers of its `mutability`. Once the format is frozen (`platform::schema::freeze`), this makes
//! a declaration changed without a migration fail: a database is the release snapshot plus later
//! migrations, never the declarations themselves.

use std::collections::BTreeSet;

use rusqlite::Connection;
use store::schema::{Kind, Snapshot, normalize, table_elements, virtual_tables};
use store::table::Table;

use super::App;
use crate::error::Result;
use crate::platform::storage::{guards, key_indexes};
use crate::platform::write_guard::platform_write;

/// The indexes `snapshot` has on table `t`, as `(name, normalized text)`.
fn held_indexes(snapshot: &Snapshot, t: &Table) -> BTreeSet<(String, String)> {
    snapshot
        .objects()
        .iter()
        .filter(|o| o.kind == Kind::Index && o.table == t.name())
        .map(|o| (o.name.clone(), o.lines.join(" ")))
        .collect()
}

impl App {
    /// The indexes the declarations give table `t`, as `(name, DDL)`: its own and those of the
    /// search keys.
    fn declared_indexes(&self, t: &Table) -> Vec<(String, String)> {
        t.indexes()
            .iter()
            .map(|ix| (t.index(ix.what()), t.create_index(ix, false)))
            .chain(key_indexes::expected_of(self, t.name()))
            .collect()
    }

    /// Makes the indexes of the declared tables exactly the declared ones: drops any other (a
    /// unique or an expression index of a stranger refuses or slows the writes of the program) and
    /// creates a missing one. For a file taken in from outside; a database of the program has them
    /// from its migrations.
    pub(super) fn restore_indexes(&self, conn: &Connection) -> Result<()> {
        let snapshot = Snapshot::of(conn)?;
        for t in &self.declared_tables() {
            if t.is_guard() || !t.has_columns() || snapshot.get(Kind::Table, t.name()).is_none() {
                continue;
            }
            let declared = self.declared_indexes(t);
            let have = held_indexes(&snapshot, t);
            let same = |name: &str, sql: &str| {
                declared
                    .iter()
                    .any(|(n, ddl)| n == name && normalize(ddl) == sql)
            };
            for (name, _) in have.iter().filter(|(n, sql)| !same(n, sql)) {
                tracing::warn!(index = %name, table = t.name(), "індекс бази не оголошено програмою: прибрано");
                platform_write(|| store::drop_index(conn, name))?;
            }
            for (name, ddl) in &declared {
                if !have.contains(&(name.clone(), normalize(ddl))) {
                    platform_write(|| conn.execute_batch(ddl))?;
                }
            }
        }
        Ok(())
    }

    /// Refuses a database taken in from outside whose tables, indexes or triggers are not the
    /// declared ones, after the opening has set what it can ([`App::restore_indexes`], the
    /// guards). A table no declaration names is left alone: the program never touches it.
    pub(super) fn refuse_altered(&self, conn: &Connection) -> Result<()> {
        Self::refuse_for(
            conn,
            &self.mismatches_of_declared(conn, &Snapshot::of(conn)?)?,
        )
    }

    /// [`App::refuse_altered`] of the tables alone, before anything is set on them.
    pub(super) fn refuse_altered_tables(&self, conn: &Connection) -> Result<()> {
        Self::refuse_for(
            conn,
            &self.mismatches_of_tables(conn, &Snapshot::of(conn)?)?,
        )
    }

    fn refuse_for(conn: &Connection, problems: &[String]) -> Result<()> {
        if problems.is_empty() {
            return Ok(());
        }
        tracing::warn!(
            // saturate: an in-memory database has no file, so the journal names none
            base = conn.path().unwrap_or_default(),
            "схема бази, прийнятої з файлу, не така, як оголошено, базу не відкрито:\n{}",
            problems.join("\n")
        );
        Err(store::Error::AlteredSchema.into())
    }

    /// Differences between the database schema and the declarations of this build, one problem per
    /// line; empty if they match. Read-only.
    pub fn declaration_mismatches(&self, conn: &Connection) -> Result<Vec<String>> {
        let declared = self.declared_tables();
        let snapshot = Snapshot::of(conn)?;
        let mut problems = self.mismatches_of_declared(conn, &snapshot)?;
        for o in snapshot.objects().iter().filter(|o| o.kind == Kind::Table) {
            // An index of a text search and its shadow tables (FTS5) belong to their declared
            // table.
            let of_search = store::table::TextSearch::is_object(&o.name)
                && declared.iter().any(|t| {
                    t.text_search().is_some_and(|s| {
                        s.indexes()
                            .any(|ix| o.name == ix || o.name.starts_with(&format!("{ix}_")))
                    })
                });
            if !of_search && !declared.iter().any(|t| t.name() == o.name) {
                problems.push(format!("{}: таблицю не оголошено", o.name));
            }
        }
        Ok(problems)
    }

    /// [`App::declaration_mismatches`] of the declared tables, with their indexes and all triggers.
    fn mismatches_of_declared(
        &self,
        conn: &Connection,
        snapshot: &Snapshot,
    ) -> Result<Vec<String>> {
        let declared = self.declared_tables();
        let mut problems = self.mismatches_of_tables(conn, snapshot)?;
        for t in declared.iter().filter(|t| !t.is_guard() && t.has_columns()) {
            let want: BTreeSet<(String, String)> = self
                .declared_indexes(t)
                .into_iter()
                .map(|(n, ddl)| (n, normalize(&ddl)))
                .collect();
            let have = held_indexes(snapshot, t);
            if want != have {
                problems.push(format!(
                    "{}: індекси не такі, як оголошено\n  у базі:     {have:?}\n  оголошено: {want:?}",
                    t.name()
                ));
            }
        }
        // No trigger off the declarations: the behavior of a write is the code of its writer.
        for m in guards::mismatches(conn, &declared)? {
            problems.push(m.message());
        }
        Ok(problems)
    }

    /// [`App::declaration_mismatches`] of the declared tables alone, with their text search.
    fn mismatches_of_tables(&self, conn: &Connection, snapshot: &Snapshot) -> Result<Vec<String>> {
        let declared = self.declared_tables();
        let virtuals = virtual_tables(conn)?;
        let table = |name: &str| snapshot.get(Kind::Table, name);
        let mut problems = Vec::new();
        for t in &declared {
            if t.is_guard() {
                continue;
            }
            if !t.has_columns() {
                problems.push(format!("{}: оголошення без стовпців", t.name()));
                continue;
            }
            if virtuals.contains_key(t.name()) {
                problems.push(format!("{}: таблиця віртуальна", t.name()));
            }
            let want = table_elements(&t.create_table(false));
            match table(t.name()) {
                None => problems.push(format!("{}: таблиці немає в базі", t.name())),
                Some(o) if o.lines != want => problems.push(format!(
                    "{}: таблиця не така, як оголошено\n  у базі:     {}\n  оголошено: {}",
                    t.name(),
                    o.lines.join(", "),
                    want.join(", ")
                )),
                Some(_) => {}
            }
            // The indexes of the text search (FTS5 virtual tables) are those the declaration makes.
            if let Some(search) = t.text_search() {
                for (name, ddl) in search.indexes().zip(search.ddl(false)) {
                    let want = normalize(&ddl);
                    match virtuals.get(&name) {
                        None => problems.push(format!("{name}: індексу пошуку немає в базі")),
                        Some(held) if *held != want => problems.push(format!(
                            "{name}: індекс пошуку не такий, як оголошено\n  у базі:     {held}\n  оголошено: {want}",
                        )),
                        Some(_) => {}
                    }
                }
                // The tables FTS5 keeps such an index in: as it makes them, with no index on them.
                let made = Snapshot::declared(&[*t])?;
                let kept_in = |name: &str| {
                    search
                        .indexes()
                        .any(|ix| name.strip_prefix(&ix).is_some_and(|r| r.starts_with('_')))
                };
                let of = |s: &Snapshot| -> BTreeSet<(Kind, String, Vec<String>)> {
                    s.objects()
                        .iter()
                        .filter(|o| o.kind != Kind::Trigger && kept_in(&o.table))
                        .map(|o| (o.kind, o.name.clone(), o.lines.clone()))
                        .collect()
                };
                if of(&made) != of(snapshot) || virtuals.keys().any(|v| kept_in(v)) {
                    problems.push(format!(
                        "{}: таблиці індексів пошуку не такі, як їх створює програма",
                        t.name()
                    ));
                }
            }
        }
        Ok(problems)
    }
}
