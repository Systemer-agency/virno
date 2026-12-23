//! Two servers on one data directory: what is stored outside the databases (the registry and the
//! daily copy marks, in the `catalog.db` catalog) is changed in transactions under the catalog's
//! write lock, which all processes share, not only under the mutexes of one process. Two
//! `CatalogDirectory` values of one directory stand for two processes here: each has its own
//! connection, and a SQLite lock belongs to the connection. A script of the private tools proves it
//! with real processes.

use std::sync::Barrier;
use std::time::Instant;

use chrono::{NaiveDate, NaiveDateTime};
use engine::Error;
use server::backups::{self, Reason};
use server::directory::CatalogDirectory;
use server::paths::Layout;
use server::registry::{BaseEntry, Registry};

fn data_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("oblik-shared-dir-")
        .tempdir()
        .expect("temporary data directory")
}

fn entry(id: &str) -> BaseEntry {
    BaseEntry {
        id: id.to_string(),
        name: id.to_string(),
        file: Layout::base_file_relative(id),
        template: "empty".into(),
        template_year: None,
        created_at: "2026-11-17T00:00:00Z".into(),
        last_opened_at: None,
        app_version_created: String::new(),
        schema_version: None,
        seeding: None,
    }
}

fn at(h: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2030, 1, 2)
        .unwrap()
        .and_hms_opt(h, 0, 0)
        .unwrap()
}

/// The catalog's write lock is held for the whole load-modify-save of the registry: another process
/// cannot take it meanwhile and gets it right afterwards.
#[test]
fn the_registry_is_locked_among_processes_for_the_whole_change() {
    let dir = data_dir();
    let layout = Layout::new(dir.path());
    let app = crate::build_app(None).unwrap();
    let registry = CatalogDirectory::load(&app, layout.clone()).unwrap();
    // «another process»: its own connection, which does not wait for the lock.
    let other = rusqlite::Connection::open(layout.catalog_file()).unwrap();
    other.busy_timeout(std::time::Duration::ZERO).unwrap();
    let probe = || match other.execute_batch("BEGIN IMMEDIATE") {
        Ok(()) => {
            other.execute_batch("ROLLBACK").unwrap();
            true
        }
        Err(e) if e.sqlite_error_code() == Some(rusqlite::ErrorCode::DatabaseBusy) => false,
        Err(e) => panic!("{e}"),
    };
    registry
        .update(|r| {
            assert!(!probe(), "the lock is free while the registry is changed");
            r.bases.push(entry("alfa"));
            Ok(())
        })
        .unwrap();
    assert!(probe(), "the lock is released after the change");
    registry
        .with_registry(|_| {
            assert!(!probe(), "the lock is free while a decision is taken");
            Ok(())
        })
        .unwrap();
}

/// Changes the registry as a caller would. A 1009 `BUSY` (the catalog lock was not free for the
/// connection's whole patience, `store::BUSY_TIMEOUT`) is reported to the caller, who repeats the
/// call after `retry_after_ms`; nothing was written, so no change is lost. SQLite does not queue
/// lock waiters: a waiter checks the lock between sleeps, and the other side, which commits and
/// takes the lock again immediately, may hold it at every check while a loaded machine slows its
/// commits (the gate has seen 1009 after 16 s). A rejection that comes sooner than the patience
/// means the change did not wait for the lock, the defect that `Catalog::write` prevents with
/// `BEGIN IMMEDIATE`, and fails the test.
fn update_as_a_caller(d: &CatalogDirectory, f: impl Fn(&mut Registry)) {
    loop {
        let started = Instant::now();
        match d.update(|r| {
            f(r);
            Ok(())
        }) {
            Ok(()) => return,
            Err(Error::Busy { .. }) if started.elapsed() >= store::BUSY_TIMEOUT => {
                eprintln!("1009 after {:?}: repeated", started.elapsed());
            }
            Err(e) => panic!("{e:?} after {:?}", started.elapsed()),
        }
    }
}

/// Two «processes» change the registry at once, and no change is lost. Without the file lock the
/// last writer would win, and a database created by one server would vanish from the registry when
/// the other wrote a login's `lastOpenedAt`.
#[test]
fn two_directories_lose_no_change_of_the_registry() {
    let dir = data_dir();
    let layout = Layout::new(dir.path());
    let app = crate::build_app(None).unwrap();
    let a = CatalogDirectory::load(&app, layout.clone()).unwrap();
    let b = CatalogDirectory::load(&app, layout.clone()).unwrap();
    a.update(|r| {
        r.bases.push(entry("shared"));
        Ok(())
    })
    .unwrap();
    const N: usize = 40;
    let start = Barrier::new(2);
    std::thread::scope(|s| {
        for (who, d) in [("a", &a), ("b", &b)] {
            let start = &start;
            s.spawn(move || {
                start.wait();
                for i in 0..N {
                    update_as_a_caller(d, |r| r.bases.push(entry(&format!("{who}-{i}"))));
                    // The other side's login updates `lastOpenedAt` of the shared database.
                    d.touch_opened("shared");
                }
            });
        }
    });
    let ids: Vec<String> = b
        .registry()
        .unwrap()
        .bases
        .into_iter()
        .map(|e| e.id)
        .collect();
    assert_eq!(ids.len(), 2 * N + 1, "{ids:?}");
    for who in ["a", "b"] {
        for i in 0..N {
            assert!(
                ids.contains(&format!("{who}-{i}")),
                "{who}-{i} lost: {ids:?}"
            );
        }
    }
}

/// When three «processes» make a day's daily copy at once, it is made once and none of them fails.
/// Otherwise three `VACUUM INTO` would write one file, and two would end with «disk I/O error».
#[test]
fn the_daily_copy_is_made_once_among_processes() {
    let dir = data_dir();
    let layout = Layout::new(dir.path());
    let file = layout.base_file("alfa");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    {
        let c = rusqlite::Connection::open(&file).unwrap();
        c.execute_batch(
            "PRAGMA journal_mode=WAL; CREATE TABLE t(b BLOB);
             WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM c WHERE n < 64)
             INSERT INTO t SELECT randomblob(65536) FROM c;",
        )
        .unwrap();
    }
    let start = Barrier::new(3);
    let made: Vec<_> = std::thread::scope(|s| {
        let jobs: Vec<_> = (0..3)
            .map(|_| {
                s.spawn(|| {
                    start.wait();
                    // «a process»: its own catalog.
                    let catalog =
                        server::catalog::Catalog::open_file(&layout.catalog_file()).unwrap();
                    server::jobs::maintenance::daily_copy_of(
                        &catalog,
                        &layout,
                        "alfa",
                        &file,
                        at(9),
                        |copy| Some(copy()),
                    )
                })
            })
            .collect();
        jobs.into_iter().map(|j| j.join().unwrap()).collect()
    });
    let made: Vec<Option<String>> = made
        .into_iter()
        .map(|r| r.expect("no process fails"))
        .collect();
    assert_eq!(made.iter().flatten().count(), 1, "{made:?}");
    let daily: Vec<_> = backups::list(&layout, "alfa")
        .unwrap()
        .into_iter()
        .filter(|b| b.reason == "daily")
        .collect();
    assert_eq!(daily.len(), 1, "{daily:?}");
    assert_no_partial(&layout);
}

/// Copies made in the same second by several writers at once (a reset alongside a daily copy, two
/// processes) each get their own name; none is overwritten or broken.
#[test]
fn copies_of_one_second_get_names_of_their_own() {
    let dir = data_dir();
    let layout = Layout::new(dir.path());
    let file = dir.path().join("source.db");
    {
        let c = rusqlite::Connection::open(&file).unwrap();
        c.execute_batch(
            "CREATE TABLE t(b BLOB);
             WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM c WHERE n < 32)
             INSERT INTO t SELECT randomblob(65536) FROM c;",
        )
        .unwrap();
    }
    let start = Barrier::new(4);
    let names: Vec<String> = std::thread::scope(|s| {
        let jobs: Vec<_> = (0..4)
            .map(|_| {
                s.spawn(|| {
                    start.wait();
                    backups::create_at(&file, &layout, "alfa", &Reason::Manual, at(10))
                })
            })
            .collect();
        jobs.into_iter()
            .map(|j| j.join().unwrap().expect("every copy is made"))
            .collect()
    });
    let mut unique = names.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), 4, "{names:?}");
    for name in &names {
        let c = rusqlite::Connection::open(layout.backups_dir("alfa").join(name)).unwrap();
        let ok: String = c
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ok, "ok", "{name}");
        let n: i64 = c
            .query_row("SELECT count(*) FROM t", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 32, "{name}");
    }
    assert_no_partial(&layout);
}

#[track_caller]
fn assert_no_partial(layout: &Layout) {
    let left: Vec<String> = std::fs::read_dir(layout.backups_dir("alfa"))
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".partial"))
        .collect();
    assert!(left.is_empty(), "temporary copies left: {left:?}");
}
