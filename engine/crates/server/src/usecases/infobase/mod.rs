//! `infobase.*`: the app mode's list of databases, like the 1C «Запуск» window. Destructive
//! operations (reset, delete, restore) require `confirm` equal to the database name and always back
//! it up first; there is no other way to wipe a database (in app mode the CLI and `system.reset`
//! cannot).

pub mod backup_create;
pub mod backup_list;
pub mod copy;
pub mod create;
pub mod delete;
pub mod demo_extend;
pub mod derived_check;
pub mod derived_rebuild;
pub mod list;
pub mod list_all;
pub mod rename;
pub mod reset;
pub mod restore;
pub mod reveal;

use engine::Error;
use serde::Serialize;

use super::Ctx;
use crate::auth::SessionInfo;
use crate::directory::CatalogDirectory;
use crate::registry::{BaseEntry, Registry, name_key};

/// Labels for `infobase.*` parameters in validation messages.
pub(crate) const LABELS: &[(&str, &str)] = &[
    ("id", "База"),
    ("name", "Назва бази"),
    ("template", "Шаблон бази"),
    ("year", "Рік демо-даних"),
    ("confirm", "Назва бази для підтвердження"),
    ("mode", "Якою стане база"),
    ("backup", "Резервна копія"),
    ("force", "Завершити сеанси інших користувачів"),
    ("firstUser", "Перший користувач"),
    ("volume", "Обсяг демо-даних"),
    ("through", "Демо-дані до"),
];

/// Under the mutex of database `id`, on `conn` (the pool's connection or one of the closed file):
/// the open sessions other than the caller's are refused (1006, `data.kind = "OTHER_SESSIONS"`) or,
/// with `force`, ended with `reason` — the check and the end in the same acquisition as the
/// operation that replaces or removes the database, so nobody logs in between them. `journal` —
/// write `SESSION_END` into the database (not into a database about to be replaced or deleted that
/// is not of this version). Their owners learn it from the 1007 of their next call, with the reason
/// of `sys_core_auth_sessions.end_reason`.
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "two facts of the operation that replaces or removes a base (forced, journaled), each a named variable at its three callers"
)]
pub(crate) fn end_others_on(
    ctx: &Ctx<'_>,
    conn: &mut rusqlite::Connection,
    id: &str,
    force: bool,
    reason: &str,
    journal: bool,
) -> Result<(), Error> {
    let others: Vec<SessionInfo> = sessions_on(ctx, conn, id)?
        .into_iter()
        .filter(|s| ctx.who().is_none_or(|m| m.id != s.id))
        .collect();
    if others.is_empty() {
        return Ok(());
    }
    if !force {
        return Err(other_sessions(&others));
    }
    // Who ended them, as the database knows its people: the caller when it works in this database;
    // otherwise — the administrator of the server (`Ctx::server_admin`), a call without a token
    // where login is optional — «Система».
    let by = ctx
        .who()
        .filter(|me| me.base == id)
        .map_or_else(|| engine::Actor::system().clone(), SessionInfo::actor);
    for s in &others {
        crate::usecases::session::end_on(ctx.app(), ctx.services(), conn, s, reason, &by, journal)?;
    }
    Ok(())
}

/// The `OTHER_SESSIONS` error, naming the users in the database.
pub(crate) fn other_sessions(others: &[SessionInfo]) -> Error {
    let sessions: Vec<serde_json::Value> = others
        .iter()
        .map(|s| {
            serde_json::json!({"id": s.id, "user": {"id": s.user_id, "name": s.user_name},
                               "since": s.since, "peer": s.peer})
        })
        .collect();
    Error::refused(
        format!(
            "У базі зараз працюють: {}. Попросіть їх вийти або повторіть із «Завершити їхні сеанси»",
            crate::usecases::session::describe(others)
        ),
        serde_json::json!({"kind": "OTHER_SESSIONS", "sessions": sessions}),
    )
}

/// The open sessions of database `id` on `conn`. A database that predates logins (no
/// `sys_core_auth_sessions`) has none. Any other failure (a busy file) is an error, never «nobody
/// is there».
pub(crate) fn sessions_on(
    ctx: &Ctx<'_>,
    conn: &rusqlite::Connection,
    id: &str,
) -> Result<Vec<SessionInfo>, Error> {
    if !store::table_exists(conn, engine::storage::tables::AUTH_SESSIONS)? {
        return Ok(Vec::new());
    }
    ctx.services().auth.sessions_of(conn, id)
}

/// The open sessions of database `id` from its `sys_core_auth_sessions`, read under the database
/// mutex: on the pool connection if the database is open, otherwise on a read-only connection to
/// its file, without migrating it (`server.shutdown` lists the users of every database).
pub(crate) fn sessions_in(ctx: &Ctx<'_>, id: &str) -> Result<Vec<SessionInfo>, Error> {
    let dir = ctx.services().bases()?;
    let file = dir.layout().resolve(&dir.entry(id)?.file);
    // A database that stays busy past its queue's wait limit is an error too (the caller reports
    // it), never an endless wait.
    ctx.services().pool.with_slot(id, |open| match open {
        Some(conn) => sessions_on(ctx, conn, id),
        None if !file.is_file() => Ok(Vec::new()),
        None => {
            let conn = store::profile::open(
                &file,
                store::profile::Profile::Inspect(std::time::Duration::from_secs(2)),
            )?;
            let list = sessions_on(ctx, &conn, id);
            if let Err((_, e)) = conn.close() {
                tracing::warn!(base = id, "з'єднання читання сеансів не закрито: {e}");
            }
            list
        }
    })?
}

/// Checks that no other database has this name (ignoring case and surrounding spaces).
pub(crate) fn check_unique_name(
    registry: &Registry,
    name: &str,
    except: Option<&str>,
) -> Result<(), Error> {
    if registry.name_taken(name, except) {
        return Err(Error::field(
            "name",
            format!("База з назвою «{}» уже є. Оберіть іншу назву", name.trim()),
        ));
    }
    Ok(())
}

/// Confirmation of a destructive operation: the database name, ignoring case and surrounding
/// spaces.
pub(crate) fn check_confirm(entry: &BaseEntry, confirm: &str) -> Result<(), Error> {
    if name_key(confirm) != name_key(&entry.name) || name_key(confirm).is_empty() {
        return Err(Error::field(
            "confirm",
            format!(
                "Назва не збігається: щоб підтвердити, введіть назву бази «{}»",
                entry.name
            ),
        ));
    }
    Ok(())
}

/// The templates a database can be created or reset from (the demo module's `demo.template.list`, a
/// build artifact that depends on no database).
pub(crate) fn templates(ctx: &mut Ctx<'_>) -> Result<Vec<crate::templates::Template>, Error> {
    crate::templates::list(ctx.app())
}

/// A database as the client sees it.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BaseView {
    pub id: String,
    pub name: String,
    /// Relative to the data directory: `bases/<id>/oblik.db`; shown only to this computer.
    // (`infobase.list`)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    pub template: String,
    pub template_year: Option<i32>,
    pub created_at: String,
    pub last_opened_at: Option<String>,
    pub size_bytes: u64,
    pub schema_version: Option<String>,
    /// For a demo database with volume, how far its months are seeded. `complete: false` means the
    /// seeding was interrupted; «Дозаповнити демо-дані» continues it (`infobase.demo.extend`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seeding: Option<crate::templates::Seeding>,
    /// The database's upgrade after the server starts (`crate::upgrade`; calls to it get 1009 while
    /// it waits or upgrades); absent if none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upgrade: Option<crate::upgrade::BaseUpgrade>,
}

impl BaseView {
    /// The view of database `e`; with `paths`, its file is included (this computer only).
    pub(crate) fn of(dir: &CatalogDirectory, e: &BaseEntry, paths: bool) -> BaseView {
        BaseView {
            id: e.id.clone(),
            name: e.name.clone(),
            file: paths.then(|| e.file.clone()),
            template: e.template.clone(),
            template_year: e.template_year,
            created_at: e.created_at.clone(),
            last_opened_at: e.last_opened_at.clone(),
            size_bytes: dir.size_bytes(e),
            schema_version: e.schema_version.clone(),
            seeding: e.seeding.clone(),
            upgrade: None,
        }
    }
}

/// A database's `{id}`.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct IdOutput {
    pub id: String,
}

/// A server action on database `id` for the server journal (`crate::catalog::journal`), with the
/// caller's address and the session user.
pub(crate) fn event(
    ctx: &Ctx<'_>,
    action: crate::catalog::journal::Action,
    id: &str,
    name: &str,
    details: serde_json::Value,
) -> crate::catalog::journal::Event {
    crate::catalog::journal::Event::of_call(action, ctx.caller(), ctx.who())
        .base(id, name)
        .details(crate::server_admin::by_server_admin(
            details,
            ctx.server_admin(),
        ))
}

/// Writes the identity of database `entry` into the database of `conn` (`sys_core_base_meta`).
pub(crate) fn write_identity(conn: &rusqlite::Connection, entry: &BaseEntry) -> Result<(), Error> {
    engine::platform::base_meta::set_identity(
        conn,
        &engine::platform::base_meta::Identity {
            id: &entry.id,
            name: &entry.name,
            template: &entry.template,
        },
    )
}

/// Gives a database made from another one's file (`infobase.copy`) its own generation and «*» in
/// its feed: `generation` stays an identity of the content, not of the file it was copied from;
/// ends the sessions and revokes the agent tokens it brought from there (the people log in to the
/// copy and issue its tokens anew); and writes who it is now (`entry`). A copy of a database of an
/// older version that was never opened by this build has no table of it yet: its first opening
/// makes a new generation and writes who it is.
pub(crate) fn renew_copy(
    app: &engine::App,
    file: &std::path::Path,
    actor: &engine::Actor,
    action: &str,
    entry: &BaseEntry,
) -> Result<(), Error> {
    let mut conn = store::open(file)?;
    let r = (|| {
        app.prepare_connection(&mut conn)?;
        if store::table_exists(&conn, engine::storage::tables::BASE_META)? {
            write_identity(&conn, entry)?;
            crate::catalog::end_access_of_copy(&mut conn, &actor.user_id)?;
            app.record_base_replaced(&mut conn, actor, action)?;
        }
        Ok(())
    })();
    crate::pool::close(conn);
    r
}
