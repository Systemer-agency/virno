//! Builds the catalog from the database files. A catalog without databases next to
//! `bases/<id>/oblik.db` (a data directory that lost everything but its database files, or a broken
//! `bases.json` set aside) gets every database back under its own name and template, as the
//! database reports them ([`super::inspect`]). The directory of a database is its id; a database
//! that reports another id (a directory copied by hand) gets the id of its directory and a new
//! generation when the server first opens it (`crate::directory`, the identity of a database). The
//! files may be copies put there, so two things are written into them here: their triggers and views
//! are dropped ([`super::drop_foreign_code`]; a file where that fails is not added), and their open
//! sessions end ([`super::end_sessions_of_copy`]), whose tokens belong to the server that was
//! lost.

use engine::Error;

use super::Catalog;
use super::journal::{Action, Event, Via};
use crate::paths::Layout;
use crate::registry::{BaseEntry, now_rfc3339};

/// A database file found under `bases/`.
struct Found {
    id: String,
    inspected: super::Inspected,
    created_at: String,
}

/// The databases under `bases/`, by id. A file that is not a database of this program is logged and
/// left alone. A directory that cannot be listed is an error: a catalog built from only some of the
/// databases would hide the others.
fn scan(layout: &Layout) -> Result<Vec<Found>, Error> {
    let dir = match std::fs::read_dir(layout.bases_dir()) {
        Ok(dir) => dir,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(Error::internal(format!("тека bases/ не прочитана: {e}"))),
    };
    let entries = dir
        .collect::<std::io::Result<Vec<_>>>()
        .map_err(|e| Error::internal(format!("тека bases/ не прочитана: {e}")))?;
    let mut ids: Vec<String> = entries
        .iter()
        .filter(|e| e.path().join("oblik.db").is_file())
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .filter(|id| crate::slug::is_valid_id(id))
        .collect();
    ids.sort();
    let mut found = Vec::new();
    for id in ids {
        let file = layout.base_file(&id);
        let inspected = match super::inspect(&file) {
            Ok(Some(i)) => i,
            Ok(None) => {
                tracing::warn!(base = %id, "файл у теці bases/ — не база chekchek: не додано");
                continue;
            }
            Err(e) => {
                tracing::warn!(base = %id, "базу не прочитано, не додано: {e}");
                continue;
            }
        };
        let created_at = match std::fs::metadata(&file).and_then(|m| m.modified()) {
            Ok(t) => chrono::DateTime::<chrono::Utc>::from(t)
                .format("%Y-%m-%dT%H:%M:%SZ")
                .to_string(),
            Err(_) => now_rfc3339(),
        };
        found.push(Found {
            id,
            inspected,
            created_at,
        });
    }
    Ok(found)
}

/// Builds the catalog from the database files if it has no database; returns a log message if it
/// did.
pub fn from_files(catalog: &Catalog, layout: &Layout) -> Result<Option<String>, Error> {
    if !catalog.registry()?.bases.is_empty() {
        return Ok(None);
    }
    let found = scan(layout)?;
    if found.is_empty() {
        return Ok(None);
    }
    let added = catalog.write(|conn| {
        let before = super::bases::load(conn)?;
        // Another process of the directory did it meanwhile.
        if !before.bases.is_empty() {
            return Ok(Vec::new());
        }
        let mut after = before.clone();
        for f in found {
            // Under the lock of the catalog: no process serves the database yet.
            let cleaned = with_file(&layout.base_file(&f.id), |conn| {
                super::drop_foreign_code(conn)?;
                if let Err(e) = super::end_sessions_of_copy(conn) {
                    tracing::warn!(base = %f.id, "сеанси бази, зібраної з файлу, не завершено: {e}");
                }
                Ok(())
            });
            if let Err(e) = cleaned {
                tracing::warn!(base = %f.id, "тригери й подання файлу не прибрано, базу не додано: {e}");
                continue;
            }
            let identity = &f.inspected.identity;
            // A database with no recorded name is shown under its id.
            let name = after.unique_name(&identity.name.clone().unwrap_or_else(|| f.id.clone()));
            after.bases.push(BaseEntry {
                file: Layout::base_file_relative(&f.id),
                id: f.id,
                name,
                template: identity
                    .template
                    .clone()
                    .unwrap_or_else(|| "unknown".to_string()),
                template_year: None,
                created_at: f.created_at,
                last_opened_at: None,
                app_version_created: String::new(),
                schema_version: f.inspected.schema_version,
                seeding: None,
            });
        }
        if after.bases.is_empty() {
            return Ok(Vec::new());
        }
        super::bases::save_changes(conn, &before, &after)?;
        let ids: Vec<String> = after.bases.iter().map(|b| b.id.clone()).collect();
        super::journal::record(
            conn,
            &Event::new(Action::CatalogRebuilt, Via::Start)
                .details(serde_json::json!({"bases": ids})),
        )?;
        Ok(after.bases)
    })?;
    if added.is_empty() {
        return Ok(None);
    }
    let names: Vec<String> = added.iter().map(|b| format!("«{}»", b.name)).collect();
    Ok(Some(format!(
        "каталог баз зібрано з файлів у теці bases/: {}",
        names.join(", ")
    )))
}

/// Runs `write` on a database file that no process serves.
fn with_file<T>(
    file: &std::path::Path,
    write: impl FnOnce(&mut rusqlite::Connection) -> Result<T, Error>,
) -> Result<T, Error> {
    let mut conn = store::open_with(file, store::OpenOptions::durable())?;
    let written = write(&mut conn);
    crate::pool::close(conn);
    written
}
