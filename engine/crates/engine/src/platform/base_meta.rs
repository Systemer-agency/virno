//! Metadata of a database kept in the database itself: the table `sys_core_base_meta(key, value)`
//! of the core's base schema (`schema::MIGRATIONS`). Only the platform writes it
//! (`write_guard::CORE_TABLES`).
//!
//! * [`GENERATION`]: a UUID, new for every database that is created or reset (the migration makes
//!   it) and for a restored or imported one ([`renew_generation`]). A client that polls the change
//!   feed with the generation of another database starts over (`reset`).
//! * [`CHART_VERSION`]: the version of the chart of accounts: 0 when the table is created, plus one
//!   on every write by the account writer ([`bump_chart_version`], called by the writing code in
//!   its transaction, not by a trigger). It is the key of the chart cache: a rolled-back
//!   transaction or a probe (`WriteCtx::probe`) brings the old value back by itself, and a commit
//!   by any connection or process is seen by all. After a reset or a restore the version may repeat
//!   an earlier value, so a cache keys on the pair (generation, version).
//! * [`BASE_ID`], [`BASE_NAME`], [`BASE_TEMPLATE`]: the identity of the database: its id, name and
//!   the template it was created (or last reset) from, as the server's catalog knows them. The
//!   server writes them ([`set_identity`]) when it creates, renames, copies, resets, restores or
//!   adopts a database and when it opens one that does not have them yet; a data directory that has
//!   lost everything but its database files builds its catalog from them ([`stored_identity`]). A
//!   database that no server has opened since these keys were added does not have them: the keys
//!   are rows of `sys_core_base_meta`, not a change of its schema.
//! * [`ACCESS_VERSION`]: the version of the database's permissions: 0 when the database is created
//!   (the base schema, `schema::MIGRATIONS`), plus one on every write of roles and users
//!   ([`bump_access_version`], called by the writing code in its transaction, not by a trigger).
//!   Together with the generation, it is the key of the cache of permission views
//!   (`platform::access::store`).
//! * [`ACCESS_SEED_VERSION`]: the version of the system role seed last applied to the database (a
//!   hash of the seed's roles, `AccessCatalog::seed_version`), written by the seeder
//!   `engine.access_roles`.
//! * [`REVISION`] and [`RELEASE`]: the revision of the build that brought the database up to date
//!   (`App::revision`: «is the database current») and its release version (the `semver` of the
//!   workspace: «which way»), written in the transaction of the opening that upgraded it; one
//!   statement reads both ([`revision_and_release`]). A database of a newer release is rejected
//!   (`store::Error::NewerRelease`), and nothing is run on it. `ledgerd bases derived clear`
//!   deletes the revision ([`forget_revision`]): the next opening takes the full path and rebuilds.

use std::collections::BTreeMap;

use rusqlite::Connection;

use crate::error::{Error, Result};
use crate::platform::write_guard::platform_write;

/// The key of the database generation.
pub const GENERATION: &str = "generation";

/// The key of the chart of accounts version.
pub const CHART_VERSION: &str = "chart_version";

/// The key of the database id in its server's catalog.
pub const BASE_ID: &str = "base.id";

/// The key of the database name.
pub const BASE_NAME: &str = "base.name";

/// The key of the template the database was created or last reset from (`empty`, `demo_trade`, …).
pub const BASE_TEMPLATE: &str = "base.template";

/// The key of the database permissions version.
pub const ACCESS_VERSION: &str = "access.version";

/// The key of the applied system role seed version.
pub const ACCESS_SEED_VERSION: &str = "access.seed_version";

/// The key of the build revision that brought the database up to date.
pub const REVISION: &str = "revision";

/// The key of the release version that brought the database up to date.
pub const RELEASE: &str = "release";

/// An SQL expression for a new random UUID (version 4, lowercase), as a literal for `concat!`, so
/// that the migration and [`renew_generation`] make the generation the same way.
macro_rules! generation_sql {
    () => {
        "lower(hex(randomblob(4))) || '-' || lower(hex(randomblob(2))) || '-4' \
         || substr(lower(hex(randomblob(2))), 2) || '-' \
         || substr('89ab', 1 + (random() & 3), 1) || substr(lower(hex(randomblob(2))), 2) \
         || '-' || lower(hex(randomblob(6)))"
    };
}
pub(crate) use generation_sql;

fn value(conn: &Connection, key: &str) -> Result<String> {
    use rusqlite::OptionalExtension;
    conn.prepare_cached("SELECT value FROM sys_core_base_meta WHERE key = ?1")?
        .query_row([key], |r| r.get(0))
        .optional()?
        .ok_or_else(|| Error::internal(format!("у базі немає запису sys_core_base_meta «{key}»")))
}

/// The database generation.
pub fn generation(conn: &Connection) -> Result<String> {
    value(conn, GENERATION)
}

/// The chart of accounts version of the database.
pub fn chart_version(conn: &Connection) -> Result<i64> {
    let v = value(conn, CHART_VERSION)?;
    v.parse().map_err(|_| {
        Error::internal(format!(
            "sys_core_base_meta «{CHART_VERSION}» не число: {v}"
        ))
    })
}

/// The permissions version of the database.
pub fn access_version(conn: &Connection) -> Result<i64> {
    let v = value(conn, ACCESS_VERSION)?;
    v.parse().map_err(|_| {
        Error::internal(format!(
            "sys_core_base_meta «{ACCESS_VERSION}» не число: {v}"
        ))
    })
}

/// Increments the permissions version of the database in the transaction of `conn` (a rollback
/// undoes it together with the role change).
pub fn bump_access_version(conn: &Connection) -> Result<()> {
    let n = platform_write(|| {
        conn.execute(
            "UPDATE sys_core_base_meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = ?1",
            [ACCESS_VERSION],
        )
    })?;
    if n != 1 {
        return Err(Error::internal(format!(
            "у базі немає запису sys_core_base_meta «{ACCESS_VERSION}»"
        )));
    }
    Ok(())
}

/// Increments the chart of accounts version in the transaction of `conn`. The account writer
/// (`WriteCtx::upsert_account`) does this on every write of `pri_core_accounts`, in its own code,
/// not in a trigger; a rollback undoes it together with the change.
pub fn bump_chart_version(conn: &Connection) -> Result<()> {
    let n = platform_write(|| {
        conn.execute(
            "UPDATE sys_core_base_meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = ?1",
            [CHART_VERSION],
        )
    })?;
    if n != 1 {
        return Err(Error::internal(format!(
            "у базі немає запису sys_core_base_meta «{CHART_VERSION}»"
        )));
    }
    Ok(())
}

/// The version of the system role seed applied to the database (`None` if never applied).
pub fn access_seed_version(conn: &Connection) -> Result<Option<String>> {
    use rusqlite::OptionalExtension;
    Ok(conn
        .prepare_cached("SELECT value FROM sys_core_base_meta WHERE key = ?1")?
        .query_row([ACCESS_SEED_VERSION], |r| r.get(0))
        .optional()?)
}

/// Stores the version of the system role seed applied to the database.
pub fn set_access_seed_version(conn: &Connection, version: &str) -> Result<()> {
    platform_write(|| {
        conn.execute(
            "INSERT INTO sys_core_base_meta(key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![ACCESS_SEED_VERSION, version],
        )
    })?;
    Ok(())
}

/// Gives the database a new generation and returns it, for use after its file was restored from a
/// copy or imported (a reset gets one from the migration, which re-creates the table).
pub fn renew_generation(conn: &Connection) -> Result<String> {
    let sql = concat!(
        "UPDATE sys_core_base_meta SET value = ",
        generation_sql!(),
        " WHERE key = 'generation'"
    );
    let n = platform_write(|| conn.execute(sql, []))?;
    if n != 1 {
        return Err(Error::internal(
            "у базі немає запису sys_core_base_meta «generation»",
        ));
    }
    generation(conn)
}

/// The identity of a database ([`set_identity`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Identity<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub template: &'a str,
}

/// The identity stored in a database: each key is absent if no server has written it there.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoredIdentity {
    pub id: Option<String>,
    pub name: Option<String>,
    pub template: Option<String>,
}

/// Writes the identity of the database: all three keys in one statement.
pub fn set_identity(conn: &Connection, identity: &Identity<'_>) -> Result<()> {
    platform_write(|| {
        conn.execute(
            "INSERT INTO sys_core_base_meta(key, value) VALUES (?1, ?2), (?3, ?4), (?5, ?6)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![
                BASE_ID,
                identity.id,
                BASE_NAME,
                identity.name,
                BASE_TEMPLATE,
                identity.template
            ],
        )
    })?;
    Ok(())
}

/// The key that records for which norms the closed months of the database were last closed again
/// after an upgrade: that re-closing runs only when the build's key differs
/// (`server::upgrade::reclose_key`), not on every restart.
pub const RECLOSED_FOR: &str = "reclosed_for";

/// The norms key of the last re-closing after an upgrade ([`RECLOSED_FOR`]); `None` if there has
/// been none.
pub fn reclosed_for(conn: &Connection) -> Result<Option<String>> {
    Ok(rusqlite::OptionalExtension::optional(
        conn.prepare_cached("SELECT value FROM sys_core_base_meta WHERE key = ?1")?
            .query_row([RECLOSED_FOR], |r| r.get(0)),
    )?)
}

/// Records that the re-closing after an upgrade was done for the norms of `key`.
pub fn set_reclosed_for(conn: &Connection, key: &str) -> Result<()> {
    put(conn, RECLOSED_FOR, key)
}

/// Sets the row `key` of `sys_core_base_meta` to `value`. This module is the only writer of the
/// table (`Writer::Service`, the `writer-sql` check): the other owners of a key (the closing with
/// its journals and marks, the change feed) write it through here.
pub(crate) fn put(conn: &Connection, key: &str, value: &str) -> Result<()> {
    platform_write(|| {
        conn.execute(
            "INSERT INTO sys_core_base_meta(key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![key, value],
        )
    })?;
    Ok(())
}

/// Removes the row `key` of `sys_core_base_meta` ([`put`]).
pub(crate) fn remove(conn: &Connection, key: &str) -> Result<()> {
    platform_write(|| conn.execute("DELETE FROM sys_core_base_meta WHERE key = ?1", [key]))?;
    Ok(())
}

/// Adds one to the counter in the row `key` of `sys_core_base_meta` (a missing row counts as 0).
pub(crate) fn count_up(conn: &Connection, key: &str) -> Result<()> {
    platform_write(|| {
        conn.execute(
            "INSERT INTO sys_core_base_meta(key, value) VALUES (?1, '1')
             ON CONFLICT(key) DO UPDATE SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT)",
            [key],
        )
    })?;
    Ok(())
}

/// The identity stored in the database, which must have `sys_core_base_meta`.
pub fn stored_identity(conn: &Connection) -> Result<StoredIdentity> {
    let mut stmt =
        conn.prepare_cached("SELECT key, value FROM sys_core_base_meta WHERE key IN (?1, ?2, ?3)")?;
    let rows = stmt.query_map([BASE_ID, BASE_NAME, BASE_TEMPLATE], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    let mut out = StoredIdentity::default();
    for row in rows {
        let (key, value) = row?;
        let value = Some(value).filter(|v| !v.trim().is_empty());
        match key.as_str() {
            BASE_ID => out.id = value,
            BASE_NAME => out.name = value,
            BASE_TEMPLATE => out.template = value,
            _ => {}
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_identity_is_written_and_read_back() {
        let t = crate::accounting::testing::TestApp::new();
        let conn = &t.conn;
        assert_eq!(stored_identity(conn).unwrap(), StoredIdentity::default());
        let before = generation(conn).unwrap();
        set_identity(
            conn,
            &Identity {
                id: "moia-tov-0a1b",
                name: "Моя ТОВ",
                template: "empty",
            },
        )
        .unwrap();
        set_identity(
            conn,
            &Identity {
                id: "moia-tov-0a1b",
                name: "Моя ТОВ (нова назва)",
                template: "demo_trade",
            },
        )
        .unwrap();
        assert_eq!(
            stored_identity(conn).unwrap(),
            StoredIdentity {
                id: Some("moia-tov-0a1b".into()),
                name: Some("Моя ТОВ (нова назва)".into()),
                template: Some("demo_trade".into()),
            }
        );
        // The database identity says nothing about its content.
        assert_eq!(generation(conn).unwrap(), before);
    }
}

/// The revision and release that brought the database up to date ([`REVISION`], [`RELEASE`]), read
/// in one statement; `None` if the database has no metadata yet (a new file).
pub fn revision_and_release(conn: &Connection) -> Result<Option<(Option<String>, Option<String>)>> {
    // No table: a new file, a database whose objects `system.reset` has just dropped (SQLite
    // re-prepares the previously cached statement when it steps it, and it fails there), or a
    // database from before epoch 9 (the full opening path handles it).
    let no_table = |e: &rusqlite::Error| matches!(e, rusqlite::Error::SqliteFailure(_, Some(m)) if m.starts_with("no such table"));
    let read = || -> rusqlite::Result<(Option<String>, Option<String>)> {
        conn.prepare_cached(
            "SELECT (SELECT value FROM sys_core_base_meta WHERE key = 'revision'),
                    (SELECT value FROM sys_core_base_meta WHERE key = 'release')",
        )?
        .query_row([], |r| Ok((r.get(0)?, r.get(1)?)))
    };
    match read() {
        Ok(v) => Ok(Some(v)),
        Err(e) if no_table(&e) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// What opening a database reads from it in one statement ([`revision_release_and_sets`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpeningMeta {
    /// [`REVISION`] (`None` if not recorded).
    pub revision: Option<String>,
    /// [`RELEASE`] (`None` if not recorded).
    pub release: Option<String>,
    /// Versions of the reference data sets applied to the database, `code` → `version`
    /// (`pri_core_reference_sets`).
    pub sets: BTreeMap<String, String>,
    /// The database has triggers (`storage::guards::any`).
    pub guarded: bool,
    /// Its schema catalog has only the rows SQLite writes (`store::PLAIN_CATALOG`).
    pub plain: bool,
}

/// The row of [`revision_release_and_sets`], in the order of [`OpeningMeta`].
type OpeningRow = (Option<String>, Option<String>, String, bool, bool);

/// [`revision_and_release`] plus the versions of the reference data sets applied to the database
/// and what its schema catalog holds, all in one statement: opening a current database reads only
/// this one, which also covers the sets of the store newer than those of the database
/// (`platform::reference::apply::pending_of`). `None`
/// if there is no metadata or no table of sets yet (a database of another revision, which the full
/// path handles).
pub fn revision_release_and_sets(conn: &Connection) -> Result<Option<OpeningMeta>> {
    let no_table = |e: &rusqlite::Error| matches!(e, rusqlite::Error::SqliteFailure(_, Some(m)) if m.starts_with("no such table"));
    let read = || -> rusqlite::Result<OpeningRow> {
        // sql-text: const expressions of the dialect layer
        conn.prepare_cached(&format!(
            "SELECT (SELECT value FROM sys_core_base_meta WHERE key = 'revision'),
                    (SELECT value FROM sys_core_base_meta WHERE key = 'release'),
                    (SELECT json_group_object(code, version) FROM pri_core_reference_sets),
                    {},
                    {}",
            store::HAS_TRIGGERS,
            store::PLAIN_CATALOG
        ))?
        .query_row([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
    };
    match read() {
        Ok((revision, release, sets, guarded, plain)) => {
            let sets: BTreeMap<String, String> = serde_json::from_str(&sets)
                .map_err(|e| Error::internal(format!("pri_core_reference_sets: {e}")))?;
            Ok(Some(OpeningMeta {
                revision,
                release,
                sets,
                guarded,
                plain,
            }))
        }
        Err(e) if no_table(&e) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Records that the build with `revision` and release `release` brought the database up to date (in
/// the upgrade transaction).
pub fn set_revision(conn: &Connection, revision: &str, release: &str) -> Result<()> {
    for (key, value) in [(REVISION, revision), (RELEASE, release)] {
        platform_write(|| {
            conn.execute(
                "INSERT INTO sys_core_base_meta(key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                rusqlite::params![key, value],
            )
        })?;
    }
    Ok(())
}

/// Forgets the revision of the database (`ledgerd bases derived clear`): the next opening takes the
/// full path (migrations, seeders, rebuild of the derived data) and writes it again.
pub fn forget_revision(conn: &Connection) -> Result<()> {
    platform_write(|| conn.execute("DELETE FROM sys_core_base_meta WHERE key = ?1", [REVISION]))?;
    Ok(())
}

/// Whether the release `base` is newer than `build` (`semver`: major, minor, patch; a version with
/// a pre-release part is older than the same version without one). A release that is not
/// `major.minor.patch` is an error: the build writes its own `CARGO_PKG_VERSION`, so only a
/// corrupted database has one.
pub fn release_is_newer(base: &str, build: &str) -> Result<bool> {
    fn parse(v: &str) -> Result<(u64, u64, u64, bool)> {
        let bad = || Error::internal(format!("версія релізу «{v}» — не major.minor.patch"));
        // `+…` — build metadata, not compared
        let version = match v.split_once('+') {
            Some((version, _)) => version,
            None => v,
        };
        let (core, release) = match version.split_once('-') {
            Some((c, _)) => (c, false),
            None => (version, true),
        };
        let numbers = core
            .split('.')
            .map(|p| p.parse::<u64>().map_err(|_| bad()))
            .collect::<Result<Vec<_>>>()?;
        match numbers[..] {
            [major, minor, patch] => Ok((major, minor, patch, release)),
            _ => Err(bad()),
        }
    }
    Ok(parse(base)? > parse(build)?)
}

#[cfg(test)]
mod release_tests {
    use super::release_is_newer;

    fn release_is_newer_ok(base: &str, build: &str) -> bool {
        release_is_newer(base, build).expect("releases of major.minor.patch")
    }

    #[test]
    fn a_release_that_is_not_major_minor_patch_is_an_error() {
        assert!(release_is_newer("0.22", "0.21.0").is_err());
        assert!(release_is_newer("0.22.0", "x.1.0").is_err());
    }

    #[test]
    fn a_release_is_newer_by_its_numbers() {
        assert!(release_is_newer_ok("0.22.0", "0.21.5"));
        assert!(release_is_newer_ok("1.0.0", "0.99.99"));
        assert!(release_is_newer_ok("0.22.0", "0.22.0-rc.1"));
        assert!(!release_is_newer_ok("0.21.0", "0.21.0"));
        assert!(!release_is_newer_ok("0.21.0", "0.22.0"));
        assert!(release_is_newer_ok("0.10.0", "0.9.0"));
    }
}
