//! Failed-login limits with no state in the process: a user's pause lives in their database
//! (`sys_core_auth_failures`), so it survives a restart and applies to every process over the same
//! data directory; the per-address limit stays in the process.

use crate::build_app;
use serde_json::{Value, json};
use server::app_mode::open_state;
use server::paths::Layout;
use server::{AppState, AuthMode, Caller, OriginPolicy};

const PORT: u16 = 17380;

fn data_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("oblik-stateless-auth-")
        .tempdir()
        .expect("temporary data directory")
}

fn start(dir: &std::path::Path) -> AppState {
    crate::app_client::with_admin(
        open_state(
            build_app(None).expect("app"),
            Layout::new(dir),
            None,
            OriginPolicy::own_origin(PORT),
            PORT,
        )
        .expect("app mode state"),
    )
    .with_auth(AuthMode::Required)
}

async fn call_from(
    state: &AppState,
    peer: &str,
    token: Option<&str>,
    method: &str,
    params: Value,
) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let caller = Caller {
        token: token.map(str::to_string),
        peer: peer.to_string(),
        ..Caller::local()
    };
    state
        .dispatch_as(body.to_string(), caller)
        .await
        .response
        .expect("a response")
}

async fn call(state: &AppState, token: Option<&str>, method: &str, params: Value) -> Value {
    call_from(state, "local", token, method, params).await
}

#[track_caller]
fn result(v: Value) -> Value {
    assert!(v.get("error").is_none(), "unexpected error: {v:#}");
    v["result"].clone()
}

#[track_caller]
fn error(v: Value) -> Value {
    assert!(v.get("result").is_none(), "an error expected: {v:#}");
    v["error"].clone()
}

/// A database with Анна (no password) logged in, and Олег with the password `секрет-1`:
/// `(base, Анна's token, Олег's id)`.
async fn base_with_oleg(s: &AppState, name: &str) -> (String, String, String) {
    let r = result(
        call(
            s,
            None,
            "infobase.create",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": name, "template": "empty", "firstUser": {"name": "Анна Коваль", "password": crate::app_client::PASSWORD}}),
        )
        .await,
    );
    let base = r["id"].as_str().unwrap().to_string();
    let anna = r["token"].as_str().unwrap().to_string();
    let oleg = result(
        call(
            s,
            Some(&anna),
            "user.create",
            json!({"name": "Олег Петренко", "password": "секрет-1", "roles": ["administrator"]}),
        )
        .await,
    );
    (base, anna, oleg["id"].as_str().unwrap().to_string())
}

async fn login(s: &AppState, base: &str, user: &str, password: &str) -> Value {
    call(
        s,
        None,
        "auth.login",
        json!({"baseId": base, "userId": user, "password": password}),
    )
    .await
}

/// `(failures, locked_until)` of the user in the database.
fn row(s: &AppState, base: &str, user: &str) -> Option<(i64, Option<String>)> {
    s.with_base(base, |conn| {
        use rusqlite::OptionalExtension as _;
        Ok(conn
            .query_row(
                "SELECT failures, locked_until FROM sys_core_auth_failures WHERE user_id = ?1",
                [user],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    })
    .expect("sys_core_auth_failures")
}

/// Seconds from now to an RFC 3339 moment.
fn seconds_until(at: &str) -> i64 {
    chrono::DateTime::parse_from_rfc3339(at)
        .unwrap()
        .signed_duration_since(chrono::Utc::now())
        .num_seconds()
}

/// Ends the pause of the user as if its time had passed.
fn pause_over(s: &AppState, base: &str, user: &str) {
    s.with_base(base, |conn| {
        Ok(conn.execute(
            "UPDATE sys_core_auth_failures SET locked_until = '2026-01-01T00:00:00.000Z' WHERE user_id = ?1",
            [user],
        )?)
    })
    .expect("end the pause");
}

#[track_caller]
fn assert_paused(v: Value) {
    let e = error(v);
    assert_eq!(e["code"], 1006, "{e}");
    assert!(
        e["message"]
            .as_str()
            .unwrap()
            .contains("Забагато невдалих спроб входу"),
        "{e}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paused_login_survives_a_restart_and_holds_on_another_process() {
    let dir = data_dir();
    let a = start(dir.path());
    let b = start(dir.path());
    let (base, _, oleg) = base_with_oleg(&a, "Ліміти").await;

    // Four failures on A: no pause yet, the right password would pass.
    for n in 1..=4 {
        let e = error(login(&a, &base, &oleg, "не той").await);
        assert_eq!(e["code"], 1001, "{e}");
        assert_eq!(row(&a, &base, &oleg), Some((n, None)));
    }
    // The fifth failure, on B (another process over the same database): the count is shared, so a
    // 30 s pause begins.
    let e = error(login(&b, &base, &oleg, "не той").await);
    assert_eq!(e["code"], 1001, "{e}");
    let (count, until) = row(&b, &base, &oleg).unwrap();
    assert_eq!(count, 5);
    let left = seconds_until(until.as_deref().unwrap());
    assert!((25..=30).contains(&left), "{left}");

    // The right password is refused on both processes …
    assert_paused(login(&a, &base, &oleg, "секрет-1").await);
    assert_paused(login(&b, &base, &oleg, "секрет-1").await);
    // … and after a restart of both
    drop((a, b));
    let c = start(dir.path());
    assert_paused(login(&c, &base, &oleg, "секрет-1").await);
    // A pause refuses without counting.
    assert_eq!(row(&c, &base, &oleg).unwrap().0, 5);

    // After the pause ends, one more failure doubles it to 60 s.
    pause_over(&c, &base, &oleg);
    error(login(&c, &base, &oleg, "не той").await);
    let (count, until) = row(&c, &base, &oleg).unwrap();
    assert_eq!(count, 6);
    let left = seconds_until(until.as_deref().unwrap());
    assert!((55..=60).contains(&left), "{left}");

    // The pause is over and the password is right: logged in, the failures forgotten.
    pause_over(&c, &base, &oleg);
    let ok = result(login(&c, &base, &oleg, "секрет-1").await);
    assert!(ok["token"].is_string(), "{ok}");
    assert_eq!(row(&c, &base, &oleg), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_pause_is_per_user_and_per_base() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna, oleg) = base_with_oleg(&s, "Ліміти").await;
    let ira = result(
        call(
            &s,
            Some(&anna),
            "user.create",
            json!({"name": "Ірина Мельник", "password": "секрет-2", "roles": ["administrator"]}),
        )
        .await,
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    for _ in 0..5 {
        error(login(&s, &base, &oleg, "не той").await);
    }
    assert_paused(login(&s, &base, &oleg, "секрет-1").await);
    // Another user in the database is not paused.
    result(login(&s, &base, &ira, "секрет-2").await);
    // Another database knows nothing of this one's failures.
    let (other, _, other_oleg) = base_with_oleg(&s, "Інша").await;
    assert_ne!(other, base);
    result(login(&s, &other, &other_oleg, "секрет-1").await);
    assert_eq!(row(&s, &other, &other_oleg), None);
}

/// A guesser pauses the user on the guesser's own network only: the user logs in from another one,
/// and that login does not end the guesser's pause.
#[tokio::test(flavor = "multi_thread")]
async fn the_pause_holds_the_user_on_the_network_of_the_failures_only() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, _, oleg) = base_with_oleg(&s, "Ліміти").await;
    let login_from = |peer: &'static str, password: &'static str| {
        let (s, base, oleg) = (&s, base.clone(), oleg.clone());
        async move {
            call_from(
                s,
                peer,
                None,
                "auth.login",
                json!({"baseId": base, "userId": oleg, "password": password}),
            )
            .await
        }
    };
    for _ in 0..5 {
        error(login_from("203.0.113.7", "не той").await);
    }
    // The guesser's network, another address of it too.
    assert_paused(login_from("203.0.113.7", "секрет-1").await);
    assert_paused(login_from("203.0.113.99", "секрет-1").await);
    // The user at the office logs in.
    let ok = result(login_from("198.51.100.20", "секрет-1").await);
    assert!(ok["token"].is_string(), "{ok}");
    assert_paused(login_from("203.0.113.7", "секрет-1").await);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_limit_by_address_stays_in_the_process() {
    let dir = data_dir();
    let a = start(dir.path());
    let (base, anna, _) = base_with_oleg(&a, "Ліміти").await;
    // With 31 users who have passwords, each failing once from the same address, no user is paused,
    // but the address is.
    let mut users = Vec::new();
    for n in 0..32 {
        let u = result(
            call(
                &a,
                Some(&anna),
                "user.create",
                json!({"name": format!("Користувач {n}"), "password": "пароль", "roles": ["administrator"]}),
            )
            .await,
        );
        users.push(u["id"].as_str().unwrap().to_string());
    }
    let peer = "192.168.1.50";
    for u in &users[..31] {
        let e = error(
            call_from(
                &a,
                peer,
                None,
                "auth.login",
                json!({"baseId": base, "userId": u, "password": "не той"}),
            )
            .await,
        );
        assert_eq!(e["code"], 1001, "{e}");
    }
    let last = json!({"baseId": base, "userId": users[31], "password": "пароль"});
    assert_paused(call_from(&a, peer, None, "auth.login", last.clone()).await);
    // Another address on the same process is not paused.
    result(call_from(&a, "192.168.1.51", None, "auth.login", last.clone()).await);
    // The limit by address is of this process only.
    let b = start(dir.path());
    result(call_from(&b, peer, None, "auth.login", last).await);
}

/// Counts the responses by code: `1001` means the password was checked and was wrong, `1006` means
/// a pause rejected the attempt without checking the password.
fn codes(answers: &[Value]) -> (usize, usize) {
    let of = |code: i64| {
        answers
            .iter()
            .filter(|v| v["error"]["code"] == code)
            .count()
    };
    assert_eq!(of(1001) + of(1006), answers.len(), "{answers:#?}");
    (of(1001), of(1006))
}

/// Parallel attempts cannot all pass the pause check before one of them fails (without the global
/// mutex, `check_limits` → `verify_password` → `failed` would let N simultaneous guesses through):
/// of 20 at once, 5 passwords are checked and the rest are paused.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn parallel_guesses_check_no_more_passwords_than_the_limit() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, _, oleg) = base_with_oleg(&s, "Ліміти").await;
    let answers = futures_util::future::join_all((0..20).map(|n| {
        let s = s.clone();
        let (base, oleg) = (base.clone(), oleg.clone());
        async move { login(&s, &base, &oleg, &format!("не той {n}")).await }
    }))
    .await;
    assert_eq!(codes(&answers), (5, 15));
    assert_eq!(row(&s, &base, &oleg).unwrap().0, 5);
    // And the right password is paused too.
    assert_paused(login(&s, &base, &oleg, "секрет-1").await);
}

/// The same for the per-address limit: 40 users guess once each from one address at the same time,
/// and at most 31 passwords are checked (more than 30 failures in 10 min pause the address).
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn parallel_guesses_from_one_address_check_no_more_than_its_limit() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna, _) = base_with_oleg(&s, "Ліміти").await;
    let mut users = Vec::new();
    for n in 0..40 {
        let u = result(
            call(
                &s,
                Some(&anna),
                "user.create",
                json!({"name": format!("Користувач {n}"), "password": "пароль", "roles": ["administrator"]}),
            )
            .await,
        );
        users.push(u["id"].as_str().unwrap().to_string());
    }
    let answers = futures_util::future::join_all(users.iter().map(|u| {
        let s = s.clone();
        let params = json!({"baseId": base, "userId": u, "password": "не той"});
        async move { call_from(&s, "192.168.1.60", None, "auth.login", params).await }
    }))
    .await;
    assert_eq!(codes(&answers), (31, 9));
    // A refused attempt is not counted for its user.
    let unpaused = users.iter().filter(|u| row(&s, &base, u).is_none()).count();
    assert_eq!(unpaused, 9);
}

#[tokio::test]
async fn there_is_no_print_ticket() {
    let dir = data_dir();
    let s = start(dir.path());
    let doc = result(call(&s, None, "rpc.discover", json!({})).await);
    let names: Vec<&str> = doc["methods"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["name"].as_str())
        .collect();
    assert!(names.contains(&"auth.login"), "{names:?}");
    assert!(names.contains(&"print.document"), "{names:?}");
    assert!(!names.contains(&"auth.printTicket.get"), "{names:?}");
}

/// A stored pause time that does not parse (a damaged database) rejects the login with an error
/// naming what is damaged, rather than reading as «no pause», which would let password guessing go
/// on.
#[tokio::test(flavor = "multi_thread")]
async fn a_damaged_moment_of_the_pause_refuses_the_login() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, _, oleg) = base_with_oleg(&s, "Пошкоджена пауза").await;
    for _ in 1..=5 {
        error(login(&s, &base, &oleg, "не той").await);
    }
    s.with_base(&base, |conn| {
        Ok(conn.execute(
            "UPDATE sys_core_auth_failures SET locked_until = 'зламано' WHERE user_id = ?1",
            [&oleg],
        )?)
    })
    .expect("damage the pause");
    let e = error(login(&s, &base, &oleg, "секрет-1").await);
    assert!(
        e["message"]
            .as_str()
            .unwrap()
            .contains("пошкоджена позначка паузи входу"),
        "{e}"
    );
}
