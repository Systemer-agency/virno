//! Changing a password ends the user's other sessions. Changing one's own keeps the session that
//! made the change and ends the others. Another user's password, set or reset by the database
//! administrator or from the console, ends all of that user's sessions. A call that itself opens a
//! session (`auth.password.set`) keeps it. Other users' sessions and stored agent tokens are not
//! ended, and a rejected change ends nothing. The password change and the session ends are one
//! transaction: no call from an old session runs after the new password, and if ending fails, the
//! password is unchanged.
//!
//! The passwords here are made up.

use std::collections::BTreeSet;

use serde_json::{Value, json};
use server::app_mode::open_state;
use server::paths::Layout;
use server::{AppState, AuthMode, Caller, OriginPolicy};

use crate::app_client::{ADMIN_PASSWORD, PASSWORD, with_admin};

const PORT: u16 = 17720;
/// The login screen's text after a password change elsewhere.
const ENDED: &str = "Пароль змінено. Увійдіть з новим паролем";
const OLEG_PASSWORD: &str = "пароль-олега-1";

fn data_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("oblik-password-sessions-")
        .tempdir()
        .expect("temporary data directory")
}

fn start(dir: &std::path::Path) -> AppState {
    with_admin(
        open_state(
            // Олег's narrow role comes from the Enterprise role set; the fixture seeds it.
            crate::app_client::build_app_with_roles(),
            Layout::new(dir),
            None,
            OriginPolicy::own_origin(PORT),
            PORT,
        )
        .expect("app mode state")
        .with_auth(AuthMode::Required),
    )
}

fn caller(token: Option<&str>) -> Caller {
    Caller {
        token: token.map(str::to_string),
        ..Caller::local()
    }
}

fn body(method: &str, params: &Value) -> String {
    json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string()
}

async fn call(s: &AppState, token: Option<&str>, method: &str, params: Value) -> Value {
    s.dispatch_as(body(method, &params), caller(token))
        .await
        .response
        .expect("a response")
}

/// The same call from its own thread (for the race).
fn call_blocking(s: &AppState, token: &str, method: &str, params: &Value) -> Value {
    s.dispatch_blocking(&body(method, params), &caller(Some(token)))
        .response
        .expect("a response")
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

/// The session of `token` is alive: a call of it passes (not a public method: a public one
/// answers an ended session anonymously).
async fn alive(s: &AppState, token: &str) -> bool {
    let v = call(
        s,
        Some(token),
        "catalog.list",
        json!({"type": "counterparty"}),
    )
    .await;
    if let Some(e) = v.get("error") {
        eprintln!("not alive: {e}");
        return false;
    }
    true
}

/// The session of `token` ended because a password was changed: 1007 `SESSION_ENDED`
/// `PASSWORD_CHANGED` with the text of the login screen.
#[track_caller]
fn ended_by_the_password(v: Value) {
    let e = error(v);
    assert_eq!(e["code"], 1007, "{e}");
    assert_eq!(e["data"]["kind"], "SESSION_ENDED", "{e}");
    assert_eq!(e["data"]["reason"], "PASSWORD_CHANGED", "{e}");
    assert_eq!(e["message"], ENDED, "{e}");
}

async fn ended(s: &AppState, token: &str) {
    ended_by_the_password(
        call(
            s,
            Some(token),
            "catalog.list",
            json!({"type": "counterparty"}),
        )
        .await,
    );
}

/// A database with Анна (its creator, «Адміністратор») logged in:
/// `(base, Анна's token, Анна's id)`.
async fn base_with_anna(s: &AppState, name: &str) -> (String, String, String) {
    let r = result(
        call(
            s,
            None,
            "infobase.create",
            json!({"serverPassword": ADMIN_PASSWORD, "name": name, "template": "empty",
                   "firstUser": {"name": "Анна Коваль", "password": PASSWORD}}),
        )
        .await,
    );
    let base = r["id"].as_str().unwrap().to_string();
    let anna = r["token"].as_str().unwrap().to_string();
    let id = me(s, &anna).await.1;
    (base, anna, id)
}

/// `(session id, user id)` of the session `token`.
async fn me(s: &AppState, token: &str) -> (String, String) {
    let st = result(call(s, Some(token), "auth.status.get", json!({})).await);
    (
        st["session"]["id"].as_str().unwrap().to_string(),
        st["session"]["user"]["id"].as_str().unwrap().to_string(),
    )
}

/// Logs `user` in to `base` and returns the token.
async fn login(s: &AppState, base: &str, user: &str, password: &str) -> String {
    let r = result(
        call(
            s,
            None,
            "auth.login",
            json!({"baseId": base, "userId": user, "password": password}),
        )
        .await,
    );
    r["token"].as_str().unwrap().to_string()
}

/// Олег, made by Анна with [`OLEG_PASSWORD`] and the role «Бухгалтер з продажу» (counterparties
/// yes, «Користувачі й ролі» no): his id.
async fn oleg(s: &AppState, anna: &str) -> String {
    let role = "sales_accountant";
    let made = result(
        call(
            s,
            Some(anna),
            "user.create",
            json!({"name": "Олег Петренко", "password": OLEG_PASSWORD, "roles": [role]}),
        )
        .await,
    );
    made["id"].as_str().unwrap().to_string()
}

async fn delegated(s: &AppState, token: &str) -> String {
    result(
        call(
            s,
            Some(token),
            "session.agentToken.create",
            json!({"access": "READ", "label": "helper"}),
        )
        .await,
    )["token"]
        .as_str()
        .unwrap()
        .to_string()
}

async fn stored(s: &AppState, token: &str) -> String {
    result(
        call(
            s,
            Some(token),
            "user.agentToken.create",
            json!({"label": "звіти", "access": "READ"}),
        )
        .await,
    )["token"]
        .as_str()
        .unwrap()
        .to_string()
}

/// `(end_reason, ended_by)` of every ended `sys_core_auth_sessions` row of `user`, ordered by
/// session id.
fn ended_rows(s: &AppState, base: &str, user: &str) -> Vec<(String, String, Option<String>)> {
    s.with_base(base, |conn| {
        let mut stmt = conn.prepare(
            "SELECT id, COALESCE(end_reason, ''), ended_by FROM sys_core_auth_sessions
             WHERE user_id = ?1 AND ended_at IS NOT NULL ORDER BY id",
        )?;
        let rows = stmt
            .query_map([user], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })
    .unwrap()
}

/// `(who, the session, the reason)` of every `SESSION_END` in the database journal.
fn journal_ends(s: &AppState, base: &str) -> Vec<(String, String, String)> {
    s.with_base(base, |conn| {
        let mut stmt = conn.prepare(
            "SELECT o.user_name, l.details FROM pri_core_audit_entries l JOIN pri_core_audit_operations o ON o.id = l.op_id
             WHERE l.action = 'SESSION_END' ORDER BY l.id",
        )?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })
    .unwrap()
    .into_iter()
    .map(|(who, details)| {
        let d: Value = serde_json::from_str(&details).unwrap();
        // An event's details are either as written or under `after`.
        let d = if d.get("reason").is_some() {
            d
        } else {
            d["after"].clone()
        };
        (
            who,
            d["sessionId"].as_str().unwrap_or_default().to_string(),
            d["reason"].as_str().unwrap_or_default().to_string(),
        )
    })
    .collect()
}

/// The ids of the sessions in `session.list` for `token`.
async fn listed(s: &AppState, token: &str) -> BTreeSet<String> {
    result(call(s, Some(token), "session.list", json!({})).await)
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_string())
        .collect()
}

/// How many times database mutexes were acquired during `f`.
async fn acquisitions<F: std::future::Future<Output = Value>>(s: &AppState, f: F) -> (u64, Value) {
    let before = s.services().pool.acquisitions();
    let v = f.await;
    (s.services().pool.acquisitions() - before, v)
}

/// Changing one's own password (`user.setPassword` with the current one; Анна is the database
/// administrator, so this is also «the administrator changes his own password»): her other tab and
/// her other computer end with `PASSWORD_CHANGED`, while the tab that made the change and Олег's
/// session stay alive. `session.list` stops listing the ended sessions, and the journal records who
/// and why. The living tab's delegated token dies because of the password fingerprint, and a new
/// one works; an ended tab's delegated token dies with its tab. The stored agent token is not
/// touched. The change, ending the sessions and the session check take one database acquisition.
#[tokio::test]
async fn ones_own_password_ends_the_other_sessions_and_keeps_this_one() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, tab1, anna) = base_with_anna(&s, "Свій пароль").await;
    let tab2 = login(&s, &base, &anna, PASSWORD).await;
    let laptop = login(&s, &base, &anna, PASSWORD).await;
    let oleg_id = oleg(&s, &tab1).await;
    let oleg = login(&s, &base, &oleg_id, OLEG_PASSWORD).await;
    let (tab1_id, tab2_id, laptop_id) = (
        me(&s, &tab1).await.0,
        me(&s, &tab2).await.0,
        me(&s, &laptop).await.0,
    );
    let oleg_session = me(&s, &oleg).await.0;
    let of_tab1 = delegated(&s, &tab1).await;
    let of_tab2 = delegated(&s, &tab2).await;
    let agent = stored(&s, &tab1).await;
    let ends_before = journal_ends(&s, &base).len();

    let (n, v) = acquisitions(
        &s,
        call(
            &s,
            Some(&tab1),
            "user.setPassword",
            json!({"id": anna, "password": "новий-пароль-анни", "currentPassword": PASSWORD}),
        ),
    )
    .await;
    result(v);
    assert_eq!(
        n, 1,
        "the check of the session, the password and the end of the sessions"
    );

    assert!(alive(&s, &tab1).await, "the tab that changed the password");
    ended(&s, &tab2).await;
    ended(&s, &laptop).await;
    assert!(alive(&s, &oleg).await, "another person");
    // Delegated tokens die with the same reason: the living tab's through the password fingerprint,
    // the ended tab's because its session ended.
    for t in [&of_tab1, &of_tab2] {
        let e = error(call(&s, Some(t), "catalog.list", json!({"type": "counterparty"})).await);
        assert_eq!(e["code"], 1007, "{e}");
        assert_eq!(e["data"]["reason"], "PASSWORD_CHANGED", "{e}");
    }
    let fresh = delegated(&s, &tab1).await;
    result(
        call(
            &s,
            Some(&fresh),
            "catalog.list",
            json!({"type": "counterparty"}),
        )
        .await,
    );
    // A stored agent token is a separate credential, revoked on its own.
    result(
        call(
            &s,
            Some(&agent),
            "catalog.list",
            json!({"type": "counterparty"}),
        )
        .await,
    );

    assert_eq!(
        listed(&s, &tab1).await,
        BTreeSet::from([tab1_id.clone(), oleg_session.clone()])
    );
    let rows = ended_rows(&s, &base, &anna);
    assert_eq!(
        rows,
        {
            let mut v = vec![
                (
                    tab2_id.clone(),
                    "PASSWORD_CHANGED".to_string(),
                    Some(anna.clone()),
                ),
                (
                    laptop_id.clone(),
                    "PASSWORD_CHANGED".to_string(),
                    Some(anna.clone()),
                ),
            ];
            v.sort();
            v
        },
        "only the other sessions of Анна, ended by her"
    );
    assert!(ended_rows(&s, &base, &oleg_id).is_empty());
    let ends: Vec<_> = journal_ends(&s, &base).split_off(ends_before);
    let mut sessions: Vec<&str> = ends.iter().map(|(_, id, _)| id.as_str()).collect();
    sessions.sort_unstable();
    let mut expected = [tab2_id.as_str(), laptop_id.as_str()];
    expected.sort_unstable();
    assert_eq!(sessions, expected, "{ends:?}");
    for (who, _, reason) in &ends {
        assert_eq!(who, "Анна Коваль");
        assert_eq!(reason, "PASSWORD_CHANGED");
    }
    // The old password no longer opens a session; the new one does.
    let e = error(
        call(
            &s,
            None,
            "auth.login",
            json!({"baseId": base, "userId": anna, "password": PASSWORD}),
        )
        .await,
    );
    assert_ne!(e["code"], 1007, "a wrong password, not a session: {e}");
    login(&s, &base, &anna, "новий-пароль-анни").await;
}

/// Setting another user's password (`user.setPassword` by the database administrator) or resetting
/// it with «попросити змінити» ends all of that user's sessions, and their delegated token with
/// them; the administrator's session stays alive.
#[tokio::test]
async fn the_administrator_ends_every_session_of_the_person() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna, _) = base_with_anna(&s, "Пароль адміністратором").await;
    let oleg_id = oleg(&s, &anna).await;
    let mut password = OLEG_PASSWORD.to_string();
    for (next, forced) in [("пароль-від-анни-1", false), ("пароль-від-анни-2", true)]
    {
        let one = login(&s, &base, &oleg_id, &password).await;
        let two = login(&s, &base, &oleg_id, &password).await;
        let of_one = delegated(&s, &one).await;
        result(
            call(
                &s,
                Some(&anna),
                "user.setPassword",
                json!({"id": oleg_id, "password": next, "mustChangePassword": forced}),
            )
            .await,
        );
        ended(&s, &one).await;
        ended(&s, &two).await;
        let e = error(
            call(
                &s,
                Some(&of_one),
                "catalog.list",
                json!({"type": "counterparty"}),
            )
            .await,
        );
        assert_eq!(e["data"]["reason"], "PASSWORD_CHANGED", "{e}");
        assert!(alive(&s, &anna).await, "the administrator");
        password = next.to_string();
    }
    let rows = ended_rows(&s, &base, &oleg_id);
    assert_eq!(rows.len(), 4, "{rows:?}");
    assert!(
        rows.iter()
            .all(|(_, reason, by)| reason == "PASSWORD_CHANGED" && by.is_some()),
        "{rows:?}"
    );
}

/// A rejected change ends nothing: a wrong current password, a too-short password, an empty one, or
/// another user's password without permission.
#[tokio::test]
async fn a_refused_change_ends_nothing() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, tab1, anna) = base_with_anna(&s, "Відмова").await;
    let tab2 = login(&s, &base, &anna, PASSWORD).await;
    let oleg_id = oleg(&s, &tab1).await;
    let oleg = login(&s, &base, &oleg_id, OLEG_PASSWORD).await;
    let refused = [
        (
            &tab1,
            json!({"id": anna, "password": "новий-пароль-анни", "currentPassword": "не той пароль"}),
        ),
        (
            &tab1,
            json!({"id": anna, "password": "1", "currentPassword": PASSWORD}),
        ),
        (&tab1, json!({"id": oleg_id, "password": ""})),
        (&oleg, json!({"id": anna, "password": "пароль-від-олега"})),
    ];
    for (token, params) in refused {
        error(call(&s, Some(token), "user.setPassword", params).await);
    }
    for t in [&tab1, &tab2, &oleg] {
        assert!(alive(&s, t).await);
    }
    assert!(ended_rows(&s, &base, &anna).is_empty());
    assert!(ended_rows(&s, &base, &oleg_id).is_empty());
}

/// A notification (no `id`, no response) sets the password like a request and also ends the other
/// sessions, because the user is read from the call, not from its response.
#[tokio::test]
async fn a_notification_ends_the_sessions_too() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, tab1, anna) = base_with_anna(&s, "Сповіщення").await;
    let tab2 = login(&s, &base, &anna, PASSWORD).await;
    let text = json!({"jsonrpc": "2.0", "method": "user.setPassword",
                      "params": {"id": anna, "password": "новий-пароль-анни", "currentPassword": PASSWORD}})
    .to_string();
    let out = s.dispatch_as(text, caller(Some(&tab1))).await;
    assert!(out.response.is_none());
    assert!(alive(&s, &tab1).await);
    ended(&s, &tab2).await;
}

/// The password change and the session ends are one transaction: when ending fails (a test trigger
/// rejects it), the password and the sessions stay as they were, never «a new password and an old
/// session alive». The same holds for `auth.password.set`.
#[tokio::test]
async fn a_failed_end_leaves_the_password_as_it_was() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, tab1, anna) = base_with_anna(&s, "Одна транзакція").await;
    let tab2 = login(&s, &base, &anna, PASSWORD).await;
    let oleg_id = oleg(&s, &tab1).await;
    let oleg = login(&s, &base, &oleg_id, OLEG_PASSWORD).await;
    refuse_the_end(dir.path(), &base);
    for (token, params) in [
        (
            &tab1,
            json!({"id": anna, "password": "новий-пароль-анни", "currentPassword": PASSWORD}),
        ),
        (
            &tab1,
            json!({"id": oleg_id, "password": "пароль-від-анни-1"}),
        ),
    ] {
        error(call(&s, Some(token), "user.setPassword", params).await);
    }
    for t in [&tab1, &tab2, &oleg] {
        assert!(alive(&s, t).await);
    }
    // The old passwords still open sessions.
    login(&s, &base, &anna, PASSWORD).await;
    login(&s, &base, &oleg_id, OLEG_PASSWORD).await;
    // `auth.password.set` for a user whose administrator-set password must be changed is rejected
    // the same way, and that password stays.
    asked_to_change(dir.path(), &base, &oleg_id);
    error(
        call(
            &s,
            None,
            "auth.password.set",
            json!({"baseId": base, "userId": oleg_id, "password": "свій-пароль-олега",
                   "currentPassword": OLEG_PASSWORD}),
        )
        .await,
    );
    assert!(alive(&s, &oleg).await);
    // The given password still has to be changed, and the rejected call opened no session either.
    let e = error(
        call(
            &s,
            None,
            "auth.login",
            json!({"baseId": base, "userId": oleg_id, "password": OLEG_PASSWORD}),
        )
        .await,
    );
    assert_eq!(e["code"], 1006, "{e}");
    assert_eq!(e["data"]["kind"], "PASSWORD_CHANGE_REQUIRED", "{e}");
}

/// Adds a trigger to the database file that rejects every session end with `PASSWORD_CHANGED`.
fn refuse_the_end(dir: &std::path::Path, base: &str) {
    let conn = rusqlite::Connection::open(Layout::new(dir).base_file(base)).unwrap();
    conn.busy_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    conn.execute_batch(
        "CREATE TRIGGER sys_core_auth_sessions__trg_test_probe_refuses_the_end BEFORE UPDATE OF ended_at ON sys_core_auth_sessions
         WHEN NEW.end_reason = 'PASSWORD_CHANGED'
         BEGIN SELECT RAISE(ABORT, 'probe'); END;",
    )
    .unwrap();
}

/// Sets «Попросити змінити пароль» for `user` directly in the database file, as the administrator
/// would with `user.setPassword {mustChangePassword}`, which would end the sessions right away.
fn asked_to_change(dir: &std::path::Path, base: &str, user: &str) {
    let conn = rusqlite::Connection::open(Layout::new(dir).base_file(base)).unwrap();
    conn.busy_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    let n = conn
        .execute(
            "UPDATE pri_core_users SET password_change = 1 WHERE id = ?1",
            [user],
        )
        .unwrap();
    assert_eq!(n, 1);
}

/// `auth.password.set` itself opens a session for the user: that one stays alive, and every earlier
/// session ends with `PASSWORD_CHANGED`. This covers replacing the password the administrator gave
/// with the user's own, and setting the first password of a user without one.
#[tokio::test]
async fn the_password_of_the_login_keeps_the_session_it_opens() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna, _) = base_with_anna(&s, "Пароль під час входу").await;
    let oleg_id = oleg(&s, &anna).await;
    // The user's own password replaces the given one.
    let old = login(&s, &base, &oleg_id, OLEG_PASSWORD).await;
    asked_to_change(dir.path(), &base, &oleg_id);
    let r = result(
        call(
            &s,
            None,
            "auth.password.set",
            json!({"baseId": base, "userId": oleg_id, "password": "свій-пароль-олега",
                   "currentPassword": OLEG_PASSWORD}),
        )
        .await,
    );
    let new = r["token"].as_str().unwrap().to_string();
    ended(&s, &old).await;
    assert!(alive(&s, &new).await);
    assert!(alive(&s, &anna).await);
    // The first password of a user without one (a database created before passwords were required).
    crate::first_password::clear_password(dir.path(), &base, &oleg_id);
    let r = result(
        call(
            &s,
            None,
            "auth.password.set",
            json!({"baseId": base, "userId": oleg_id, "password": "перший-пароль-олега"}),
        )
        .await,
    );
    let first = r["token"].as_str().unwrap().to_string();
    ended(&s, &new).await;
    assert!(alive(&s, &first).await);
    assert!(alive(&s, &anna).await);
    let rows = ended_rows(&s, &base, &oleg_id);
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(
        rows.iter()
            .all(|(_, reason, _)| reason == "PASSWORD_CHANGED"),
        "{rows:?}"
    );
}

/// The user's sessions in another database stay alive, because a user is a row in one database's
/// users.
#[tokio::test]
async fn the_sessions_in_another_base_live() {
    let dir = data_dir();
    let s = start(dir.path());
    let (_, here, anna) = base_with_anna(&s, "Перша база").await;
    let (_, there, _) = base_with_anna(&s, "Друга база").await;
    result(
        call(
            &s,
            Some(&here),
            "user.setPassword",
            json!({"id": anna, "password": "новий-пароль-анни", "currentPassword": PASSWORD}),
        )
        .await,
    );
    assert!(
        alive(&s, &there).await,
        "Анна Коваль of another base is another person"
    );
}

/// A race: while one tab changes the password, the other writes as fast as it can. Every successful
/// write from the other tab is in the journal before the password change, and once it is rejected,
/// it stays rejected.
#[test]
fn a_call_of_an_old_session_never_succeeds_after_the_change() {
    let dir = data_dir();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let s = start(dir.path());
    let (base, tab1, anna) = rt.block_on(base_with_anna(&s, "Гонка"));
    let tab2 = rt.block_on(login(&s, &base, &anna, PASSWORD));
    let tab2_id = rt.block_on(me(&s, &tab2)).0;
    let go = std::sync::Arc::new(std::sync::Barrier::new(2));
    let writer = {
        let (s, tab2, go) = (s.clone(), tab2.clone(), go.clone());
        std::thread::spawn(move || {
            go.wait();
            let mut answers = Vec::new();
            for i in 0..400 {
                let v = call_blocking(
                    &s,
                    &tab2,
                    "catalog.save",
                    &json!({"type": "counterparty", "item": {"name": format!("ТОВ «Гонка {i}»"), "data": {"kind": "LEGAL"}}}),
                );
                let refused = v.get("error").is_some();
                answers.push(v);
                if refused && answers.len() > 3 {
                    // Makes a few more writes after the rejection to check that it stays.
                    if answers
                        .iter()
                        .rev()
                        .take(3)
                        .all(|a| a.get("error").is_some())
                    {
                        break;
                    }
                }
            }
            answers
        })
    };
    go.wait();
    std::thread::sleep(std::time::Duration::from_millis(30));
    result(call_blocking(
        &s,
        &tab1,
        "user.setPassword",
        &json!({"id": anna, "password": "новий-пароль-анни", "currentPassword": PASSWORD}),
    ));
    let answers = writer.join().unwrap();
    let first_refusal = answers
        .iter()
        .position(|a| a.get("error").is_some())
        .expect("the old tab is refused at last");
    assert!(
        answers[first_refusal..]
            .iter()
            .all(|a| a.get("error").is_some()),
        "a success after a refusal"
    );
    ended_by_the_password(answers[first_refusal].clone());
    let (last_write, change): (Option<i64>, i64) = s
        .with_base(&base, |conn| {
            let last = conn.query_row(
                "SELECT max(id) FROM pri_core_audit_operations WHERE method = 'catalog.save' AND session_id = ?1",
                [&tab2_id],
                |r| r.get(0),
            )?;
            let change = conn.query_row(
                "SELECT id FROM pri_core_audit_operations WHERE method = 'user.setPassword'",
                [],
                |r| r.get(0),
            )?;
            Ok((last, change))
        })
        .unwrap();
    assert_eq!(
        answers.iter().filter(|a| a.get("error").is_none()).count(),
        first_refusal
    );
    if let Some(last) = last_write {
        assert!(
            last < change,
            "a write of the old tab after the change: {last} > {change}"
        );
    }
}

/// `user.setPassword` of one's own password with `current` as the current one.
fn own_change(user: &str, current: Value, password: &str) -> Value {
    json!({"id": user, "currentPassword": current, "password": password})
}

/// The answer of a paused login: 1006 with the seconds to wait.
#[track_caller]
fn paused(v: Value) {
    let e = error(v);
    assert_eq!(e["code"], 1006, "{e}");
    assert!(e["message"].as_str().unwrap().contains("спроб"), "{e}");
}

/// An open session does not let anyone try the current password of its user again and again: the
/// attempts are counted with those of the login, and the pause is the same. A value that is not a
/// text is refused unchecked.
#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_current_password_is_paused_like_a_login() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna, id) = base_with_anna(&s, "Паузи").await;
    for guess in [
        json!(12345),
        json!("здогад-1"),
        json!("здогад-2"),
        json!("здогад-3"),
        json!("здогад-4"),
        json!("здогад-5"),
    ] {
        let e = error(
            call(
                &s,
                Some(&anna),
                "user.setPassword",
                own_change(&id, guess, "новий-пароль-1"),
            )
            .await,
        );
        assert_eq!(e["code"], 1001, "{e}");
        assert_eq!(e["data"]["messages"][0]["field"], "currentPassword", "{e}");
    }
    // The right one is not checked during the pause, here or at the login.
    paused(
        call(
            &s,
            Some(&anna),
            "user.setPassword",
            own_change(&id, json!(PASSWORD), "новий-пароль-1"),
        )
        .await,
    );
    paused(
        call(
            &s,
            None,
            "auth.login",
            json!({"baseId": base, "userId": id, "password": PASSWORD}),
        )
        .await,
    );
    assert!(alive(&s, &anna).await, "the session itself goes on");
}

/// The calls of a batch count one by one: the sixth is not checked.
#[tokio::test(flavor = "multi_thread")]
async fn a_batch_does_not_get_around_the_pause() {
    let dir = data_dir();
    let s = start(dir.path());
    let (_, anna, id) = base_with_anna(&s, "Пакет").await;
    let batch: Vec<Value> = (0..10)
        .map(|n| {
            let guess = if n == 9 {
                PASSWORD.to_string()
            } else {
                format!("здогад-{n}")
            };
            json!({"jsonrpc": "2.0", "id": n, "method": "user.setPassword",
                   "params": own_change(&id, json!(guess), "новий-пароль-1")})
        })
        .collect();
    let answers = s
        .dispatch_as(Value::Array(batch).to_string(), caller(Some(&anna)))
        .await
        .response
        .expect("a response");
    let codes: Vec<i64> = answers
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["error"]["code"].as_i64().unwrap_or(0))
        .collect();
    assert_eq!(
        codes,
        [1001, 1001, 1001, 1001, 1001, 1006, 1006, 1006, 1006, 1006]
    );
}

/// The right password clears the count; a new password the rules refuse and another user's
/// password are no attempts.
#[tokio::test(flavor = "multi_thread")]
async fn only_wrong_current_passwords_in_a_row_count() {
    let dir = data_dir();
    let s = start(dir.path());
    let (_, anna, id) = base_with_anna(&s, "Без паузи").await;
    let mut current = PASSWORD.to_string();
    for round in 0..3 {
        for n in 0..4 {
            let guess = json!(format!("здогад-{n}"));
            let e = error(
                call(
                    &s,
                    Some(&anna),
                    "user.setPassword",
                    own_change(&id, guess, "новий-пароль-1"),
                )
                .await,
            );
            assert_eq!(e["code"], 1001, "{e}");
        }
        let next = format!("новий-пароль-{round}");
        result(
            call(
                &s,
                Some(&anna),
                "user.setPassword",
                own_change(&id, json!(current), &next),
            )
            .await,
        );
        current = next;
    }
    for _ in 0..7 {
        // No current password is no attempt.
        let e = error(
            call(
                &s,
                Some(&anna),
                "user.setPassword",
                json!({"id": id, "password": "новий-пароль-9"}),
            )
            .await,
        );
        assert_eq!(e["code"], 1001, "{e}");
        let e = error(
            call(
                &s,
                Some(&anna),
                "user.setPassword",
                own_change(&id, json!(current), "1"),
            )
            .await,
        );
        assert_eq!(e["code"], 1001, "{e}");
        assert_eq!(e["data"]["messages"][0]["field"], "password", "{e}");
    }
    result(
        call(
            &s,
            Some(&anna),
            "user.setPassword",
            own_change(&id, json!(current), "новий-пароль-9"),
        )
        .await,
    );
}
