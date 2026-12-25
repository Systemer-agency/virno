//! `ledgerd bases adopt <файл чи тека>` brings copies of databases kept elsewhere (backups, the
//! files of another data directory) into this one. Each copy is copied (`VACUUM INTO`, the source
//! is only read) into `bases/<id>/oblik.db` and registered under the id, the name and the template
//! it says it has. A copy whose id another database of the catalog already has, or a deleted one had
//! whose backups are still here, gets a new id and a new generation (two databases with one id
//! would be one database for the clients that poll them, and the backups of one would be offered to
//! the other); a name another database has gets « (2)». Only the data of the copy are taken: its triggers and
//! views are dropped first ([`super::drop_foreign_code`]).

use std::path::{Path, PathBuf};

use engine::Error;

use super::Catalog;
use super::journal::{Action, Event, Via};
use crate::paths::Layout;
use crate::registry::{BaseEntry, now_rfc3339};

/// A copy put into the catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adopted {
    pub id: String,
    pub name: String,
    /// The copy reported another id (or none), so it got this one and a new generation.
    pub new_id: bool,
}

/// The files of `path`: the file itself, or a directory's `*.db` files and the `<тека>/oblik.db`
/// one level below it (a copy of `bases/`).
pub fn files_of(path: &Path) -> Result<Vec<PathBuf>, Error> {
    if path.is_file() {
        return Ok(vec![path.to_path_buf()]);
    }
    let entries = std::fs::read_dir(path).map_err(|e| {
        Error::business(format!(
            "«{}» не знайдено або не прочитано: {e}",
            path.display()
        ))
    })?;
    let mut files = Vec::new();
    for e in entries {
        let p = e
            .map_err(|e| Error::business(format!("«{}» не прочитано: {e}", path.display())))?
            .path();
        if p.is_file() && p.extension().is_some_and(|x| x == "db") {
            files.push(p);
        } else if p.join("oblik.db").is_file() {
            files.push(p.join("oblik.db"));
        }
    }
    files.sort();
    Ok(files)
}

/// Puts the copy `file` into the catalog of `layout`.
pub fn adopt_file(catalog: &Catalog, layout: &Layout, file: &Path) -> Result<Adopted, Error> {
    let inspected = super::inspect(file)
        .map_err(|e| Error::business(format!("файл не прочитано як базу: {e}")))?
        .ok_or_else(|| Error::business("це не база chekchek (у файлі немає змін схеми)"))?;
    let identity = inspected.identity;
    let said_name = identity.name.clone().unwrap_or_else(|| {
        file.file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "База".to_string())
    });
    let template = identity
        .template
        .clone()
        .unwrap_or_else(|| "unknown".to_string());
    // The id is reserved by its directory under the lock of the catalog; the copy is made
    // without it.
    let (id, name) = catalog.with_registry(|r| {
        let id = match identity.id.as_deref() {
            Some(id) if crate::slug::is_valid_id(id) && r.is_free(layout, id) => id.to_string(),
            Some(_) | None => r.fresh_id(layout, &said_name),
        };
        std::fs::create_dir_all(layout.base_dir(&id))
            .map_err(|e| Error::internal(format!("створення теки бази: {e}")))?;
        Ok((id, r.unique_name(&said_name)))
    })?;
    let new_id = identity.id.as_deref() != Some(id.as_str());
    let registered = copy_into(file, &layout.base_file(&id))
        .and_then(|()| write_identity(&layout.base_file(&id), &id, &name, &template, new_id))
        .and_then(|()| {
            catalog.write(|conn| {
                let before = super::bases::load(conn)?;
                let mut after = before.clone();
                // Another database could take the name while the copy was made.
                let name = after.unique_name(&name);
                let now = now_rfc3339();
                after.bases.push(BaseEntry {
                    id: id.clone(),
                    name: name.clone(),
                    file: Layout::base_file_relative(&id),
                    template: template.clone(),
                    template_year: None,
                    created_at: now,
                    last_opened_at: None,
                    app_version_created: env!("CARGO_PKG_VERSION").into(),
                    schema_version: inspected.schema_version.clone(),
                    seeding: None,
                });
                super::bases::save_changes(conn, &before, &after)?;
                // Only the file name: a path may contain the OS user name.
                let from = file.file_name().map(|n| n.to_string_lossy().into_owned());
                super::journal::record(
                    conn,
                    &Event::new(Action::BaseAdopted, Via::Console)
                        .base(&id, &name)
                        .details(serde_json::json!({"from": from, "newId": new_id})),
                )?;
                Ok(name)
            })
        });
    match registered {
        Ok(name) => Ok(Adopted { id, name, new_id }),
        Err(e) => {
            crate::paths::discard_dir(&layout.base_dir(&id));
            Err(e)
        }
    }
}

/// A consistent copy of `source` at `target`, the source only read.
fn copy_into(source: &Path, target: &Path) -> Result<(), Error> {
    let conn = store::profile::open(source, store::profile::Profile::Copy)?;
    let copied = store::backup_into(&conn, target);
    if let Err((_, e)) = conn.close() {
        tracing::debug!("з'єднання з копією не закрито: {e}");
    }
    copied.map_err(|e| Error::business(format!("копію не скопійовано: {e}")))
}

/// Writes the identity of the adopted database into its new file, with a new generation if
/// `new_id`. A copy from a version without `sys_core_base_meta` gets both when the server first
/// opens it.
fn write_identity(
    file: &Path,
    id: &str,
    name: &str,
    template: &str,
    new_id: bool,
) -> Result<(), Error> {
    let mut conn = store::open_with(file, store::OpenOptions::durable())?;
    let written = (|| -> Result<(), Error> {
        super::drop_foreign_code(&mut conn)?;
        // The sessions of the copy end: its tokens belong to the server that was lost.
        super::end_sessions_of_copy(&mut conn)?;
        let has_meta = store::table_exists(&conn, engine::storage::tables::BASE_META)?;
        if !has_meta {
            return Ok(());
        }
        engine::platform::base_meta::set_identity(
            &conn,
            &engine::platform::base_meta::Identity { id, name, template },
        )?;
        if new_id {
            engine::platform::base_meta::renew_generation(&conn)?;
        }
        Ok(())
    })();
    crate::pool::close(conn);
    written
}
