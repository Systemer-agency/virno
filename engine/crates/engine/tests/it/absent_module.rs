//! The portability of a database: a database in which an over-ledger module worked opens in a build
//! without it. The migrations of the module are kept, its tables and rows stay as they are, its
//! cards and documents are read-only («модуль … не підключено»); back in a build with the module,
//! its data are whole. A migration that this build does not know, belonging to the core, a
//! regulated module or a module the build has, means a newer schema (`store::Error::NewerSchema`).

use engine::app::Seed;
use engine::prelude::*;
use engine::testing::TestApp;
use pretty_assertions::assert_eq;
use rusqlite::Connection;

/// The module's table: opening without the module must not touch its rows.
const NOTES: &[engine::storage::Table] =
    &[engine::table! { tier: Primary, owner: proj, entity: notes }];

/// The module's base schema: its id names its owner (`<module>_e9_NNN`).
const SCHEMA: &[Migration] = &[Migration::new(
    "proj_e9_001",
    "CREATE TABLE pri_proj_notes (id TEXT PRIMARY KEY, note TEXT NOT NULL)",
)];

/// A later migration of the module.
const SCHEMA_2: &[Migration] = &[Migration::new(
    "proj_e9_002",
    "CREATE INDEX pri_proj_notes__ix_note ON pri_proj_notes(note)",
)];

/// The module's plan register.
const PLAN: &str = "proj.plan";

fn project() -> CatalogTypeMeta {
    CatalogTypeMeta::of("proj.project", "Проєкт", "Проєкти")
}

/// A module over the books with a migration, a table and a catalog (a module over the books
/// declares no document: `engine::platform::extension_module::findings`).
struct Proj {
    tier_extension: bool,
    migrations: &'static [&'static [Migration]],
}

impl Module for Proj {
    fn manifest(&self) -> Manifest {
        let m = Manifest::new("proj", "Проєкти")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests();
        if self.tier_extension {
            m.extension()
        } else {
            m
        }
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        m.tables(NOTES);
        for ms in self.migrations {
            m.migrations(ms);
        }
        m.catalog(project());
        // The plan of the module is a register that the closing does not read.
        m.register(
            engine::InfoRegisterDef::new(
                PLAN,
                "План проєктів",
                engine::Overlap::Exclusive,
                engine::typed::DataClass::Protected,
            )
            .dim("project", "Проєкт", None)
            .value(engine::FieldMeta::string("amount", "Сума")),
        );
        m.seed(Seed::run("proj.seed", |tx| {
            tx.write_own(NOTES[0], None, ChangeFrom::Start, |own| {
                own.execute(
                    "INSERT INTO pri_proj_notes (id, note) VALUES ('n1', 'перша нотатка')",
                    [],
                )
            })?;
            // A plan record in the database for January (a month that the tests close).
            tx.set_info(
                PLAN,
                None,
                engine::testing::date("2026-01-01"),
                &["alpha"],
                json!({"amount": "1500.00"}),
                None,
            )?;
            Ok(())
        }));
    }
}

const EXTENSION: Proj = Proj {
    tier_extension: true,
    migrations: &[SCHEMA],
};

/// The engine with the module.
fn with_module(module: Proj) -> TestApp {
    TestApp::builder().module(module).build()
}

/// The engine without it.
fn without_module() -> engine::App {
    TestApp::builder().try_build().expect("build")
}

/// Opens the database of `conn` with `app` (as the server opens a file with another build).
fn reopen(app: &engine::App, conn: &mut Connection) -> engine::Result<()> {
    app.prepare_connection(conn)?;
    app.init(conn)?;
    Ok(())
}

fn call(app: &engine::App, conn: &mut Connection, method: &str, params: Value) -> Value {
    match app.call(conn, method, params.clone()) {
        Ok((v, _)) => v,
        Err(e) => panic!("{method}({params}) failed: {e}"),
    }
}

fn call_err(app: &engine::App, conn: &mut Connection, method: &str, params: Value) -> String {
    match app.call(conn, method, params.clone()) {
        Ok((v, _)) => panic!("{method}({params}) unexpectedly succeeded: {v}"),
        Err(e) => e.to_string(),
    }
}

/// Everything the database holds for the module: its table, its cards and documents in the shared
/// tables of the core, its versions, its migrations and its seeder.
fn module_rows(conn: &Connection) -> Vec<String> {
    let mut out = Vec::new();
    for sql in [
        "SELECT id || '|' || note FROM pri_proj_notes ORDER BY id",
        "SELECT id || '|' || type || '|' || name || '|' || data || '|' || version || '|' \
         || deletion_mark || '|' || updated_at FROM pri_core_catalog_items WHERE type LIKE 'proj.%' ORDER BY id",
        "SELECT CAST(count(*) AS TEXT) FROM pri_core_catalog_versions v JOIN pri_core_catalog_items c \
         ON c.id = v.item_id WHERE c.type LIKE 'proj.%'",
        "SELECT group_concat(id) FROM sys_core_migrations WHERE id LIKE 'proj_%'",
        "SELECT group_concat(name) FROM sys_core_seeders WHERE name LIKE 'proj.%'",
        "SELECT group_concat(name) FROM sqlite_master WHERE tbl_name = 'pri_proj_notes'",
    ] {
        let mut stmt = conn.prepare(sql).unwrap_or_else(|e| panic!("{sql}: {e}"));
        let rows = stmt
            .query_map([], |r| {
                r.get::<_, Option<String>>(0).map(Option::unwrap_or_default)
            })
            .unwrap()
            .collect::<rusqlite::Result<Vec<String>>>()
            .unwrap();
        out.push(format!("{sql}\n  {}", rows.join("\n  ")));
    }
    out
}

/// A database with the module's data: its card and a row of its table.
fn base_with_data() -> (TestApp, Id) {
    let mut t = with_module(EXTENSION);
    let project = Id::parse(
        t.ok(
            "catalog.save",
            json!({"type": "proj.project", "item": {"name": "Проєкт «Альфа»", "data": {}}}),
        )["id"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    (t, project)
}

/// The status of January 2026 of `org` (`closing.month.list`).
fn january(app: &engine::App, conn: &mut Connection, org: Id) -> Value {
    call(
        app,
        conn,
        "closing.month.list",
        json!({"org": org, "year": 2026}),
    )["months"][0]["status"]
        .clone()
}

/// The closing does not depend on an over-ledger module: the records of its register (`Protected`)
/// are not an input of the closing, either with the module or in a build without it. A month closed
/// with the module, with its plan in that month, stays closed when the database opens without the
/// module, and when it opens with it again.
#[test]
fn a_month_closed_with_a_module_over_the_books_stays_closed_without_it() {
    let (mut t, _) = base_with_data();
    let org = t.org("ТОВ «Проєкти»");
    t.manual(org, "2026-01-15", &[("361", "703", "1000")]);
    let r = t.close_month(json!({"org": org, "period": "2026-01"}));
    assert_eq!(r["closed"], true, "{r:#}");
    let app = t.app.clone();
    assert_eq!(january(&app, &mut t.conn, org), "CLOSED");
    let mut conn = std::mem::replace(&mut t.conn, store::open_in_memory().unwrap());

    let bare = without_module();
    reopen(&bare, &mut conn).expect("the base opens without the module over the books");
    assert_eq!(
        january(&bare, &mut conn, org),
        "CLOSED",
        "the records of the plan of the absent module are not read by the closing"
    );

    let back = with_module(EXTENSION).app;
    reopen(&back, &mut conn).expect("the base opens with the module again");
    assert_eq!(january(&back, &mut conn, org), "CLOSED");
}

/// The database opens without the module and its data stay; the module is absent, and its data are
/// read-only; back with the module, everything is whole and writable again.
#[test]
fn a_base_opens_without_a_module_over_the_books_and_keeps_its_data() {
    let (mut t, project) = base_with_data();
    let before = module_rows(&t.conn);
    assert_eq!(t.app.absent_modules(&t.conn).unwrap(), vec![]);
    let mut conn = std::mem::replace(&mut t.conn, store::open_in_memory().unwrap());

    // A build without the module opens the database and touches nothing of the module.
    let bare = without_module();
    reopen(&bare, &mut conn).expect("the base opens without the module over the books");
    assert_eq!(module_rows(&conn), before);
    let absent = bare.absent_modules(&conn).unwrap();
    assert_eq!(
        absent
            .iter()
            .map(|m| (m.code.as_str(), m.label.as_str()))
            .collect::<Vec<_>>(),
        vec![("proj", "Проєкти")]
    );
    assert!(absent[0].notice.contains("не підключено"), "{absent:?}");
    // On a second opening by the same build the database is current, which takes one statement.
    assert!(bare.is_current(&conn).unwrap());

    // read: the card answers, marked read only
    let card = call(
        &bare,
        &mut conn,
        "catalog.get",
        json!({"type": "proj.project", "id": project}),
    );
    assert_eq!(card["name"], "Проєкт «Альфа»", "{card:#}");
    assert!(
        card["warnings"][0]["message"]
            .as_str()
            .is_some_and(|m| m.contains("Модуль «Проєкти» не підключено")),
        "{card:#}"
    );

    // write: refused with the text
    let refused = |e: String| {
        assert!(
            e.contains("Модуль «Проєкти» не підключено"),
            "the refusal names the module: {e}"
        );
    };
    refused(call_err(
        &bare,
        &mut conn,
        "catalog.save",
        json!({"type": "proj.project", "item": {"id": project, "name": "Проєкт «Бета»", "data": {}}}),
    ));
    refused(call_err(
        &bare,
        &mut conn,
        "catalog.save",
        json!({"type": "proj.project", "item": {"name": "Проєкт «Гамма»", "data": {}}}),
    ));
    refused(call_err(
        &bare,
        &mut conn,
        "catalog.markDeleted",
        json!({"type": "proj.project", "id": project, "mark": true}),
    ));

    // The books: the check of the integrity does not fail on the module rows.
    let check = call(&bare, &mut conn, "integrity.start", json!({}));
    assert_eq!(check["ok"], true, "{check:#}");
    assert_eq!(module_rows(&conn), before, "nothing of the module changed");

    // Back with the module: everything whole, the module ordinary again.
    let full = with_module(EXTENSION);
    reopen(&full.app, &mut conn).expect("the base opens with the module again");
    assert_eq!(module_rows(&conn), before);
    assert_eq!(full.app.absent_modules(&conn).unwrap(), vec![]);
    let card = call(
        &full.app,
        &mut conn,
        "catalog.get",
        json!({"type": "proj.project", "id": project}),
    );
    assert!(card.get("warnings").is_none(), "{card:#}");
    call(
        &full.app,
        &mut conn,
        "catalog.save",
        json!({"type": "proj.project", "item": {"id": project, "name": "Проєкт «Бета»", "data": {}, "version": card["version"]}}),
    );
}

/// A later migration of an over-ledger module that the build lacks is kept too: a build with a
/// newer version of the module upgraded the database.
#[test]
fn a_newer_migration_of_an_absent_module_over_the_books_is_kept() {
    let mut t = with_module(Proj {
        tier_extension: true,
        migrations: &[SCHEMA, SCHEMA_2],
    });
    let mut conn = std::mem::replace(&mut t.conn, store::open_in_memory().unwrap());
    reopen(&without_module(), &mut conn).expect("opens");
    // The build with the older version of the module: its newer migration is a newer schema.
    let older = with_module(EXTENSION);
    let err = reopen(&older.app, &mut conn).unwrap_err().to_string();
    assert!(
        err.contains("новішою версією") && err.contains("proj_e9_002"),
        "{err}"
    );
}

/// A migration of a regulated module that the build lacks means a newer schema.
#[test]
fn an_unknown_migration_of_a_regulated_module_is_a_newer_schema() {
    let mut t = with_module(Proj {
        tier_extension: false,
        migrations: &[SCHEMA],
    });
    let mut conn = std::mem::replace(&mut t.conn, store::open_in_memory().unwrap());
    let err = reopen(&without_module(), &mut conn)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("Базу створено новішою версією програми") && err.contains("proj_e9_001"),
        "{err}"
    );
    assert!(
        without_module().absent_modules(&conn).unwrap().is_empty(),
        "a regulated module is never «absent»"
    );
}

/// A migration of the core that the build does not know means a newer schema, even when an
/// over-ledger module is absent.
#[test]
fn an_unknown_migration_of_the_core_is_a_newer_schema() {
    let mut t = with_module(EXTENSION);
    t.conn
        .execute(
            "INSERT INTO sys_core_migrations(id) VALUES ('engine_e9_999')",
            [],
        )
        .unwrap();
    let mut conn = std::mem::replace(&mut t.conn, store::open_in_memory().unwrap());
    let err = reopen(&without_module(), &mut conn)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("Базу створено новішою версією програми")
            && err.contains("engine_e9_999")
            && !err.contains("proj_e9_001"),
        "{err}"
    );
}

/// The database records the tier of every module it has seen; the build writes it on opening.
#[test]
fn the_base_records_the_modules_of_the_build() {
    let t = with_module(EXTENSION);
    let tier: String = t
        .conn
        .query_row(
            "SELECT tier FROM sys_core_modules WHERE code = 'proj'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(tier, "EXTENSION");
    let engine: String = t
        .conn
        .query_row(
            "SELECT tier FROM sys_core_modules WHERE code = 'engine'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(engine, "LEDGER");
}

/// An over-ledger module as `module-sdk` makes one: no migration, no seeder, no table of its own;
/// its catalog and its register live in the shared tables of the core.
struct Light;

impl Module for Light {
    fn manifest(&self) -> Manifest {
        Manifest::new("light", "Легкий модуль")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
            .extension()
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        m.catalog(CatalogTypeMeta::of("light.item", "Елемент", "Елементи"));
        m.register(
            engine::InfoRegisterDef::new(
                "light.plan",
                "План",
                engine::Overlap::Exclusive,
                engine::typed::DataClass::Protected,
            )
            .dim("item", "Елемент", None)
            .value(engine::FieldMeta::string("amount", "Сума")),
        );
    }
}

/// A database made by a build without an over-ledger module and opened by a build with it records
/// the module even when nothing of its schema changes (a module of `module-sdk` brings no
/// migration), so a later build without the module treats its data as data of an absent module.
#[test]
fn a_base_learns_a_module_over_the_books_that_brings_no_migration() {
    let mut t = TestApp::builder().build();
    let mut conn = std::mem::replace(&mut t.conn, store::open_in_memory().unwrap());
    let with = TestApp::builder().module(Light).try_build().expect("build");
    reopen(&with, &mut conn).expect("opens with the module");
    let bare = without_module();
    reopen(&bare, &mut conn).expect("opens without the module");
    assert_eq!(
        bare.absent_modules(&conn)
            .unwrap()
            .iter()
            .map(|m| m.code.as_str())
            .collect::<Vec<_>>(),
        vec!["light"],
        "the base knows the module it was opened with"
    );
}
