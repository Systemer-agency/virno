//! A database file the server did not write itself (`ledgerd bases adopt`, files put into `bases/`,
//! a backup file) brings its data and none of its code: the triggers and the views of the file are
//! gone before the server writes the first row into it, and the guards of the program are set again.
//! A file whose schema is not the one of the program is not taken at all.

use rusqlite::Connection;
use serde_json::{Value, json};
use server::app_mode::open_state;
use server::catalog::{Catalog, adopt};
use server::paths::Layout;
use server::{AppState, AuthMode, OriginPolicy};
use std::path::Path;

use crate::app_client::{ADMIN_PASSWORD, PASSWORD, with_admin};
use crate::without_session::one;

const PORT: u16 = 17393;
const NAME: &str = "ТОВ «Чужа»";

fn data_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("oblik-foreign-file-")
        .tempdir()
        .expect("temporary data directory")
}

fn start(dir: &Path) -> AppState {
    with_admin(
        open_state(
            crate::build_app(None).expect("app"),
            Layout::new(dir),
            None,
            OriginPolicy::own_origin(PORT),
            PORT,
        )
        .expect("app mode state"),
    )
    .with_auth(AuthMode::Required)
}

/// A database with its first user, logged in: `(id, token)`.
fn base(s: &AppState) -> (String, String) {
    let r = one(
        s,
        None,
        "infobase.create",
        json!({"serverPassword": ADMIN_PASSWORD, "name": NAME, "template": "empty",
               "firstUser": {"name": "Анна Коваль", "password": PASSWORD}}),
    );
    let text = |k: &str| r[k].as_str().expect("text").to_string();
    (text("id"), text("token"))
}

/// The file name of a new backup of `id`.
fn backup(s: &AppState, id: &str, token: &str) -> String {
    one(s, Some(token), "infobase.backup.create", json!({"id": id}))["file"]
        .as_str()
        .expect("file")
        .to_string()
}

/// Logs into `id` as its first user.
fn enter(s: &AppState, id: &str) -> String {
    let users = one(s, None, "auth.user.list", json!({"baseId": id}));
    let user = users["users"][0]["id"].as_str().expect("user").to_string();
    crate::without_session::login(s, id, &user)
}

/// Puts into `file` what a stranger could: triggers on the tables the server writes first, a guard
/// of the program that guards nothing, a view and a unique index of their own.
fn spoil(file: &Path) {
    let c = Connection::open(file).expect("file");
    let (guard, table, _) = store::triggers(&c)
        .expect("triggers")
        .into_iter()
        .find(|(name, _, _)| name.ends_with("__trg_no_delete"))
        .expect("a guard");
    let mut sql = String::from("CREATE TABLE zz_log(what TEXT);");
    for t in [
        "sys_core_base_meta",
        "sys_core_auth_sessions",
        "pri_core_users",
    ] {
        for on in ["INSERT", "UPDATE", "DELETE"] {
            sql.push_str(&format!(
                "CREATE TRIGGER \"zz \"\"{t}\"\" {on}\" AFTER {on} ON {t} \
                 BEGIN INSERT INTO zz_log VALUES ('{t} {on}'); END;"
            ));
        }
    }
    sql.push_str(&format!(
        "DROP TRIGGER {guard};
         CREATE TRIGGER {guard} BEFORE DELETE ON {table} BEGIN SELECT 1; END;
         CREATE VIEW zz_people AS SELECT * FROM pri_core_users;
         CREATE UNIQUE INDEX zz_one_name ON pri_core_users(lower(name));"
    ));
    c.execute_batch(&sql).expect("spoil");
}

/// What the schema of `file` holds besides its tables, by name with the text.
fn code_of(file: &Path) -> Vec<(String, String)> {
    let c = Connection::open(file).expect("file");
    let mut stmt = c
        .prepare(
            "SELECT name, sql FROM sqlite_master
             WHERE type IN ('trigger', 'view', 'index') AND sql IS NOT NULL ORDER BY name",
        )
        .expect("schema");
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .expect("rows")
        .collect::<rusqlite::Result<_>>()
        .expect("rows")
}

/// No trigger of the stranger has run in `file`, and its triggers, views and indexes are those of
/// `clean`, a database the server made itself.
#[track_caller]
fn is_ours(file: &Path, clean: &[(String, String)]) {
    let ran: Vec<String> = {
        let c = Connection::open(file).expect("file");
        let mut stmt = c.prepare("SELECT what FROM zz_log").expect("the log");
        stmt.query_map([], |r| r.get(0))
            .expect("rows")
            .collect::<rusqlite::Result<_>>()
            .expect("rows")
    };
    assert_eq!(ran, Vec::<String>::new(), "a trigger of the file has run");
    let held = code_of(file);
    let extra: Vec<_> = held.iter().filter(|o| !clean.contains(o)).collect();
    let missing: Vec<_> = clean.iter().filter(|o| !held.contains(o)).collect();
    assert!(
        extra.is_empty() && missing.is_empty(),
        "{extra:?} {missing:?}"
    );
}

#[test]
fn an_adopted_copy_brings_no_code() {
    let first = data_dir();
    let s = start(first.path());
    let (id, token) = base(&s);
    let layout = Layout::new(first.path());
    let copy = layout.backups_dir(&id).join(backup(&s, &id, &token));
    drop(s);
    let clean = code_of(&copy);
    spoil(&copy);

    let second = data_dir();
    let layout = Layout::new(second.path());
    layout.create().expect("layout");
    let catalog = Catalog::open(&layout).expect("catalog");
    let adopted = adopt::adopt_file(&catalog, &layout, &copy).expect("adopted");
    assert_eq!(adopted.id, id);
    drop(catalog);
    let s = start(second.path());
    enter(&s, &id);
    drop(s);
    is_ours(&layout.base_file(&id), &clean);
}

#[test]
fn a_file_put_into_bases_brings_no_code() {
    let first = data_dir();
    let s = start(first.path());
    let (id, token) = base(&s);
    let copy = Layout::new(first.path())
        .backups_dir(&id)
        .join(backup(&s, &id, &token));
    drop(s);
    let clean = code_of(&copy);
    spoil(&copy);

    let second = data_dir();
    let layout = Layout::new(second.path());
    std::fs::create_dir_all(layout.base_dir(&id)).expect("dir");
    std::fs::copy(&copy, layout.base_file(&id)).expect("copy");
    let s = start(second.path());
    enter(&s, &id);
    drop(s);
    is_ours(&layout.base_file(&id), &clean);
}

#[test]
fn a_restored_backup_brings_no_code() {
    let dir = data_dir();
    let layout = Layout::new(dir.path());
    let s = start(dir.path());
    let (id, token) = base(&s);
    let file = backup(&s, &id, &token);
    let copy = layout.backups_dir(&id).join(&file);
    let clean = code_of(&copy);
    spoil(&copy);
    one(
        &s,
        Some(&token),
        "infobase.restore",
        json!({"id": id, "backup": file, "confirm": NAME}),
    );
    let list = one(
        &s,
        Some(&token),
        "catalog.list",
        json!({"type": "counterparty"}),
    );
    assert!(list["items"].is_array(), "{list}");
    drop(s);
    is_ours(&layout.base_file(&id), &clean);
}

/// A table of the file whose declaration was altered (a generated column, another default) is not a
/// table of the program: the file does not open, as a database of an earlier test build.
#[test]
fn an_adopted_copy_with_an_altered_table_is_not_opened() {
    let first = data_dir();
    let s = start(first.path());
    let (id, token) = base(&s);
    let copy = Layout::new(first.path())
        .backups_dir(&id)
        .join(backup(&s, &id, &token));
    drop(s);
    Connection::open(&copy)
        .expect("copy")
        .execute_batch(
            "ALTER TABLE pri_core_users ADD COLUMN zz TEXT GENERATED ALWAYS AS (upper(name))",
        )
        .expect("alter");
    let second = data_dir();
    let layout = Layout::new(second.path());
    layout.create().expect("layout");
    let catalog = Catalog::open(&layout).expect("catalog");
    adopt::adopt_file(&catalog, &layout, &copy).expect("adopted");
    drop(catalog);
    let s = start(second.path());
    let answer = s
        .dispatch_blocking(
            &crate::without_session::request(1, "auth.user.list", json!({"baseId": id}))
                .to_string(),
            &crate::without_session::caller(None),
        )
        .response
        .expect("a response");
    assert_ne!(answer["error"], Value::Null, "{answer}");
}

/// A backup of a new database: `(the data directory, id, the backup)`.
fn copy_of_a_base() -> (tempfile::TempDir, String, std::path::PathBuf) {
    let first = data_dir();
    let s = start(first.path());
    let (id, token) = base(&s);
    let copy = Layout::new(first.path())
        .backups_dir(&id)
        .join(backup(&s, &id, &token));
    drop(s);
    (first, id, copy)
}

/// Runs `sql` on `file` with its schema catalog open to writes, without the triggers of the
/// program in the way.
fn edit(file: &Path, sql: &str) {
    let c = Connection::open(file).expect("file");
    c.set_db_config(rusqlite::config::DbConfig::SQLITE_DBCONFIG_DEFENSIVE, false)
        .expect("config");
    c.pragma_update(None, "writable_schema", true)
        .expect("writable schema");
    c.execute_batch(sql).expect("edit");
}

/// The error of the first call to database `id`.
fn refused(s: &AppState, id: &str) -> String {
    let answer = s
        .dispatch_blocking(
            &crate::without_session::request(1, "auth.user.list", json!({"baseId": id}))
                .to_string(),
            &crate::without_session::caller(None),
        )
        .response
        .expect("a response");
    assert_eq!(answer["error"]["code"], 1006, "{answer}");
    answer["error"]["message"]
        .as_str()
        .expect("message")
        .to_string()
}

/// `copy` taken into a new data directory.
fn adopted(copy: &Path) -> (tempfile::TempDir, Result<adopt::Adopted, engine::Error>) {
    let dir = data_dir();
    let layout = Layout::new(dir.path());
    layout.create().expect("layout");
    let catalog = Catalog::open(&layout).expect("catalog");
    let adopted = adopt::adopt_file(&catalog, &layout, copy);
    (dir, adopted)
}

/// The rows a stranger's trigger wrote into `file`.
fn ran(file: &Path) -> i64 {
    Connection::open(file)
        .expect("file")
        .query_row("SELECT count(*) FROM zz_log", [], |r| r.get(0))
        .expect("the log")
}

/// The answer to `infobase.restore` of `file` over `id`.
fn restore(s: &AppState, id: &str, token: &str, file: &str) -> Value {
    s.dispatch_blocking(
        &crate::without_session::request(
            1,
            "infobase.restore",
            json!({"id": id, "backup": file, "confirm": NAME, "force": true}),
        )
        .to_string(),
        &crate::without_session::caller(Some(token)),
    )
    .response
    .expect("a response")
}

const DAMAGED: &str = "Файл бази пошкоджено або змінено поза програмою";
const ALTERED: &str = "Таблиці бази не такі, як їх створює програма";

/// A file whose schema catalog has a row of an unknown kind is refused in the same words by every
/// way into the server, and nothing of it runs.
#[test]
fn a_file_with_a_damaged_schema_catalog_is_not_taken() {
    let (first, id, copy) = copy_of_a_base();
    let clean = first.path().join("clean.db");
    std::fs::copy(&copy, &clean).expect("copy");
    let kinds = [
        "'TRIGGER'",
        "X'74726967676572'",
        "CAST(X'747269676765720078' AS TEXT)",
    ];
    for kind in kinds {
        std::fs::copy(&clean, &copy).expect("copy");
        spoil(&copy);
        edit(
            &copy,
            &format!(
                "UPDATE sqlite_master SET type = {kind} WHERE type = 'trigger' AND name LIKE 'zz%'"
            ),
        );
        // Taken in from the console.
        let (dir, adopted) = adopted(&copy);
        let error = adopted.expect_err(kind).to_string();
        assert!(error.contains(DAMAGED), "{kind}: {error}");
        assert!(!Layout::new(dir.path()).base_dir(&id).exists(), "{kind}");
    }

    // Put into `bases/` of a directory without a catalog.
    let second = data_dir();
    let layout = Layout::new(second.path());
    std::fs::create_dir_all(layout.base_dir(&id)).expect("dir");
    std::fs::copy(&copy, layout.base_file(&id)).expect("copy");
    let s = start(second.path());
    let list = one(&s, None, "infobase.list", json!({}));
    assert_eq!(list["bases"], json!([]), "{list}");
    drop(s);
    assert_eq!(ran(&layout.base_file(&id)), 0);

    // Restored.
    let layout = Layout::new(first.path());
    let s = start(first.path());
    let token = enter(&s, &id);
    let name = copy.file_name().expect("name").to_string_lossy();
    let answer = restore(&s, &id, &token, &name);
    let error = answer["error"]["message"].as_str().unwrap_or_default();
    assert!(error.contains(DAMAGED), "{answer}");
    enter(&s, &id);
    drop(s);
    let base = layout.base_file(&id);
    assert!(!code_of(&base).iter().any(|(n, _)| n.starts_with("zz")));

    // Put in the place of a database the catalog knows.
    std::fs::copy(&copy, &base).expect("copy");
    let s = start(first.path());
    let error = refused(&s, &id);
    assert!(error.contains(DAMAGED), "{error}");
    drop(s);
    assert_eq!(ran(&base), 0);
}

/// A restore that cannot go on never puts the file in the place of the database: it is the same
/// file as before, not a copy put back.
#[cfg(unix)]
#[test]
fn a_refused_restore_leaves_the_file_of_the_database_in_place() {
    use std::os::unix::fs::MetadataExt as _;
    let (first, id, copy) = copy_of_a_base();
    Connection::open(&copy)
        .expect("copy")
        .execute_batch("ALTER TABLE pri_core_users ADD COLUMN zz TEXT")
        .expect("alter");
    let layout = Layout::new(first.path());
    let s = start(first.path());
    let token = enter(&s, &id);
    let of = |p: &Path| std::fs::metadata(p).expect("file").ino();
    let before = of(&layout.base_file(&id));
    let name = copy.file_name().expect("name").to_string_lossy();
    let answer = restore(&s, &id, &token, &name);
    assert_eq!(answer["error"]["code"], 1006, "{answer}");
    assert_eq!(of(&layout.base_file(&id)), before);
    let left: Vec<_> = std::fs::read_dir(layout.base_dir(&id))
        .expect("dir")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".restore"))
        .collect();
    assert_eq!(left, Vec::<String>::new());
}

/// What a file changed outside the program may look like while its catalog is in order.
const ALTERATIONS: [(&str, &str); 7] = [
    (
        "a table altered and the mark of its migration removed",
        "ALTER TABLE pri_core_users ADD COLUMN zz TEXT GENERATED ALWAYS AS (upper(name));
         DELETE FROM sys_core_migrations WHERE id = 'engine_e9_001';",
    ),
    (
        "the mark of a migration of a module removed",
        "DELETE FROM sys_core_migrations WHERE id =
            (SELECT id FROM sys_core_migrations WHERE id NOT LIKE 'engine%' LIMIT 1);",
    ),
    (
        "a derived table altered",
        "ALTER TABLE drv_core_card_texts ADD COLUMN zz TEXT;",
    ),
    (
        "an ordinary table made a virtual one",
        "DROP TABLE sys_core_modules;
         CREATE VIRTUAL TABLE sys_core_modules USING fts3(code TEXT NOT NULL PRIMARY KEY, tier TEXT NOT NULL, label TEXT NOT NULL,
            first_seen TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')));",
    ),
    (
        "a stray constraint inside the text search",
        "CREATE UNIQUE INDEX zz_one ON drv_core_card_texts__fts_words_data(id);",
    ),
    (
        "a table missing",
        "DROP TABLE drv_core_card_texts;",
    ),
    (
        "a unique index under a name that looks like one of SQLite",
        "CREATE UNIQUE INDEX sqlitex_one ON pri_core_users(lower(name));",
    ),
];

/// A database at this revision whose tables are not those of the program does not open, whatever
/// it says of its migrations. An index of a stranger is removed, and the database opens.
#[test]
fn a_file_with_an_altered_schema_is_not_opened() {
    let (first, _, copy) = copy_of_a_base();
    let clean = first.path().join("clean.db");
    std::fs::copy(&copy, &clean).expect("copy");
    let indexes = code_of(&clean);
    let dir = data_dir();
    let layout = Layout::new(dir.path());
    layout.create().expect("layout");
    let catalog = Catalog::open(&layout).expect("catalog");
    let ids = ALTERATIONS.map(|(what, sql)| {
        std::fs::copy(&clean, &copy).expect("copy");
        let c = Connection::open(&copy).expect("copy");
        for (name, _, _) in store::triggers(&c).expect("triggers") {
            store::drop_trigger(&c, &name).expect("drop");
        }
        c.execute_batch(sql).expect(what);
        drop(c);
        adopt::adopt_file(&catalog, &layout, &copy).expect(what).id
    });
    drop(catalog);
    let s = start(dir.path());
    let mut opened = None;
    for ((what, _), id) in ALTERATIONS.iter().zip(&ids) {
        if what.contains("looks like one of SQLite") {
            enter(&s, id);
            opened = Some(id);
            continue;
        }
        let error = refused(&s, id);
        assert!(
            error.contains(ALTERED) || error.contains("попередньою тестовою версією"),
            "{what}: {error}"
        );
    }
    drop(s);
    let opened = opened.expect("the file with the index");
    assert_eq!(code_of(&layout.base_file(opened)), indexes);
}

/// Makes `table` of `file` anew with `old` of its text replaced by `new`, its rows kept.
fn remade(file: &Path, table: &str, old: &str, new: &str) {
    let c = Connection::open(file).expect("copy");
    c.pragma_update(None, "foreign_keys", false)
        .expect("foreign keys");
    for (name, _, _) in store::triggers(&c).expect("triggers") {
        store::drop_trigger(&c, &name).expect("drop");
    }
    let one = |sql: &str| -> String { c.query_row(sql, [table], |r| r.get(0)).expect(table) };
    let text = one("SELECT sql FROM sqlite_master WHERE type = 'table' AND name = ?1");
    assert!(text.contains(old), "{text}");
    let columns = one("SELECT group_concat(name) FROM pragma_table_info(?1)");
    c.execute_batch(&format!(
        "CREATE TEMP TABLE kept AS SELECT * FROM {table};
         DROP TABLE {table};
         {};
         INSERT INTO {table} ({columns}) SELECT {columns} FROM kept;",
        text.replacen(old, new, 1)
    ))
    .expect("the table made anew");
}

/// A table whose text differs from the declared one only where SQLite reads it differently is a
/// different table.
#[test]
fn a_table_that_only_looks_like_the_declared_one_is_not_opened() {
    let (first, _, copy) = copy_of_a_base();
    let clean = first.path().join("clean.db");
    std::fs::copy(&copy, &clean).expect("copy");
    let roles = "pri_core_access_roles";
    for (table, old, new) in [
        (roles, "name TEXT NOT NULL", "name TEXT NOT\u{a0}NULL"),
        (roles, "DEFAULT ''", "DEFAULT 'IF NOT EXISTS '"),
        (
            "pri_core_reference_sets",
            ") WITHOUT ROWID",
            ", WITHOUT ROWID)",
        ),
    ] {
        std::fs::copy(&clean, &copy).expect("copy");
        remade(&copy, table, old, new);
        let (dir, adopted) = adopted(&copy);
        let id = adopted.expect(new).id;
        let s = start(dir.path());
        let error = refused(&s, &id);
        assert!(
            error.contains(ALTERED) || error.contains("попередньою тестовою версією"),
            "{new}: {error}"
        );
    }
    // The same table made anew without a change opens.
    std::fs::copy(&clean, &copy).expect("copy");
    remade(&copy, roles, "name TEXT NOT NULL", "name TEXT\n  NOT NULL");
    let (dir, adopted) = adopted(&copy);
    let id = adopted.expect("adopted").id;
    enter(&start(dir.path()), &id);
}

/// A row of the schema catalog that names one table and creates another is not taken for the first.
#[test]
fn a_row_of_the_catalog_creates_the_table_it_names() {
    let (_first, _, copy) = copy_of_a_base();
    let c = Connection::open(&copy).expect("copy");
    c.execute_batch("CREATE TABLE zz_other(id TEXT, code TEXT, name TEXT, name_key TEXT);")
        .expect("another table");
    drop(c);
    edit(
        &copy,
        "UPDATE sqlite_master SET sql = CASE name
            WHEN 'zz_other' THEN replace(sql, 'zz_other', 'pri_core_access_roles')
            ELSE replace(sql, 'pri_core_access_roles', 'zz_other') END
          WHERE type = 'table' AND name IN ('zz_other', 'pri_core_access_roles')",
    );
    let (_dir, adopted) = adopted(&copy);
    let error = adopted.expect_err("the file is not taken").to_string();
    assert!(!error.is_empty());
}

/// A database an earlier version took in with the triggers of its file: the update drops them
/// before its first write, a guard of another text with them, and none of them runs.
#[test]
fn an_update_drops_the_triggers_of_a_stranger_before_it_writes() {
    let (first, id, _) = copy_of_a_base();
    let layout = Layout::new(first.path());
    let base = layout.base_file(&id);
    let clean = code_of(&base);
    let c = Connection::open(&base).expect("base");
    let guards = store::triggers(&c).expect("triggers");
    let of_modules = |sql: &str| c.execute_batch(sql).expect("edit");
    // The first writes of an update: the modules of the build and their versions.
    for (name, _, _) in guards
        .iter()
        .filter(|(_, t, _)| t.starts_with("sys_core_module"))
    {
        of_modules(&format!("DROP TRIGGER {name}"));
    }
    of_modules(
        "CREATE TABLE zz_log(what TEXT);
         DELETE FROM sys_core_modules; DELETE FROM sys_core_module_versions;
         CREATE TRIGGER zz_modules AFTER INSERT ON SYS_CORE_MODULES
         BEGIN INSERT INTO zz_log VALUES ('modules'); END;",
    );
    let (guard, table, _) = guards
        .iter()
        .find(|(_, t, _)| t == "sys_core_module_versions")
        .cloned()
        .expect("a guard of the versions");
    of_modules(&format!(
        "CREATE TRIGGER {guard} AFTER INSERT ON {table} BEGIN INSERT INTO zz_log VALUES ('guard'); END;
         UPDATE sys_core_base_meta SET value = 'an earlier build' WHERE key = 'revision';"
    ));
    drop(c);
    let s = start(first.path());
    enter(&s, &id);
    drop(s);
    is_ours(&base, &clean);
}
