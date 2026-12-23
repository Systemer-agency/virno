//! Writing, rebuilding and checking a projection (`DerivedKind::Projection`). Every object of its
//! source is projected by its pure function, the same one the writer of the object runs when it
//! writes the object ([`write_object`], which rewrites the rows of the object in the transaction of
//! its body).

use std::collections::BTreeSet;

use rusqlite::types::Value as SqlValue;

use super::Table;
use super::tiers::{DerivedKind, Projection};
use crate::app::App;
use crate::catalog::CatalogItem;
use crate::ctx::{ReadCtx, WriteCtx};
use crate::document::Document;
use crate::error::Result;
use crate::platform::write_guard::platform_write;

/// The objects a projection derives its rows from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The stored documents (`pri_core_documents`).
    Documents,
    /// The catalog cards (`pri_core_catalog_items`).
    CatalogItems,
}

/// One object of a [`Source`].
#[derive(Debug, Clone, Copy)]
pub enum Object<'a> {
    /// A stored document.
    Document(&'a Document),
    /// A card of a catalog.
    Card(&'a CatalogItem),
}

impl Object<'_> {
    fn source(&self) -> Source {
        match self {
            Object::Document(_) => Source::Documents,
            Object::Card(_) => Source::CatalogItems,
        }
    }

    fn id(&self) -> kernel::Id {
        match self {
            Object::Document(d) => d.id,
            Object::Card(c) => c.id,
        }
    }
}

/// Calls `f` for every object of `source`, one at a time.
fn each_object(
    conn: &rusqlite::Connection,
    source: Source,
    mut f: impl FnMut(Object<'_>) -> Result<()>,
) -> Result<()> {
    match source {
        Source::Documents => {
            let mut stmt = conn.prepare(&format!(
                "SELECT {} FROM pri_core_documents ORDER BY rowid",
                crate::platform::document::DOC_COLS
            ))?;
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                f(Object::Document(&crate::platform::document::row_to_doc(r)?))?;
            }
        }
        Source::CatalogItems => {
            let mut stmt = conn.prepare(&format!(
                "SELECT {} FROM pri_core_catalog_items ORDER BY rowid",
                crate::platform::catalog::ITEM_COLS
            ))?;
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                f(Object::Card(&crate::platform::catalog::row_to_item(r)?))?;
            }
        }
    }
    Ok(())
}

/// A value as text, for the comparison of the stored rows with the projection.
fn text(v: &SqlValue) -> String {
    match v {
        SqlValue::Null => String::new(),
        SqlValue::Integer(n) => n.to_string(),
        SqlValue::Real(x) => x.to_string(),
        SqlValue::Text(s) => s.clone(),
        SqlValue::Blob(_) => "<blob>".into(),
    }
}

/// The table of a projection: its first (and only) table.
fn table_of(tables: &[Table]) -> Option<Table> {
    tables.first().copied()
}

/// The columns of `t` that a projection writes, in order: every declared column except a rowid
/// alias, which is neither projected nor compared (`Integer [pk]`: the table numbers its rows
/// itself, and the text search indexes refer to these numbers, `store::table::TextSearch`).
fn projected_columns(t: &Table) -> String {
    t.columns()
        .iter()
        .filter(|c| !c.is_rowid_alias())
        .map(|c| crate::platform::sql::col(c.name()))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Rewrites the rows of `object` in the table `t` of the projection `p` (the write is prepared
/// inside the flag and never cached: `cached-writes`).
fn write_rows(
    conn: &rusqlite::Connection,
    app: &App,
    t: Table,
    p: &dyn Projection,
    object: Object<'_>,
) -> Result<()> {
    let rows = p.project(app, object)?;
    let name = crate::platform::sql::table(t.name());
    let object_column = crate::platform::sql::col(p.object_column());
    let delete = format!("DELETE FROM {name} WHERE {object_column} = ?1");
    platform_write(|| -> rusqlite::Result<()> {
        conn.execute(&delete, [object.id()])?;
        if let Some(first) = rows.first() {
            let marks = vec!["?"; first.len()].join(", ");
            let columns = projected_columns(&t);
            let mut insert = conn.prepare(&format!(
                // sql-text: the name and columns from the declaration of the projected table
                // (`table!`)
                "INSERT INTO {name}({columns}) VALUES ({marks})"
            ))?;
            for row in &rows {
                insert.execute(rusqlite::params_from_iter(row.iter()))?;
            }
        }
        Ok(())
    })?;
    Ok(())
}

/// Rewrites the rows of every projection of `app` whose source is that of `object`. The writer of
/// the object calls it in the transaction of the body it wrote (a document, a card). This is the
/// only write of projections, so no other place writes one.
pub(crate) fn write_object(
    conn: &rusqlite::Connection,
    app: &App,
    object: Object<'_>,
) -> Result<()> {
    for d in app.derived() {
        if let DerivedKind::Projection(p) = d.derived.kind
            && p.source() == object.source()
            && let Some(t) = table_of(d.derived.tables)
        {
            write_rows(conn, app, t, p, object)?;
        }
    }
    Ok(())
}

/// Every row of every object in the source of `p`, as text.
fn projected(
    conn: &rusqlite::Connection,
    app: &App,
    p: &dyn Projection,
) -> Result<BTreeSet<Vec<String>>> {
    let mut out = BTreeSet::new();
    each_object(conn, p.source(), |o| {
        out.extend(
            p.project(app, o)?
                .iter()
                .map(|row| row.iter().map(text).collect::<Vec<_>>()),
        );
        Ok(())
    })?;
    Ok(out)
}

/// The rows of the table `t`, every value as text.
fn stored(conn: &rusqlite::Connection, t: &Table) -> Result<BTreeSet<Vec<String>>> {
    let mut stmt = conn.prepare(&format!(
        // sql-text: the columns and name from the declaration of the projected table (`table!`)
        "SELECT {} FROM {}",
        projected_columns(t),
        crate::platform::sql::table(t.name())
    ))?;
    let width = stmt.column_count();
    let mut rows = stmt.query([])?;
    let mut out = BTreeSet::new();
    while let Some(r) = rows.next()? {
        let mut row = Vec::with_capacity(width);
        for i in 0..width {
            let v: SqlValue = r.get(i)?;
            row.push(text(&v));
        }
        out.insert(row);
    }
    Ok(out)
}

/// Writes the projection of every object into the table of `tables`, which the caller has emptied.
pub(super) fn rebuild(ctx: &mut WriteCtx<'_>, tables: &[Table], p: &dyn Projection) -> Result<()> {
    let Some(t) = table_of(tables) else {
        return Ok(());
    };
    let (app, conn) = (ctx.app(), ctx.conn());
    each_object(conn, p.source(), |o| write_rows(conn, app, t, p, o))
}

/// Describes how the table of `tables` differs from the projection of every object.
pub(super) fn check(
    ctx: &ReadCtx<'_>,
    tables: &[Table],
    p: &dyn Projection,
) -> Result<Vec<String>> {
    let Some(t) = table_of(tables) else {
        return Ok(Vec::new());
    };
    let conn = ctx.conn();
    let (want, have) = (projected(conn, ctx.app(), p)?, stored(conn, &t)?);
    let mut out: Vec<String> = have
        .difference(&want)
        .map(|r| {
            format!(
                "{}: збережений рядок, якого немає в проєкції: {r:?}",
                t.name()
            )
        })
        .chain(want.difference(&have).map(|r| {
            format!(
                "{}: рядок проєкції, якого немає серед збережених: {r:?}",
                t.name()
            )
        }))
        .collect();
    out.truncate(20);
    Ok(out)
}
