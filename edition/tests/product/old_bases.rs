//! How databases of another format epoch are rejected, tested with a real binary of an earlier
//! release:
//!
//! * a database made by an earlier release (epoch 7) is rejected by this build with «створіть нову
//!   базу», both through `ledgerd serve --db` (the app of one file) and through the data directory
//!   of `ledgerd app` (the list of the databases, the login screen), and its file stays byte for
//!   byte the same;
//! * the binary of an earlier release rejects a fresh database of this build (its base schema has
//!   migration ids that 0.14.0 does not know) with «створено новішою версією програми» and writes
//!   nothing into it.
//!
//! `#[ignore]`: they need the binary of an earlier release and its databases: a folder with
//! `ledgerd` of the tag and `empty.db` (`ledgerd init --db`) and/or `demo_trade.db`
//! (`ledgerd seed-demo --db … --template demo_trade`) made by that binary:
//!
//! ```text
//! OBLIK_OLD_BASES=<the folder> cargo test -p edition-community --test product -- old_bases:: --ignored
//! ```

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::build_app;
use serde_json::{Value, json};
use server::OriginPolicy;
use server::app_mode::open_state;
use server::paths::Layout;

use super::app_client::{Client, rpc};

const PORT: u16 = 17381;

/// The release folder (`OBLIK_OLD_BASES`): its `ledgerd` and the databases it made.
fn old_bases() -> PathBuf {
    let dir = std::env::var_os("OBLIK_OLD_BASES")
        .map(PathBuf::from)
        .expect("OBLIK_OLD_BASES: the folder with the binary and the bases of the release");
    assert!(
        dir.join("ledgerd").is_file(),
        "{}: no ledgerd of the release",
        dir.display()
    );
    dir
}

/// The databases of the tag that the script made.
fn bases_of_the_tag(dir: &Path) -> Vec<PathBuf> {
    let bases: Vec<PathBuf> = ["empty.db", "demo_trade.db"]
        .iter()
        .map(|f| dir.join(f))
        .filter(|f| f.is_file())
        .collect();
    assert!(!bases.is_empty(), "{}: no bases of the tag", dir.display());
    for b in &bases {
        // The tag's binary closed its databases, so each one is entirely in its main file.
        let wal = PathBuf::from(format!("{}-wal", b.display()));
        assert!(
            !wal.exists() || std::fs::metadata(&wal).unwrap().len() == 0,
            "{}: a WAL is left",
            b.display()
        );
    }
    bases
}

fn temp_dir(prefix: &str) -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(prefix)
        .tempdir()
        .expect("a temporary directory")
}

fn epoch_of(file: &Path) -> i64 {
    let db =
        rusqlite::Connection::open_with_flags(file, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    db.query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap()
}

#[test]
#[ignore = "needs the binary of the release 0.14.0 and its bases: OBLIK_OLD_BASES"]
fn a_base_of_0_14_0_is_refused_by_this_build_and_left_unchanged() {
    let dir = old_bases();
    for original in bases_of_the_tag(&dir) {
        let epoch = epoch_of(&original);
        assert!(
            epoch < store::FORMAT_EPOCH,
            "{}: epoch {epoch}",
            original.display()
        );
        // The single-file app (`ledgerd serve --db`, `ledgerd init --db`).
        let work = temp_dir("oblik-old-base-");
        let file = work.path().join("oblik.db");
        std::fs::copy(&original, &file).unwrap();
        let before = std::fs::read(&file).unwrap();
        let path = file.display().to_string();
        let app = build_app(Some(&path)).expect("app");
        let e = match server::open_db(&app, &file) {
            Ok(_) => panic!("{}: a base of epoch {epoch} was opened", original.display()),
            Err(e) => e.to_string(),
        };
        assert!(e.contains("Створіть нову базу"), "{e}");
        assert!(e.contains(&format!("формат даних {epoch}")), "{e}");
        assert!(!e.contains("новішою версією"), "{e}");
        drop(app);
        assert_eq!(
            std::fs::read(&file).unwrap(),
            before,
            "{}: the refused base is changed",
            original.display()
        );
        // The binary does the same: `ledgerd init --db` fails and writes nothing.
        let out = Command::new(env!("CARGO_BIN_EXE_ledgerd"))
            .args(["init", "--db"])
            .arg(&file)
            .current_dir(work.path())
            .env("HOME", work.path())
            .env("RUST_LOG", "warn")
            .output()
            .expect("ledgerd runs");
        let text = String::from_utf8_lossy(&out.stderr).to_string()
            + &String::from_utf8_lossy(&out.stdout);
        assert!(!out.status.success(), "{text}");
        assert!(text.contains("Створіть нову базу"), "{text}");
        assert_eq!(std::fs::read(&file).unwrap(), before);
    }
}

#[tokio::test]
#[ignore = "needs the binary of the release 0.14.0 and its bases: OBLIK_OLD_BASES"]
async fn the_bases_of_0_14_0_in_a_data_directory_say_make_a_new_base() {
    let dir = old_bases();
    let data = temp_dir("oblik-old-data-");
    let mut files = Vec::new();
    for (i, original) in bases_of_the_tag(&dir).iter().enumerate() {
        // The data directory layout of 0.14.0: bases/<id>/oblik.db (the catalog is built from the
        // files, as for a data directory copied without its catalog.db).
        let id = format!("old-{i}");
        let file = data.path().join("bases").join(&id).join("oblik.db");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::copy(original, &file).unwrap();
        let before = std::fs::read(&file).unwrap();
        files.push((id, file, before));
    }
    let client = Client::new(
        open_state(
            build_app(None).expect("app"),
            Layout::new(data.path()),
            None,
            OriginPolicy::own_origin(PORT),
            PORT,
        )
        .expect("app mode state"),
    );
    // The list shows every old database (it stays there until the administrator deletes it).
    let list = rpc(&client, "infobase.list", json!({})).await;
    let ids: Vec<&str> = list["result"]["bases"]
        .as_array()
        .unwrap_or_else(|| panic!("{list}"))
        .iter()
        .filter_map(|b| b["id"].as_str())
        .collect();
    for (id, ..) in &files {
        assert!(ids.contains(&id.as_str()), "{list}");
    }
    // Choosing one: the reason for the accountant, not an error of the program.
    for (id, ..) in &files {
        let v: Value = rpc(&client, "auth.user.list", json!({"baseId": id})).await;
        let e = &v["error"];
        assert_eq!(e["code"], 1006, "{v}");
        let msg = e["message"].as_str().unwrap();
        assert!(msg.contains("Створіть нову базу"), "{msg}");
        assert!(!msg.contains("новішою версією"), "{msg}");
    }
    drop(client);
    for (id, file, before) in &files {
        assert_eq!(
            &std::fs::read(file).unwrap(),
            before,
            "{id}: the refused base is changed"
        );
    }
}

#[test]
#[ignore = "needs the binary of the release 0.14.0 and its bases: OBLIK_OLD_BASES"]
fn the_binary_of_0_14_0_refuses_a_base_of_this_build_and_writes_nothing() {
    let dir = old_bases();
    let work = temp_dir("oblik-new-base-");
    let file = work.path().join("fresh.db");
    let out = Command::new(env!("CARGO_BIN_EXE_ledgerd"))
        .args(["init", "--db"])
        .arg(&file)
        .current_dir(work.path())
        .env("HOME", work.path())
        .env("RUST_LOG", "warn")
        .output()
        .expect("ledgerd runs");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(epoch_of(&file), store::FORMAT_EPOCH);
    let before = std::fs::read(&file).unwrap();
    // What a tester with the older release in ~/oblik/0.14.0 runs on the shared data.
    for args in [
        &["init", "--db"][..],
        &["seed-demo", "--template", "demo_trade", "--db"][..],
    ] {
        let out = Command::new(dir.join("ledgerd"))
            .args(args)
            .arg(&file)
            .current_dir(work.path())
            .env("HOME", work.path())
            .env("RUST_LOG", "warn")
            .output()
            .expect("the ledgerd of the tag runs");
        let text = String::from_utf8_lossy(&out.stderr).to_string()
            + &String::from_utf8_lossy(&out.stdout);
        assert!(!out.status.success(), "{args:?}: {text}");
        assert!(
            text.contains("Базу створено новішою версією програми"),
            "{args:?}: {text}"
        );
        assert_eq!(
            std::fs::read(&file).unwrap(),
            before,
            "{args:?}: the binary of the tag wrote into a base of epoch {}",
            store::FORMAT_EPOCH
        );
        assert_eq!(epoch_of(&file), store::FORMAT_EPOCH);
    }
}
