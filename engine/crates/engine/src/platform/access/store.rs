//! The role store of a database: the rows of the `access_*` tables (from the base schema of the
//! core, `schema::MIGRATIONS`), the permissions version of the database and the cache of users'
//! permission views.
//!
//! * **Rows.** A role is a row of `pri_core_access_roles` with its bricks and roles
//!   (`pri_core_access_role_includes`: a brick code or a role `id`) and its explicit permissions
//!   (`pri_core_access_role_grants`); a user's roles are rows of `pri_core_access_user_roles` (the
//!   role `id`, in assignment order). Only the platform writes them (`write_guard::CORE_TABLES`,
//!   [`platform_write`]); the SQL is standard and portable to PostgreSQL (no `json_`, `IFNULL`,
//!   `INSERT OR`, `rowid`, `PRAGMA`, `ukey()`; the test
//!   `engine::it access_store::the_sql_of_the_permissions_is_portable`).
//! * **The view** of a user ([`App::user_access_view`]) is [`AccessView::of_rows`] over the roles
//!   that are not marked for deletion: a marked role gives nothing, neither to its users nor to the
//!   roles that include it. «Система» has every permission.
//! * **The version** `access.version` in `sys_core_base_meta`: every write of roles or users raises
//!   it by one in the same transaction ([`bump`]; `platform::base_meta`), so a rollback or a
//!   `dryRun` undoes it along with the change.
//! * **The cache** ([`ViewCache`], a slot of the application): one view per (database location,
//!   generation, `access.version`, user), read with one ordinary `SELECT` of `sys_core_base_meta`.
//!   It is valid on a stateless server too, because every process sees the same pair after a
//!   commit. A context that changed roles in its own transaction (its changes have an `access` row)
//!   does not use the shared cache ([`WriteCtx::access_view_of`]): the version it sees is not
//!   committed and may repeat with different content after a rollback.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use kernel::Id;
use rusqlite::{Connection, OptionalExtension, params};

use super::catalog::AccessCatalog;
use super::view::{AccessView, RoleRow};
use crate::app::App;
use crate::ctx::{Actor, ReadCtx, WriteCtx, now_ts};
use crate::error::Result;
use crate::platform::base_meta;
/// The base schema of the core, which holds the migration of the role tables (`access_*`) that the
/// store writes. The SQL portability test reads it.
pub use crate::platform::schema::MIGRATIONS as BASE_SCHEMA;
use crate::platform::token_life;
use crate::platform::write_guard::platform_write;

/// The entity of the change feed rows that a write of roles produces; the client then reloads the
/// menu.
pub const FEED_ENTITY: crate::audit::AuditEntity = crate::audit::AuditEntity::Access;

/// A role as stored in the database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredRole {
    pub id: Id,
    pub code: String,
    pub name: String,
    pub description: String,
    pub system: bool,
    pub seed: Option<String>,
    /// The module whose presence the system role depends on (`seed_owner`, [`super::seed`]).
    pub seed_owner: Option<String>,
    pub start_section: Option<String>,
    pub deleted: bool,
    pub version: i64,
    pub created_at: String,
    pub updated_at: String,
    /// The codes of the bricks and the ids of the roles it includes, sorted.
    pub includes: Vec<String>,
    /// The codes of its explicit permissions (`*` — all), sorted.
    pub grants: Vec<String>,
}

impl StoredRole {
    /// The row of the view ([`AccessView::of_rows`]): the role named by its `id`.
    pub fn row(&self) -> RoleRow {
        RoleRow {
            key: self.id.to_string(),
            code: self.code.clone(),
            label: self.name.clone(),
            includes: self.includes.clone(),
            grants: self.grants.clone(),
        }
    }
}

const ROLE_COLS: &str = "id, code, name, description, system, seed, start_section, deleted, \
                         version, created_at, updated_at, seed_owner";

fn role_of(r: &rusqlite::Row<'_>) -> rusqlite::Result<StoredRole> {
    Ok(StoredRole {
        id: r.get(0)?,
        code: r.get(1)?,
        name: r.get(2)?,
        description: r.get(3)?,
        system: r.get::<_, i64>(4)? != 0,
        seed: r.get(5)?,
        start_section: r.get(6)?,
        deleted: r.get::<_, i64>(7)? != 0,
        version: r.get(8)?,
        created_at: r.get(9)?,
        updated_at: r.get(10)?,
        seed_owner: r.get(11)?,
        includes: Vec::new(),
        grants: Vec::new(),
    })
}

/// Every role in the database with its includes and grants, ordered by code.
pub fn roles(conn: &Connection) -> Result<Vec<StoredRole>> {
    let mut out: Vec<StoredRole> = conn
        .prepare_cached(&format!(
            "SELECT {ROLE_COLS} FROM pri_core_access_roles ORDER BY code"
        ))?
        .query_map([], role_of)?
        .collect::<rusqlite::Result<_>>()?;
    let mut by_id: HashMap<Id, usize> = HashMap::new();
    for (i, r) in out.iter().enumerate() {
        by_id.insert(r.id, i);
    }
    let parts = |sql: &str| -> Result<Vec<(Id, String)>> {
        Ok(conn
            .prepare_cached(sql)?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    };
    for (role, inc) in parts(
        "SELECT role_id, included FROM pri_core_access_role_includes ORDER BY role_id, included",
    )? {
        if let Some(&i) = by_id.get(&role) {
            out[i].includes.push(inc);
        }
    }
    for (role, perm) in parts(
        "SELECT role_id, permission FROM pri_core_access_role_grants ORDER BY role_id, permission",
    )? {
        if let Some(&i) = by_id.get(&role) {
            out[i].grants.push(perm);
        }
    }
    Ok(out)
}

/// The role with this id.
pub fn role(conn: &Connection, id: &Id) -> Result<Option<StoredRole>> {
    Ok(roles(conn)?.into_iter().find(|r| r.id == *id))
}

/// The role with this code.
pub fn role_by_code(conn: &Connection, code: &str) -> Result<Option<StoredRole>> {
    let id: Option<Id> = conn
        .prepare_cached("SELECT id FROM pri_core_access_roles WHERE code = ?1")?
        .query_row([code], |r| r.get(0))
        .optional()?;
    match id {
        Some(id) => role(conn, &id),
        None => Ok(None),
    }
}

/// The rows of the view: the roles not marked for deletion.
pub fn rows(roles: &[StoredRole]) -> Vec<RoleRow> {
    roles
        .iter()
        .filter(|r| !r.deleted)
        .map(StoredRole::row)
        .collect()
}

/// The ids of a user's roles, in assignment order.
pub fn user_roles(conn: &Connection, user: &Id) -> Result<Vec<Id>> {
    Ok(conn
        .prepare_cached(
            "SELECT role FROM pri_core_access_user_roles WHERE user_id = ?1 ORDER BY position, role",
        )?
        .query_map([user], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

/// Every role assignment in the database, as `(user, role)`, ordered by user and position.
pub fn assignments(conn: &Connection) -> Result<Vec<(Id, Id)>> {
    Ok(conn
        .prepare_cached(
            "SELECT user_id, role FROM pri_core_access_user_roles ORDER BY user_id, position, role",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?)
}

/// What [`insert_role`] and [`update_role`] write of a role.
#[derive(Debug, Clone)]
pub struct RoleWrite<'a> {
    pub code: &'a str,
    pub name: &'a str,
    pub description: &'a str,
    pub system: bool,
    pub seed: Option<&'a str>,
    /// The module whose presence a system role depends on; `None` for the database's own roles.
    pub seed_owner: Option<&'a str>,
    pub start_section: Option<&'a str>,
    pub includes: &'a [String],
    pub grants: &'a [String],
}

pub use super::seed::ReleaseSeed;

/// A write of role rows and of a user's roles. It is a platform write ([`platform_write`]), and it
/// may change what a token gives, so the write scope is told about it ([`token_life::note`]). Every
/// write of this store goes through here.
fn access_write<T>(conn: &Connection, f: impl FnOnce() -> rusqlite::Result<T>) -> Result<T> {
    token_life::note(conn)?;
    Ok(platform_write(f)?)
}

/// Rejects a write of a system role without the release seed proof. The type [`ReleaseSeed`], not a
/// trigger, decides who writes a system role.
fn system_needs_seed(system: bool, seed: Option<&ReleaseSeed>) -> Result<()> {
    if system && seed.is_none() {
        return Err(crate::error::Error::business(
            "Системну роль змінює лише оновлення програми",
        ));
    }
    Ok(())
}

/// Whether the stored role `id` is a system one.
fn stored_system(conn: &Connection, id: &Id) -> Result<bool> {
    Ok(role(conn, id)?.is_some_and(|r| r.system))
}

/// Adds a role written by `by`; returns its id. A system role only with `seed`.
pub fn insert_role(
    conn: &Connection,
    w: &RoleWrite<'_>,
    by: &Actor,
    seed: Option<&ReleaseSeed>,
) -> Result<Id> {
    system_needs_seed(w.system, seed)?;
    let id = Id::new();
    let now = now_ts();
    access_write(conn, || {
        conn.execute(
            "INSERT INTO pri_core_access_roles(id, code, name, name_key, description, system, seed,
                                      start_section, deleted, version, created_at, created_by,
                                      updated_at, updated_by, seed_owner)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, 1, ?9, ?10, ?9, ?10, ?11)",
            params![
                id,
                w.code,
                w.name,
                crate::users::name_key(w.name),
                w.description,
                i64::from(w.system),
                w.seed,
                w.start_section,
                now,
                by.user_id,
                w.seed_owner
            ],
        )
    })?;
    write_parts(conn, &id, w.includes, w.grants)?;
    Ok(id)
}

/// Rewrites a role (its code, name, description, flags, start section, includes and grants) on
/// behalf of `by` and raises its version by one. A system role, whether stored or being written,
/// requires `seed`.
pub fn update_role(
    conn: &Connection,
    id: &Id,
    w: &RoleWrite<'_>,
    by: &Actor,
    seed: Option<&ReleaseSeed>,
) -> Result<()> {
    system_needs_seed(w.system || stored_system(conn, id)?, seed)?;
    access_write(conn, || {
        conn.execute(
            "UPDATE pri_core_access_roles SET code = ?2, name = ?3, name_key = ?4, description = ?5,
                    system = ?6, seed = ?7, start_section = ?8, version = version + 1,
                    updated_at = ?9, updated_by = ?10, seed_owner = ?11
             WHERE id = ?1",
            params![
                id,
                w.code,
                w.name,
                crate::users::name_key(w.name),
                w.description,
                i64::from(w.system),
                w.seed,
                w.start_section,
                now_ts(),
                by.user_id,
                w.seed_owner
            ],
        )
    })?;
    access_write(conn, || {
        conn.execute(
            "DELETE FROM pri_core_access_role_includes WHERE role_id = ?1",
            [id],
        )
    })?;
    access_write(conn, || {
        conn.execute(
            "DELETE FROM pri_core_access_role_grants WHERE role_id = ?1",
            [id],
        )
    })?;
    write_parts(conn, id, w.includes, w.grants)
}

fn write_parts(conn: &Connection, id: &Id, includes: &[String], grants: &[String]) -> Result<()> {
    for inc in includes {
        access_write(conn, || {
            conn.execute(
                "INSERT INTO pri_core_access_role_includes(role_id, included) VALUES (?1, ?2)
                 ON CONFLICT (role_id, included) DO NOTHING",
                params![id, inc],
            )
        })?;
    }
    for g in grants {
        access_write(conn, || {
            conn.execute(
                "INSERT INTO pri_core_access_role_grants(role_id, permission) VALUES (?1, ?2)
                 ON CONFLICT (role_id, permission) DO NOTHING",
                params![id, g],
            )
        })?;
    }
    Ok(())
}

/// Marks a role for deletion or clears the mark on behalf of `by` and raises its version by one.
/// Not for a system role: the release seed turns a role it no longer has into an ordinary one and
/// never marks it.
pub fn set_role_deleted(conn: &Connection, id: &Id, deleted: bool, by: &Actor) -> Result<()> {
    system_needs_seed(stored_system(conn, id)?, None)?;
    access_write(conn, || {
        conn.execute(
            "UPDATE pri_core_access_roles SET deleted = ?2, version = version + 1, updated_at = ?3,
                    updated_by = ?4
             WHERE id = ?1",
            params![id, i64::from(deleted), now_ts(), by.user_id],
        )
    })?;
    Ok(())
}

/// Gives a user exactly these roles, in this order.
pub fn set_user_roles(conn: &Connection, user: &Id, roles: &[Id]) -> Result<()> {
    access_write(conn, || {
        conn.execute(
            "DELETE FROM pri_core_access_user_roles WHERE user_id = ?1",
            [user],
        )
    })?;
    for (position, role) in (0_i64..).zip(roles) {
        access_write(conn, || {
            conn.execute(
                "INSERT INTO pri_core_access_user_roles(user_id, role, org_id, position)
                 VALUES (?1, ?2, '', ?3)",
                params![user, role, position],
            )
        })?;
    }
    Ok(())
}

/// Raises the permissions version of the database ([`base_meta::bump_access_version`]).
pub fn bump(conn: &Connection) -> Result<()> {
    base_meta::bump_access_version(conn)
}

/// The permissions view of `user` built from the database rows, bypassing every cache.
pub fn view_uncached(
    conn: &Connection,
    catalog: Arc<AccessCatalog>,
    user: &Id,
) -> Result<AccessView> {
    if *user == crate::users::SYSTEM_USER {
        return Ok(AccessView::system(catalog));
    }
    let roles = roles(conn)?;
    let assigned: Vec<String> = user_roles(conn, user)?.iter().map(Id::to_string).collect();
    Ok(AccessView::of_rows(catalog, &rows(&roles), &assigned))
}

/// The key of a [`ViewCache`] entry.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Key {
    /// The database file, or the connection number of an in-memory database.
    place: String,
    generation: String,
    version: String,
    user: Id,
}

/// The cache holds at most this many views; one more empties it (one generation and version have
/// few views: the users of the databases the process serves).
const CACHED_VIEWS: usize = 4096;

/// Users' permission views for the databases the process serves; a slot of the application.
#[derive(Debug, Default)]
pub struct ViewCache {
    entries: Mutex<HashMap<Key, AccessView>>,
}

impl ViewCache {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<Key, AccessView>> {
        self.entries.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The number of cached views.
    pub fn len(&self) -> usize {
        self.lock().len()
    }

    /// Whether nothing is cached.
    pub fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }

    /// Forgets the views of the database in file `path`. The server closes the database to replace,
    /// delete or rebuild its file, and a file put in its place may repeat the generation and the
    /// permissions version with other roles.
    pub fn forget(&self, path: &str) {
        self.lock().retain(|k, _| k.place != path);
    }
}

/// Where the database of `conn` is, for the process caches keyed by database (this one and the
/// database artifacts, `platform::artifacts`): the database file, or the connection number of an
/// in-memory database. `None` for an in-memory database without one.
pub(crate) fn base_place(conn: &Connection) -> Option<String> {
    match conn.path() {
        Some(path) if !path.is_empty() => Some(path.to_string()),
        // An in-memory database: the identity of its connection (`store::profile::connection_id`).
        _ => store::profile::connection_id(conn).map(|n| format!("memory:{n}")),
    }
}

/// The cache key for what `conn` sees now. `None` if it is not cached (no `sys_core_base_meta`, or
/// an in-memory database without a connection number).
fn key(conn: &Connection, user: &Id) -> Option<Key> {
    let (generation, version): (Option<String>, Option<String>) = conn
        .prepare_cached(
            "SELECT (SELECT value FROM sys_core_base_meta WHERE key = 'generation'),
                    (SELECT value FROM sys_core_base_meta WHERE key = 'access.version')",
        )
        .ok()?
        .query_row([], |r| Ok((r.get(0)?, r.get(1)?)))
        .ok()?;
    Some(Key {
        place: base_place(conn)?,
        generation: generation?,
        version: version?,
        user: *user,
    })
}

impl App {
    /// The permissions view of `user` in the database of `conn`: «Система» has every permission,
    /// and a user has their roles from the database, through the process cache. The dispatcher
    /// takes the caller's view from its role source ([`App::access_view`]); the core registers this
    /// store as one ([`StoreSource`]).
    pub fn user_access_view(&self, conn: &Connection, user: &Id) -> Result<AccessView> {
        let catalog = self.access_catalog();
        if *user == crate::users::SYSTEM_USER {
            return Ok(AccessView::system(catalog));
        }
        let Some(cache) = self.slot::<ViewCache>() else {
            return view_uncached(conn, catalog, user);
        };
        let Some(key) = key(conn, user) else {
            return view_uncached(conn, catalog, user);
        };
        if let Some(v) = cache.lock().get(&key) {
            return Ok(v.clone());
        }
        let view = view_uncached(conn, catalog, user)?;
        let mut entries = cache.lock();
        if entries.len() >= CACHED_VIEWS {
            entries.clear();
        }
        entries.insert(key, view.clone());
        Ok(view)
    }

    /// The permissions view cache (for the cache tests).
    pub fn access_view_cache(&self) -> Option<&ViewCache> {
        self.slot::<ViewCache>()
    }
}

/// The role store as the dispatcher's role source (`CoreBuilder::role_source`, registered with the
/// `access.*` methods): rows from the database, views through the cache of
/// [`App::user_access_view`]. A user without roles has no permissions.
pub struct StoreSource;

impl crate::platform::api::access::RoleSource for StoreSource {
    fn roles(
        &self,
        conn: &Connection,
        user: &Id,
    ) -> Result<Option<crate::platform::api::access::UserRoles>> {
        let all = roles(conn)?;
        Ok(Some(crate::platform::api::access::UserRoles {
            rows: rows(&all),
            assigned: user_roles(conn, user)?.iter().map(Id::to_string).collect(),
        }))
    }

    fn view(&self, app: &App, conn: &Connection, user: &Id) -> Result<Option<AccessView>> {
        app.user_access_view(conn, user).map(Some)
    }
}

impl ReadCtx<'_> {
    /// The permissions view of `user` ([`App::user_access_view`]).
    pub fn access_view_of(&self, user: &Id) -> Result<AccessView> {
        self.app().user_access_view(self.conn(), user)
    }

    /// The user of the database's login session `session` (`sys_core_auth_sessions`, written by the
    /// server), that is, whose session `session.end` ends. `None` if there is no such session.
    pub fn session_user(&self, session: &str) -> Result<Option<Id>> {
        let row: Option<String> = self
            .conn()
            .prepare_cached("SELECT user_id FROM sys_core_auth_sessions WHERE id = ?1")?
            .query_row([session], |r| r.get(0))
            .optional()?;
        row.map(|u| {
            Id::parse(&u).map_err(|e| {
                crate::error::Error::internal(format!(
                    "сеанс «{session}»: ідентифікатор користувача — {e}"
                ))
            })
        })
        .transpose()
    }
}

impl WriteCtx<'_> {
    /// The permissions view of `user` as this transaction sees it. If the context has changed
    /// roles, it bypasses the shared cache (its uncommitted version may repeat with different
    /// content after a rollback); otherwise it goes through the cache.
    pub fn access_view_of(&self, user: &Id) -> Result<AccessView> {
        if self.wrote_access() {
            return view_uncached(self.conn(), self.app().access_catalog(), user);
        }
        self.app().user_access_view(self.conn(), user)
    }

    /// Whether this context changed the roles or the users (a row [`FEED_ENTITY`] among its
    /// changes).
    pub fn wrote_access(&self) -> bool {
        self.changes()
            .iter()
            .any(|c| c.entity == FEED_ENTITY.code())
    }

    /// After a write of roles or users: raises the permissions version by one and adds an `access`
    /// row to the change feed.
    pub(crate) fn access_changed(&mut self) -> Result<()> {
        // A write of users or roles may end a token.
        token_life::note(self.conn())?;
        bump(self.conn())?;
        self.notify(FEED_ENTITY, "roles", "CHANGED");
        Ok(())
    }
}

/// A database's roles and assignments, kept across `system.reset` ([`export`], [`import`]) and
/// `infobase.restore` (`users::keep_withdrawn`) together with the users: the database's own roles
/// and every assignment (the seed writes the system roles again).
#[derive(Debug, Clone, Default)]
pub struct Exported {
    roles: Vec<StoredRole>,
    assignments: Vec<(Id, Id)>,
}

impl Exported {
    /// The codes of the roles of `user`, in assignment order.
    pub fn codes_of<'e>(&'e self, user: &'e Id) -> impl Iterator<Item = &'e str> {
        self.assignments
            .iter()
            .filter(move |(u, _)| u == user)
            .filter_map(move |(_, role)| self.roles.iter().find(|r| r.id == *role))
            .map(|r| r.code.as_str())
    }
}

/// The database's roles and assignments.
pub fn export(conn: &Connection) -> Result<Exported> {
    Ok(Exported {
        roles: roles(conn)?,
        assignments: assignments(conn)?,
    })
}

/// Writes the roles and assignments from [`export`] into a freshly re-created database whose system
/// roles have been seeded again: the database's own roles with their ids, and the assignments to
/// system roles by their codes. A system role that the seed of this build did not write again,
/// because the module of its `seed_owner` is not in the build (the open version: a database of
/// Enterprise reset by a Community build), is kept as it was, a system role with its id, just as
/// opening such a database keeps it ([`super::seed::sync_roles`]). Assignments of users the
/// database no longer has are dropped.
pub fn import(conn: &Connection, e: &Exported) -> Result<()> {
    if e.roles.is_empty() && e.assignments.is_empty() {
        return Ok(());
    }
    let now_roles = roles(conn)?;
    // A role's id in the new database: a system role is matched by its code, the database's own by
    // its id.
    let mut ids: HashMap<Id, Id> = HashMap::new();
    for r in e.roles.iter().filter(|r| r.system) {
        if let Some(n) = now_roles.iter().find(|n| n.code == r.code) {
            ids.insert(r.id, n.id);
        }
    }
    // The database's own roles and the system roles of a module the build lacks.
    let own: Vec<&StoredRole> = e
        .roles
        .iter()
        .filter(|r| !now_roles.iter().any(|n| n.code == r.code))
        .collect();
    for r in &own {
        ids.insert(r.id, r.id);
    }
    for r in &own {
        let includes: Vec<String> = r
            .includes
            .iter()
            .map(|inc| match Id::parse(inc) {
                Ok(id) => ids.get(&id).map_or_else(|| inc.clone(), Id::to_string),
                Err(_) => inc.clone(),
            })
            .collect();
        access_write(conn, || {
            conn.execute(
                &format!(
                    "INSERT INTO pri_core_access_roles({ROLE_COLS}, name_key, created_by, updated_by)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?14)"
                ),
                params![
                    r.id,
                    r.code,
                    r.name,
                    r.description,
                    i64::from(r.system),
                    r.seed,
                    r.start_section,
                    i64::from(r.deleted),
                    r.version,
                    r.created_at,
                    r.updated_at,
                    r.seed_owner,
                    crate::users::name_key(&r.name),
                    crate::users::SYSTEM_USER
                ],
            )
        })?;
        write_parts(conn, &r.id, &includes, &r.grants)?;
    }
    let users: Vec<Id> = conn
        .prepare_cached("SELECT id FROM pri_core_users")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut by_user: Vec<(Id, Vec<Id>)> = Vec::new();
    for (user, role) in &e.assignments {
        let Some(role) = ids.get(role) else { continue };
        if !users.contains(user) {
            continue;
        }
        match by_user.iter_mut().find(|(u, _)| u == user) {
            Some((_, list)) => list.push(*role),
            None => by_user.push((*user, vec![*role])),
        }
    }
    for (user, list) in &by_user {
        set_user_roles(conn, user, list)?;
    }
    bump(conn)
}

/// The code of the seed role that gives every permission (`*`, «Адміністратор»): the role every
/// user of a database had before the permissions, and the one the creator of a database gets.
pub fn everything_role(catalog: &AccessCatalog) -> Option<String> {
    catalog
        .seeds()
        .find(|s| s.grants.iter().any(|g| g == "*"))
        .map(|s| s.code.clone())
}

/// The id of the role `code` in the database, if it exists and is not marked for deletion.
pub fn live_role_id(conn: &Connection, code: &str) -> Result<Option<Id>> {
    Ok(conn
        .prepare_cached("SELECT id FROM pri_core_access_roles WHERE code = ?1 AND deleted = 0")?
        .query_row([code], |r| r.get(0))
        .optional()?)
}

#[cfg(test)]
mod tests {
    use crate::testing::TestApp;

    /// When the server closes a database to replace its file (restore, reset, delete), the views of
    /// its users are forgotten along with its chart, since a file put in its place may repeat the
    /// generation and the permissions version with other roles. Another database keeps its views.
    #[test]
    fn a_closed_base_forgets_the_views_of_its_users() {
        let t = TestApp::new();
        let open = |tag: &str| {
            let dir = std::env::temp_dir().join(format!("oblik-views-{tag}-{}", kernel::Id::new()));
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("base.db");
            let conn = t.app.open(&path).unwrap();
            (path, conn)
        };
        let ((a, ca), (b, cb)) = (open("a"), open("b"));
        let user = kernel::Id::new();
        t.app.user_access_view(&ca, &user).unwrap();
        t.app.user_access_view(&cb, &user).unwrap();
        let cache = t.app.access_view_cache().unwrap();
        assert_eq!(cache.len(), 2);
        t.app.forget_base(ca.path().unwrap());
        assert_eq!(cache.len(), 1, "only the views of the closed base go");
        t.app.forget_base(cb.path().unwrap());
        assert!(cache.is_empty());
        drop((ca, cb));
        for p in [a, b] {
            let _ = std::fs::remove_dir_all(p.parent().unwrap());
        }
    }
}
