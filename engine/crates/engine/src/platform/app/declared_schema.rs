//! «Схема = оголошення» ([`App::declaration_mismatches`]): a database schema is exactly what the
//! declarations (`table!`) generate. Every table has the text of `Table::create_table`, the indexes
//! of its declaration plus the search key indexes (`storage::key_indexes`), and only the guard
//! triggers of its `mutability`. Once the format is frozen (`platform::schema::freeze`), this makes
//! a declaration changed without a migration fail: a database is the release snapshot plus later
//! migrations, never the declarations themselves.

use std::collections::BTreeSet;

use rusqlite::Connection;
use store::schema::{Kind, Snapshot, normalize, table_elements};

use super::App;
use crate::error::Result;
use crate::platform::storage::{guards, key_indexes};

impl App {
    /// Differences between the database schema and the declarations of this build, one problem per
    /// line; empty if they match. Read-only.
    pub fn declaration_mismatches(&self, conn: &Connection) -> Result<Vec<String>> {
        let declared = self.declared_tables();
        let snapshot = Snapshot::of(conn)?;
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
            let mut want: BTreeSet<(String, String)> = t
                .indexes()
                .iter()
                .map(|ix| (t.index(ix.what()), normalize(&t.create_index(ix, false))))
                .collect();
            want.extend(
                key_indexes::expected_of(self, t.name())
                    .into_iter()
                    .map(|(n, ddl)| (n, normalize(&ddl))),
            );
            let have: BTreeSet<(String, String)> = snapshot
                .objects()
                .iter()
                .filter(|o| o.kind == Kind::Index && o.table == t.name())
                .map(|o| (o.name.clone(), o.lines.join(" ")))
                .collect();
            if want != have {
                problems.push(format!(
                    "{}: індекси не такі, як оголошено\n  у базі:     {have:?}\n  оголошено: {want:?}",
                    t.name()
                ));
            }
            // The indexes of the text search (FTS5 virtual tables) are those the declaration makes.
            if let Some(search) = t.text_search() {
                for (name, ddl) in search.indexes().zip(search.ddl(false)) {
                    let want = table_elements(&ddl);
                    match table(&name) {
                        None => problems.push(format!("{name}: індексу пошуку немає в базі")),
                        Some(o) if o.lines != want => problems.push(format!(
                            "{name}: індекс пошуку не такий, як оголошено\n  у базі:     {}\n  оголошено: {}",
                            o.lines.join(", "),
                            want.join(", ")
                        )),
                        Some(_) => {}
                    }
                }
            }
        }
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
        // No trigger off the declarations: the behavior of a write is the code of its writer.
        for m in guards::mismatches(conn, &declared)? {
            problems.push(m.message());
        }
        Ok(problems)
    }
}
