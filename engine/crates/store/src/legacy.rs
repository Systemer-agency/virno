//! The table names of `store` before the `<tier>_<owner>_<entity>` convention (epoch 9). These are
//! deliberately the old names: the one-pass rename of the tables did not cover this file.

/// The ledger of applied migrations of an older program. It is read only to recognize such a
/// database: a database of epoch 8 is rejected (`Error::OldFormat`), and a service database is
/// converted by its owner (`server::catalog::legacy`).
///
/// A catalog of this program also keeps a table with the same name: the guard against older
/// versions (`crate::table::Table::guard_of_older_versions`), with the row of a migration no older
/// program knows.
pub const LEGACY_LEDGER: &str = crate::table::GUARD_NAME;

/// Whether the schema has a table of an older program under its old name (the ledger
/// [`LEGACY_LEDGER`], the tables of an older catalog). This is the only way to ask by a name given
/// as text; for the tables of this program, use [`crate::table_exists`] with their declaration.
pub fn old_table_exists(conn: &rusqlite::Connection, name: &str) -> crate::Result<bool> {
    crate::schema_object_exists(conn, "table", name)
}
