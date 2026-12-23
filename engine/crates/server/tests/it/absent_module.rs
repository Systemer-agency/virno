//! Database portability through the database catalog: a database created by an edition with an
//! over-ledger module opens in the open build through `infobase` / `directory`. The migrations of
//! the module are kept, its table and rows stay as they are, and `system.info.get` names the module
//! in `absentModules`. A database with a core migration that this build does not know is still
//! rejected with its usual message.

use serde_json::{Value, json};
use server::app_mode::open_state;
use server::paths::Layout;
use server::{Composition, OriginPolicy};

use super::app_client::{ADMIN_PASSWORD, Client, rpc};

const PORT: u16 = 17393;

/// The table of the over-ledger module.
const NOTES: &[engine::storage::Table] =
    &[engine::table! { tier: Primary, owner: svproj, entity: notes }];

/// Its base schema, which also inserts a row; the id names its owner (`<module>_e9_NNN`).
const SCHEMA: &[engine::Migration] = &[engine::Migration::new(
    "svproj_e9_001",
    "CREATE TABLE pri_svproj_notes (id TEXT PRIMARY KEY, note TEXT NOT NULL);
     INSERT INTO pri_svproj_notes (id, note) VALUES ('n1', 'нотатка модуля');",
)];

/// An over-ledger module of an edition: a table and its migration, nothing in the books.
struct SvProj;

impl engine::Module for SvProj {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("svproj", "Проєкти (перевірка переносимості)")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
            .extension()
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        m.tables(NOTES);
        m.migrations(SCHEMA);
    }
}

static SVPROJ: SvProj = SvProj;

/// A data directory under `$TMPDIR` (never `/tmp`).
fn data_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("oblik-absent-module-")
        .tempdir()
        .expect("temporary data directory")
}

/// The app mode over `dir` with the build of `composition`.
fn start(dir: &std::path::Path, composition: &Composition) -> Client {
    Client::new(
        open_state(
            composition.build_app(None).expect("the build"),
            Layout::new(dir),
            None,
            OriginPolicy::own_origin(PORT),
            PORT,
        )
        .expect("app mode state"),
    )
}

#[track_caller]
fn result(v: Value) -> Value {
    assert!(v.get("error").is_none(), "unexpected error: {v:#}");
    v["result"].clone()
}

/// What the database keeps of the module: its rows and its migration.
fn module_rows(file: &std::path::Path) -> (String, String) {
    let db = rusqlite::Connection::open(file).unwrap();
    let notes: String = db
        .query_row(
            "SELECT group_concat(id || '|' || note) FROM pri_svproj_notes",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let migrations: String = db
        .query_row(
            "SELECT group_concat(id) FROM sys_core_migrations WHERE id LIKE 'svproj_%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    (notes, migrations)
}

/// Creates a database of an edition with the module through the catalog and returns its id and
/// file.
async fn base_of_the_edition(dir: &std::path::Path) -> (String, std::path::PathBuf) {
    let edition =
        Composition::of(&edition_community::EDITION).with_module("absent-module-test", &SVPROJ);
    let client = start(dir, &edition);
    let id = result(
        rpc(
            &client,
            "infobase.create",
            json!({"serverPassword": ADMIN_PASSWORD, "name": "З модулем", "template": "empty"}),
        )
        .await,
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    let info = result(rpc(&client, "system.info.get", json!({})).await);
    assert_eq!(info["absentModules"], json!([]), "{info:#}");
    drop(client);
    (id.clone(), Layout::new(dir).base_file(&id))
}

#[tokio::test]
async fn a_base_of_an_edition_opens_with_the_open_build_and_names_the_absent_module() {
    let dir = data_dir();
    let (id, file) = base_of_the_edition(dir.path()).await;
    let before = module_rows(&file);
    assert_eq!(
        before,
        ("n1|нотатка модуля".to_string(), "svproj_e9_001".to_string())
    );

    // In the open build the database opens through the catalog, and the module is reported as
    // absent.
    let client = start(dir.path(), &Composition::of(&edition_community::EDITION));
    client.enter(&id).await;
    let info = result(rpc(&client, "system.info.get", json!({})).await);
    let absent = info["absentModules"].as_array().expect("absentModules");
    assert_eq!(absent.len(), 1, "{info:#}");
    assert_eq!(absent[0]["code"], "svproj");
    assert_eq!(absent[0]["label"], "Проєкти (перевірка переносимості)");
    assert!(
        absent[0]["notice"]
            .as_str()
            .unwrap()
            .contains("не підключено"),
        "{info:#}"
    );
    drop(client);
    assert_eq!(module_rows(&file), before, "the data of the module stay");

    // Back in the edition: the module is ordinary again.
    let edition =
        Composition::of(&edition_community::EDITION).with_module("absent-module-test", &SVPROJ);
    let client = start(dir.path(), &edition);
    client.enter(&id).await;
    let info = result(rpc(&client, "system.info.get", json!({})).await);
    assert_eq!(info["absentModules"], json!([]), "{info:#}");
    drop(client);
    assert_eq!(module_rows(&file), before);
}

#[tokio::test]
async fn a_base_with_an_unknown_migration_of_the_core_is_refused_as_before() {
    let dir = data_dir();
    let (id, file) = base_of_the_edition(dir.path()).await;
    {
        let db = rusqlite::Connection::open(&file).unwrap();
        db.execute(
            "INSERT INTO sys_core_migrations(id) VALUES ('engine_e9_999')",
            [],
        )
        .unwrap();
    }
    let client = start(dir.path(), &Composition::of(&edition_community::EDITION));
    let v = rpc(&client, "auth.user.list", json!({"baseId": id})).await;
    let e = &v["error"];
    assert_eq!(e["code"], 1006, "{v:#}");
    let msg = e["message"].as_str().unwrap();
    assert!(
        msg.contains("створено новішою версією програми (невідомі зміни схеми: engine_e9_999)"),
        "the text of a newer schema, the migration of the module kept: {msg}"
    );
}
