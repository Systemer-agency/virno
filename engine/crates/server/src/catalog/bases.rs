//! The catalog table `pri_server_bases` ↔ [`Registry`]. It is read in full (a data directory has
//! tens of databases at most) and written as the difference between two snapshots inside one
//! transaction (`super::Catalog::update_registry`).

use engine::Error;
use rusqlite::{Connection, params};

use crate::registry::{BaseEntry, Registry, name_key};

const COLUMNS: &str = "id, name, location, template, template_year, created_at, last_opened_at, \
                       app_version_created, schema_version, seeding";

/// All databases, in registration order.
pub fn load(conn: &Connection) -> Result<Registry, Error> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {COLUMNS} FROM pri_server_bases ORDER BY seq"
    ))?;
    let rows = stmt.query_map([], row)?;
    let mut registry = Registry::default();
    for r in rows {
        registry.bases.push(entry_of(r?)?);
    }
    Ok(registry)
}

/// Database `id`, one row looked up by its primary key (a call does not read the whole registry to
/// find its database). `None` if there is no such database.
pub fn load_one(conn: &Connection, id: &str) -> Result<Option<BaseEntry>, Error> {
    let found = rusqlite::OptionalExtension::optional(
        conn.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM pri_server_bases WHERE id = ?1"
        ))?
        .query_row([id], row),
    )?;
    found.map(entry_of).transpose()
}

/// Sets `last_opened_at` of database `id`: one row, nothing else is read or written.
pub fn touch_opened(conn: &Connection, id: &str, at: &str) -> Result<(), Error> {
    conn.execute(
        "UPDATE pri_server_bases SET last_opened_at = ?2 WHERE id = ?1",
        params![id, at],
    )?;
    Ok(())
}

type Row = (BaseEntry, Option<String>);

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Row> {
    Ok((
        BaseEntry {
            id: r.get(0)?,
            name: r.get(1)?,
            file: r.get(2)?,
            template: r.get(3)?,
            template_year: r.get(4)?,
            created_at: r.get(5)?,
            last_opened_at: r.get(6)?,
            app_version_created: r.get(7)?,
            schema_version: r.get(8)?,
            seeding: None,
        },
        r.get::<_, Option<String>>(9)?,
    ))
}

fn entry_of((mut entry, seeding): Row) -> Result<BaseEntry, Error> {
    entry.seeding = match seeding {
        Some(text) => Some(serde_json::from_str(&text).map_err(|e| {
            Error::internal(format!(
                "каталог: стан початкового заповнення бази «{}» не прочитано: {e}",
                entry.id
            ))
        })?),
        None => None,
    };
    Ok(entry)
}

/// Writes the differences between `before` (as loaded in this transaction) and `after`: removed
/// databases are deleted, new ones inserted (after the others) and changed ones updated.
pub fn save_changes(conn: &Connection, before: &Registry, after: &Registry) -> Result<(), Error> {
    for gone in before.bases.iter().filter(|b| after.get(&b.id).is_none()) {
        conn.execute("DELETE FROM pri_server_bases WHERE id = ?1", [&gone.id])?;
    }
    for entry in &after.bases {
        match before.get(&entry.id) {
            Some(old) if old == entry => {}
            Some(_) => update(conn, entry)?,
            None => insert(conn, entry)?,
        }
    }
    Ok(())
}

fn seeding_text(entry: &BaseEntry) -> Result<Option<String>, Error> {
    entry
        .seeding
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(|e| {
            Error::internal(format!(
                "каталог: стан початкового заповнення не записано: {e}"
            ))
        })
}

fn insert(conn: &Connection, e: &BaseEntry) -> Result<(), Error> {
    conn.execute(
        &format!(
            "INSERT INTO pri_server_bases({COLUMNS}, name_key) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"
        ),
        params![
            e.id,
            e.name,
            e.file,
            e.template,
            e.template_year,
            e.created_at,
            e.last_opened_at,
            e.app_version_created,
            e.schema_version,
            seeding_text(e)?,
            name_key(&e.name),
        ],
    )
    .map_err(|err| refused(err, e))?;
    Ok(())
}

fn update(conn: &Connection, e: &BaseEntry) -> Result<(), Error> {
    conn.execute(
        "UPDATE pri_server_bases SET name = ?2, location = ?3, template = ?4, template_year = ?5,
                created_at = ?6, last_opened_at = ?7, app_version_created = ?8,
                schema_version = ?9, seeding = ?10, name_key = ?11
         WHERE id = ?1",
        params![
            e.id,
            e.name,
            e.file,
            e.template,
            e.template_year,
            e.created_at,
            e.last_opened_at,
            e.app_version_created,
            e.schema_version,
            seeding_text(e)?,
            name_key(&e.name),
        ],
    )
    .map_err(|err| refused(err, e))?;
    Ok(())
}

/// A name another database already has is a user error (the use cases check it first, under the
/// same lock; the constraint is the guarantee).
fn refused(err: rusqlite::Error, e: &BaseEntry) -> Error {
    if err.sqlite_error_code() == Some(rusqlite::ErrorCode::ConstraintViolation)
        && err.to_string().contains("name_key")
    {
        return Error::field(
            "name",
            format!(
                "База з назвою «{}» уже є. Оберіть іншу назву",
                e.name.trim()
            ),
        );
    }
    err.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::Layout;

    fn entry(id: &str, name: &str) -> BaseEntry {
        BaseEntry {
            id: id.into(),
            name: name.into(),
            file: Layout::base_file_relative(id),
            template: "empty".into(),
            template_year: Some(2025),
            created_at: "2026-11-22T10:00:00Z".into(),
            last_opened_at: None,
            app_version_created: "0.1.0".into(),
            schema_version: Some("engine_001".into()),
            seeding: None,
        }
    }

    fn conn() -> Connection {
        let mut c = store::open_in_memory().unwrap();
        super::super::schema::migrate(&mut c).unwrap();
        c
    }

    #[test]
    fn the_registry_round_trips_through_the_table() {
        let c = conn();
        let empty = load(&c).unwrap();
        let mut r = empty.clone();
        r.bases.push(entry("b-0002", "Друга"));
        r.bases.push(entry("a-0001", "Перша"));
        save_changes(&c, &empty, &r).unwrap();
        assert_eq!(load(&c).unwrap(), r, "the order of registration is kept");
        let mut changed = r.clone();
        changed.get_mut("a-0001").unwrap().name = "Перша (нова)".into();
        changed.get_mut("a-0001").unwrap().seeding = Some(crate::templates::Seeding {
            volume: "SMOKE".into(),
            from: "2025-01-01".into(),
            through: "2025-03-31".into(),
            cursor: "2025-02-28".into(),
            complete: false,
            months: 3,
            months_done: 2,
            month_end: false,
            image: false,
            requested: None,
        });
        changed.remove("b-0002");
        save_changes(&c, &r, &changed).unwrap();
        assert_eq!(load(&c).unwrap(), changed);
    }

    #[test]
    fn two_bases_never_share_a_name() {
        let c = conn();
        let empty = load(&c).unwrap();
        let mut r = empty.clone();
        r.bases.push(entry("a-0001", "Моя ТОВ"));
        r.bases.push(entry("b-0002", "  моя   тов "));
        let err = save_changes(&c, &empty, &r).unwrap_err();
        assert!(err.to_string().contains("уже є"), "{err}");
    }
}
