//! `ledgerd seed-demo` of the edition's built binary: a demo company in a file database, and a
//! second run rejected.

use serde_json::json;
use server::open_db;

use crate::build_app;

#[test]
fn ledgerd_seed_demo_fills_a_file_database_and_reset_seeds_it_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("demo.db");
    let run = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_ledgerd"))
            .args(args)
            .env("RUST_LOG", "warn")
            .output()
            .expect("ledgerd runs")
    };
    let db = path.display().to_string();
    // A finished year: the current year (by the real clock) is seeded only up to the last finished
    // month.
    let out = run(&["seed-demo", "--db", &db, "--year", "2025"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{stdout} {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.contains("\"closedMonths\":12"), "{stdout}");
    // The second run is refused with the reason.
    let again = run(&["seed-demo", "--db", &db]);
    assert!(!again.status.success());
    assert!(
        String::from_utf8_lossy(&again.stderr).contains("Демо-дані вже створено"),
        "{}",
        String::from_utf8_lossy(&again.stderr)
    );
    // The database is complete: the company and its closed year.
    let app = build_app(Some(&db)).unwrap();
    let mut conn = open_db(&app, &path).unwrap();
    let orgs = server::call_once(
        &app,
        &mut conn,
        "catalog.list",
        json!({"type": "organization"}),
    )
    .unwrap();
    assert_eq!(orgs["total"], 1);
    assert_eq!(orgs["items"][0]["name"], "ТОВ «Приклад Трейд»");
    let org = orgs["items"][0]["id"].clone();
    let status = server::call_once(
        &app,
        &mut conn,
        "closing.month.list",
        json!({"org": org, "year": 2025}),
    )
    .unwrap();
    assert!(
        status["months"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["status"] == "CLOSED")
    );
    // system.reset with demo data recreates the database with a new demo company
    server::call_once(&app, &mut conn, "system.reset", json!({"seedDemo": true})).unwrap();
    let orgs = server::call_once(
        &app,
        &mut conn,
        "catalog.list",
        json!({"type": "organization"}),
    )
    .unwrap();
    assert_eq!(orgs["total"], 1);
    assert_ne!(orgs["items"][0]["id"], org);
}

/// The only pack next to the program is one it does not accept: `seed-demo` says what is missing,
/// which file was rejected and what to do, and creates no database file.
#[test]
fn ledgerd_seed_demo_without_a_pack_it_takes_is_refused_before_the_base_is_made() {
    let dir = tempfile::tempdir().unwrap();
    let packs = dir.path().join("packs");
    std::fs::create_dir(&packs).unwrap();
    std::fs::write(packs.join("broken.oblikdata"), b"not a pack").unwrap();
    let db = dir.path().join("demo.db");
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_ledgerd"))
        .args(["seed-demo", "--template", "demo_fop3", "--db"])
        .arg(&db)
        .env("RUST_LOG", "error")
        .env("OBLIK_DATA_PACKS", &packs)
        .output()
        .expect("ledgerd runs");
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{said}");
    for part in [
        "Для демо-бази потрібні довідкові дані",
        "Файл broken.oblikdata не прийнято",
        "data/packs",
    ] {
        assert!(said.contains(part), "«{part}»: {said}");
    }
    assert!(!db.exists(), "no file of a base is left");
}

/// `print-samples` reads the packs from the server's locations: given a pack it does not accept in
/// `data/packs` next to the program, it names that file and prints nothing (if it did not look for
/// packs there, it would not know of any).
#[test]
fn ledgerd_print_samples_looks_for_the_packs_next_to_the_program() {
    let dir = tempfile::tempdir().unwrap();
    let ledgerd = dir
        .path()
        .join(format!("ledgerd{}", std::env::consts::EXE_SUFFIX));
    let built = env!("CARGO_BIN_EXE_ledgerd");
    if std::fs::hard_link(built, &ledgerd).is_err() {
        std::fs::copy(built, &ledgerd).unwrap();
    }
    let packs = dir.path().join("data").join("packs");
    std::fs::create_dir_all(&packs).unwrap();
    std::fs::write(packs.join("broken.oblikdata"), b"not a pack").unwrap();
    let samples = dir.path().join("samples");
    let out = std::process::Command::new(&ledgerd)
        .args(["print-samples", "--out"])
        .arg(&samples)
        .env("RUST_LOG", "error")
        .env_remove("OBLIK_DATA_PACKS")
        .output()
        .expect("ledgerd runs");
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{said}");
    assert!(said.contains("Файл broken.oblikdata не прийнято"), "{said}");
    assert!(!samples.exists(), "nothing is printed");
}
