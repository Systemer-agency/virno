//! The catalog of a data directory: the registry of databases, the journal of the server and the
//! marks of the daily copies in `catalog.db`; who a database is, stored in the database itself; and
//! the principle that **when all is lost but the copies of the databases, they are enough to bring
//! the server up and go on**.

use crate::build_app;
use serde_json::{Value, json};
use server::app_mode::open_state;
use server::catalog::journal::Action;
use server::catalog::{Catalog, adopt};
use server::paths::Layout;
use server::{AppState, AuthMode, Caller, OriginPolicy};

const PORT: u16 = 17380;

fn data_dir(prefix: &str) -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(prefix)
        .tempdir()
        .expect("temporary data directory")
}

fn start(dir: &std::path::Path) -> AppState {
    crate::app_client::with_admin(start_without_admin(dir))
}

/// `ledgerd app` whose server administrator password is only the one its catalog keeps (no
/// `OBLIK_SERVER_ADMIN_PASSWORD`).
fn start_without_admin(dir: &std::path::Path) -> AppState {
    open_state(
        crate::app_client::build_app_with_roles(),
        Layout::new(dir),
        None,
        OriginPolicy::own_origin(PORT),
        PORT,
    )
    .expect("app mode state")
    .with_auth(AuthMode::Required)
}

async fn call(state: &AppState, token: Option<&str>, method: &str, params: Value) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let caller = Caller {
        token: token.map(str::to_string),
        ..Caller::local()
    };
    state
        .dispatch_as(body.to_string(), caller)
        .await
        .response
        .expect("a response")
}

#[track_caller]
fn result(v: Value) -> Value {
    assert!(v.get("error").is_none(), "unexpected error: {v:#}");
    v["result"].clone()
}

/// A new database with its first user, who has a password: `(id, token)`.
async fn base_with_password(
    state: &AppState,
    name: &str,
    user: &str,
    password: &str,
) -> (String, String) {
    let r = result(
        call(
            state,
            None,
            "infobase.create",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": name, "template": "empty",
                   "firstUser": {"name": user, "password": password}}),
        )
        .await,
    );
    (
        r["id"].as_str().unwrap().to_string(),
        r["token"].as_str().unwrap().to_string(),
    )
}

/// Logs into database `id` as the user named `user` with `password` and returns the token.
async fn login(state: &AppState, id: &str, user: &str, password: &str) -> Result<String, Value> {
    let users = result(call(state, None, "auth.user.list", json!({"baseId": id})).await);
    let user_id = users["users"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["name"] == user)
        .unwrap_or_else(|| panic!("{user} in {users:#}"))["id"]
        .clone();
    let v = call(
        state,
        None,
        "auth.login",
        json!({"baseId": id, "userId": user_id, "password": password}),
    )
    .await;
    match v.get("error") {
        Some(e) => Err(e.clone()),
        None => Ok(v["result"]["token"].as_str().unwrap().to_string()),
    }
}

async fn counterparties(state: &AppState, token: &str) -> Vec<String> {
    let list = result(
        call(
            state,
            Some(token),
            "catalog.list",
            json!({"type": "counterparty"}),
        )
        .await,
    );
    list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["name"].as_str().unwrap().to_string())
        .collect()
}

/// `(name, template)` of the databases that `infobase.list` shows, sorted by name.
async fn listed(state: &AppState) -> Vec<(String, String)> {
    let list = result(call(state, None, "infobase.list", json!({})).await);
    let mut out: Vec<(String, String)> = list["bases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            (
                b["name"].as_str().unwrap().to_string(),
                b["template"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    out.sort();
    out
}

fn journal(dir: &std::path::Path) -> Vec<server::catalog::journal::Row> {
    let catalog = Catalog::open_file(&Layout::new(dir).catalog_file()).unwrap();
    catalog.read(server::catalog::journal::list).unwrap()
}

fn actions(dir: &std::path::Path) -> Vec<Action> {
    journal(dir).into_iter().map(|r| r.event.action).collect()
}

/// The data directory of the copies: two databases with users who have passwords and data, one of
/// them renamed after it was created, and a backup of each. The server stops; what is returned is
/// all that is left, the copies.
struct Copies {
    _dir: tempfile::TempDir,
    alfa: (String, std::path::PathBuf),
    beta: (String, std::path::PathBuf),
}

async fn copies() -> Copies {
    let dir = data_dir("oblik-catalog-src-");
    let s = start(dir.path());
    let (alfa, olena) = base_with_password(&s, "ТОВ «Альфа»", "Олена Шевчук", "пароль-альфа").await;
    let petro = result(
        call(
            &s,
            Some(&olena),
            "user.create",
            json!({"name": "Петро Іваненко", "password": "пароль-петра", "roles": ["administrator"]}),
        )
        .await,
    );
    // The roles of the database (in place): a custom role and a system role.
    result(
        call(
            &s,
            Some(&olena),
            "role_fixture.save",
            json!({"role": {"code": "cash_payroll", "name": "Каса й зарплата",
                            "includes": ["cash_work", "payroll_view"]}}),
        )
        .await,
    );
    result(
        call(
            &s,
            Some(&olena),
            "access.userRoles.set",
            json!({"user": petro["id"], "roles": ["cash_payroll", "hr_officer"]}),
        )
        .await,
    );
    result(
        call(
            &s,
            Some(&olena),
            "catalog.save",
            json!({"type": "counterparty", "item": {"name": "ТОВ «Постачальник Альфи»",
                   "data": {"kind": "LEGAL"}}}),
        )
        .await,
    );
    let (beta, ivan) = base_with_password(&s, "ТОВ «Бета»", "Іван Коваль", "пароль-бети").await;
    result(
        call(
            &s,
            Some(&ivan),
            "infobase.rename",
            json!({"id": beta, "name": "ТОВ «Бета» (нова назва)"}),
        )
        .await,
    );
    let mut files = Vec::new();
    for (id, token) in [(&alfa, &olena), (&beta, &ivan)] {
        let file = result(call(&s, Some(token), "infobase.backup.create", json!({"id": id})).await)
            ["file"]
            .as_str()
            .unwrap()
            .to_string();
        files.push(Layout::new(dir.path()).backups_dir(id).join(file));
    }
    drop(s);
    let beta_file = files.pop().unwrap();
    let alfa_file = files.pop().unwrap();
    Copies {
        _dir: dir,
        alfa: (alfa, alfa_file),
        beta: (beta, beta_file),
    }
}

/// What a server started from the copies alone must show: the databases under their own names,
/// users logging in with their own passwords, the data in place, and a new database possible.
async fn the_server_goes_on(dir: &std::path::Path, alfa: &str, beta: &str) {
    // The catalog was lost, and the server administrator password in it was lost too.
    let s = start_without_admin(dir);
    assert_eq!(
        listed(&s).await,
        vec![
            ("ТОВ «Альфа»".to_string(), "empty".to_string()),
            ("ТОВ «Бета» (нова назва)".to_string(), "empty".to_string()),
        ]
    );
    let olena = login(&s, alfa, "Олена Шевчук", "пароль-альфа")
        .await
        .unwrap();
    assert!(
        counterparties(&s, &olena)
            .await
            .contains(&"ТОВ «Постачальник Альфи»".to_string())
    );
    let petro = login(&s, alfa, "Петро Іваненко", "пароль-петра")
        .await
        .unwrap();
    // The roles are in place: the creator has «Адміністратор», and Петро has his own two.
    let roles = |v: &Value| -> Vec<String> {
        v["roles"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["code"].as_str().unwrap().to_string())
            .collect()
    };
    let mine = result(call(&s, Some(&olena), "access.effective.get", json!({})).await);
    assert_eq!(roles(&mine), ["administrator"]);
    let his = result(call(&s, Some(&petro), "access.effective.get", json!({})).await);
    assert_eq!(roles(&his), ["cash_payroll", "hr_officer"]);
    assert!(his["count"].as_u64().unwrap() > 0);
    let wrong = login(&s, alfa, "Петро Іваненко", "не той")
        .await
        .unwrap_err();
    assert_eq!(wrong["code"], 1001, "{wrong}");
    login(&s, beta, "Іван Коваль", "пароль-бети").await.unwrap();
    // A new database can be created once the server administrator password is set again. Before
    // that, the server action is rejected; this computer sets the password.
    let refused = call(
        &s,
        None,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "ТОВ «Гамма»",
               "template": "empty"}),
    )
    .await;
    assert_eq!(
        refused["error"]["data"]["reason"], "SERVER_PASSWORD_NOT_SET",
        "{refused}"
    );
    result(
        call(
            &s,
            None,
            "server.adminPassword.set",
            json!({"password": crate::app_client::ADMIN_PASSWORD}),
        )
        .await,
    );
    base_with_password(&s, "ТОВ «Гамма»", "Ганна Гуменюк", "пароль-гамми").await;
    assert_eq!(listed(&s).await.len(), 3);
}

/// The database files put back into `bases/` of an empty data directory: the server builds its
/// catalog from them at startup and records that in the journal.
#[tokio::test(flavor = "multi_thread")]
async fn the_copies_of_the_bases_put_into_bases_are_enough() {
    let copies = copies().await;
    let dir = data_dir("oblik-catalog-lost-");
    let layout = Layout::new(dir.path());
    for (id, file) in [&copies.alfa, &copies.beta] {
        std::fs::create_dir_all(layout.base_dir(id)).unwrap();
        std::fs::copy(file, layout.base_file(id)).unwrap();
    }
    the_server_goes_on(dir.path(), &copies.alfa.0, &copies.beta.0).await;
    let journal = actions(dir.path());
    assert_eq!(
        journal.first(),
        Some(&Action::CatalogRebuilt),
        "{journal:?}"
    );
    assert!(journal.contains(&Action::BaseCreated), "{journal:?}");
}

/// Copies kept elsewhere: `ledgerd bases adopt` puts them into an empty data directory under their
/// own ids and names.
#[tokio::test(flavor = "multi_thread")]
async fn the_copies_adopted_from_elsewhere_are_enough() {
    let copies = copies().await;
    let dir = data_dir("oblik-catalog-adopt-");
    let layout = Layout::new(dir.path());
    layout.create().unwrap();
    let catalog = Catalog::open(&layout).unwrap();
    for (id, file) in [&copies.alfa, &copies.beta] {
        let a = adopt::adopt_file(&catalog, &layout, file).unwrap();
        assert_eq!(&a.id, id, "the copy keeps its id");
        assert!(!a.new_id);
    }
    // The same copy once more: it is now another database, with another id, name and generation.
    let again = adopt::adopt_file(&catalog, &layout, &copies.alfa.1).unwrap();
    assert!(again.new_id);
    assert_ne!(again.id, copies.alfa.0);
    assert_eq!(again.name, "ТОВ «Альфа» (2)");
    let generation = |id: &str| {
        let c = rusqlite::Connection::open(layout.base_file(id)).unwrap();
        c.query_row(
            "SELECT value FROM sys_core_base_meta WHERE key = 'generation'",
            [],
            |r| r.get::<_, String>(0),
        )
        .unwrap()
    };
    assert_ne!(generation(&again.id), generation(&copies.alfa.0));
    let said = server::catalog::inspect(&layout.base_file(&again.id))
        .unwrap()
        .unwrap();
    assert_eq!(said.identity.id.as_deref(), Some(again.id.as_str()));
    assert_eq!(said.identity.name.as_deref(), Some("ТОВ «Альфа» (2)"));
    // A file that is not a database is rejected, and nothing of it is left.
    let junk = dir.path().join("junk.db");
    std::fs::write(&junk, b"not a database").unwrap();
    assert!(adopt::adopt_file(&catalog, &layout, &junk).is_err());
    assert_eq!(catalog.registry().unwrap().bases.len(), 3);
    drop(catalog);
    let journal = actions(dir.path());
    assert_eq!(
        journal
            .iter()
            .filter(|a| **a == Action::BaseAdopted)
            .count(),
        3,
        "{journal:?}"
    );
    // The copy adopted twice is a separate database, so the third one is removed for the check.
    {
        let s = start(dir.path());
        let token = login(&s, &again.id, "Олена Шевчук", "пароль-альфа")
            .await
            .unwrap();
        result(
            call(
                &s,
                Some(&token),
                "infobase.delete",
                // The copy carries the session open when it was made.
                json!({"id": again.id, "confirm": "ТОВ «Альфа» (2)", "force": true}),
            )
            .await,
        );
    }
    the_server_goes_on(dir.path(), &copies.alfa.0, &copies.beta.0).await;
}

/// A copy of a database that was deleted here gets another id: the copies of the deleted one are
/// still in `backups/<id>`, and under the same id they would be the backups of the adopted one.
#[tokio::test(flavor = "multi_thread")]
async fn a_copy_does_not_take_the_id_whose_backups_are_still_here() {
    let copies = copies().await;
    let dir = data_dir("oblik-catalog-adopt-deleted-");
    let layout = Layout::new(dir.path());
    layout.create().unwrap();
    let catalog = Catalog::open(&layout).unwrap();
    let (id, file) = &copies.alfa;
    std::fs::create_dir_all(layout.backups_dir(id)).unwrap();
    let a = adopt::adopt_file(&catalog, &layout, file).unwrap();
    assert!(a.new_id);
    assert_ne!(&a.id, id);
    assert!(!layout.backups_dir(&a.id).exists());
}

/// A database stores who it is: created, renamed, copied and reset databases say so
/// (`sys_core_base_meta`), and the journal of the server records the actions of the server.
#[tokio::test(flavor = "multi_thread")]
async fn a_base_says_who_it_is_and_the_server_journals_its_actions() {
    let dir = data_dir("oblik-catalog-identity-");
    let layout = Layout::new(dir.path());
    let s = start(dir.path());
    let (id, token) = base_with_password(&s, "Перша", "Олена Шевчук", "пароль-1").await;
    let said = |id: &str| {
        server::catalog::inspect(&layout.base_file(id))
            .unwrap()
            .unwrap()
            .identity
    };
    assert_eq!(said(&id).id.as_deref(), Some(id.as_str()));
    assert_eq!(said(&id).name.as_deref(), Some("Перша"));
    assert_eq!(said(&id).template.as_deref(), Some("empty"));
    result(
        call(
            &s,
            Some(&token),
            "infobase.rename",
            json!({"id": id, "name": "Перша (нова)"}),
        )
        .await,
    );
    assert_eq!(said(&id).name.as_deref(), Some("Перша (нова)"));
    let copy = result(
        call(
            &s,
            Some(&token),
            "infobase.copy",
            json!({"id": id, "name": "Копія першої"}),
        )
        .await,
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(said(&copy).id.as_deref(), Some(copy.as_str()));
    assert_eq!(said(&copy).name.as_deref(), Some("Копія першої"));
    result(
        call(
            &s,
            Some(&token),
            "infobase.reset",
            json!({"id": id, "confirm": "Перша (нова)", "mode": "empty"}),
        )
        .await,
    );
    assert_eq!(
        said(&id).id.as_deref(),
        Some(id.as_str()),
        "the reset keeps it"
    );
    assert_eq!(said(&id).name.as_deref(), Some("Перша (нова)"));
    let copy_token = login(&s, &copy, "Олена Шевчук", "пароль-1").await.unwrap();
    result(
        call(
            &s,
            Some(&copy_token),
            "infobase.delete",
            // The copy carries the session of its source.
            json!({"id": copy, "confirm": "Копія першої", "force": true}),
        )
        .await,
    );
    drop(s);
    let rows = journal(dir.path());
    let actions: Vec<Action> = rows.iter().map(|r| r.event.action).collect();
    assert_eq!(
        actions,
        [
            Action::BaseCreated,
            Action::BaseCopied,
            // A reset is an action of the server too.
            Action::BaseReset,
            Action::BaseDeleted
        ]
    );
    let copied = &rows[1].event;
    assert_eq!(copied.base_id.as_deref(), Some(copy.as_str()));
    assert_eq!(copied.peer.as_deref(), Some("local"));
    let by = copied.user.as_ref().expect("the user of the session");
    assert_eq!(
        (by.base.as_str(), by.user_name.as_str()),
        (id.as_str(), "Олена Шевчук")
    );
    assert_eq!(copied.details.as_ref().unwrap()["from"], json!(id));
}

/// A database whose `sys_core_base_meta` states a different id (its directory was copied by hand
/// into a data directory whose catalog is built from the files) gets the id of its directory and a
/// new generation when it is first opened.
#[tokio::test(flavor = "multi_thread")]
async fn a_base_copied_by_hand_gets_its_own_id_and_generation() {
    let copies = copies().await;
    let dir = data_dir("oblik-catalog-by-hand-");
    let layout = Layout::new(dir.path());
    let other = "kopiia-alfy-0f0f";
    std::fs::create_dir_all(layout.base_dir(other)).unwrap();
    std::fs::copy(&copies.alfa.1, layout.base_file(other)).unwrap();
    let before = server::catalog::inspect(&layout.base_file(other))
        .unwrap()
        .unwrap();
    assert_eq!(before.identity.id.as_deref(), Some(copies.alfa.0.as_str()));
    let generation = || {
        let c = rusqlite::Connection::open(layout.base_file(other)).unwrap();
        c.query_row(
            "SELECT value FROM sys_core_base_meta WHERE key = 'generation'",
            [],
            |r| r.get::<_, String>(0),
        )
        .unwrap()
    };
    let first = generation();
    let s = start(dir.path());
    assert_eq!(
        listed(&s).await,
        vec![("ТОВ «Альфа»".to_string(), "empty".to_string())]
    );
    login(&s, other, "Олена Шевчук", "пароль-альфа")
        .await
        .unwrap();
    drop(s);
    let after = server::catalog::inspect(&layout.base_file(other))
        .unwrap()
        .unwrap();
    assert_eq!(after.identity.id.as_deref(), Some(other));
    assert_ne!(generation(), first);
}

/// The first start of this version on a data directory of an older one: `bases.json` moves into the
/// catalog in one transaction and is kept as `bases.json.migrated-<час>`; an interrupted transfer
/// (the catalog committed, the file not renamed) is not duplicated; a broken `bases.json` is set
/// aside and the catalog is built from the files.
#[test]
fn bases_json_moves_into_the_catalog() {
    let dir = data_dir("oblik-catalog-transfer-");
    let layout = Layout::new(dir.path());
    layout.create().unwrap();
    let legacy = json!({"schema": 1, "current": "alfa-0001", "bases": [
        {"id": "alfa-0001", "name": "Альфа", "file": "bases/alfa-0001/oblik.db",
         "template": "demo_trade", "templateYear": 2025, "createdAt": "2026-01-01T00:00:00Z",
         "lastOpenedAt": "2026-02-01T00:00:00Z", "appVersionCreated": "0.12.0",
         "schemaVersion": "engine_016_stateless"},
        {"id": "beta-0002", "name": "  альфа ", "file": "bases/beta-0002/oblik.db",
         "template": "empty", "createdAt": "2026-01-02T00:00:00Z",
         "seeding": {"volume": "SMOKE", "from": "2025-01-01", "through": "2025-03-31",
                     "cursor": "2025-02-28", "complete": false, "months": 3, "monthsDone": 2}}
    ]});
    let file = layout.legacy_registry_file();
    std::fs::write(&file, legacy.to_string()).unwrap();
    let catalog = Catalog::open(&layout).unwrap();
    let r = catalog.registry().unwrap();
    let names: Vec<&str> = r.bases.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(
        names,
        ["Альфа", "альфа (2)"],
        "the name of another base is not taken"
    );
    let alfa = r.get("alfa-0001").unwrap();
    assert_eq!(alfa.template_year, Some(2025));
    assert_eq!(alfa.last_opened_at.as_deref(), Some("2026-02-01T00:00:00Z"));
    assert_eq!(
        r.get("beta-0002").unwrap().seeding.as_ref().unwrap().cursor,
        "2025-02-28"
    );
    assert!(!file.exists());
    let aside: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("bases.json."))
        .collect();
    assert_eq!(aside.len(), 1, "{aside:?}");
    assert!(aside[0].starts_with("bases.json.migrated-"), "{aside:?}");
    drop(catalog);
    // Interrupted after the commit: the file is back, and nothing is duplicated.
    std::fs::write(&file, legacy.to_string()).unwrap();
    let catalog = Catalog::open(&layout).unwrap();
    assert_eq!(catalog.registry().unwrap().bases.len(), 2);
    drop(catalog);
    assert_eq!(
        actions(dir.path()),
        [Action::CatalogTransferred, Action::CatalogTransferred]
    );

    // A broken registry next to a database file is set aside, and the catalog is built from the
    // file.
    let dir = data_dir("oblik-catalog-broken-");
    let layout = Layout::new(dir.path());
    layout.create().unwrap();
    std::fs::create_dir_all(layout.base_dir("gamma-0003")).unwrap();
    let app = build_app(None).unwrap();
    server::pool::close(server::open_db(&app, &layout.base_file("gamma-0003")).unwrap());
    std::fs::write(layout.legacy_registry_file(), b"{not json").unwrap();
    let catalog = Catalog::open(&layout).unwrap();
    let r = catalog.registry().unwrap();
    assert_eq!(r.bases.len(), 1);
    // A database that no server has opened since then says nothing about itself, so it is shown
    // under its id.
    assert_eq!(
        (r.bases[0].name.as_str(), r.bases[0].template.as_str()),
        ("gamma-0003", "unknown")
    );
    assert!(
        std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .any(|e| e
                .file_name()
                .to_string_lossy()
                .starts_with("bases.json.broken-"))
    );
}

/// The outbox of bug reports of an older version: `progress.json` of a waiting report and
/// `sent.log` move into the catalog, the files are kept renamed.
#[test]
fn the_state_of_the_outbox_moves_into_the_catalog() {
    let dir = data_dir("oblik-catalog-outbox-");
    let layout = Layout::new(dir.path());
    layout.create().unwrap();
    let outbox = layout.bug_reports_dir();
    let waiting = outbox.join("20261107-101500-0a1b2c");
    std::fs::create_dir_all(&waiting).unwrap();
    std::fs::write(waiting.join("context.json"), b"{}").unwrap();
    std::fs::write(
        waiting.join("progress.json"),
        br#"{"screenshotUrl": "https://example.com/s.png", "attempts": 2}"#,
    )
    .unwrap();
    std::fs::write(
        outbox.join("sent.log"),
        "2026-11-07T10:20:00Z\t20261107-100000-ffffff\t#17\thttps://example.com/issues/17\n",
    )
    .unwrap();
    let catalog = Catalog::open(&layout).unwrap();
    let sent = server::catalog::bug_reports::sent(&catalog).unwrap();
    assert_eq!(sent.len(), 1);
    assert_eq!(
        (sent[0].id.as_str(), sent[0].number),
        ("20261107-100000-ffffff", 17)
    );
    assert!(!waiting.join("progress.json").exists());
    assert!(!outbox.join("sent.log").exists());
    assert!(waiting.join("context.json").exists(), "the report waits");
    // The reporter of the catalog finds it waiting.
    let reporter = server::bug_report::Reporter::new(
        &outbox,
        server::bug_report::GithubConfig::for_api("http://127.0.0.1:9", "", ""),
    )
    .with_catalog(std::sync::Arc::new(catalog));
    assert_eq!(
        reporter.pending(),
        vec!["20261107-101500-0a1b2c".to_string()]
    );
}

/// The daily copy of the catalog (a job of the queue) goes to `backups/_catalog/` once a day, over
/// its own copy connection.
#[tokio::test(flavor = "multi_thread")]
async fn the_catalog_is_copied_daily() {
    let dir = data_dir("oblik-catalog-daily-");
    let layout = Layout::new(dir.path());
    let s = start(dir.path());
    let (_id, token) = base_with_password(&s, "Щоденна", "Олена Шевчук", "пароль-1").await;
    result(call(&s, Some(&token), "auth.status.get", json!({})).await);
    let catalog_copies = || {
        server::backups::list(&layout, server::catalog::daily::CATALOG_COPY)
            .unwrap()
            .into_iter()
            .filter(|b| b.reason == "daily")
            .count()
    };
    let made = server::jobs::maintenance::catalog_copy(&s.live()).unwrap();
    assert!(made.is_some());
    assert_eq!(catalog_copies(), 1);
    // Run again on the same day, it does nothing.
    assert_eq!(
        server::jobs::maintenance::catalog_copy(&s.live()).unwrap(),
        None
    );
    assert_eq!(catalog_copies(), 1);
    let copy = server::backups::list(&layout, server::catalog::daily::CATALOG_COPY).unwrap();
    let c = rusqlite::Connection::open(
        layout
            .backups_dir(server::catalog::daily::CATALOG_COPY)
            .join(&copy[0].file),
    )
    .unwrap();
    let n: i64 = c
        .query_row("SELECT count(*) FROM pri_server_bases", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 1, "the copy is a catalog with the base");
}

/// `infobase.derived.check` / `infobase.derived.rebuild`: a new database holds its derived data at
/// the versions of their declarations; a row of the totals changed behind the program's back is
/// named by the check and fixed by the rebuild, while the server keeps working with the database.
#[tokio::test]
async fn the_derived_data_of_a_base_are_checked_and_rebuilt_by_the_administrator() {
    let dir = data_dir("oblik-derived-");
    let s = start(dir.path());
    let (id, token) = base_with_password(&s, "ТОВ «Гамма»", "Олена Шевчук", "пароль-гами").await;
    let checked = result(
        call(
            &s,
            Some(&token),
            "infobase.derived.check",
            json!({"id": id}),
        )
        .await,
    );
    assert_eq!(checked["ok"], json!(true), "{checked:#}");
    let names: Vec<&str> = checked["derived"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"drv_core_gl_totals"), "{names:?}");
    assert!(names.contains(&"drv_core_reg_totals"), "{names:?}");
    // Another program writes a row of the totals the books do not give.
    let file = dir.path().join("bases").join(&id).join("oblik.db");
    let raw = rusqlite::Connection::open(&file).unwrap();
    raw.execute(
        "INSERT INTO drv_core_gl_totals(org_id, period, account, dr_amount, cr_amount, dr_qty, cr_qty)
         VALUES ('00000000-0000-0000-0000-000000000000', '2026-01', '311', 100, 0, 0, 0)",
        [],
    )
    .unwrap();
    drop(raw);
    let checked = result(
        call(
            &s,
            Some(&token),
            "infobase.derived.check",
            json!({"id": id}),
        )
        .await,
    );
    assert_eq!(checked["ok"], json!(false), "{checked:#}");
    let gl = checked["derived"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["name"] == "drv_core_gl_totals")
        .unwrap()
        .clone();
    assert!(
        gl["problems"][0].as_str().unwrap().contains("account=311"),
        "{gl:#}"
    );
    let rebuilt = result(
        call(
            &s,
            Some(&token),
            "infobase.derived.rebuild",
            json!({"id": id}),
        )
        .await,
    );
    assert!(
        rebuilt["rebuilt"]
            .as_array()
            .unwrap()
            .contains(&json!("drv_core_gl_totals")),
        "{rebuilt:#}"
    );
    let checked = result(
        call(
            &s,
            Some(&token),
            "infobase.derived.check",
            json!({"id": id}),
        )
        .await,
    );
    assert_eq!(checked["ok"], json!(true), "{checked:#}");
}
