//! The base schema of the core, format epoch 9. One migration, [`BASE`], creates every table and
//! index of the engine in a new database **from the snapshot of the release** [`SNAPSHOT`]
//! (`store::Migration::base`: the tables of [`crate::platform::storage::tables`] as the snapshot
//! holds them, none written here) and writes the rows every database needs (the user «Система», the
//! rows of `sys_core_base_meta`). The migrations of epoch 8 (`engine_e8_001…008`) are folded into
//! it: a database of an older epoch is rejected (`store::check_format`), never converted. The guard
//! triggers are not in a migration: the database opening routine sets them from the `mutability` of
//! the declarations ([`crate::platform::storage::guards`]). Module tables are created by the base
//! migrations of the modules (`<module>_e9_001`), from their declarations.
//!
//! **The snapshot of the release** (`store::schema`): `engine/schema/e9.txt` is the schema of a
//! fresh database of the epoch 9 release and the source of the base migrations of the core and of
//! every module (each takes its tables from it). A fresh database is the snapshot plus the
//! migrations after it, the same path an updated database of the release takes. Until the format is
//! frozen ([`freeze`] is `None`), the snapshot is regenerated from the declarations
//! (`SCHEMA_UPDATE=1`). After that the snapshot is the text of the release, pinned by its SHA-256,
//! and a schema change is a migration after [`BASE`]: a simple one is generated ([`GENERATED`]), a
//! data conversion is written by hand. The test «схема = оголошення» compares a fresh database and
//! a database of the frozen release with the declarations.
//!
//! **The first migration after the freeze** (`engine_e9_002`; for a module `<module>_e9_002`, while
//! its own base migration stays `_e9_001`), appended to [`MIGRATIONS`]:
//!
//! ```text
//! // a new table, a column at the end, an index: the text is generated once into GENERATED
//! Migration::generated("engine_e9_002", GENERATED, GENERATED_PATH, &[tables::SETTINGS]),
//! // anything else (a renamed or retyped column, a new CHECK, a rewritten JSON field): by hand
//! Migration::changing("engine_e9_002", SQL, Touches::Inputs { schema: &[..], inputs: &[..] }),
//! ```
//!
//! **The keys of the stored JSON are only added** after the freeze (`schema/e9.keys.txt`, the
//! edition's test `the_keys_of_the_stored_json_are_only_added`). A version of a document or a card
//! is never rewritten, so a key or a list value that a release has written is read for good.
//!
//! A table that is newer than the freeze is never in a base migration (`Migration::base` takes only
//! what the snapshot holds), so a module added after the freeze also creates its tables with a
//! generated migration.

use store::Migration;

use crate::platform::storage::tables;

/// The id of the core's base migration. It is new in epoch 9, so a build of epoch 8 that opens an
/// epoch 9 database finds a migration it does not know and rejects the database
/// (`store::Error::NewerSchema`) instead of running its seeders over it.
pub const BASE: &str = "engine_e9_001";

/// The rows every database needs, written by [`BASE`] after its tables: the user «Система» (the
/// actor of the seeders and of the release), the database generation, and the versions of the chart
/// of accounts and of the permissions.
const BASE_ROWS: &str = crate::__const_concat!(
    "INSERT INTO pri_core_users(id, name, name_key, kind, created_at, updated_at)
VALUES ('00000000-0000-8000-8000-000000000001', 'Система', 'система', 'SYSTEM',
        strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
INSERT INTO sys_core_base_meta(key, value) VALUES ('generation', ",
    crate::platform::base_meta::generation_sql!(),
    ");
INSERT INTO sys_core_base_meta(key, value) VALUES ('chart_version', '0');
INSERT INTO sys_core_base_meta(key, value) VALUES ('access.version', '0');
"
);

/// The epoch 9 release snapshot: the schema of a fresh database as the release created it
/// (`store::schema::Snapshot`), the source of the base migrations of the core and of the modules.
pub const SNAPSHOT: &str = include_str!("../../schema/e9.txt");

/// The epoch 9 freeze file (`store::schema::Freeze`): one line written by the release that opens
/// the format, and none before that.
pub const FREEZE: &str = include_str!("../../schema/e9.freeze");

/// The release that froze [`SNAPSHOT`] and the first schema of the catalog. `None` if epoch 9 is
/// not frozen yet; the snapshots are then regenerated from the declarations (`SCHEMA_UPDATE=1`). An
/// error if [`FREEZE`] is not one line with a tag and two hashes.
pub fn freeze() -> Result<Option<store::schema::Freeze<'static>>, String> {
    store::schema::Freeze::parse(FREEZE)
}

/// The SHA-256 of a text, in hex: the hash a freeze pins.
pub fn sha256(text: &str) -> String {
    use sha2::Digest;
    hex::encode(sha2::Sha256::digest(text.as_bytes()))
}

/// The texts of the generated migrations of epoch 9 (`store::Migration::generated`): a simple
/// change of a table of the core or of a module after the release of [`SNAPSHOT`].
pub const GENERATED: &str = include_str!("../../schema/e9.generated.sql");

/// [`GENERATED`] as a path relative to `ce/` (the test of the schema writes a missing text).
pub const GENERATED_PATH: &str = "engine/crates/engine/schema/e9.generated.sql";

/// The base schema of the core.
pub const MIGRATIONS: &[Migration] = &[Migration::base(
    BASE,
    SNAPSHOT,
    tables::BASE_SCHEMA,
    BASE_ROWS,
)];

/// Journal and history tables: a module migration must not update or delete their rows or drop
/// their triggers. They include the movement journal (`led_core_journal`) and the explanations of
/// document versions (`platform::explain::store`).
pub const GUARDED_TABLES: &[&str] = &[
    "pri_core_audit_entries",
    "pri_core_audit_operations",
    "pri_core_document_versions",
    "pri_core_catalog_versions",
    "led_core_journal",
    "led_core_explanation_bodies",
    "led_core_doc_explanation_sets",
    "led_core_doc_explanations",
];

/// The engine's own migrations that may touch the guarded tables: the base schema creates them.
pub const GUARD_EXEMPT: &[&str] = &[BASE];

/// The problem of a module migration that writes into the journal or drops its triggers.
pub fn guard_violation(m: &Migration) -> Option<String> {
    if GUARD_EXEMPT.contains(&m.id) {
        return None;
    }
    let sql = m.sql.to_lowercase();
    let touches = GUARDED_TABLES.iter().any(|t| sql.contains(t));
    let writes = [
        "delete",
        "update",
        "drop trigger",
        "drop table",
        "alter table",
    ]
    .iter()
    .any(|w| sql.contains(w));
    (touches && writes).then(|| {
        format!(
            "міграція `{}` змінює таблиці журналу змін або історії версій (лише додавання)",
            m.id
        )
    })
}

#[cfg(test)]
mod tests {
    /// Every generated migration of the core has its text in [`super::GENERATED`] (the schema test
    /// of the full application writes a missing one:
    /// `SCHEMA_UPDATE=1 cargo test -p edition-community --test product -- schema::`); this test
    /// prints the text if it is missing.
    #[test]
    fn the_generated_migrations_of_the_core_have_their_text() {
        let missing = store::schema::missing_generated(super::MIGRATIONS).expect("simple changes");
        assert!(
            missing.is_empty(),
            "{}",
            missing
                .iter()
                .map(|m| format!("{} → {}\n{}", m.id, m.path, m.block))
                .collect::<String>()
        );
    }

    /// The file of the freeze parses; once it has its line, `e9.txt` is the text of the release.
    #[test]
    fn the_snapshot_is_the_text_the_freeze_pinned() {
        if let Some(f) = super::freeze().expect("schema/e9.freeze") {
            assert_eq!(
                super::sha256(super::SNAPSHOT),
                f.bases,
                "schema/e9.txt: знімок заморожено релізом {} — зміна схеми після нього є міграцією \
                 після engine_e9_001 (Migration::generated для простої зміни), а не правкою знімка",
                f.tag
            );
        }
    }
}
