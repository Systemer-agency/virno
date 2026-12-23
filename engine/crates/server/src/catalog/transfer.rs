//! On the first start of a version with the catalog over a data directory of an older version, the
//! registry `bases.json` and the delivery state of the outbox (`progress.json` of each report,
//! `sent.log`) move into the catalog, each in one transaction. The files are then renamed
//! `<file>.migrated-<час>`: they are the backup, and nothing writes to them again. If interrupted
//! anywhere, the next start does it again and skips what the catalog already has.

use std::path::Path;

use engine::Error;

use super::Catalog;
use super::journal::{Action, Event, Via};
use crate::paths::Layout;
use crate::registry::read_legacy;

fn stamp() -> String {
    crate::clock::local_now()
        .format("%Y-%m-%d_%H-%M-%S")
        .to_string()
}

/// Renames `path` to `<name>.<suffix>-<час>` next to it and returns the new name.
fn set_aside(path: &Path, suffix: &str) -> std::io::Result<String> {
    let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
        return Err(std::io::Error::other(format!(
            "{} — не файл",
            path.display()
        )));
    };
    let aside = format!("{name}.{suffix}-{}", stamp());
    std::fs::rename(path, path.with_file_name(&aside))?;
    Ok(aside)
}

fn io(what: &str, e: &std::io::Error) -> Error {
    Error::internal(format!("{what}: {e}"))
}

/// Moves `bases.json` into the catalog. A registry that cannot be read is set aside
/// (`bases.json.broken-<час>`): the catalog is then built from the database files
/// (`super::rebuild`). Returns a message for the log when there was a file.
pub fn bases_json(catalog: &Catalog, layout: &Layout) -> Result<Option<String>, Error> {
    let path = layout.legacy_registry_file();
    let legacy = match read_legacy(&path).map_err(|e| io("читання bases.json", &e))? {
        None => return Ok(None),
        Some(Err(reason)) => {
            let aside = set_aside(&path, "broken").map_err(|e| io("bases.json", &e))?;
            return Ok(Some(format!(
                "bases.json пошкоджено ({reason}); файл збережено як {aside}, каталог збирається з файлів баз"
            )));
        }
        Some(Ok(registry)) => registry,
    };
    let moved = catalog.write(|conn| {
        let before = super::bases::load(conn)?;
        let mut after = before.clone();
        let mut moved = 0_usize;
        for mut entry in legacy.bases {
            if after.get(&entry.id).is_some() {
                continue;
            }
            entry.name = after.unique_name(&entry.name);
            after.bases.push(entry);
            moved += 1;
        }
        super::bases::save_changes(conn, &before, &after)?;
        super::journal::record(
            conn,
            &Event::new(Action::CatalogTransferred, Via::Start)
                .details(serde_json::json!({"from": "bases.json", "bases": moved})),
        )?;
        Ok(moved)
    })?;
    let aside = set_aside(&path, "migrated").map_err(|e| io("bases.json", &e))?;
    let mut lock = path.into_os_string();
    lock.push(".lock");
    crate::paths::discard_file(Path::new(&lock));
    Ok(Some(format!(
        "реєстр баз перенесено в каталог {}: {moved} баз; bases.json збережено як {aside}",
        super::CATALOG_FILE
    )))
}

const PROGRESS_FILE: &str = "progress.json";
const SENT_LOG: &str = "sent.log";

/// Moves the delivery state of the outbox `dir` into the catalog: the `progress.json` of each
/// waiting report and the lines of `sent.log`.
pub fn bug_reports(catalog: &Catalog, dir: &Path) -> Result<Option<String>, Error> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io("тека bug-reports/", &e)),
    };
    let mut queued = 0_usize;
    let entries = entries
        .collect::<std::io::Result<Vec<_>>>()
        .map_err(|e| io("тека bug-reports/", &e))?;
    let mut ids: Vec<String> = entries
        .iter()
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .filter(|id| crate::bug_report::is_report_id(id))
        .collect();
    ids.sort();
    for id in ids {
        let file = dir.join(&id).join(PROGRESS_FILE);
        // A report without a progress file has nothing to move; a file that cannot be read fails
        // the move instead of skipping the report.
        let bytes = match std::fs::read(&file) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(io("progress.json", &e)),
        };
        if super::bug_reports::progress(catalog, &id)?.is_none() {
            // A state that cannot be read starts the delivery over: the report is not lost.
            let progress = match serde_json::from_slice(&bytes) {
                Ok(p) => p,
                Err(e) => {
                    tracing::warn!(report = %id, "стан надсилання звіту не прочитано: {e}");
                    crate::bug_report::Progress::default()
                }
            };
            super::bug_reports::save_progress(catalog, &id, &progress)?;
            queued += 1;
        }
        set_aside(&file, "migrated").map_err(|e| io("progress.json", &e))?;
    }
    let log = dir.join(SENT_LOG);
    let mut sent = 0_usize;
    if let Ok(text) = std::fs::read_to_string(&log) {
        let known: std::collections::HashSet<String> = super::bug_reports::sent(catalog)?
            .into_iter()
            .map(|s| s.id)
            .collect();
        for line in text.lines() {
            let mut parts = line.split('\t');
            let (Some(at), Some(id), Some(number), Some(url)) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let Ok(number) = number.trim_start_matches('#').parse::<u64>() else {
                continue;
            };
            if known.contains(id) {
                continue;
            }
            super::bug_reports::mark_sent(
                catalog,
                &super::bug_reports::Sent {
                    id: id.to_string(),
                    number,
                    url: url.to_string(),
                    sent_at: at.to_string(),
                },
            )?;
            sent += 1;
        }
        set_aside(&log, "migrated").map_err(|e| io("sent.log", &e))?;
    }
    Ok((queued + sent > 0)
        .then(|| format!("черга звітів перенесена в каталог: у черзі {queued}, надісланих {sent}")))
}
