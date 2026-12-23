//! Databases after a server start (`server::upgrade`). Before the server answers, it already knows
//! that a database of an older build (one lacking a later migration of the next build, declared
//! with its `Touches`) has to wait. A call to it is rejected immediately with 1009 `UPGRADING`
//! «База оновлюється після оновлення програми…» (the database is not opened on the thread of the
//! call). The background brings it up to this build and records that in the server journal, and
//! `GET /health` and `infobase.list` report the state. A current database is not touched. The
//! closing of months again after an upgrade is covered by `edition/tests/product/upgrade.rs`
//! (`upgrade::a_volume_base_is_closed_again_by_the_server_after_its_start`).

use crate::build_app;
use serde_json::{Value, json};
use server::OriginPolicy;
use server::app_mode::open_state;
use server::paths::Layout;

use super::app_client::{Client, call, rpc};

const PORT: u16 = 17380;

fn start(dir: &std::path::Path) -> Client {
    start_with(dir, build_app(None).expect("app"))
}

fn start_with(dir: &std::path::Path, app: engine::App) -> Client {
    Client::new(
        open_state(
            app,
            Layout::new(dir),
            None,
            OriginPolicy::own_origin(PORT),
            PORT,
        )
        .expect("app mode state"),
    )
}

/// The module of the next build: a table added by a simple change generated from its declaration
/// (`Touches::Schema`), so a database of this build waits for it.
struct NextBuild;

const NEXT_NOTES: engine::storage::Table = engine::table! {
    tier: Primary, owner: upgstart, entity: notes,
    columns: { id: Integer [pk], note: Text },
};

const NEXT_TABLES: &[engine::storage::Table] = &[NEXT_NOTES];

/// The last migration of the next build.
const NEXT_MIGRATION: &str = "upgstart_e9_002";

static NEXT_MIGRATIONS: std::sync::LazyLock<Vec<store::Migration>> =
    std::sync::LazyLock::new(|| {
        vec![engine::testing::generated_migration(
            NEXT_MIGRATION,
            NEXT_TABLES,
        )]
    });

impl engine::Module for NextBuild {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("upgstart", "upgstart")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        m.tables(NEXT_TABLES);
        m.migrations(NEXT_MIGRATIONS.as_slice());
    }
}

/// The server of the next build: this one with [`NextBuild`].
fn start_next(dir: &std::path::Path) -> Client {
    start_with(
        dir,
        crate::app_builder()
            .module(NextBuild)
            .build()
            .expect("the next build"),
    )
}

fn journal(c: &Client) -> Vec<Value> {
    let dir = c.services().bases().expect("a catalog");
    dir.catalog()
        .read(server::catalog::journal::list)
        .expect("the journal")
        .into_iter()
        .map(|r| {
            json!({"action": r.event.action.code(), "outcome": r.event.outcome.code(),
                   "via": r.event.via.code(), "base": r.event.base_id})
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_base_of_an_older_build_is_upgraded_in_the_background_after_the_start() {
    let dir = tempfile::Builder::new()
        .prefix("oblik-upgrade-start-")
        .tempdir()
        .expect("a data directory");
    let c = start(dir.path());
    let created = rpc(
        &c,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Стара база",
               "template": "empty"}),
    )
    .await;
    let old = created["result"]["id"].as_str().expect("id").to_string();
    drop(c);
    // Under the next build, a database that it creates is current, while the one from this build
    // waits for its migration.
    let c = start_next(dir.path());
    let current = rpc(
        &c,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Поточна база",
               "template": "empty"}),
    )
    .await;
    let current = current["result"]["id"].as_str().expect("id").to_string();
    drop(c);

    // At the start the old database waits before any call, and a call to it is rejected
    // immediately.
    let c = start_next(dir.path());
    let upgrades = &c.services().upgrades;
    // Nothing runs yet: `start` starts the background.
    assert!(!upgrades.refuses(&old));
    // `start` decides which databases wait before it returns; the queue may take the database
    // immediately.
    assert!(server::upgrade::start(&c, false), "a base waits");
    let state = upgrades.of(&old).map(|b| b.state);
    assert!(
        matches!(
            state,
            Some(
                server::upgrade::UpgradeState::Waiting
                    | server::upgrade::UpgradeState::Upgrading
                    | server::upgrade::UpgradeState::Done
            )
        ),
        "{state:?}"
    );
    assert_eq!(upgrades.of(&current), None, "a current base is not touched");
    // The work runs on the threads of the queue, so waiting here holds none of them.
    assert!(
        upgrades.wait_done(std::time::Duration::from_secs(120)),
        "the upgrade ended"
    );

    // Done: the database opens, the server journal records it, and /health and the list report it.
    let state = upgrades.of(&old).expect("the state of the base");
    assert_eq!(
        state.state,
        server::upgrade::UpgradeState::Done,
        "{state:?}"
    );
    let users = call(&c, "auth.user.list", json!({"baseId": old})).await;
    assert!(users.get("error").is_none(), "{users:#}");
    let rows = journal(&c);
    assert!(
        rows.contains(
            &json!({"action": "BASE_UPGRADED", "outcome": "DONE", "via": "START",
                               "base": old})
        ),
        "{rows:#?}"
    );
    let health = upgrades.health();
    assert_eq!(health["running"], false, "{health:#}");
    assert_eq!(health["done"], 1, "{health:#}");
    let list = call(&c, "infobase.list", json!({})).await;
    let base = list["result"]["bases"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|b| b["id"] == json!(old))
        .cloned()
        .unwrap_or_default();
    assert_eq!(base["upgrade"]["state"], "DONE", "{base:#}");
    assert_eq!(base["schemaVersion"], NEXT_MIGRATION, "{base:#}");

    // The next start finds every database current: nothing waits and nothing runs.
    drop(c);
    let c = start_next(dir.path());
    assert!(!server::upgrade::start(&c, false));
    assert_eq!(c.services().upgrades.of(&old), None);
}

/// After every program update, the derived data of every database are rebuilt. A database of
/// another build waits before the server answers, like a database with a migration, although no
/// migration or seeder of it is new and only the program build differs (it is a part of the
/// revision). Its calls are rejected with 1009 until the queue job opens it: opening it rebuilds
/// every derived declaration, and the progress is the message of its state. Then it is current, and
/// the next start of the same build touches nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_base_of_another_build_waits_for_the_rebuild_of_its_derived_data() {
    let dir = tempfile::Builder::new()
        .prefix("oblik-upgrade-build-")
        .tempdir()
        .expect("a data directory");
    let before = {
        let mut b = crate::app_builder();
        b.server_build("the build before");
        b.build().expect("the build before")
    };
    let this = || crate::app_builder().build().expect("this build");
    assert_ne!(before.revision(), this().revision());
    let c = start_with(dir.path(), before);
    let created = rpc(
        &c,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "База старої збірки",
               "template": "empty"}),
    )
    .await;
    let old = created["result"]["id"].as_str().expect("id").to_string();
    drop(c);

    let c = start_with(dir.path(), this());
    let dirs = c.services().bases().expect("a catalog");
    assert!(
        dirs.needs_upgrade(c.app(), &old),
        "another build: not current"
    );
    let upgrades = &c.services().upgrades;
    assert!(server::upgrade::start(&c, false), "the base waits");
    assert!(
        upgrades.wait_done(std::time::Duration::from_secs(120)),
        "the upgrade ended"
    );
    let state = upgrades.of(&old).expect("the state of the base");
    assert_eq!(
        state.state,
        server::upgrade::UpgradeState::Done,
        "{state:?}"
    );
    assert!(
        !dirs.needs_upgrade(c.app(), &old),
        "current after its opening"
    );
    let users = call(&c, "auth.user.list", json!({"baseId": old})).await;
    assert!(users.get("error").is_none(), "{users:#}");
    drop(c);
    let c = start_with(dir.path(), this());
    assert!(!server::upgrade::start(&c, false), "nothing waits");
}

/// Two server copies on one data directory: opening a database that the other copy currently holds
/// (it rebuilds the database for the same build; here a separate connection holds the write lock)
/// stays busy past `busy_timeout`. Meanwhile the database is «оновлюється» (`WAITING`, its calls
/// get 1009), not «Базу не оновлено» (`FAILED`). When the other copy releases it, it is tried again
/// and upgraded.
#[tokio::test(flavor = "multi_thread")]
async fn a_base_another_copy_holds_waits_and_is_not_failed() {
    use server::upgrade::UpgradeState;
    let dir = tempfile::Builder::new()
        .prefix("oblik-upgrade-busy-")
        .tempdir()
        .expect("a data directory");
    let before = {
        let mut b = crate::app_builder();
        b.server_build("the build before");
        b.build().expect("the build before")
    };
    let c = start_with(dir.path(), before);
    let created = rpc(
        &c,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "База іншої копії",
               "template": "empty"}),
    )
    .await;
    let old = created["result"]["id"].as_str().expect("id").to_string();
    drop(c);

    let c = start_with(
        dir.path(),
        crate::app_builder().build().expect("this build"),
    );
    let dirs = c.services().bases().expect("a catalog");
    let file = dirs
        .layout()
        .resolve(&dirs.entry(&old).expect("the base").file);
    // The other copy holds the write lock of the database while it rebuilds.
    let other = rusqlite::Connection::open(&file).expect("the file of the base");
    other.execute_batch("BEGIN EXCLUSIVE").expect("the lock");
    let upgrades = &c.services().upgrades;
    assert!(server::upgrade::start(&c, false), "the base waits");
    // The opening tries, finds the database busy past `busy_timeout` and waits again.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let mut tried = false;
    loop {
        let state = upgrades.of(&old).map(|b| b.state);
        assert_ne!(
            state,
            Some(UpgradeState::Failed),
            "a busy base is not failed"
        );
        match state {
            Some(UpgradeState::Upgrading) => tried = true,
            Some(UpgradeState::Waiting) if tried => break,
            _ => {}
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the opening was tried"
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let state = upgrades.of(&old).expect("the state of the base");
    assert!(
        state
            .message
            .starts_with("База оновлюється після оновлення програми"),
        "{state:?}"
    );
    assert!(upgrades.refuses(&old), "its calls wait (1009)");
    // The other copy releases the database, and the next try upgrades it.
    other.execute_batch("COMMIT").expect("the lock let go");
    drop(other);
    assert!(
        upgrades.wait_done(std::time::Duration::from_secs(120)),
        "the upgrade ended"
    );
    let state = upgrades.of(&old).expect("the state of the base");
    assert_eq!(state.state, UpgradeState::Done, "{state:?}");
}

/// The progress of a rebuild in the state of a database shows the step, the number of steps and
/// what is being rebuilt.
#[test]
fn the_progress_of_a_rebuild_says_what_is_rebuilt() {
    let text = server::upgrade::rebuilding_text(engine::storage::tiers::RebuildStep {
        done: 2,
        total: 14,
        title: "Сальдо рахунків",
    });
    assert!(
        text.starts_with("База оновлюється після оновлення програми"),
        "{text}"
    );
    assert!(
        text.ends_with("Перебудова підсумків бази: 3 з 14 — «Сальдо рахунків»"),
        "{text}"
    );
}

/// A waiting database rejects calls immediately with 1009 `UPGRADING` and a message for the user.
#[test]
fn the_refusal_says_the_base_is_upgraded_after_an_update() {
    let e = server::upgrade::Upgrades::refusal();
    assert_eq!(e.code(), 1009);
    assert!(
        e.to_string()
            .starts_with("База оновлюється після оновлення програми"),
        "{e}"
    );
}

/// After an upgrade, a database is closed again only when the norms key of the build differs from
/// the one it stores (`reclosed_for`); restarting the server with the same norms queues no
/// re-closing.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_without_a_change_of_the_norms_closes_nothing_again() {
    use server::jobs::JobKind;
    let dir = tempfile::Builder::new()
        .prefix("oblik-reclose-key-")
        .tempdir()
        .expect("a data directory");
    let c = start(dir.path());
    let created = rpc(
        &c,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "База",
               "template": "empty"}),
    )
    .await;
    let id = created["result"]["id"].as_str().expect("id").to_string();
    let reclosings = |c: &Client| {
        c.services()
            .jobs
            .health()
            .slices
            .get(&JobKind::Reclose)
            .copied()
            .unwrap_or(0)
    };
    assert!(server::upgrade::start(&c, true), "the re-closing is asked");
    assert!(
        c.services()
            .upgrades
            .wait_done(std::time::Duration::from_secs(120))
    );
    // A step a slice: the organizations, then the end of the chain.
    assert!(reclosings(&c) >= 1, "a base without the key is looked at");
    let key = server::upgrade::reclose_key(c.app());
    let kept = c
        .services()
        .with_base_background(c.app(), &id, |conn| {
            engine::platform::base_meta::reclosed_for(conn)
        })
        .expect("the key");
    assert_eq!(kept.as_deref(), Some(key.as_str()));
    drop(c);
    // A stand restarts with the same build and the same norms.
    let c = start(dir.path());
    assert!(server::upgrade::start(&c, true));
    assert!(
        c.services()
            .upgrades
            .wait_done(std::time::Duration::from_secs(120))
    );
    assert_eq!(reclosings(&c), 0, "nothing is closed again");
}
