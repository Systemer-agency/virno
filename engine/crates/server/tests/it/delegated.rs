//! Delegated agent tokens: acceptance tests that need a server (the `session.agentToken.create`
//! method, the check on every call, the journal, the log, the write queue). An agent channel is
//! tested by the build that mounts it. The others are
//! `config::tests::channel_jobs_come_from_the_environment` and
//! `channel::tests::the_fingerprint_of_a_delegation`. Pure logic is covered by unit tests:
//! `auth_delegated` (the term, the code `k`), `rpc` (the levels exhaustively, `Ctx::with_base` and
//! the path of `ServerGate::open`), `auth` (the grammar, `Debug`), `channel::signer` (the domains).
//!
//! The secrets here are made up; the server under test issues the tokens, which live for minutes.

use std::time::{Duration, Instant};

use crate::build_app;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Value, json};
use server::app_mode::open_state;
use server::auth_delegated::BindingSecret;
use server::paths::Layout;
use server::{AppState, AuthMode, Caller, OriginPolicy};

const PORT: u16 = 17380;

pub(crate) fn data_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("oblik-delegated-")
        .tempdir()
        .expect("temporary data directory")
}

pub(crate) fn start(dir: &std::path::Path) -> AppState {
    crate::app_client::with_admin(
        open_state(
            crate::app_client::build_app_with_roles(),
            Layout::new(dir),
            None,
            OriginPolicy::own_origin(PORT),
            PORT,
        )
        .expect("app mode state"),
    )
    .with_auth(AuthMode::Required)
}

pub(crate) fn caller(token: Option<&str>) -> Caller {
    Caller {
        token: token.map(str::to_string),
        ..Caller::local()
    }
}

pub(crate) async fn send(state: &AppState, token: Option<&str>, body: Value) -> Value {
    state
        .dispatch_as(body.to_string(), caller(token))
        .await
        .response
        .expect("a response")
}

pub(crate) async fn call(
    state: &AppState,
    token: Option<&str>,
    method: &str,
    params: Value,
) -> Value {
    send(
        state,
        token,
        json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}),
    )
    .await
}

#[track_caller]
pub(crate) fn result(v: Value) -> Value {
    assert!(v.get("error").is_none(), "unexpected error: {v:#}");
    v["result"].clone()
}

#[track_caller]
pub(crate) fn error(v: Value) -> Value {
    assert!(v.get("result").is_none(), "an error expected: {v:#}");
    v["error"].clone()
}

/// `(code, kind, reason)` of an error.
#[track_caller]
pub(crate) fn refusal(v: Value) -> (i64, String, String) {
    let e = error(v);
    (
        e["code"].as_i64().unwrap_or_default(),
        e["data"]["kind"].as_str().unwrap_or_default().to_string(),
        e["data"]["reason"].as_str().unwrap_or_default().to_string(),
    )
}

/// A database with Анна logged in: `(base, Анна's token, Анна's id)`.
pub(crate) async fn base_with_anna(s: &AppState, name: &str) -> (String, String, String) {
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
    let st = result(call(s, Some(&anna), "auth.status.get", json!({})).await);
    let id = st["session"]["user"]["id"].as_str().unwrap().to_string();
    (base, anna, id)
}

/// Logs `user` in to `base` and returns the session token.
pub(crate) async fn login(s: &AppState, base: &str, user: &str, password: &str) -> String {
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

/// A user of `base` created by Анна with `roles` (`None`: «Адміністратор») and logged in:
/// `(id, token)`.
pub(crate) async fn person(
    s: &AppState,
    base: &str,
    anna: &str,
    name: &str,
    roles: Option<Vec<String>>,
) -> (String, String) {
    let roles = roles.unwrap_or_else(|| vec!["administrator".into()]);
    let params = json!({"name": name, "password": "пароль-людини-1", "roles": roles});
    let made = result(call(s, Some(anna), "user.create", params).await);
    let id = made["id"].as_str().unwrap().to_string();
    let token = login(s, base, &id, "пароль-людини-1").await;
    (id, token)
}

/// `session.agentToken.create` of the session `token`: the result.
pub(crate) async fn delegate(s: &AppState, token: &str, access: &str) -> Value {
    result(
        call(
            s,
            Some(token),
            "session.agentToken.create",
            json!({"access": access, "label": "helper"}),
        )
        .await,
    )
}

pub(crate) async fn delegated(s: &AppState, token: &str, access: &str) -> String {
    delegate(s, token, access).await["token"]
        .as_str()
        .unwrap()
        .to_string()
}

async fn counterparties(s: &AppState, token: &str) -> Value {
    call(
        s,
        Some(token),
        "catalog.list",
        json!({"type": "counterparty"}),
    )
    .await
}

/// The parts of a delegated token: the database, the kid and the seal's envelope `{e, v}`.
fn parts(token: &str) -> (String, String, Value) {
    let (base, rest) = token.split_once('.').unwrap();
    let rest = rest.strip_prefix("agd_v2~").unwrap();
    let mut p = rest.split('~');
    let kid = p.next().unwrap().to_string();
    let payload = URL_SAFE_NO_PAD.decode(p.next().unwrap()).unwrap();
    (
        base.to_string(),
        kid,
        serde_json::from_slice(&payload).unwrap(),
    )
}

/// A token that seals the envelope `text` (any JSON text) with the real key `kid` of `s` for the
/// database `base`: what a holder of the server key can make.
fn seal_text(s: &AppState, base: &str, kid: &str, text: &str) -> String {
    let keys = s.services().keys();
    let key = keys.get(kid).expect("the kid of the server");
    let derived = channel::hmac_sha256(
        key.bytes(),
        format!("oblik/token/delegated/{base}").as_bytes(),
    );
    let signed = format!("v2.{kid}.{}", URL_SAFE_NO_PAD.encode(text));
    let tag = URL_SAFE_NO_PAD.encode(channel::hmac_sha256(&derived, signed.as_bytes()));
    format!("{base}.agd_{}.{tag}", signed)
        .replace('.', "~")
        .replacen('~', ".", 1)
}

/// The token of `token` with its claim changed by `change`, sealed again with the real key.
fn changed(s: &AppState, token: &str, change: impl FnOnce(&mut Value)) -> String {
    let (base, kid, mut env) = parts(token);
    change(&mut env);
    seal_text(s, &base, &kid, &env.to_string())
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

/// Every JSON line logged while `f` runs on a runtime in this thread (with the binary's subscriber,
/// `crate::without_session::capture_log`).
fn captured<T>(f: impl FnOnce(&tokio::runtime::Runtime) -> T) -> (T, Vec<Value>) {
    use crate::without_session::{Buffer, CAPTURE, capture_log};
    capture_log();
    let buf = Buffer::default();
    let blocking = buf.clone();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .on_thread_start(move || CAPTURE.with(|c| *c.borrow_mut() = Some(blocking.clone())))
        .build()
        .expect("runtime");
    CAPTURE.with(|c| *c.borrow_mut() = Some(buf.clone()));
    let out = f(&rt);
    drop(rt);
    CAPTURE.with(|c| *c.borrow_mut() = None);
    let text = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
    let lines = text
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .collect();
    (out, lines)
}

/// A digest of every row of every table of the database `base`, except the tables in `except`.
fn digest(s: &AppState, base: &str, except: &[&str]) -> Vec<(String, i64, String)> {
    s.with_base(base, |conn| {
        let tables: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")?
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        let mut out = Vec::new();
        for t in tables.into_iter().filter(|t| !except.contains(&t.as_str())) {
            let mut stmt = conn.prepare(&format!("SELECT * FROM \"{t}\""))?;
            let n = stmt.column_count();
            let mut rows = stmt.query([])?;
            let mut text = String::new();
            let mut count = 0;
            while let Some(r) = rows.next()? {
                count += 1;
                for i in 0..n {
                    let v: rusqlite::types::Value = r.get(i)?;
                    text.push_str(&format!("{v:?}|"));
                }
                text.push('\n');
            }
            out.push((t, count, server::auth::sha256_hex(&text)));
        }
        Ok(out)
    })
    .unwrap()
}

/// Whether any text in the database contains `needle`.
fn base_holds(s: &AppState, base: &str, needle: &str) -> bool {
    digest_text(s, base).contains(needle)
}

fn digest_text(s: &AppState, base: &str) -> String {
    s.with_base(base, |conn| {
        let tables: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")?
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        let mut text = String::new();
        for t in tables {
            let mut stmt = conn.prepare(&format!("SELECT * FROM \"{t}\""))?;
            let n = stmt.column_count();
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                for i in 0..n {
                    let v: rusqlite::types::Value = r.get(i)?;
                    text.push_str(&format!("{v:?}|"));
                }
            }
        }
        Ok(text)
    })
    .unwrap()
}

/// The `last_seen_at` of the session `id` of `base`.
fn last_seen(s: &AppState, base: &str, id: &str) -> String {
    s.with_base(base, |conn| {
        Ok(conn.query_row(
            "SELECT last_seen_at FROM sys_core_auth_sessions WHERE id = ?1",
            [id],
            |r| r.get(0),
        )?)
    })
    .unwrap()
}

async fn session_id(s: &AppState, token: &str) -> String {
    result(call(s, Some(token), "auth.status.get", json!({})).await)["session"]["id"]
        .as_str()
        .unwrap()
        .to_string()
}

/// The term is 60–600 s, or 300 if none is given, and `expiresAt` is that long from now.
#[tokio::test]
async fn the_term_is_from_one_to_ten_minutes() {
    let dir = data_dir();
    let s = start(dir.path());
    let (_, anna, _) = base_with_anna(&s, "Строк").await;
    for bad in [59, 601, 0] {
        let e = error(
            call(
                &s,
                Some(&anna),
                "session.agentToken.create",
                json!({"access": "READ", "label": "helper", "ttlSeconds": bad}),
            )
            .await,
        );
        assert_eq!(e["code"], 1001, "{bad}: {e}");
    }
    for (asked, given) in [(None, 300), (Some(60), 60), (Some(600), 600)] {
        let mut params = json!({"access": "READ", "label": "helper"});
        if let Some(t) = asked {
            params["ttlSeconds"] = json!(t);
        }
        let before = chrono::Utc::now();
        let t = result(call(&s, Some(&anna), "session.agentToken.create", params).await);
        assert_eq!(t["ttlSeconds"], given, "{t}");
        assert_eq!(t["access"], "READ");
        assert_eq!(t["label"], "helper");
        let at = chrono::DateTime::parse_from_rfc3339(t["expiresAt"].as_str().unwrap()).unwrap();
        let left = at.signed_duration_since(before).num_seconds();
        assert!(
            (given - 2..=given + 2).contains(&left),
            "{left} for {given}"
        );
        // The seal carries the same expiry as the response.
        let (_, _, env) = parts(t["token"].as_str().unwrap());
        assert_eq!(env["e"].as_i64().unwrap(), at.timestamp());
    }
    for bad in [
        json!({"access": "ADMIN", "label": "helper"}),
        json!({"access": "READ", "label": "Помічник"}),
        json!({"access": "READ"}),
        json!({"label": "helper"}),
    ] {
        let e = error(call(&s, Some(&anna), "session.agentToken.create", bad.clone()).await);
        assert_eq!(e["code"], 1001, "{bad}: {e}");
    }
}

/// A token dies with its session (a logout, ending by another session, or idleness) at the next
/// call, with the session's reason, and the check writes nothing to the database.
#[tokio::test]
async fn a_token_dies_with_the_session() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna, anna_id) = base_with_anna(&s, "Сеанс").await;
    // the logout
    let t = delegated(&s, &anna, "READ").await;
    result(counterparties(&s, &t).await);
    result(call(&s, Some(&anna), "auth.logout", json!({})).await);
    assert_eq!(
        refusal(counterparties(&s, &t).await),
        (1007, "SESSION_ENDED".into(), "LOGOUT".into())
    );
    // The end by another session of hers.
    let one = login(&s, &base, &anna_id, crate::app_client::PASSWORD).await;
    let other = login(&s, &base, &anna_id, crate::app_client::PASSWORD).await;
    let t = delegated(&s, &one, "READ").await;
    result(counterparties(&s, &t).await);
    let id = session_id(&s, &one).await;
    result(call(&s, Some(&other), "session.end", json!({"id": id})).await);
    assert_eq!(
        refusal(counterparties(&s, &t).await),
        (1007, "SESSION_ENDED".into(), "ENDED_BY".into())
    );
    // Idleness: the call is rejected, and the agent does not record the end of the session; the
    // user's next call does.
    let t = delegated(&s, &other, "READ").await;
    let id = session_id(&s, &other).await;
    s.services().auth.set_idle_limit(Duration::from_secs(3600));
    s.with_base(&base, |conn| {
        conn.execute(
            "UPDATE sys_core_auth_sessions SET last_seen_at = '2026-01-01T00:00:00.000Z' WHERE id = ?1",
            [&id],
        )?;
        Ok(())
    })
    .unwrap();
    let before = digest(&s, &base, &[]);
    assert_eq!(
        refusal(counterparties(&s, &t).await),
        (1007, "SESSION_ENDED".into(), "IDLE".into())
    );
    assert_eq!(digest(&s, &base, &[]), before, "the check wrote nothing");
}

/// A token opens only in its own database: not with another prefix, nor on another server with the
/// same keys and the same secret over its own `local` database. A database deleted and recreated
/// with the same id is likewise a different file without the session.
#[tokio::test]
async fn a_token_opens_only_in_its_base() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna, _) = base_with_anna(&s, "Своя").await;
    let (other, _, _) = base_with_anna(&s, "Чужа").await;
    let t = delegated(&s, &anna, "READ").await;
    let moved = t.replacen(&format!("{base}."), &format!("{other}."), 1);
    assert_eq!(refusal(counterparties(&s, &moved).await).1, "NOT_LOGGED_IN");
    // Two servers, each with its own `local` database, share the keys and the binding secret.
    let shared = BindingSecret::shared([42; 32]);
    let keys = server::secrets::ServerKeys::new(
        vec![server::secrets::SigningKey::for_tests([7; 32])],
        server::secrets::KeySource::Process,
    );
    let serve = || {
        let app = build_app(Some(":memory:")).expect("app");
        let conn = app.open_in_memory().expect("base");
        crate::app_client::with_admin(AppState::new(app, conn))
            .with_auth(AuthMode::Required)
            .with_signing_keys(keys.clone())
            .with_delegation_secret(shared.clone())
    };
    let first_user = |st: &AppState| {
        let st = st.clone();
        async move {
            let made = result(
                call(
                    &st,
                    None,
                    "auth.firstUser.create",
                    json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "baseId": "local", "name": "Анна Коваль", "password": crate::app_client::PASSWORD}),
                )
                .await,
            );
            made["token"]
                .as_str()
                .expect("a token of a login")
                .to_string()
        }
    };
    let (a, b) = (serve(), serve());
    let (anna_a, _) = (first_user(&a).await, first_user(&b).await);
    let ta = delegated(&a, &anna_a, "READ").await;
    result(counterparties(&a, &ta).await);
    assert_eq!(refusal(counterparties(&b, &ta).await).1, "NOT_LOGGED_IN");
    // The database is deleted and recreated with the same id: the `local` file is removed and a new
    // one is created at the same path, with the same keys and secret. The token's session is not
    // there.
    let file_dir = data_dir();
    let file = file_dir.path().join("oblik.db");
    let serve_file = || {
        let app = build_app(Some(file.to_str().unwrap())).expect("app");
        let conn = app.open(&file).expect("base");
        crate::app_client::with_admin(AppState::new(app, conn))
            .with_auth(AuthMode::Required)
            .with_signing_keys(keys.clone())
            .with_delegation_secret(shared.clone())
    };
    let old = serve_file();
    let anna_old = first_user(&old).await;
    let t_old = delegated(&old, &anna_old, "READ").await;
    result(counterparties(&old, &t_old).await);
    old.shutdown_bases();
    drop(old);
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", file.display()));
    }
    let new = serve_file();
    first_user(&new).await;
    assert_eq!(
        refusal(counterparties(&new, &t_old).await).1,
        "NOT_LOGGED_IN"
    );
}

/// A delegated token has the same limits as a stored token of the same level, with byte-for-byte
/// the same rejection for the effects `NONE`, `PREFERENCES`, `DATA`, `ADMIN`, `EXTERNAL`, `Never`,
/// and for an unknown param.
#[tokio::test]
async fn a_delegated_token_has_the_limits_of_an_agent_token() {
    let dir = data_dir();
    let s = start(dir.path());
    let (_, anna, _) = base_with_anna(&s, "Межі").await;
    let probes = [
        ("catalog.list", json!({"type": "counterparty", "bogus": 1})),
        ("ui.prefs.set", json!({})),
        ("catalog.save", json!({"type": "counterparty"})),
        ("user.create", json!({"name": "Хтось"})),
        ("bug.report", json!({})),
        ("user.agentToken.list", json!({})),
        (
            "session.agentToken.create",
            json!({"access": "READ", "label": "a"}),
        ),
        ("infobase.list", json!({"filter": 1})),
        ("nope.method", json!({})),
    ];
    for access in ["READ", "WRITE"] {
        let stored = result(
            call(
                &s,
                Some(&anna),
                "user.agentToken.create",
                json!({"label": "тест", "access": access}),
            )
            .await,
        )["token"]
            .as_str()
            .unwrap()
            .to_string();
        let mine = delegated(&s, &anna, access).await;
        for (method, params) in &probes {
            let a = call(&s, Some(&stored), method, params.clone()).await;
            let b = call(&s, Some(&mine), method, params.clone()).await;
            assert_eq!(
                a.get("error"),
                b.get("error"),
                "{access} {method}: {a} / {b}"
            );
            assert!(b.get("error").is_some(), "{access} {method}: {b}");
        }
    }
}

/// The codes of all roles in the database except the administrator role.
async fn roles(s: &AppState, anna: &str) -> Vec<String> {
    let list = result(call(s, Some(anna), "access.role.list", json!({})).await);
    let items = list.as_array().cloned().unwrap_or_default();
    items
        .iter()
        .filter_map(|r| r["code"].as_str())
        .filter(|c| *c != "administrator")
        .map(str::to_string)
        .collect()
}

/// Widening or narrowing the rights stops the token (`ACCESS_CHANGED`); switching to a copy of the
/// role with the same composition does not. Disabling the user also stops it.
#[tokio::test]
async fn a_token_dies_when_the_rights_change() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna, _) = base_with_anna(&s, "Права").await;
    let codes = roles(&s, &anna).await;
    let role = codes.first().expect("a role but the administrator").clone();
    let (oleg, oleg_token) =
        person(&s, &base, &anna, "Олег Петренко", Some(vec![role.clone()])).await;
    let set = |roles: Vec<String>| {
        let (s, anna, oleg) = (s.clone(), anna.clone(), oleg.clone());
        async move {
            result(
                call(
                    &s,
                    Some(&anna),
                    "access.userRoles.set",
                    json!({"user": oleg, "roles": roles}),
                )
                .await,
            );
        }
    };
    // widened
    let t = delegated(&s, &oleg_token, "READ").await;
    set(vec![role.clone(), "administrator".into()]).await;
    assert_eq!(
        refusal(call(&s, Some(&t), "auth.status.get", json!({})).await),
        (1007, "SESSION_ENDED".into(), "ACCESS_CHANGED".into())
    );
    // narrowed
    let t = delegated(&s, &oleg_token, "READ").await;
    set(vec![role.clone()]).await;
    assert_eq!(
        refusal(call(&s, Some(&t), "auth.status.get", json!({})).await).2,
        "ACCESS_CHANGED"
    );
    // A copy with the same composition grants the same rights, so the token stays valid.
    let t = delegated(&s, &oleg_token, "READ").await;
    let copy = result(
        call(
            &s,
            Some(&anna),
            "role_fixture.copy",
            json!({"code": role, "newCode": "copy_of_role", "newName": "Копія ролі"}),
        )
        .await,
    );
    let copy_code = copy["code"].as_str().unwrap_or("copy_of_role").to_string();
    set(vec![copy_code]).await;
    result(call(&s, Some(&t), "auth.status.get", json!({})).await);
    // disabled
    result(call(&s, Some(&anna), "user.disable", json!({"id": oleg})).await);
    assert_eq!(
        refusal(call(&s, Some(&t), "auth.status.get", json!({})).await).0,
        1007
    );
}

/// Issuing 100 `READ` tokens and making 100 calls with a `READ` token (some of them rejected)
/// leaves the database unchanged. A batch of an issue and a write adds only the rows of the write.
/// Issuing a `WRITE` token adds one journal operation, without the token.
#[tokio::test]
async fn issuing_and_checking_leave_no_row() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna, _) = base_with_anna(&s, "Без рядків").await;
    let t = delegated(&s, &anna, "READ").await;
    result(counterparties(&s, &t).await);
    let before = digest(&s, &base, &[]);
    for _ in 0..100 {
        result(
            call(
                &s,
                Some(&anna),
                "session.agentToken.create",
                json!({"access": "READ", "label": "helper", "background": true}),
            )
            .await,
        );
    }
    for i in 0..100 {
        if i % 2 == 0 {
            result(counterparties(&s, &t).await);
        } else {
            let e = error(
                call(
                    &s,
                    Some(&t),
                    "catalog.save",
                    json!({"type": "counterparty", "item": {"name": "ТОВ «Ні»"}}),
                )
                .await,
            );
            assert_eq!(e["data"]["reason"], "READ_ONLY", "{e}");
        }
    }
    assert_eq!(digest(&s, &base, &[]), before);
    // A batch of an issue and a write adds only the rows of the write.
    let counts = |d: &[(String, i64, String)]| -> Vec<(String, i64)> {
        d.iter().map(|(t, n, _)| (t.clone(), *n)).collect()
    };
    let save = |name: &str| {
        json!({"jsonrpc": "2.0", "id": 2, "method": "catalog.save",
               "params": {"type": "counterparty", "background": true, "item": {"name": name, "data": {"kind": "LEGAL"}}}})
    };
    // The first card of a type adds its change-mark row (`drv_core_change_marks`), and every later
    // save only raises it. The counts below therefore compare saves made after the first.
    result(send(&s, Some(&anna), save("ТОВ «Нуль»")).await);
    let a = counts(&digest(&s, &base, &[]));
    result(send(&s, Some(&anna), save("ТОВ «Один»")).await);
    let b = counts(&digest(&s, &base, &[]));
    let batch = json!([
        {"jsonrpc": "2.0", "id": 1, "method": "session.agentToken.create",
         "params": {"access": "READ", "label": "helper", "background": true}},
        save("ТОВ «Два»"),
    ]);
    let answers = send(&s, Some(&anna), batch).await;
    assert!(answers[0].get("result").is_some(), "{answers}");
    assert!(answers[1].get("result").is_some(), "{answers}");
    let c = counts(&digest(&s, &base, &[]));
    let delta = |x: &[(String, i64)], y: &[(String, i64)]| -> Vec<(String, i64)> {
        x.iter()
            .zip(y)
            .map(|((t, n), (_, m))| (t.clone(), m - n))
            .filter(|(_, d)| *d != 0)
            .collect()
    };
    assert_eq!(
        delta(&b, &c),
        delta(&a, &b),
        "the batch wrote more than its write"
    );
    // Issuing a WRITE token adds one journal operation.
    let w = delegate(&s, &anna, "WRITE").await;
    let d = counts(&digest(&s, &base, &[]));
    let added = delta(&c, &d);
    assert!(
        added
            .iter()
            .any(|(t, n)| t == "pri_core_audit_operations" && *n == 1),
        "{added:?}"
    );
    assert!(added.iter().all(|(_, n)| *n == 1), "{added:?}");
    let token = w["token"].as_str().unwrap();
    let (_, _, env) = parts(token);
    assert!(!base_holds(&s, &base, token));
    assert!(!base_holds(&s, &base, env["v"]["k"].as_str().unwrap()));
    assert!(!base_holds(&s, &base, "agd_"));
}

/// A response with a token is never stored. A second issue with the same `requestId` is a new
/// issue, with its own response and a different token, and `sys_core_api_requests` has no row for
/// it. (Two issues of the same input in the same second give identical bytes, because the claim has
/// no nonce, so the second one here asks for a different term.)
#[tokio::test]
async fn the_answer_with_a_token_is_never_stored() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna, _) = base_with_anna(&s, "Повтор").await;
    let params = |ttl: u64| json!({"access": "READ", "label": "helper", "requestId": "r-1", "ttlSeconds": ttl});
    let a = result(call(&s, Some(&anna), "session.agentToken.create", params(300)).await);
    let b = result(call(&s, Some(&anna), "session.agentToken.create", params(301)).await);
    assert_eq!(
        (a["ttlSeconds"].clone(), b["ttlSeconds"].clone()),
        (json!(300), json!(301))
    );
    assert_ne!(a["token"], b["token"]);
    let stored: i64 = s
        .with_base(&base, |conn| {
            Ok(
                conn.query_row("SELECT count(*) FROM sys_core_api_requests", [], |r| {
                    r.get(0)
                })?,
            )
        })
        .unwrap();
    assert_eq!(stored, 0);
}

/// Only a person can issue a token, and only for themselves. A stored or delegated token is
/// rejected with `ADMIN`; where login is optional, there is no token (`NOT_LOGGED_IN`); a `user`
/// naming another person is not read; a claim naming the «session» of a stored token is not a valid
/// claim.
#[tokio::test]
async fn only_a_person_issues_a_token_to_himself() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna, _) = base_with_anna(&s, "Собі").await;
    let (oleg, _) = person(&s, &base, &anna, "Олег Петренко", None).await;
    let stored = result(
        call(
            &s,
            Some(&anna),
            "user.agentToken.create",
            json!({"label": "тест", "access": "WRITE"}),
        )
        .await,
    )["token"]
        .as_str()
        .unwrap()
        .to_string();
    let mine = delegated(&s, &anna, "WRITE").await;
    for agent in [&stored, &mine] {
        let (code, kind, reason) = refusal(
            call(
                &s,
                Some(agent),
                "session.agentToken.create",
                json!({"access": "READ", "label": "helper"}),
            )
            .await,
        );
        assert_eq!(
            (code, kind.as_str(), reason.as_str()),
            (1007, "FORBIDDEN", "ADMIN")
        );
    }
    // Naming another person in the input gives 1001, since the method has no such param.
    let e = call(
        &s,
        Some(&anna),
        "session.agentToken.create",
        json!({"access": "READ", "label": "a", "user": oleg}),
    )
    .await;
    assert_eq!(e["error"]["code"], 1001, "{e}");
    assert_eq!(
        e["error"]["data"]["messages"][0]["code"], "UNKNOWN_FIELD",
        "{e}"
    );
    assert_eq!(e["error"]["data"]["messages"][0]["field"], "user", "{e}");
    // The token is always the caller's.
    let t = result(
        call(
            &s,
            Some(&anna),
            "session.agentToken.create",
            json!({"access": "READ", "label": "a"}),
        )
        .await,
    )["token"]
        .as_str()
        .unwrap()
        .to_string();
    let st = result(call(&s, Some(&t), "auth.status.get", json!({})).await);
    assert_eq!(st["session"]["user"]["name"], "Анна Коваль", "{st}");
    // A claim naming the «session» of a stored token.
    let forged = changed(&s, &t, |env| {
        env["v"]["s"] = json!("agent-token:0190a0f0-1234-7abc-8def-0123456789ab");
    });
    assert_eq!(
        refusal(counterparties(&s, &forged).await).1,
        "NOT_LOGGED_IN"
    );
    // `serve --db --auth optional` without a token: no session, no token
    let app = build_app(Some(":memory:")).expect("app");
    let conn = app.open_in_memory().expect("base");
    let optional = AppState::new(app, conn);
    assert_eq!(
        refusal(
            call(
                &optional,
                None,
                "session.agentToken.create",
                json!({"access": "READ", "label": "helper"}),
            )
            .await
        )
        .1,
        "NOT_LOGGED_IN"
    );
}

/// A term 661 s ahead is refused with a line `warn` without the token.
#[test]
fn a_token_of_a_clock_ahead_is_refused() {
    let dir = data_dir();
    let s = start(dir.path());
    let rt = runtime();
    let (_, anna, _) = rt.block_on(base_with_anna(&s, "Годинник"));
    let t = rt.block_on(delegated(&s, &anna, "READ"));
    let ahead = changed(&s, &t, |env| {
        let now = chrono::Utc::now().timestamp();
        env["e"] = json!(now + 661 + 5);
    });
    drop(rt);
    let (answer, lines) = captured(|rt| rt.block_on(counterparties(&s, &ahead)));
    assert_eq!(refusal(answer).1, "NOT_LOGGED_IN");
    let warned: Vec<&Value> = lines
        .iter()
        .filter(|l| {
            l["level"] == "WARN" && l["msg"].as_str().is_some_and(|m| m.contains("поспішає"))
        })
        .collect();
    assert_eq!(warned.len(), 1, "{lines:#?}");
    let text = lines.iter().map(Value::to_string).collect::<String>();
    assert!(!text.contains("agd_"), "{text}");
}

/// The token appears in no log: not the request log, the change journal or a problem report. A
/// canonical token's database is logged as `baseId`, a token that matches no grammar has none, and
/// a stored token followed by `.x` never puts its secret there.
#[test]
fn the_token_is_in_no_log() {
    let dir = data_dir();
    let s = start(dir.path());
    let rt = runtime();
    let (base, anna, _) = rt.block_on(base_with_anna(&s, "Журнали"));
    let t = rt.block_on(delegated(&s, &anna, "WRITE"));
    let stored = result(rt.block_on(call(
        &s,
        Some(&anna),
        "user.agentToken.create",
        json!({"label": "тест", "access": "READ"}),
    )))["token"]
        .as_str()
        .unwrap()
        .to_string();
    drop(rt);
    let (_, sealed) = t.split_once('.').unwrap();
    let seal = sealed.strip_prefix("agd_").unwrap();
    let noncanonical = [
        format!("{base}.{}", seal.replace('~', ".")),
        format!(
            "{base}.agd_{}",
            seal.replacen('~', ".", 3).replacen('.', "~", 2)
        ),
        format!("{t}.x"),
        format!("{t}~"),
        format!("{}/x.{sealed}", base),
        format!("{}.{sealed}", base.to_uppercase()),
    ];
    server::logging::set_request_log(true);
    let body = |method: &str, params: Value| {
        json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string()
    };
    let (_, lines) = captured(|rt| {
        rt.block_on(async {
            use tower::ServiceExt;
            let router = server::router(s.clone());
            for (token, body) in [(t.clone(), body("catalog.list", json!({"type": "counterparty"}))),
                (t.clone(), body("catalog.save", json!({"type": "counterparty", "item": {"name": "ТОВ «Лог»", "data": {"kind": "LEGAL"}}}))),
                (format!("{stored}.x"), body("catalog.list", json!({"type": "counterparty"})))]
                .into_iter()
                .chain(noncanonical.iter().map(|n| (n.clone(), body("catalog.list", json!({"type": "counterparty"})))))
            {
                let req = axum::http::Request::builder()
                    .method("POST")
                    .uri("/rpc")
                    .header("host", format!("127.0.0.1:{PORT}"))
                    .header("content-type", "application/json")
                    .header("authorization", format!("Bearer {token}"))
                    .body(axum::body::Body::from(body))
                    .unwrap();
                let _ = router.clone().oneshot(req).await.unwrap();
            }
        })
    });
    let rpc: Vec<&Value> = lines
        .iter()
        .filter(|l| l["target"] == "oblik::rpc")
        .collect();
    assert_eq!(rpc.len(), 3 + noncanonical.len(), "{lines:#?}");
    // The canonical token: its database is logged, and the actor is an agent.
    assert_eq!(rpc[0]["baseId"], base.as_str());
    assert_eq!(rpc[0]["actor"], "AGENT");
    assert_eq!(rpc[1]["baseId"], base.as_str());
    // The stored token with `.x` and the forms that match no grammar get no database at all.
    for line in &rpc[2..] {
        assert!(line.get("baseId").is_none_or(Value::is_null), "{line}");
    }
    // No fragment of a secret anywhere in the log.
    let text = lines.iter().map(Value::to_string).collect::<String>();
    let (_, secret) = stored.rsplit_once('_').unwrap();
    assert!(!text.contains(secret), "the secret of a stored token");
    let payload = seal.split('~').nth(2).unwrap();
    for at in (0..payload.len().saturating_sub(16)).step_by(8) {
        assert!(!text.contains(&payload[at..at + 16]), "a part of the token");
    }
    assert!(!text.contains("agd_"), "{text}");
    // Neither the change journal nor a problem report contains the token.
    let rt = runtime();
    assert!(!base_holds(&s, &base, "agd_"));
    let op = result(rt.block_on(call(
        &s,
        Some(&anna),
        "audit.operation.list",
        json!({"actorKind": "AGENT"}),
    )));
    assert!(!op.to_string().contains("agd_"), "{op}");
    // `Debug` of the caller and of the session
    let shown = format!("{:?}", caller(Some(&t)));
    assert!(!shown.contains("agd_"), "{shown}");
}

/// The server key plus a token seen before are not enough to make a token. Every claim field is
/// changed alone and sealed again with the right key: the code `k` refuses it at step 1, a changed
/// `f` is refused at step 0, and a changed `q` gives `TOKEN_STALE`. A made-up `k` is refused. The
/// same JSON written differently (another order of the keys, spaces) is the same claim. A claim
/// without the binding is `NOT_LOGGED_IN` even if the session has ended or the user is disabled, so
/// it reveals nothing about that state.
#[tokio::test]
async fn the_key_and_a_seen_token_do_not_make_a_token() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna, anna_id) = base_with_anna(&s, "Ключ").await;
    let t = delegated(&s, &anna, "READ").await;
    result(counterparties(&s, &t).await);
    let (_, kid, env) = parts(&t);
    // The same values in differently written JSON make the same claim.
    let v = &env["v"];
    let keys: Vec<&str> = ["k", "p", "r", "l", "a", "q", "s", "u", "g", "b", "f"].to_vec();
    let fields = keys
        .iter()
        .map(|k| format!("  \"{k}\" :  {}", v[*k]))
        .collect::<Vec<_>>()
        .join(" ,\n");
    let text = format!("{{ \"v\": {{\n{fields}\n}} ,  \"e\" : {} }}", env["e"]);
    result(counterparties(&s, &seal_text(&s, &base, &kid, &text)).await);
    let other_uuid = "0190a0f0-1234-7abc-8def-0123456789ab";
    let changes: Vec<(&str, Value)> = vec![
        ("g", json!("0190a0f0-1234-4abc-8def-0123456789ab")),
        ("u", json!(other_uuid)),
        ("s", json!(other_uuid)),
        ("a", json!("WRITE")),
        ("l", json!("other")),
        ("r", json!("0000000000000000")),
        ("p", json!("0000000000000000")),
    ];
    for (field, value) in changes {
        let forged = changed(&s, &t, |env| env["v"][field] = value.clone());
        assert_eq!(
            refusal(counterparties(&s, &forged).await).1,
            "NOT_LOGGED_IN",
            "{field}"
        );
    }
    // the term
    let forged = changed(&s, &t, |env| {
        env["e"] = json!(env["e"].as_i64().unwrap() + 60)
    });
    assert_eq!(
        refusal(counterparties(&s, &forged).await).1,
        "NOT_LOGGED_IN",
        "e"
    );
    // The claim moves to another database, with that database's prefix and a seal in its domain.
    let (other, _, _) = base_with_anna(&s, "Інша").await;
    let mut moved = env.clone();
    moved["v"]["b"] = json!(other);
    let forged = seal_text(&s, &other, &kid, &moved.to_string());
    assert_eq!(
        refusal(counterparties(&s, &forged).await).1,
        "NOT_LOGGED_IN",
        "b"
    );
    // `f` at step 0, `q` stale
    let forged = changed(&s, &t, |env| env["v"]["f"] = json!(2));
    assert_eq!(
        refusal(counterparties(&s, &forged).await).1,
        "NOT_LOGGED_IN",
        "f"
    );
    let forged = changed(&s, &t, |env| env["v"]["q"] = json!("0000000000000000"));
    assert_eq!(
        refusal(counterparties(&s, &forged).await).2,
        "TOKEN_STALE",
        "q"
    );
    // A made-up code; an unknown field.
    let made_up = changed(&s, &t, |env| env["v"]["k"] = json!("0".repeat(32)));
    assert_eq!(
        refusal(counterparties(&s, &made_up).await).1,
        "NOT_LOGGED_IN"
    );
    let extra = changed(&s, &t, |env| env["v"]["x"] = json!(1));
    assert_eq!(refusal(counterparties(&s, &extra).await).1, "NOT_LOGGED_IN");
    // No oracle: after the session ends or the user is disabled, an unbound claim still gets
    // NOT_LOGGED_IN.
    result(call(&s, Some(&anna), "auth.logout", json!({})).await);
    assert_eq!(
        refusal(counterparties(&s, &made_up).await).1,
        "NOT_LOGGED_IN"
    );
    let other_session = login(&s, &base, &anna_id, crate::app_client::PASSWORD).await;
    let (oleg, oleg_token) = person(&s, &base, &other_session, "Олег Петренко", None).await;
    let o = delegated(&s, &oleg_token, "READ").await;
    let unbound = changed(&s, &o, |env| env["v"]["k"] = json!("1".repeat(32)));
    result(
        call(
            &s,
            Some(&other_session),
            "user.disable",
            json!({"id": oleg}),
        )
        .await,
    );
    assert_eq!(
        refusal(counterparties(&s, &unbound).await).1,
        "NOT_LOGGED_IN"
    );
}

/// A forged or too long token, one with a foreign tag under a known key, and every form that
/// matches no grammar get 1007, and no database is opened for them (the pool counters do not
/// change).
#[tokio::test]
async fn a_forged_token_opens_no_base() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna, _) = base_with_anna(&s, "Підробка").await;
    let t = delegated(&s, &anna, "READ").await;
    let (_, kid, env) = parts(&t);
    let mut forms = vec![
        // A changed character of the tag.
        format!(
            "{}{}",
            &t[..t.len() - 2],
            if t.ends_with("AA") { "BB" } else { "AA" }
        ),
        // too long
        format!("{base}.agd_v2~{kid}~{}~{}", "A".repeat(900), "A".repeat(43)),
        format!("{t}.x"),
        t.replace('~', "."),
    ];
    // A foreign tag of a known kid: the payload of another claim under the tag of this one.
    let other = changed(&s, &t, |e| e["v"]["l"] = json!("x"));
    let tag = t.rsplit('~').next().unwrap();
    let (head, _) = other.rsplit_once('~').unwrap();
    forms.push(format!("{head}~{tag}"));
    let _ = env;
    let pool = &s.services().pool;
    let before = (pool.acquisitions(), pool.open_count(), pool.free_writes());
    for f in &forms {
        let e = refusal(counterparties(&s, f).await);
        assert_eq!(e.0, 1007, "{f}: {e:?}");
    }
    assert_eq!(
        (pool.acquisitions(), pool.open_count(), pool.free_writes()),
        before,
        "a forged token opened a base"
    );
}

/// After `infobase.restore`, the session of the user who restored stays alive, but its delegated
/// token gets `BASE_CHANGED`.
#[tokio::test]
async fn a_token_dies_with_a_restore_of_the_base() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna, _) = base_with_anna(&s, "Відновлення").await;
    let made = result(
        call(
            &s,
            Some(&anna),
            "infobase.backup.create",
            json!({"id": base}),
        )
        .await,
    );
    let backup = made["file"].as_str().unwrap().to_string();
    let t = delegated(&s, &anna, "READ").await;
    result(counterparties(&s, &t).await);
    result(
        call(
            &s,
            Some(&anna),
            "infobase.restore",
            json!({"id": base, "backup": backup, "confirm": "Відновлення", "force": true}),
        )
        .await,
    );
    result(call(&s, Some(&anna), "auth.status.get", json!({})).await);
    assert_eq!(
        refusal(counterparties(&s, &t).await),
        (1007, "SESSION_ENDED".into(), "BASE_CHANGED".into())
    );
    // A reset keeps the session of the user who ran it alive, but the token gets `BASE_CHANGED`.
    let t = delegated(&s, &anna, "READ").await;
    result(counterparties(&s, &t).await);
    result(
        call(
            &s,
            Some(&anna),
            "infobase.reset",
            json!({"id": base, "confirm": "Відновлення", "mode": "empty", "force": true}),
        )
        .await,
    );
    result(call(&s, Some(&anna), "auth.status.get", json!({})).await);
    assert_eq!(
        refusal(counterparties(&s, &t).await),
        (1007, "SESSION_ENDED".into(), "BASE_CHANGED".into())
    );
    // After a deletion there is no database and no session: 1007.
    let t = delegated(&s, &anna, "READ").await;
    result(counterparties(&s, &t).await);
    result(
        call(
            &s,
            Some(&anna),
            "infobase.delete",
            json!({"id": base, "confirm": "Відновлення", "force": true}),
        )
        .await,
    );
    assert_eq!(refusal(counterparties(&s, &t).await).0, 1007);
}

/// Neither a delegated call nor issuing a `READ` token marked `background` keeps the session alive
/// (its `last_seen_at` does not change). Issuing `WRITE` marked `background` gives `NEEDS_PERSON`;
/// without the mark it yields a token and a journal operation.
#[tokio::test]
async fn a_delegated_call_does_not_keep_the_session_and_write_needs_the_person() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna, _) = base_with_anna(&s, "Активність").await;
    let id = session_id(&s, &anna).await;
    let t = delegated(&s, &anna, "WRITE").await;
    s.with_base(&base, |conn| {
        conn.execute(
            "UPDATE sys_core_auth_sessions SET last_seen_at = '2026-11-26T00:00:00.000Z' WHERE id = ?1",
            [&id],
        )?;
        Ok(())
    })
    .unwrap();
    s.services()
        .auth
        .set_idle_limit(Duration::from_secs(1_000_000_000));
    for _ in 0..3 {
        result(counterparties(&s, &t).await);
    }
    result(
        call(
            &s,
            Some(&t),
            "catalog.save",
            json!({"type": "counterparty", "item": {"name": "ТОВ «Агент»", "data": {"kind": "LEGAL"}}}),
        )
        .await,
    );
    result(
        call(
            &s,
            Some(&anna),
            "session.agentToken.create",
            json!({"access": "READ", "label": "helper", "background": true}),
        )
        .await,
    );
    assert_eq!(last_seen(&s, &base, &id), "2026-11-26T00:00:00.000Z");
    // A background token that may write is not issued.
    assert_eq!(
        refusal(
            call(
                &s,
                Some(&anna),
                "session.agentToken.create",
                json!({"access": "WRITE", "label": "helper", "background": true}),
            )
            .await
        ),
        (1007, "FORBIDDEN".into(), "NEEDS_PERSON".into())
    );
}

/// While the database's write queue is held, `doc.post` (any write) with a delegated `READ` is
/// rejected with `READ_ONLY` sooner than the queue wait, and a user without the right is rejected
/// with `NO_PERMISSION` first. Issuing `READ` does not wait either.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_refusal_of_the_token_never_waits_for_the_write_queue() {
    let dir = data_dir();
    let s = start(dir.path());
    s.services().pool.set_limits(server::PoolLimits {
        write_wait: Duration::from_millis(1500),
        ..server::PoolLimits::default()
    });
    let (base, anna, _) = base_with_anna(&s, "Черга").await;
    let codes = roles(&s, &anna).await;
    let t = delegated(&s, &anna, "READ").await;
    let held = s
        .services()
        .pool
        .lease(&base, server::Route::Write)
        .await
        .expect("the write queue");
    let started = Instant::now();
    let e = refusal(
        call(
            &s,
            Some(&t),
            "catalog.save",
            json!({"type": "counterparty", "item": {"name": "ТОВ «Черга»"}}),
        )
        .await,
    );
    assert_eq!(e.2, "READ_ONLY", "{e:?}");
    assert!(
        started.elapsed() < Duration::from_millis(1000),
        "{:?}",
        started.elapsed()
    );
    // Issuing a READ token uses a read connection and no queue.
    let started = Instant::now();
    result(
        call(
            &s,
            Some(&anna),
            "session.agentToken.create",
            json!({"access": "READ", "label": "helper"}),
        )
        .await,
    );
    assert!(
        started.elapsed() < Duration::from_millis(1000),
        "{:?}",
        started.elapsed()
    );
    drop(held);
    // A user without the right gets NO_PERMISSION (the user's check comes first, not the token's
    // READ_ONLY), even while the queue is held. The role has no «Користувачі й ролі» and no
    // `access.userRoles.set`; both methods write, so a READ token alone would say READ_ONLY.
    let _ = codes;
    result(
        call(
            &s,
            Some(&anna),
            "role_fixture.save",
            json!({"role": {"code": "no_rights", "name": "Без прав", "includes": [], "grants": []}}),
        )
        .await,
    );
    let (_, oleg) = person(
        &s,
        &base,
        &anna,
        "Олег Петренко",
        Some(vec!["no_rights".into()]),
    )
    .await;
    let o = delegated(&s, &oleg, "READ").await;
    let held = s
        .services()
        .pool
        .lease(&base, server::Route::Write)
        .await
        .expect("the write queue");
    for (method, params) in [
        (
            "catalog.save",
            json!({"type": "counterparty", "item": {"name": "ТОВ «Без прав»"}}),
        ),
        (
            "user.create",
            json!({"name": "Хтось", "password": "пароль-людини-2", "roles": ["administrator"]}),
        ),
        (
            "access.userRoles.set",
            json!({"user": "0190a0f0-1234-7abc-8def-0123456789ab", "roles": []}),
        ),
    ] {
        let started = Instant::now();
        let e = refusal(call(&s, Some(&o), method, params).await);
        assert!(
            started.elapsed() < Duration::from_millis(1000),
            "{method}: {:?}",
            started.elapsed()
        );
        assert_eq!(
            (e.0, e.1.as_str(), e.2.as_str()),
            (1007, "FORBIDDEN", "NO_PERMISSION"),
            "{method}"
        );
    }
    drop(held);
}

/// A write with a delegated `WRITE` token is journaled as the user acting through an agent, with
/// the delegation label and the session, and the journal chain stays intact.
#[tokio::test]
async fn the_journal_names_the_person_through_an_agent() {
    let dir = data_dir();
    let s = start(dir.path());
    let (_, anna, _) = base_with_anna(&s, "Журнал").await;
    let id = session_id(&s, &anna).await;
    let t = delegated(&s, &anna, "WRITE").await;
    result(
        call(
            &s,
            Some(&t),
            "catalog.save",
            json!({"type": "counterparty", "item": {"name": "ТОВ «Агент»", "data": {"kind": "LEGAL"}}}),
        )
        .await,
    );
    let ops = result(
        call(
            &s,
            Some(&anna),
            "audit.operation.list",
            json!({"actorKind": "AGENT"}),
        )
        .await,
    );
    let items = ops["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{ops}");
    assert_eq!(items[0]["user"]["name"], "Анна Коваль");
    assert_eq!(items[0]["user"]["kind"], "AGENT");
    let op = result(
        call(
            &s,
            Some(&anna),
            "audit.operation.get",
            json!({"id": items[0]["id"]}),
        )
        .await,
    );
    assert_eq!(op["sessionId"], format!("delegated:helper:{id}"), "{op}");
    let chain = result(call(&s, Some(&anna), "audit.chain.check", json!({})).await);
    assert_ne!(chain["ok"], json!(false), "{chain}");
    assert!(chain.get("broken").is_none_or(Value::is_null), "{chain}");
}

/// Two processes over one data directory with a shared binding secret accept each other's tokens,
/// also after a restart, and logging out on one stops the token on the other. Without the shared
/// secret, a restart makes a token stale and a new one works. Key rotation keeps a token valid for
/// its term, and dropping the old key makes it stale. The secret appears in no file and no `Debug`
/// output.
#[tokio::test]
async fn a_token_of_one_process_passes_on_another() {
    let dir = data_dir();
    let shared = BindingSecret::shared([9; 32]);
    let a = start(dir.path()).with_delegation_secret(shared.clone());
    let (base, anna, anna_id) = base_with_anna(&a, "Процеси").await;
    let b = start(dir.path()).with_delegation_secret(shared.clone());
    let t = delegated(&a, &anna, "READ").await;
    result(counterparties(&b, &t).await);
    let restarted = start(dir.path()).with_delegation_secret(shared.clone());
    result(counterparties(&restarted, &t).await);
    // The user logs out on the other process.
    result(call(&b, Some(&anna), "auth.logout", json!({})).await);
    assert_eq!(refusal(counterparties(&a, &t).await).2, "LOGOUT");
    // Without a shared secret: a restart makes the token stale, a new token works.
    let anna2 = login(&a, &base, &anna_id, crate::app_client::PASSWORD).await;
    let own = start(dir.path());
    let t = delegated(&own, &anna2, "READ").await;
    result(counterparties(&own, &t).await);
    let again = start(dir.path());
    assert_eq!(refusal(counterparties(&again, &t).await).2, "TOKEN_STALE");
    let fresh = delegated(&again, &anna2, "READ").await;
    result(counterparties(&again, &fresh).await);
    // After a rotation the old key still opens the token; dropping it makes the token stale.
    let old = again.services().keys();
    let new = server::secrets::SigningKey::new("rotated", [77; 32]).unwrap();
    let mut both = vec![new.clone()];
    both.extend(old.kids().iter().map(|k| old.get(k).unwrap().clone()));
    let rotated = again
        .clone()
        .with_signing_keys(server::secrets::ServerKeys::new(
            both,
            server::secrets::KeySource::Process,
        ));
    result(counterparties(&rotated, &fresh).await);
    let only_new = rotated
        .clone()
        .with_signing_keys(server::secrets::ServerKeys::new(
            vec![new],
            server::secrets::KeySource::Process,
        ));
    assert_eq!(
        refusal(counterparties(&only_new, &fresh).await).2,
        "TOKEN_STALE"
    );
    // The secret: not in secrets.json, not in a `Debug`.
    let secrets = std::fs::read_to_string(dir.path().join("secrets.json")).unwrap_or_default();
    let bytes = URL_SAFE_NO_PAD.encode([9u8; 32]);
    assert!(!secrets.contains(&bytes));
    let shown = format!("{:?}", a.services());
    assert!(shown.contains("BindingSecret(***)"), "{shown}");
    assert!(
        !shown.contains(&bytes) && !shown.contains("[9, 9"),
        "{shown}"
    );
}

/// A server without keys issues nothing (1006).
#[tokio::test]
async fn a_server_without_keys_issues_nothing() {
    let dir = data_dir();
    let s = start(dir.path()).with_signing_keys(server::secrets::ServerKeys::new(
        Vec::new(),
        server::secrets::KeySource::Env,
    ));
    let (_, anna, _) = base_with_anna(&s, "Без ключів").await;
    let e = error(
        call(
            &s,
            Some(&anna),
            "session.agentToken.create",
            json!({"access": "READ", "label": "helper"}),
        )
        .await,
    );
    assert_eq!(e["code"], 1006, "{e}");
}

/// Every request path: a token with `a` changed without a new tag, and one with `e` a year ahead,
/// are rejected with 1007 through both `dispatch_logged` and `dispatch_blocking`, before any
/// database is opened. (`ServerGate::open` and `Ctx::with_base` are covered by the unit tests of
/// `rpc`.)
#[tokio::test]
async fn every_way_to_a_session_checks_the_seal() {
    let dir = data_dir();
    let s = start(dir.path());
    let (_, anna, _) = base_with_anna(&s, "Шляхи").await;
    let t = delegated(&s, &anna, "READ").await;
    let (base, kid, env) = parts(&t);
    let tag = t.rsplit('~').next().unwrap().to_string();
    let mut with_write = env.clone();
    with_write["v"]["a"] = json!("WRITE");
    let mut a_year = env.clone();
    a_year["e"] = json!(env["e"].as_i64().unwrap() + 365 * 86_400);
    let pool = &s.services().pool;
    for forged_env in [with_write, a_year] {
        let forged = format!(
            "{base}.agd_v2~{kid}~{}~{tag}",
            URL_SAFE_NO_PAD.encode(forged_env.to_string())
        );
        let before = pool.acquisitions();
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": "catalog.list", "params": {"type": "counterparty"}}).to_string();
        let (out, _) = s.dispatch_logged(body.clone(), caller(Some(&forged))).await;
        assert_eq!(out.response.unwrap()["error"]["code"], 1007);
        let s2 = s.clone();
        let blocking = tokio::task::spawn_blocking(move || {
            s2.dispatch_blocking(&body, &caller(Some(&forged)))
        })
        .await
        .unwrap();
        assert_eq!(blocking.response.unwrap()["error"]["code"], 1007);
        assert_eq!(pool.acquisitions(), before);
    }
}

/// An agent token (stored `WRITE` or `READ`, or delegated `WRITE`) that sets a password
/// (`user.setPassword` for itself or another person, `auth.password.set`) is rejected like every
/// administration call it may not make: the same response as `user.disable` with the same token
/// (1007), never -32603 from asking a read connection to write, and no `INTERNAL` in the log.
/// Passwords and sessions stay as they were.
#[test]
fn an_agent_setting_a_password_is_refused_as_any_call_of_the_administration() {
    let dir = data_dir();
    let s = start(dir.path());
    let rt = runtime();
    let (base, anna, anna_id) = rt.block_on(base_with_anna(&s, "Агент і пароль"));
    let (oleg, oleg_token) = rt.block_on(person(&s, &base, &anna, "Олег Петренко", None));
    let stored = |access: &str| {
        let r = rt.block_on(call(
            &s,
            Some(&anna),
            "user.agentToken.create",
            json!({"label": format!("звіти {access}"), "access": access}),
        ));
        result(r)["token"].as_str().unwrap().to_string()
    };
    let tokens = [
        stored("WRITE"),
        stored("READ"),
        rt.block_on(delegated(&s, &anna, "WRITE")),
    ];
    drop(rt);
    let (answers, lines) = captured(|rt| {
        let mut answers = Vec::new();
        for token in &tokens {
            for target in [&anna_id, &oleg] {
                let set = rt.block_on(call(
                    &s,
                    Some(token),
                    "user.setPassword",
                    json!({"id": target, "password": "пароль-агента-1",
                           "currentPassword": crate::app_client::PASSWORD}),
                ));
                let control =
                    rt.block_on(call(&s, Some(token), "user.disable", json!({"id": target})));
                answers.push((set, control));
            }
            let first = rt.block_on(call(
                &s,
                Some(token),
                "auth.password.set",
                json!({"baseId": base, "userId": oleg, "password": "пароль-агента-2",
                       "currentPassword": "пароль-людини-1"}),
            ));
            answers.push((first, Value::Null));
        }
        answers
    });
    for (set, control) in &answers {
        let e = error(set.clone());
        assert!(
            !e.to_string().contains("database") && e["data"]["kind"] != "INTERNAL",
            "{e}"
        );
        if !control.is_null() {
            assert_eq!(e["code"], 1007, "{e}");
            let c = error(control.clone());
            assert_eq!(
                e.to_string().replace("user.setPassword", "user.disable"),
                c.to_string(),
                "the same refusal as user.disable"
            );
        }
    }
    let internal: Vec<&Value> = lines
        .iter()
        .filter(|l| l.to_string().contains("INTERNAL"))
        .collect();
    assert!(internal.is_empty(), "{internal:#?}");
    // Nothing changed: the sessions are alive and the old passwords still work.
    let rt = runtime();
    result(rt.block_on(counterparties(&s, &anna)));
    result(rt.block_on(counterparties(&s, &oleg_token)));
    rt.block_on(login(&s, &base, &anna_id, crate::app_client::PASSWORD));
    rt.block_on(login(&s, &base, &oleg, "пароль-людини-1"));
}

/// Any password change (by the user, by the administrator, or a forced one) stops the delegated
/// token (`PASSWORD_CHANGED`). The user's own change keeps the session that made it: its delegated
/// token dies through the fingerprint `p`, and a new one works. The administrator's change ends all
/// the user's sessions, so the token dies with its session, with the same reason.
#[tokio::test]
async fn a_token_dies_with_a_change_of_the_password() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna, anna_id) = base_with_anna(&s, "Пароль").await;
    // by herself
    let t = delegated(&s, &anna, "READ").await;
    result(
        call(
            &s,
            Some(&anna),
            "user.setPassword",
            json!({"id": anna_id, "password": "новий-пароль-1", "currentPassword": crate::app_client::PASSWORD}),
        )
        .await,
    );
    assert_eq!(refusal(counterparties(&s, &t).await).2, "PASSWORD_CHANGED");
    // The session that changed it lives (not a public method: those answer anonymously).
    result(counterparties(&s, &anna).await);
    let again = delegated(&s, &anna, "READ").await;
    result(counterparties(&s, &again).await);
    // A change by the administrator, then a forced change: the user's session ends too.
    let (oleg, _) = person(&s, &base, &anna, "Олег Петренко", None).await;
    let mut current = "пароль-людини-1".to_string();
    for (password, forced) in [("пароль-адміна-1", false), ("пароль-адміна-2", true)]
    {
        let oleg_token = login(&s, &base, &oleg, &current).await;
        let o = delegated(&s, &oleg_token, "READ").await;
        result(
            call(
                &s,
                Some(&anna),
                "user.setPassword",
                json!({"id": oleg, "password": password, "mustChangePassword": forced}),
            )
            .await,
        );
        assert_eq!(refusal(counterparties(&s, &o).await).2, "PASSWORD_CHANGED");
        assert_eq!(
            refusal(counterparties(&s, &oleg_token).await),
            (1007, "SESSION_ENDED".into(), "PASSWORD_CHANGED".into())
        );
        result(counterparties(&s, &anna).await);
        current = password.to_string();
    }
}

/// An invalid delegated token is rejected on public methods too, with no anonymous response.
#[tokio::test]
async fn an_invalid_delegated_token_is_refused_also_on_public_methods() {
    let dir = data_dir();
    let s = start(dir.path());
    let (_, anna, _) = base_with_anna(&s, "Публічні").await;
    let t = delegated(&s, &anna, "READ").await;
    let expired = changed(&s, &t, |env| env["e"] = json!(1_000));
    let forged = format!(
        "{}{}",
        &t[..t.len() - 2],
        if t.ends_with("AA") { "BB" } else { "AA" }
    );
    for token in [&expired, &forged] {
        for method in ["auth.status.get", "rpc.discover", "system.info.get"] {
            let e = error(call(&s, Some(token), method, json!({})).await);
            assert_eq!(e["code"], 1007, "{method}: {e}");
        }
    }
    // After the session ends, the result is the same, not an anonymous description of the API.
    result(call(&s, Some(&anna), "auth.logout", json!({})).await);
    let e = error(call(&s, Some(&t), "rpc.discover", json!({})).await);
    assert_eq!(e["data"]["reason"], "LOGOUT", "{e}");
}

/// A valid seal without the binding (another session's code `k`) gets 1007 and logs an `error` line
/// with the database and the key, never the token.
#[test]
fn a_valid_seal_without_the_binding_is_logged_as_a_key_leak() {
    let dir = data_dir();
    let s = start(dir.path());
    let rt = runtime();
    let (base, anna, _) = rt.block_on(base_with_anna(&s, "Витік"));
    let t = rt.block_on(delegated(&s, &anna, "READ"));
    drop(rt);
    let forged = changed(&s, &t, |env| env["v"]["k"] = json!("ab".repeat(16)));
    let (answer, lines) = captured(|rt| rt.block_on(counterparties(&s, &forged)));
    assert_eq!(refusal(answer).1, "NOT_LOGGED_IN");
    let leaks: Vec<&Value> = lines
        .iter()
        .filter(|l| {
            l["level"] == "ERROR" && l["msg"].as_str().is_some_and(|m| m.contains("витік ключа"))
        })
        .collect();
    assert_eq!(leaks.len(), 1, "{lines:#?}");
    assert_eq!(leaks[0]["base"], base.as_str());
    let (_, kid, _) = parts(&t);
    assert_eq!(leaks[0]["kid"], kid.as_str());
    assert!(!leaks[0].to_string().contains("agd_"));
}

/// A delegated call takes no write connection, not even a free one (a stored token
/// records its use «if free»).
#[tokio::test]
async fn a_delegated_call_takes_no_write_connection() {
    let dir = data_dir();
    let s = start(dir.path());
    let (_, anna, _) = base_with_anna(&s, "Запис").await;
    let t = delegated(&s, &anna, "WRITE").await;
    result(counterparties(&s, &t).await);
    let pool = &s.services().pool;
    let before = pool.free_writes();
    for _ in 0..5 {
        result(counterparties(&s, &t).await);
        result(call(&s, Some(&t), "auth.status.get", json!({})).await);
    }
    assert_eq!(pool.free_writes(), before);
    // Control case: a stored token takes it to record its use.
    let stored = result(
        call(
            &s,
            Some(&anna),
            "user.agentToken.create",
            json!({"label": "тест", "access": "READ"}),
        )
        .await,
    )["token"]
        .as_str()
        .unwrap()
        .to_string();
    result(counterparties(&s, &stored).await);
    assert!(pool.free_writes() > before);
}

/// A copy of the database plus the server keys cannot make a token: the code `k` needs the process
/// secret, which is in neither.
#[tokio::test]
async fn a_copy_of_the_base_with_the_keys_makes_no_token() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna, _) = base_with_anna(&s, "Копія").await;
    let t = delegated(&s, &anna, "READ").await;
    let (_, kid, env) = parts(&t);
    // What a copy provides is the hash of the session token.
    let session = env["v"]["s"].as_str().unwrap().to_string();
    let token_hash: String = s
        .with_base(&base, |conn| {
            Ok(conn.query_row(
                "SELECT token_hash FROM sys_core_auth_sessions WHERE id = ?1",
                [&session],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    // The attacker's guesses at the binding secret (the bytes of a server key, the key file,
    // nothing): every `WRITE` claim they seal is rejected.
    let keys = s.services().keys();
    let key_bytes = *keys.get(&kid).unwrap().bytes();
    for guess in [key_bytes, [0u8; 32]] {
        let hash = hex::decode(&token_hash).unwrap();
        let mut msg = b"oblik/delegated/session\0".to_vec();
        msg.extend_from_slice(&hash);
        let session_key = channel::hmac_sha256(&guess, &msg);
        let v = &env["v"];
        let e = env["e"].as_u64().unwrap();
        let mut m = b"oblik/delegated/bind".to_vec();
        for text in [
            "1".to_string(),
            v["b"].as_str().unwrap().into(),
            v["g"].as_str().unwrap().into(),
            v["u"].as_str().unwrap().into(),
            v["s"].as_str().unwrap().into(),
            v["q"].as_str().unwrap().into(),
            "WRITE".into(),
            v["l"].as_str().unwrap().into(),
            v["r"].as_str().unwrap().into(),
            v["p"].as_str().unwrap().into(),
            e.to_string(),
        ] {
            m.push(0);
            m.extend_from_slice(text.as_bytes());
        }
        let k = hex::encode(&channel::hmac_sha256(&session_key, &m)[..16]);
        let forged = changed(&s, &t, |env| {
            env["v"]["a"] = json!("WRITE");
            env["v"]["k"] = json!(k);
        });
        assert_eq!(
            refusal(counterparties(&s, &forged).await).1,
            "NOT_LOGGED_IN"
        );
    }
    result(counterparties(&s, &t).await);
}

/// Ten `WRITE` issues within 15 minutes for one session and label make one journal operation.
/// Another label adds one, as does passing the 15 minutes, and two simultaneous issues make one. An
/// issue inside the window does not wait for the write queue, and the 13th issue in an hour logs a
/// `warn` line.
#[test]
fn the_journal_gets_one_delegation_per_fifteen_minutes() {
    let dir = data_dir();
    let s = start(dir.path());
    let rt = runtime();
    let (base, anna, _) = rt.block_on(base_with_anna(&s, "Зведення"));
    let ops = |s: &AppState| -> i64 {
        s.with_base(&base, |conn| {
            Ok(conn.query_row(
                "SELECT count(*) FROM pri_core_audit_entries WHERE action = 'AGENT_DELEGATION'",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap()
    };
    let issue = |label: &str| {
        let (s, anna, label) = (s.clone(), anna.clone(), label.to_string());
        async move {
            result(
                call(
                    &s,
                    Some(&anna),
                    "session.agentToken.create",
                    json!({"access": "WRITE", "label": label}),
                )
                .await,
            )
        }
    };
    // Issues two at once, then eight more.
    rt.block_on(async {
        let (x, y) = tokio::join!(issue("helper"), issue("helper"));
        let _ = (x, y);
        for _ in 0..8 {
            issue("helper").await;
        }
    });
    assert_eq!(ops(&s), 1);
    rt.block_on(issue("other"));
    assert_eq!(ops(&s), 2);
    // Inside the window: no wait for the queue of the writes.
    s.services().pool.set_limits(server::PoolLimits {
        write_wait: Duration::from_millis(1500),
        ..server::PoolLimits::default()
    });
    rt.block_on(async {
        let held = s
            .services()
            .pool
            .lease(&base, server::Route::Write)
            .await
            .unwrap();
        let started = Instant::now();
        issue("helper").await;
        assert!(
            started.elapsed() < Duration::from_millis(1000),
            "{:?}",
            started.elapsed()
        );
        drop(held);
    });
    // 15 minutes later
    s.services().set_clock_offset(16 * 60);
    rt.block_on(issue("helper"));
    assert_eq!(ops(&s), 3);
    drop(rt);
    // The 13th of an hour (12 issues of the session so far: 2 + 8 + 1 + 1 + 1 = 13 with this one).
    let (_, lines) = captured(|rt| rt.block_on(issue("helper")));
    let warned = lines
        .iter()
        .filter(|l| l["level"] == "WARN" && l["target"] == "oblik::auth")
        .count();
    assert!(warned >= 1, "{lines:#?}");
    // Every issue logs an `oblik::auth` line without the token.
    let issued: Vec<&Value> = lines
        .iter()
        .filter(|l| l["target"] == "oblik::auth" && l["level"] == "INFO")
        .collect();
    assert_eq!(issued.len(), 1, "{lines:#?}");
    assert_eq!(issued[0]["access"], "WRITE");
    assert!(!issued[0].to_string().contains("agd_"));
}

/// The live-token cache stores the verdict and drops a delegated token on every event that stops
/// it. After the session ends, the user is disabled, roles change, the database is restored or the
/// password changes, the token is no longer cached as live, and its next call is rejected, not
/// answered from the cache.
#[tokio::test]
async fn the_memory_of_live_tokens_forgets_a_stopped_delegation() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna, _) = base_with_anna(&s, "Пам'ять").await;
    let auth = &s.services().auth;
    let discover = json!({"jsonrpc": "2.0", "id": 1, "method": "rpc.discover"});
    let long = |n: usize| {
        Value::Array(
            (0..n)
                .map(|i| json!({"jsonrpc": "2.0", "id": i, "method": "auth.status.get"}))
                .collect(),
        )
    };
    let codes = roles(&s, &anna).await;
    let (oleg, mut oleg_token) = person(
        &s,
        &base,
        &anna,
        "Олег Петренко",
        codes.first().map(|c| vec![c.clone()]),
    )
    .await;
    // Each event: a fresh token remembered live, the event, then the memory and the next call.
    for event in ["roles", "password", "disable"] {
        let t = delegated(&s, &oleg_token, "READ").await;
        result(send(&s, Some(&t), discover.clone()).await);
        assert!(auth.seen_live(&t), "{event}: remembered");
        assert_eq!(
            auth.live_verdict(&t).and_then(|v| v.agent),
            Some(engine::users::TokenAccess::Read)
        );
        assert!(auth.live_verdict(&t).and_then(|v| v.expires).is_some());
        match event {
            "roles" => {
                result(
                    call(
                        &s,
                        Some(&anna),
                        "access.userRoles.set",
                        json!({"user": oleg, "roles": ["administrator"]}),
                    )
                    .await,
                );
            }
            "password" => {
                result(
                    call(
                        &s,
                        Some(&anna),
                        "user.setPassword",
                        json!({"id": oleg, "password": "пароль-людини-3"}),
                    )
                    .await,
                );
            }
            _ => {
                result(call(&s, Some(&anna), "user.disable", json!({"id": oleg})).await);
            }
        }
        assert!(!auth.seen_live(&t), "{event}: forgotten");
        // A batch of a public method is checked before it queues, and then each request is checked:
        // all are rejected, none answered anonymously or from the cache.
        let answers = send(&s, Some(&t), long(4)).await;
        for a in answers.as_array().unwrap() {
            assert_eq!(a["error"]["code"], 1007, "{event}: {answers}");
        }
        if event == "password" {
            // The password the administrator gave ended Олег's session too: he logs in with the new
            // one.
            oleg_token = login(&s, &base, &oleg, "пароль-людини-3").await;
        }
    }
    // The session ends, and the database is restored.
    let t = delegated(&s, &anna, "READ").await;
    result(send(&s, Some(&t), discover.clone()).await);
    assert!(auth.seen_live(&t));
    let made = result(
        call(
            &s,
            Some(&anna),
            "infobase.backup.create",
            json!({"id": base}),
        )
        .await,
    );
    result(send(&s, Some(&t), discover.clone()).await);
    assert!(auth.seen_live(&t));
    let backup = made["file"].as_str().unwrap().to_string();
    result(
        call(
            &s,
            Some(&anna),
            "infobase.restore",
            json!({"id": base, "backup": backup, "confirm": "Пам'ять", "force": true}),
        )
        .await,
    );
    assert!(!auth.seen_live(&t), "restore: forgotten");
    assert_eq!(
        error(send(&s, Some(&t), discover.clone()).await)["data"]["reason"],
        "BASE_CHANGED"
    );
    let t = delegated(&s, &anna, "READ").await;
    result(send(&s, Some(&t), discover.clone()).await);
    assert!(auth.seen_live(&t));
    result(call(&s, Some(&anna), "auth.logout", json!({})).await);
    assert!(!auth.seen_live(&t), "logout: forgotten");
    assert_eq!(
        error(send(&s, Some(&t), discover).await)["data"]["reason"],
        "LOGOUT"
    );
}

/// For an agent token (stored or delegated), `system.info.get` reveals nothing about the operator's
/// machine; a user's response is unchanged.
#[tokio::test]
async fn system_info_of_an_agent_tells_nothing_of_the_machine() {
    let dir = data_dir();
    let s = start(dir.path());
    let (_, anna, _) = base_with_anna(&s, "Машина").await;
    let person = result(call(&s, Some(&anna), "system.info.get", json!({})).await);
    for field in [
        "build",
        "releasesUrl",
        "dbPath",
        "dataDirRelativePath",
        "baseId",
    ] {
        assert!(person.get(field).is_some(), "{field}: {person}");
    }
    let stored = result(
        call(
            &s,
            Some(&anna),
            "user.agentToken.create",
            json!({"label": "тест", "access": "READ"}),
        )
        .await,
    )["token"]
        .as_str()
        .unwrap()
        .to_string();
    let mine = delegated(&s, &anna, "READ").await;
    for agent in [&stored, &mine] {
        let info = result(call(&s, Some(agent), "system.info.get", json!({})).await);
        for field in server::OF_THE_MACHINE {
            assert!(info.get(*field).is_none(), "{field}: {info}");
        }
        let mut expected = person.clone();
        for field in server::OF_THE_MACHINE {
            expected.as_object_mut().unwrap().remove(*field);
        }
        assert_eq!(info, expected);
    }
    // The status of a delegated token names its delegation.
    let st = result(call(&s, Some(&mine), "auth.status.get", json!({})).await);
    assert_eq!(st["agent"]["access"], "READ");
    assert_eq!(st["agent"]["delegation"]["label"], "helper");
    assert!(st["agent"]["delegation"]["expiresAt"].is_string(), "{st}");
    let st = result(call(&s, Some(&stored), "auth.status.get", json!({})).await);
    assert!(st["agent"].get("delegation").is_none(), "{st}");
}

/// A `POST` of `body` to `path` through the router with the token: the HTTP status.
async fn post_raw(state: &AppState, path: &str, token: &str, body: String) -> u16 {
    use tower::ServiceExt;
    let req = axum::http::Request::builder()
        .method("POST")
        .uri(path)
        .header("host", format!("127.0.0.1:{PORT}"))
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {token}"))
        .body(axum::body::Body::from(body))
        .unwrap();
    server::router(state.clone())
        .oneshot(req)
        .await
        .unwrap()
        .status()
        .as_u16()
}

/// With a large body, a delegated token that step 0 refuses (forged, expired or stale), sent to
/// `/rpc` with a 200 KB body (over the limit for a body read before the session check), opens no
/// database and takes no connection. The same holds for a channel (tested by the build that mounts
/// one): reading a large body asks «a live session?» before the message is parsed, and the verdict
/// of step 0 answers without the database.
#[tokio::test]
async fn a_refused_delegated_token_with_a_big_body_opens_no_base() {
    let dir = data_dir();
    let shared = BindingSecret::shared([31; 32]);
    let s = start(dir.path()).with_delegation_secret(shared.clone());
    let (_, anna, _) = base_with_anna(&s, "Велике тіло").await;
    let t = delegated(&s, &anna, "READ").await;
    let forged = format!(
        "{}{}",
        &t[..t.len() - 2],
        if t.ends_with("AA") { "BB" } else { "AA" }
    );
    let expired = changed(&s, &t, |env| env["e"] = json!(1_000));
    let big = json!({"jsonrpc": "2.0", "id": 1, "method": "catalog.list",
                     "params": {"type": "counterparty", "search": "x".repeat(200_000)}})
    .to_string();
    assert!(big.len() > 200_000);
    // A fresh process over the same directory has no database open. With the shared secret, the
    // expired token is rejected for its term; to a process with another secret, the token is stale.
    for (what, token, secret) in [
        ("forged", forged.clone(), shared.clone()),
        ("expired", expired.clone(), shared.clone()),
        ("stale", t.clone(), BindingSecret::shared([32; 32])),
    ] {
        let fresh = start(dir.path()).with_delegation_secret(secret);
        let pool = &fresh.services().pool;
        assert_eq!(pool.open_count(), 0, "{what}: a fresh process");
        let before = pool.acquisitions();
        let status = post_raw(&fresh, "/rpc", &token, big.clone()).await;
        assert!(status == 200 || status == 401, "{what}: {status}");
        assert_eq!(pool.open_count(), 0, "{what}: a base opened");
        assert_eq!(pool.acquisitions(), before, "{what}: a connection taken");
        // The small body alike, and the answer is the refusal of step 0.
        let e = refusal(counterparties(&fresh, &token).await);
        assert_eq!(e.0, 1007, "{what}: {e:?}");
        assert_eq!(pool.open_count(), 0, "{what}: a small body");
    }
}

/// An agent (with a stored or delegated token) never gets the operator's network or users'
/// addresses. `server.network.get` rejects it (`ADMIN`), and `session.list` and `infobase.list`
/// answer it without the `HiddenFromAgents` fields of their rows. A user gets the full responses,
/// and a delegated session counts as the caller's own (`self`).
#[tokio::test]
async fn an_agent_sees_no_network_nor_addresses() {
    let dir = data_dir();
    let s = start(dir.path());
    let (_, anna, _) = base_with_anna(&s, "Мережа").await;
    let person_list = result(call(&s, Some(&anna), "session.list", json!({})).await);
    let rows = person_list.as_array().unwrap();
    assert!(
        rows.iter()
            .all(|r| r.get("peer").is_some() && r.get("agent").is_some())
    );
    let person_bases = result(call(&s, Some(&anna), "infobase.list", json!({})).await);
    assert!(person_bases.get("dataDir").is_some(), "{person_bases}");
    assert!(
        person_bases["bases"][0].get("file").is_some(),
        "{person_bases}"
    );
    result(call(&s, Some(&anna), "server.network.get", json!({})).await);
    let stored = result(
        call(
            &s,
            Some(&anna),
            "user.agentToken.create",
            json!({"label": "тест", "access": "READ"}),
        )
        .await,
    )["token"]
        .as_str()
        .unwrap()
        .to_string();
    let mine = delegated(&s, &anna, "READ").await;
    for agent in [&stored, &mine] {
        assert_eq!(
            refusal(call(&s, Some(agent), "server.network.get", json!({})).await),
            (1007, "FORBIDDEN".into(), "ADMIN".into())
        );
        let list = result(call(&s, Some(agent), "session.list", json!({})).await);
        let mut expected = person_list.clone();
        for r in expected.as_array_mut().unwrap() {
            let r = r.as_object_mut().unwrap();
            r.remove("peer");
            r.remove("agent");
            // `self` and `lastSeenAt` are the caller's view: compared apart
            r.remove("self");
            r.remove("lastSeenAt");
        }
        let mut seen = list.clone();
        for r in seen.as_array_mut().unwrap() {
            let r = r.as_object_mut().unwrap();
            assert!(
                r.get("peer").is_none() && r.get("agent").is_none(),
                "{list}"
            );
            r.remove("self");
            r.remove("lastSeenAt");
        }
        assert_eq!(seen, expected);
        let bases = result(call(&s, Some(agent), "infobase.list", json!({})).await);
        assert!(bases.get("dataDir").is_none(), "{bases}");
        assert!(
            bases["bases"]
                .as_array()
                .unwrap()
                .iter()
                .all(|b| b.get("file").is_none()),
            "{bases}"
        );
    }
    // The change journal returns each operation's caller address (`client`) to a user, never to an
    // agent.
    let ops = result(call(&s, Some(&anna), "audit.operation.list", json!({})).await);
    let first = ops["items"][0].clone();
    assert!(first.get("client").is_some(), "{ops}");
    let one = result(
        call(
            &s,
            Some(&anna),
            "audit.operation.get",
            json!({"id": first["id"]}),
        )
        .await,
    );
    assert!(one.get("client").is_some(), "{one}");
    for agent in [&stored, &mine] {
        let ops = result(call(&s, Some(agent), "audit.operation.list", json!({})).await);
        let items = ops["items"].as_array().unwrap();
        assert!(
            !items.is_empty() && items.iter().all(|o| o.get("client").is_none()),
            "{ops}"
        );
        let one = result(
            call(
                &s,
                Some(agent),
                "audit.operation.get",
                json!({"id": first["id"]}),
            )
            .await,
        );
        assert!(
            one.get("client").is_none() && one.get("title").is_some(),
            "{one}"
        );
    }
    // The delegated session is the user's own login session.
    let list = result(call(&s, Some(&mine), "session.list", json!({})).await);
    let own = session_id(&s, &anna).await;
    let row = list
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == own)
        .unwrap();
    assert_eq!(row["self"], true, "{list}");
    // The user's response is also unchanged.
    let again = result(call(&s, Some(&anna), "session.list", json!({})).await);
    assert_eq!(again.as_array().unwrap().len(), rows.len());
}

/// A delegated token of the session `token` with a term of `ttl` seconds: two tokens of one
/// delegation issued in one second differ by their term only.
pub(crate) async fn delegated_for(s: &AppState, token: &str, access: &str, ttl: u64) -> String {
    result(
        call(
            s,
            Some(token),
            "session.agentToken.create",
            json!({"access": access, "label": "helper", "ttlSeconds": ttl}),
        )
        .await,
    )["token"]
        .as_str()
        .unwrap()
        .to_string()
}

// ---- the level of a stored token before the queue

/// A stored agent token of Анна with `access` (`anna` is her session).
pub(crate) async fn stored_token(s: &AppState, anna: &str, access: &str) -> String {
    result(
        call(
            s,
            Some(anna),
            "user.agentToken.create",
            json!({"label": "тест", "access": access}),
        )
        .await,
    )["token"]
        .as_str()
        .unwrap()
        .to_string()
}

/// While the write queue is held, a write with a stored `READ` token is rejected with `READ_ONLY`
/// sooner than `write_wait`. The token's row is read once per message (a batch of five reads no
/// more than a single call) on a read connection, taking no write connection. A token that yields
/// no session, for a database that exists or not, is also rejected without the queue, while a
/// stored `WRITE` still waits its turn.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_read_stored_token_is_refused_without_the_write_queue() {
    let dir = data_dir();
    let s = start(dir.path());
    s.services().pool.set_limits(server::PoolLimits {
        write_wait: Duration::from_millis(1500),
        ..server::PoolLimits::default()
    });
    let (base, anna, _) = base_with_anna(&s, "Черга збереженого").await;
    let read = stored_token(&s, &anna, "READ").await;
    let write = stored_token(&s, &anna, "WRITE").await;
    let unknown = format!("{base}.agt_{}_{}", "7".repeat(32), "7".repeat(64));
    let elsewhere = format!("nemaie-bazy.agt_{}_{}", "7".repeat(32), "7".repeat(64));
    let save = |n: usize| {
        json!({"jsonrpc": "2.0", "id": n, "method": "catalog.save",
               "params": {"type": "counterparty", "item": {"name": format!("ТОВ «Черга {n}»")}}})
    };
    let held = s
        .services()
        .pool
        .lease(&base, server::Route::Write)
        .await
        .expect("the write queue");
    let pool = &s.services().pool;
    let mut used = Vec::new();
    for batch in [1usize, 5] {
        // The memory of the live tokens would spare the read: forgotten, so the row is read.
        s.services().auth.token_life_changed();
        let body = if batch == 1 {
            save(1)
        } else {
            Value::Array((1..=batch).map(save).collect())
        };
        let before = (pool.acquisitions(), pool.free_writes());
        let started = Instant::now();
        let answer = send(&s, Some(&read), body).await;
        assert!(
            started.elapsed() < Duration::from_millis(1000),
            "{batch}: {:?}",
            started.elapsed()
        );
        let answers = match answer {
            Value::Array(items) => items,
            one => vec![one],
        };
        assert_eq!(answers.len(), batch);
        for a in answers {
            assert_eq!(refusal(a).2, "READ_ONLY", "{batch}");
        }
        assert_eq!(
            pool.free_writes(),
            before.1,
            "{batch}: a write connection taken"
        );
        used.push(pool.acquisitions() - before.0);
    }
    assert_eq!(used[0], used[1], "the row is read once a message: {used:?}");
    // A token that yields no session is rejected immediately, whether or not the database exists.
    for token in [&unknown, &elsewhere] {
        let started = Instant::now();
        let e = refusal(send(&s, Some(token), save(1)).await);
        assert!(started.elapsed() < Duration::from_millis(1000), "{token}");
        assert_eq!((e.0, e.1.as_str()), (1007, "NOT_LOGGED_IN"), "{token}");
    }
    // The stored `WRITE` still waits its turn.
    let e = error(send(&s, Some(&write), save(1)).await);
    assert_eq!(e["code"], 1009, "{e}");
    drop(held);
    let saved = send(&s, Some(&write), save(2)).await;
    result(saved);
}

/// A stored agent token for a nonexistent database and an unknown stored token for an existing one
/// get identical responses (code, text, data), for a message that reads and one that writes,
/// through `/rpc` (a channel is tested by the build that mounts one). So does a real token with the
/// wrong secret.
#[tokio::test]
async fn the_answer_to_a_stored_token_tells_nothing_of_the_base() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna, _) = base_with_anna(&s, "Оракул").await;
    let real = stored_token(&s, &anna, "READ").await;
    let tail = format!("agt_{}_{}", "7".repeat(32), "7".repeat(64));
    let (id_part, _) = real.rsplit_once('_').unwrap();
    let tokens = [
        ("unknown here", format!("{base}.{tail}")),
        ("no such base", format!("nemaie-bazy.{tail}")),
        ("a wrong secret", format!("{id_part}_{}", "7".repeat(64))),
    ];
    for (method, params) in [
        ("catalog.list", json!({"type": "counterparty"})),
        (
            "catalog.save",
            json!({"type": "counterparty", "item": {"name": "ТОВ «Оракул»"}}),
        ),
    ] {
        let answers: Vec<Value> = errors_of(&s, &tokens, method, &params).await;
        for (a, (what, _)) in answers.iter().zip(&tokens) {
            assert_eq!(a, &answers[0], "{method}: {what} ≠ {}", tokens[0].0);
        }
        assert_eq!(answers[0]["code"], 1007, "{}", answers[0]);
        assert_eq!(
            answers[0]["data"]["kind"], "NOT_LOGGED_IN",
            "{}",
            answers[0]
        );
    }
}

/// The error of `method` with `params` for each token, in token order.
async fn errors_of(
    s: &AppState,
    tokens: &[(&str, String)],
    method: &str,
    params: &Value,
) -> Vec<Value> {
    let mut out = Vec::new();
    for (_, token) in tokens {
        out.push(error(call(s, Some(token), method, params.clone()).await));
    }
    out
}

// ---- The live-token cache knows the database

/// Sets a short `write_wait`: a message that reached the write queue of a held database is rejected
/// with 1009 `BUSY` when the wait ends, while one rejected before the queue gets 1007. The code,
/// not a clock, tells them apart.
fn quick_queue(s: &AppState) {
    s.services().pool.set_limits(server::PoolLimits {
        write_wait: Duration::from_millis(400),
        ..server::PoolLimits::default()
    });
}

/// `token` with the database `base` written in front instead of its own.
fn in_base(token: &str, base: &str) -> String {
    format!("{base}.{}", token.split_once('.').unwrap().1)
}

/// A valid token of database A (stored `WRITE`, delegated `WRITE` or a user's login), just found
/// live on A but with database B written in front, never waits in B's write queue. While B's queue
/// is held, a write is rejected with 1007 (it never reached the queue, which would give 1009 when
/// `write_wait` ends), and the same token on its own database is answered as usual. The same holds
/// for made-up tokens of B of each kind, never found live: a message that would take the write
/// queue checks its token's session first.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_token_of_another_base_never_waits_for_its_write_queue() {
    let dir = data_dir();
    let s = start(dir.path());
    let (a, anna, _) = base_with_anna(&s, "База А").await;
    let (b, _, _) = base_with_anna(&s, "База Б").await;
    let tokens = [
        ("stored WRITE", stored_token(&s, &anna, "WRITE").await),
        ("delegated WRITE", delegated(&s, &anna, "WRITE").await),
        ("login", anna.clone()),
    ];
    let save = json!({"jsonrpc": "2.0", "id": 1, "method": "catalog.save",
                      "params": {"type": "counterparty", "item": {"name": "ТОВ «Чужа черга»"}}});
    quick_queue(&s);
    // Each was just found live on its own database, so it is in the live-token cache.
    for (what, t) in &tokens {
        result(send(&s, Some(t), save.clone()).await);
        assert!(s.services().auth.seen_live(t), "{what}");
        assert!(!s.services().auth.seen_live(&in_base(t, &b)), "{what}");
    }
    let held = s
        .services()
        .pool
        .lease(&b, server::Route::Write)
        .await
        .expect("the write queue of B");
    for (what, t) in &tokens {
        let e = error(send(&s, Some(&in_base(t, &b)), save.clone()).await);
        assert_eq!(e["code"], 1007, "{what}: reached the write queue of B: {e}");
    }
    // And as a made-up token of B of each kind, which this process never found live.
    for (what, t) in [
        ("made-up login", format!("{b}.{}", "Q".repeat(43))),
        (
            "made-up stored",
            format!("{b}.agt_{}_{}", "7".repeat(32), "7".repeat(64)),
        ),
    ] {
        let e = error(send(&s, Some(&t), save.clone()).await);
        assert_eq!(e["code"], 1007, "{what}: reached the write queue of B: {e}");
    }
    // Their own database is not held, so they still write there.
    for (what, t) in &tokens {
        result(send(&s, Some(t), save.clone()).await);
        let _ = what;
    }
    drop(held);
    let _ = a;
}

/// A token stopped after it was found live is still rejected immediately: a stored token once
/// revoked (the write of the revocation clears the cache), and a delegated token after the user
/// logs out (its session is checked before the queue). While the write queue of its database is
/// held, each gets 1007 with its reason, not 1009.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stopped_token_found_live_a_moment_ago_is_refused_before_the_queue() {
    let dir = data_dir();
    let s = start(dir.path());
    let (a, anna, _) = base_with_anna(&s, "Відкликання").await;
    let stored = stored_token(&s, &anna, "WRITE").await;
    let second = login(
        &s,
        &a,
        &session_user_id(&s, &anna).await,
        crate::app_client::PASSWORD,
    )
    .await;
    let deleg = delegated(&s, &second, "WRITE").await;
    let save = json!({"jsonrpc": "2.0", "id": 1, "method": "catalog.save",
                      "params": {"type": "counterparty", "item": {"name": "ТОВ «Відкликано»"}}});
    quick_queue(&s);
    for t in [&stored, &deleg] {
        result(send(&s, Some(t), save.clone()).await);
        assert!(s.services().auth.seen_live(t));
    }
    let listed = result(call(&s, Some(&anna), "user.agentToken.list", json!({})).await);
    let id = listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["access"] == "WRITE" && t["revokedAt"].is_null())
        .unwrap()["id"]
        .clone();
    result(call(&s, Some(&anna), "user.agentToken.revoke", json!({"id": id})).await);
    result(call(&s, Some(&second), "auth.logout", json!({})).await);
    let held = s
        .services()
        .pool
        .lease(&a, server::Route::Write)
        .await
        .expect("the write queue");
    for (t, reason) in [(&stored, "TOKEN_REVOKED"), (&deleg, "LOGOUT")] {
        let e = error(send(&s, Some(t), save.clone()).await);
        assert_eq!(
            (e["code"].as_i64(), e["data"]["reason"].as_str()),
            (Some(1007), Some(reason)),
            "{e}"
        );
    }
    drop(held);
}

/// The user id of the session `token`.
async fn session_user_id(s: &AppState, token: &str) -> String {
    result(call(s, Some(token), "auth.status.get", json!({})).await)["session"]["user"]["id"]
        .as_str()
        .unwrap()
        .to_string()
}

/// The `oblik::rpc` log line of a delegated-token call through `/rpc` (and through a channel,
/// tested by the build that mounts one) has `actor = AGENT` and `delegation` set to the delegation
/// label. The lines of stored tokens and of users have no `delegation`.
#[test]
fn the_log_line_names_the_delegation() {
    let dir = data_dir();
    let s = start(dir.path());
    let rt = runtime();
    let (_, anna, _) = rt.block_on(base_with_anna(&s, "Рядок журналу"));
    let t = rt.block_on(delegated(&s, &anna, "READ"));
    let stored = result(rt.block_on(call(
        &s,
        Some(&anna),
        "user.agentToken.create",
        json!({"label": "тест", "access": "READ"}),
    )))["token"]
        .as_str()
        .unwrap()
        .to_string();
    drop(rt);
    server::logging::set_request_log(true);
    let list = json!({"jsonrpc": "2.0", "id": 1, "method": "catalog.list",
                      "params": {"type": "counterparty"}})
    .to_string();
    let (_, lines) = captured(|rt| {
        rt.block_on(async {
            for token in [&t, &stored, &anna] {
                assert_eq!(post_raw(&s, "/rpc", token, list.clone()).await, 200);
            }
        })
    });
    let rpc: Vec<&Value> = lines
        .iter()
        .filter(|l| l["target"] == "oblik::rpc" && l["method"] == "catalog.list")
        .collect();
    let via_rpc: Vec<&&Value> = rpc.iter().filter(|l| l["via"].is_null()).collect();
    assert_eq!(via_rpc.len(), 3, "{lines:#?}");
    let line = via_rpc[0];
    assert_eq!(line["actor"], "AGENT", "{line}");
    assert_eq!(line["delegation"], "helper", "{line}");
    assert!(
        line["sessionId"]
            .as_str()
            .is_some_and(|s| s.starts_with("delegated:helper:")),
        "{line}"
    );
    assert_eq!(via_rpc[1]["actor"], "AGENT", "{}", via_rpc[1]);
    assert_eq!(via_rpc[2]["actor"], "PERSON", "{}", via_rpc[2]);
    for line in &via_rpc[1..] {
        assert!(line.get("delegation").is_none_or(Value::is_null), "{line}");
    }
}
