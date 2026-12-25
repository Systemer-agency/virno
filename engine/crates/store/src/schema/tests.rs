//! A release snapshot, the database created from it, and the generated simple migrations.

use super::*;
use crate::{Migration, migrate, open_in_memory};

/// The table as the release declared it.
const AT_RELEASE: Table = crate::table! {
    tier: Primary, owner: core, entity: probe_items,
    columns: { id: Text [pk], name: Text },
    indexes: [ix("name", &["name"])],
    writer: Settings,
};

/// The same table as declared after the release: a column added at the end, the index now on two
/// columns, and a new index.
const LATER: Table = crate::table! {
    tier: Primary, owner: core, entity: probe_items,
    columns: { id: Text [pk], name: Text, note: Text [null] },
    indexes: [ix("name", &["name", "id"]), ix("note", &["note"])],
    writer: Settings,
};

/// A table newer than the release.
const NEWER: Table = crate::table! {
    tier: Primary, owner: core, entity: probe_newer,
    columns: { id: Integer [pk], at: Text },
    mutability: [AppendOnly],
    refusal: "Не змінюється",
    writer: Settings,
};

/// The snapshot of the release: the schema of [`AT_RELEASE`].
fn release() -> String {
    Snapshot::declared(&[AT_RELEASE]).unwrap().text()
}

/// The schema of `conn` without triggers or the migration ledger.
fn schema(conn: &Connection) -> Snapshot {
    Snapshot::of(conn).unwrap().without_triggers().of_tables(&[
        "pri_core_probe_items",
        "pri_core_probe_newer",
        "led_core_probe_pairs",
    ])
}

fn declared(tables: &[Table]) -> Snapshot {
    Snapshot::declared(tables).unwrap().without_triggers()
}

#[test]
fn the_dump_normalizes_spacing_comments_and_alter_columns() {
    let created = "CREATE TABLE t (\n  a INTEGER PRIMARY KEY, -- the key\n  b TEXT NOT NULL DEFAULT '' CHECK (b IN ('x', 'y'))\n, c TEXT)";
    assert_eq!(
        table_elements(created),
        [
            "a INTEGER PRIMARY KEY",
            "b TEXT NOT NULL DEFAULT '' CHECK (b IN ('x', 'y'))",
            "c TEXT"
        ]
    );
    assert_eq!(
        normalize("CREATE INDEX IF NOT EXISTS i ON t( a ,  b );"),
        "CREATE INDEX i ON t(a, b)"
    );
    let old = Snapshot::parse("table t\n  a INTEGER\n  b TEXT\nindex i: CREATE INDEX i ON t(a)\n");
    let new = Snapshot::parse("table t\n  b TEXT\n  a BIGINT\ntable u\n  x TEXT\n");
    assert_eq!(
        old.difference(&new),
        "- index i\n~ table t\n  - a INTEGER\n  + a BIGINT\n+ table u\n"
    );
}

/// The normalized text tells apart whatever SQLite reads differently: only the spaces of its own
/// syntax are spacing, a literal is kept as it is, and a column is never the suffix of its table.
#[test]
fn texts_that_sqlite_reads_differently_stay_different() {
    let declared = "CREATE TABLE t (a TEXT NOT NULL UNIQUE, b TEXT DEFAULT '') WITHOUT ROWID";
    for other in [
        // Any other space of Unicode is a letter of a name.
        "CREATE TABLE t (a TEXT NOT\u{a0}NULL UNIQUE, b TEXT DEFAULT '') WITHOUT ROWID",
        "CREATE TABLE t (a TEXT NOT NULL\u{2003}UNIQUE, b TEXT DEFAULT '') WITHOUT ROWID",
        "CREATE TABLE t (a TEXT NOT NULL UNIQUE\u{a0}, b TEXT DEFAULT '') WITHOUT ROWID",
        "CREATE TABLE t (a TEXT NOT NULL UNIQUE, b TEXT DEFAULT 'IF NOT EXISTS ') WITHOUT ROWID",
        "CREATE TABLE t (a TEXT NOT NULL UNIQUE, b TEXT DEFAULT ' ') WITHOUT ROWID",
        "CREATE TABLE t (a TEXT NOT NULL UNIQUE, b TEXT DEFAULT '', WITHOUT ROWID)",
    ] {
        assert_ne!(table_elements(other), table_elements(declared), "{other}");
    }
    assert_ne!(
        table_elements("CREATE TABLE t (a TEXT, STRICT)"),
        table_elements("CREATE TABLE t (a TEXT) STRICT")
    );
    let index = "CREATE INDEX i ON t(a) WHERE b <> ''";
    for other in [
        "CREATE INDEX i ON t(a) WHERE b <> 'IF NOT EXISTS '",
        "CREATE INDEX i ON t(a) WHERE b <> ''\u{a0}",
    ] {
        assert_ne!(normalize(other), normalize(index), "{other}");
    }
    // The spacing of SQLite and the words of a statement that creates.
    assert_eq!(
        table_elements(
            "CREATE TABLE IF NOT EXISTS t(\n\ta TEXT\r\n NOT\x0c NULL UNIQUE ,b TEXT DEFAULT '' )\nWITHOUT  ROWID ;"
        ),
        table_elements(declared)
    );
    for what in ["TABLE", "INDEX", "UNIQUE INDEX", "TRIGGER", "VIRTUAL TABLE"] {
        assert_eq!(
            normalize(&format!("CREATE  {what}\nIF NOT EXISTS  x y")),
            format!("CREATE {what} x y")
        );
    }
}

/// A snapshot's text parses back to the same snapshot, and its DDL builds the same schema: a
/// snapshot is a source that a database is created from, not only a reference to compare with.
#[test]
fn a_snapshot_reads_back_and_its_ddl_builds_the_same_schema() {
    const KEYED: Table = crate::table! {
        tier: Ledger, owner: core, entity: probe_pairs,
        columns: { a: Text, b: Integer [null default(0) check("b >= 0")] },
        primary_key: [a, b],
        constraints: [check("a <> ''")],
        without_rowid: true,
        indexes: [ix("b", &["b"]).unique().partial("b > 0")],
        mutability: [AppendOnly],
        refusal: "Пари не змінюються",
        writer: Ledger,
    };
    let snapshot = Snapshot::declared(&[AT_RELEASE, KEYED]).unwrap();
    assert_eq!(Snapshot::parse(&snapshot.text()), snapshot);
    let conn = open_in_memory().unwrap();
    for name in ["pri_core_probe_items", "led_core_probe_pairs"] {
        for sql in snapshot.ddl_of(name).unwrap() {
            conn.execute_batch(&sql).unwrap();
        }
    }
    assert_eq!(schema(&conn), snapshot.without_triggers());
    assert_eq!(snapshot.ddl_of("pri_core_absent"), None);
}

/// A fresh database is built from the release snapshot, not from today's declarations. It does not
/// have the column the declaration gained after the release (if it did, a later `ADD COLUMN` would
/// fail), and the test «схема = оголошення» sees the difference.
#[test]
fn a_fresh_base_is_its_snapshot_not_its_declarations() {
    let snapshot: &'static str = Box::leak(release().into_boxed_str());
    let tables: &'static [Table] = &[LATER];
    let mut conn = open_in_memory().unwrap();
    migrate(&mut conn, &[Migration::base("t_001", snapshot, tables, "")]).unwrap();
    assert_eq!(schema(&conn), declared(&[AT_RELEASE]));
    assert_ne!(
        schema(&conn).difference(&declared(&[LATER])),
        "",
        "a declaration changed without a migration differs from the base"
    );
}

/// A table newer than the release is not in the database: a later migration adds it.
#[test]
fn a_table_newer_than_the_snapshot_is_not_in_the_base() {
    let snapshot: &'static str = Box::leak(release().into_boxed_str());
    let tables: &'static [Table] = &[LATER, NEWER];
    let mut conn = open_in_memory().unwrap();
    migrate(&mut conn, &[Migration::base("t_001", snapshot, tables, "")]).unwrap();
    assert!(
        Snapshot::of(&conn)
            .unwrap()
            .get(Kind::Table, NEWER.name())
            .is_none()
    );
}

#[test]
fn the_simple_changes_are_generated_from_the_declarations() {
    let before = Snapshot::parse(&release());
    assert_eq!(
        changes(&before, &[LATER, NEWER]).unwrap(),
        [
            "ALTER TABLE pri_core_probe_items ADD COLUMN note TEXT",
            "DROP INDEX pri_core_probe_items__ix_name",
            "CREATE INDEX pri_core_probe_items__ix_name ON pri_core_probe_items(name, id)",
            "CREATE INDEX pri_core_probe_items__ix_note ON pri_core_probe_items(note)",
            &NEWER.create_table(false),
        ]
    );
    assert_eq!(
        changes(&before, &[AT_RELEASE]).unwrap(),
        Vec::<String>::new()
    );
    // An index the declaration no longer has is dropped.
    const WITHOUT_INDEX: Table = crate::table! {
        tier: Primary, owner: core, entity: probe_items,
        columns: { id: Text [pk], name: Text },
        writer: Settings,
    };
    assert_eq!(
        changes(&before, &[WITHOUT_INDEX]).unwrap(),
        ["DROP INDEX pri_core_probe_items__ix_name"]
    );
}

/// A fresh database and one upgraded from the release take the same path (the snapshot, then the
/// generated migration), and both end up matching their declarations.
#[test]
fn a_generated_migration_brings_a_fresh_and_an_updated_base_to_the_declarations() {
    let snapshot: &'static str = Box::leak(release().into_boxed_str());
    let statements = changes(&Snapshot::parse(snapshot), &[LATER, NEWER]).unwrap();
    let file: &'static str = Box::leak(
        format!(
            "-- the generated migrations\n{}",
            generated_block("t_002", &statements)
        )
        .into_boxed_str(),
    );
    const OLD: &[Table] = &[AT_RELEASE];
    const NOW: &[Table] = &[LATER, NEWER];
    let base_then = Migration::base("t_001", snapshot, OLD, "");
    let base_now = Migration::base("t_001", snapshot, NOW, "");
    let generated = Migration::generated("t_002", file, "probe.sql", NOW);
    // updated: the database of the release, then this build
    let mut updated = open_in_memory().unwrap();
    migrate(&mut updated, &[base_then]).unwrap();
    updated
        .execute_batch("INSERT INTO pri_core_probe_items(id, name) VALUES ('1', 'перший')")
        .unwrap();
    migrate(&mut updated, &[base_now, generated]).unwrap();
    // fresh: created directly by this build
    let mut fresh = open_in_memory().unwrap();
    migrate(&mut fresh, &[base_now, generated]).unwrap();
    assert_eq!(schema(&fresh), declared(NOW));
    assert_eq!(schema(&updated), declared(NOW));
    let kept: String = updated
        .query_row("SELECT name FROM pri_core_probe_items", [], |r| r.get(0))
        .unwrap();
    assert_eq!(kept, "перший");
}

#[test]
fn a_change_that_is_not_simple_is_refused() {
    let before = Snapshot::parse(&release());
    const RETYPED: Table = crate::table! {
        tier: Primary, owner: core, entity: probe_items,
        columns: { id: Text [pk], name: Integer },
        writer: Settings,
    };
    const REQUIRED: Table = crate::table! {
        tier: Primary, owner: core, entity: probe_items,
        columns: { id: Text [pk], name: Text, code: Text },
        indexes: [ix("name", &["name"])],
        writer: Settings,
    };
    const CHECKED: Table = crate::table! {
        tier: Primary, owner: core, entity: probe_items,
        columns: { id: Text [pk], name: Text },
        constraints: [check("name <> ''")],
        indexes: [ix("name", &["name"])],
        writer: Settings,
    };
    const IN_THE_MIDDLE: Table = crate::table! {
        tier: Primary, owner: core, entity: probe_items,
        columns: { id: Text [pk], note: Text [null], name: Text },
        indexes: [ix("name", &["name"])],
        writer: Settings,
    };
    const KEYED: Table = crate::table! {
        tier: Primary, owner: core, entity: probe_items,
        columns: { id: Text [pk], name: Text, code: Text [null unique] },
        indexes: [ix("name", &["name"])],
        writer: Settings,
    };
    for t in [RETYPED, REQUIRED, CHECKED, IN_THE_MIDDLE, KEYED] {
        let err = changes(&before, &[t]).unwrap_err();
        assert_eq!(err.table, "pri_core_probe_items");
        assert!(
            err.to_string()
                .contains("потрібна міграція, написана вручну"),
            "{err}"
        );
    }
}

#[test]
fn a_generated_migration_without_its_text_fails() {
    let snapshot: &'static str = Box::leak(release().into_boxed_str());
    const NOW: &[Table] = &[LATER];
    let mut conn = open_in_memory().unwrap();
    let err = migrate(
        &mut conn,
        &[
            Migration::base("t_001", snapshot, NOW, ""),
            Migration::generated("t_002", "-- nothing yet\n", "probe.sql", NOW),
        ],
    )
    .unwrap_err();
    assert!(matches!(err, crate::Error::Migration { ref id, .. } if id == "t_002"));
    assert_eq!(
        generated_text("-- migration a\nX;\n-- migration b\nY;\nZ;\n", "b").as_deref(),
        Some("Y;\nZ;")
    );
}

/// The text of a generated migration is generated once, from the schema that the migrations before
/// it build: a migration whose text is already stored is not generated again.
#[test]
fn the_missing_texts_are_generated_from_the_schema_before_them() {
    let snapshot: &'static str = Box::leak(release().into_boxed_str());
    const NOW: &[Table] = &[LATER, NEWER];
    let base = Migration::base("t_001", snapshot, NOW, "");
    let missing = missing_generated(&[
        base,
        Migration::generated("t_002", "", "crates/x/probe.sql", NOW),
    ])
    .unwrap();
    let statements = changes(&Snapshot::parse(snapshot), NOW).unwrap();
    assert_eq!(
        missing,
        [Missing {
            id: "t_002",
            path: "crates/x/probe.sql",
            block: generated_block("t_002", &statements),
        }]
    );
    let file: &'static str = Box::leak(missing[0].block.clone().into_boxed_str());
    assert_eq!(
        missing_generated(&[
            base,
            Migration::generated("t_002", file, "crates/x/probe.sql", NOW)
        ])
        .unwrap(),
        []
    );
    // A change that is not simple is reported, not generated.
    const RETYPED: &[Table] = &[crate::table! {
        tier: Primary, owner: core, entity: probe_items,
        columns: { id: Text [pk], name: Integer },
        writer: Settings,
    }];
    let err = missing_generated(&[base, Migration::generated("t_002", "", "p.sql", RETYPED)])
        .unwrap_err();
    assert!(
        matches!(err, GenerateError::NotSimple { id: "t_002", .. }),
        "{err}"
    );
}

/// The freeze file: no line means not frozen; one line with a tag and two hashes means frozen; any
/// other line, or a second one, is an error rather than a silent «not frozen».
#[test]
fn the_freeze_is_one_line_of_a_tag_and_two_hashes() {
    let a = "a".repeat(64);
    let b = "0123456789abcdef".repeat(4);
    assert_eq!(Freeze::parse("# not yet\n\n").unwrap(), None);
    let text = format!("# the freeze\nv0.23.0 {a} {b}\n");
    assert_eq!(
        Freeze::parse(&text).unwrap(),
        Some(Freeze {
            tag: "v0.23.0",
            bases: &a,
            catalog: &b,
        })
    );
    for bad in [
        format!("v0.23.0 {a}"),
        format!("v0.23.0 {a} {}", &b[1..]),
        format!("v0.23.0 {a} {}", "g".repeat(64)),
        format!("v0.23.0 {a} {b}\nv0.24.0 {a} {b}"),
    ] {
        assert!(Freeze::parse(&bad).is_err(), "{bad}");
    }
}
