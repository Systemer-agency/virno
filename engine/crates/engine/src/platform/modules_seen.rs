//! The modules a database has seen, and the over-ledger modules that a build lacks (the minimum for
//! database portability).
//!
//! * **What a database knows.** Every opening that brings a database up to its build writes the
//!   modules of the build into `sys_core_modules` ([`record`]): code, tier ([`crate::ModuleTier`])
//!   and label. A module the build lacks keeps its row, so the database knows the tier of every
//!   module it has seen. The same opening writes the version of every module into
//!   `sys_core_module_versions`: the authors of the ledger rows
//!   ([`crate::platform::ledger::writer::author`]).
//! * **The owner of a migration** is read from its id, `<owner>_e<epoch>_<NNN>`
//!   (`store::migration_owner`; the build enforces the rule for every module migration, D03 for
//!   tables).
//! * **An over-ledger module absent from the build** ([`absent`]): its row says `EXTENSION`, and
//!   the build has no module with that code. Its applied migrations are kept ([`Opening::kept`]):
//!   the database opens, no migration, seeder or rebuild runs over its tables, and its rows stay as
//!   they are. Any other migration the build does not know (from the core, a regulated module or a
//!   module in the build) means a newer schema (`store::Error::NewerSchema`). An over-ledger module
//!   never writes the books (no entries, movements of core registers or closing step), so the
//!   books, reposting and closing do not depend on it.
//! * **Its data** (the cards, documents and records that the shared tables of the core keep under
//!   the codes of its types) is read-only: a type that no module of the build declares is read from
//!   what is stored, and every write of it is rejected ([`refusal`]) with «модуль … не підключено».
//!   In a build with the module again, everything is as it was.

use rusqlite::Connection;
use serde::Serialize;

use crate::app::App;
use crate::error::{Error, Result};
use crate::platform::manifest::ModuleTier;
use crate::platform::storage::tables::MODULES;
use crate::platform::write_guard::platform_write;

/// The stored value of [`ModuleTier::Ledger`].
pub const LEDGER: &str = "LEDGER";

/// The stored value of [`ModuleTier::Extension`].
pub const EXTENSION: &str = "EXTENSION";

/// The stored value of a tier.
pub fn tier_value(tier: ModuleTier) -> &'static str {
    match tier {
        ModuleTier::Ledger => LEDGER,
        ModuleTier::Extension => EXTENSION,
    }
}

/// An over-ledger module that the database has seen and the build lacks (`system.info.get` →
/// `absentModules`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AbsentModule {
    pub code: String,
    pub label: String,
    /// What the user reads: «Модуль «…» не підключено: його дані лише для читання».
    pub notice: String,
}

impl AbsentModule {
    fn new(code: String, label: String) -> Self {
        let notice = format!(
            "Модуль «{label}» не підключено в цій збірці програми: його дані лише для читання"
        );
        AbsentModule {
            code,
            label,
            notice,
        }
    }
}

/// The modules the database has seen: `(code, tier, label)` ordered by code; empty for a database
/// without the table (one created in the window of epoch 9 before the table existed).
fn seen(conn: &Connection) -> Result<Vec<(String, String, String)>> {
    if !store::table_exists(conn, MODULES)? {
        return Ok(Vec::new());
    }
    let mut stmt =
        conn.prepare_cached("SELECT code, tier, label FROM sys_core_modules ORDER BY code")?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Writes the modules of the build into the database (in the opening transaction): a new one with
/// the time it is first seen, a known one with its current tier and label. Modules that the build
/// lacks keep their rows.
pub(crate) fn record(conn: &Connection, app: &App) -> Result<()> {
    platform_write(|| -> rusqlite::Result<()> {
        // A write statement is never cached (write_guard.rs): prepared and dropped here.
        let mut stmt = conn.prepare(
            "INSERT INTO sys_core_modules(code, tier, label) VALUES (?1, ?2, ?3)
             ON CONFLICT(code) DO UPDATE SET tier = excluded.tier, label = excluded.label
             WHERE tier <> excluded.tier OR label <> excluded.label",
        )?;
        for m in &app.manifests {
            stmt.execute([m.code, tier_value(m.tier), m.label])?;
        }
        // The version of every module in the build (for the authorship of a write,
        // `ledger::writer::author`): a version seen before keeps its row and id, so the rows it
        // wrote keep their author; a row is never changed.
        let mut stmt = conn.prepare(
            "INSERT INTO sys_core_module_versions(code, version, tier) VALUES (?1, ?2, ?3)
             ON CONFLICT(code, version) DO NOTHING",
        )?;
        for m in &app.manifests {
            stmt.execute([m.code, App::version_of(m), tier_value(m.tier)])?;
        }
        Ok(())
    })?;
    Ok(())
}

/// The over-ledger modules the database has seen and `app` lacks, ordered by code.
pub fn absent(conn: &Connection, app: &App) -> Result<Vec<AbsentModule>> {
    Ok(seen(conn)?
        .into_iter()
        .filter(|(code, tier, _)| tier == EXTENSION && !app.has_module(code))
        .map(|(code, _, label)| AbsentModule::new(code, label))
        .collect())
}

/// The module of any tier (over-ledger, or from another edition, such as the report builder of the
/// Enterprise edition) that the database has seen, `app` lacks and that owns the namespace of
/// `code` (`report_builder.custom_report` belongs to `report_builder`): `(code, label)` from its
/// `sys_core_modules` row. `None` if the namespace belongs to a module in the build or to one the
/// database has never seen.
pub fn seen_owner_lacking(
    conn: &Connection,
    app: &App,
    code: &str,
) -> Result<Option<(String, String)>> {
    let Some((space, _)) = code.split_once('.') else {
        return Ok(None);
    };
    if app.has_module(space) {
        return Ok(None);
    }
    Ok(seen(conn)?
        .into_iter()
        .find(|(c, _, _)| c == space)
        .map(|(c, _, label)| (c, label)))
}

/// The message for a report that the build lacks but whose module the database has seen (a saved
/// report builder variant in a build without it): the report belongs to a module of another build,
/// and the saved variants stay in the database. `None` if the report is not from such a module. A
/// platform read for the read use cases (`report.run`) and the checks of saved variants, which pass
/// their read context rather than the connection.
pub fn report_of_lacking_module(
    ctx: &crate::ctx::ReadCtx<'_>,
    report: &str,
) -> Result<Option<String>> {
    let app = ctx.app();
    if app.report_meta(report).is_some() {
        return Ok(None);
    }
    Ok(seen_owner_lacking(ctx.conn(), app, report)?.map(|(_, label)| {
        format!(
            "Звіт належить модулю «{label}», якого немає в цій збірці програми. Збережені варіанти звіту лишаються в базі й відкриються в збірці з цим модулем"
        )
    }))
}

/// Whether the type or register code `code` is in the namespace of one of the `absent` modules
/// (`proj.plan` belongs to `proj`): the codes of an over-ledger module are always `<module>.<code>`
/// (`module_sdk::ObjectCode`).
pub(crate) fn is_of_absent(absent: &[AbsentModule], code: &str) -> bool {
    code.split_once('.')
        .is_some_and(|(space, _)| absent.iter().any(|m| m.code == space))
}

/// What an opening does with the migrations in a database that `app` does not know.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Opening {
    /// Migrations of an over-ledger module the build lacks: kept, and nothing runs over them.
    pub kept: Vec<String>,
    /// All others: the database is from a newer program (`store::Error::NewerSchema`).
    pub newer: Vec<String>,
}

/// The migrations applied to the database that `app` does not know, split by owner.
pub fn opening(conn: &Connection, app: &App) -> Result<Opening> {
    let unknown = store::unknown_migrations(conn, app.migrations())?;
    if unknown.is_empty() {
        return Ok(Opening::default());
    }
    let absent = absent(conn, app)?;
    let (kept, newer) = unknown.into_iter().partition(|id| {
        store::migration_owner(id).is_some_and(|owner| absent.iter().any(|a| a.code == owner))
    });
    Ok(Opening { kept, newer })
}

/// The over-ledger module absent from `app` that owns type `code` (a type no module of the build
/// declares): the module of the code's namespace (`proj.project` belongs to `proj`), otherwise the
/// only absent module. `None` if no module is absent or the type belongs to none.
pub fn owner_of_type(conn: &Connection, app: &App, code: &str) -> Result<Option<AbsentModule>> {
    let absent = absent(conn, app)?;
    let space = code.split_once('.').map(|(s, _)| s);
    if let Some(m) = absent.iter().find(|m| Some(m.code.as_str()) == space) {
        return Ok(Some(m.clone()));
    }
    Ok(match absent.as_slice() {
        [only] => Some(only.clone()),
        _ => None,
    })
}

/// The error that rejects a write of an object of type `code` from a module the build lacks; `None`
/// if the build declares the type or no absent module owns it.
pub fn refusal(conn: &Connection, app: &App, code: &str) -> Result<Option<Error>> {
    if app.catalog_meta(code).is_some() || app.document_meta(code).is_some() {
        return Ok(None);
    }
    Ok(owner_of_type(conn, app, code)?.map(|m| {
        Error::business(format!(
            "Модуль «{}» не підключено в цій збірці програми: його дані лише для читання. Щоб змінити їх, відкрийте базу збіркою з цим модулем",
            m.label
        ))
    }))
}

/// If `code` is a type of an over-ledger module the build lacks, puts the warning «Модуль … не
/// підключено: його дані лише для читання» first among the `warnings` of the card or document
/// representation `v` (`doc.get`, `catalog.get`). For a type of the build, does nothing.
pub(crate) fn mark_read_only(
    conn: &Connection,
    app: &App,
    code: &str,
    v: &mut serde_json::Value,
) -> Result<()> {
    if app.catalog_meta(code).is_some() || app.document_meta(code).is_some() {
        return Ok(());
    }
    let Some(module) = owner_of_type(conn, app, code)? else {
        return Ok(());
    };
    let warning = serde_json::to_value(crate::error::FieldError::new("", module.notice))?;
    match v.get_mut("warnings") {
        Some(serde_json::Value::Array(w)) => w.insert(0, warning),
        // The representation omits `warnings` when there are none.
        _ => v["warnings"] = serde_json::Value::Array(vec![warning]),
    }
    Ok(())
}

/// Whether `code` is a card or document type of an over-ledger module the build lacks (no module of
/// the build declares it): it is read from what is stored and never written.
pub(crate) fn is_absent_type(conn: &Connection, app: &App, code: &str) -> Result<bool> {
    if app.catalog_meta(code).is_some() || app.document_meta(code).is_some() {
        return Ok(false);
    }
    Ok(owner_of_type(conn, app, code)?.is_some())
}
