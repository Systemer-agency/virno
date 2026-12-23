//! Rotation and emergency revocation of the server's signing keys: acceptance tests on servers that
//! keep running without a restart. The rotation is the command's
//! (`server::secrets::rotate_from_console`, which `ledgerd server rotate-signing-keys` calls).
//! Processes reread the key file at most once per `KEYS_RECHECK`, timed by the test clock
//! (`Services::set_clock_offset`, feature `test-clock`) instead of a pause. The pure parts (the
//! atomic write, two operators at once, watching the file, refusing the orchestrator's keys) are
//! unit tests of `server::secrets`; the binary itself is tested by
//! `app_process::the_console_rotates_the_signing_keys` (`edition-community`).
//!
//! The secrets here are made up; the server under test issues the tokens, which live for minutes.

use crate::build_app;
use serde_json::{Value, json};
use server::app_mode::open_state;
use server::auth_delegated::BindingSecret;
use server::catalog::Catalog;
use server::catalog::journal::{self, Action, Outcome, Via};
use server::paths::Layout;
use server::secrets::{KEYS_RECHECK, RETIRED_KEY_TERM, Rotation, rotate_from_console};
use server::{AppState, AuthMode, Caller, OriginPolicy};

const PORT: u16 = 17380;

fn data_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("oblik-signing-keys-")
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

/// The environment of a command without the orchestrator's keys.
fn no_env(_: &str) -> Option<String> {
    None
}

/// `ledgerd server rotate-signing-keys [--drop-old]` on the data directory `dir`, the pause of a
/// normal rotation between its phases left out (no process looks meanwhile).
fn rotate(dir: &std::path::Path, rotation: Rotation) -> server::secrets::Rotated {
    rotate_waiting(dir, rotation, &mut |_| {})
}

/// [`rotate`] with `wait` in the pause of a normal rotation.
fn rotate_waiting(
    dir: &std::path::Path,
    rotation: Rotation,
    wait: &mut dyn FnMut(std::time::Duration),
) -> server::secrets::Rotated {
    let layout = Layout::new(dir);
    let catalog = Catalog::open_existing(&layout).unwrap();
    rotate_from_console(
        &layout.secrets_file(),
        catalog.as_ref(),
        rotation,
        &no_env,
        wait,
    )
    .expect("rotated")
}

/// The seconds of `KEYS_RECHECK`: the clock of a test moved by them makes the next call look at
/// the file of the keys.
fn recheck() -> i64 {
    i64::try_from(KEYS_RECHECK.as_secs()).unwrap()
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

/// `(code, reason)` of an error.
#[track_caller]
fn refusal(v: Value) -> (i64, String) {
    assert!(v.get("result").is_none(), "an error expected: {v:#}");
    (
        v["error"]["code"].as_i64().unwrap_or_default(),
        v["error"]["data"]["reason"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
    )
}

/// A database with Анна logged in: `(base, Анна's token)`.
async fn base_with_anna(s: &AppState, name: &str) -> (String, String) {
    let r = result(
        call(
            s,
            None,
            "infobase.create",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": name, "template": "empty", "firstUser": {"name": "Анна Коваль", "password": crate::app_client::PASSWORD}}),
        )
        .await,
    );
    (
        r["id"].as_str().unwrap().to_string(),
        r["token"].as_str().unwrap().to_string(),
    )
}

/// A delegated token of the session `token` (`session.agentToken.create`) of `ttl` seconds.
async fn delegated(s: &AppState, token: &str, ttl: u64) -> String {
    result(
        call(
            s,
            Some(token),
            "session.agentToken.create",
            json!({"access": "READ", "label": "helper", "ttlSeconds": ttl}),
        )
        .await,
    )["token"]
        .as_str()
        .unwrap()
        .to_string()
}

/// A stored agent token `WRITE` of the session `token` (`user.agentToken.create`).
async fn stored(s: &AppState, token: &str) -> String {
    result(
        call(
            s,
            Some(token),
            "user.agentToken.create",
            json!({"access": "WRITE"}),
        )
        .await,
    )["token"]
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

/// The kid that sealed a delegated token.
fn kid_of(token: &str) -> String {
    let (_, rest) = token.split_once('.').unwrap();
    let rest = rest.strip_prefix("agd_v2~").unwrap();
    rest.split('~').next().unwrap().to_string()
}

/// The `SIGNING_KEYS_ROTATED` rows of the server journal of `dir`.
fn rotations(dir: &std::path::Path) -> Vec<journal::Event> {
    let catalog = Catalog::open_existing(&Layout::new(dir)).unwrap().unwrap();
    catalog
        .read(journal::list)
        .unwrap()
        .into_iter()
        .map(|r| r.event)
        .filter(|e| e.action == Action::SigningKeysRotated)
        .collect()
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

/// Two processes over one data directory. After a rotation by the command, each process seals with
/// the new key within `KEYS_RECHECK`, without a restart, and a token issued by either opens on both
/// (old ones too, as this is a normal rotation). A process looks at the file at most once per
/// `KEYS_RECHECK`, so a second rotation right after a look is only picked up at the next one.
#[tokio::test]
async fn a_process_rereads_the_keys_of_the_file() {
    let dir = data_dir();
    let shared = BindingSecret::shared([23; 32]);
    let a = start(dir.path()).with_delegation_secret(shared.clone());
    let (_, anna) = base_with_anna(&a, "Два процеси").await;
    let b = start(dir.path()).with_delegation_secret(shared.clone());
    let before_a = delegated(&a, &anna, 600).await;
    let before_b = delegated(&b, &anna, 600).await;
    let k0 = kid_of(&before_a);
    assert_eq!(kid_of(&before_b), k0);

    let first = rotate(dir.path(), Rotation::Normal);
    assert_eq!(first.retired, vec![k0.clone()]);
    for p in [&a, &b] {
        p.services().set_clock_offset(recheck());
    }
    let new_a = delegated(&a, &anna, 600).await;
    let new_b = delegated(&b, &anna, 600).await;
    assert_eq!(kid_of(&new_a), first.active);
    assert_eq!(kid_of(&new_b), first.active);
    for (p, t) in [
        (&a, &new_b),
        (&b, &new_a),
        (&a, &before_b),
        (&b, &before_a),
        (&a, &new_a),
        (&b, &new_b),
    ] {
        result(counterparties(p, t).await);
    }

    // Not more often than once per `KEYS_RECHECK`: the clock of `a` set back far, a second rotation
    // is not seen…
    a.services().set_clock_offset(-3600);
    let second = rotate(dir.path(), Rotation::Normal);
    assert_eq!(kid_of(&delegated(&a, &anna, 600).await), first.active);
    // … until the time of a look has come
    a.services().set_clock_offset(3600);
    let after = delegated(&a, &anna, 600).await;
    assert_eq!(kid_of(&after), second.active);
    b.services().set_clock_offset(3600);
    result(counterparties(&b, &after).await);
    assert_eq!(kid_of(&delegated(&b, &anna, 600).await), second.active);
}

/// During a normal rotation the processes look at the file at different moments, and no valid token
/// is ever `TOKEN_STALE` on any of them. Two processes over one data directory: in the pause
/// between the phases of the command both look (the new key only verifies there, and both still
/// seal with the old one). After the last phase process `a` looks again and seals with the new key,
/// while `b` has **not** looked again yet, and still opens the token of `a` because it learned the
/// new key in the first phase. With a rotation of one write `b` would reject it as `TOKEN_STALE`
/// for up to `KEYS_RECHECK`. Every token issued at any step passes on both processes at every later
/// step.
#[test]
fn a_normal_rotation_gives_no_process_a_token_it_cannot_open() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let dir = data_dir();
    let shared = BindingSecret::shared([29; 32]);
    let a = start(dir.path()).with_delegation_secret(shared.clone());
    let b = start(dir.path()).with_delegation_secret(shared.clone());
    let anna = rt.block_on(async { base_with_anna(&a, "Дві фази").await.1 });
    let issue = |p: &AppState| rt.block_on(delegated(p, &anna, 600));
    let mut tokens: Vec<String> = vec![issue(&a), issue(&b)];
    let old = kid_of(&tokens[0]);
    // Every token so far passes on both processes, and none is stale.
    let all_pass = |tokens: &[String]| {
        for t in tokens {
            for p in [&a, &b] {
                let answer = rt.block_on(counterparties(p, t));
                assert!(
                    answer.get("error").is_none(),
                    "a valid token refused (kid {}): {answer:#}",
                    kid_of(t)
                );
            }
        }
    };
    all_pass(&tokens);

    let mut in_pause = Vec::new();
    let b_looked = std::cell::RefCell::new(None::<std::time::Instant>);
    let rotated = rotate_waiting(dir.path(), Rotation::Normal, &mut |pause| {
        assert_eq!(pause, server::secrets::ROTATION_PAUSE);
        // `a` looks now, `b` not yet.
        a.services().set_clock_offset(recheck());
        assert_eq!(a.services().keys().kids().len(), 2);
        let from_a = issue(&a);
        assert_eq!(
            kid_of(&from_a),
            old,
            "the new key does not sign in the pause"
        );
        in_pause.push(from_a);
        all_pass(&in_pause);
        // then `b` looks
        b.services().set_clock_offset(recheck());
        assert_eq!(b.services().keys().kids().len(), 2);
        *b_looked.borrow_mut() = Some(std::time::Instant::now());
        in_pause.push(issue(&b));
        all_pass(&in_pause);
    });
    tokens.extend(in_pause);
    assert_eq!(rotated.retired, vec![old.clone()]);
    // `a` looks again and seals with the new key; `b` has not looked since the pause
    a.services().set_clock_offset(recheck() * 2);
    let new_from_a = issue(&a);
    assert_eq!(kid_of(&new_from_a), rotated.active);
    // `b` looks again only `KEYS_RECHECK` of real time after its look in the pause: a machine
    // slower than that makes the case an easier one, never a wrong one
    let b_since = b_looked.borrow().map(|t| t.elapsed()).unwrap();
    if b_since < KEYS_RECHECK - std::time::Duration::from_secs(1) {
        assert_eq!(
            b.services().keys().active().unwrap().kid(),
            old,
            "b has not looked again"
        );
    }
    tokens.push(new_from_a);
    all_pass(&tokens);
    // `b` looks: both seal with the new key, everything still passes
    b.services().set_clock_offset(recheck() * 2);
    let new_from_b = issue(&b);
    assert_eq!(kid_of(&new_from_b), rotated.active);
    tokens.push(new_from_b);
    all_pass(&tokens);
}

/// `ledgerd server rotate-signing-keys --drop-old` on a server that keeps running without a
/// restart. Within `KEYS_RECHECK` a delegated token issued before is 1007 `TOKEN_STALE`, and a
/// channel confirmation requested before no longer opens (`-32602`, since the channel's signer is
/// derived from the current keys), with nothing marked. The user's session and the stored agent
/// token stay valid, and a new token is sealed with the new key. The server journal records the
/// rotation (the kids, never a key). The orchestrator's keys are refused with the reason, and the
/// file is untouched. If the file is broken afterwards, the current set is kept: tokens of the new
/// key still pass, with one `error` in the log for the event, not one per call.
#[test]
fn rotate_signing_keys_drop_old_stops_every_delegated_token() {
    let dir = data_dir();
    let ((), log) = captured(|rt| {
        rt.block_on(async {
            let s = start(dir.path());
            let (_, anna) = base_with_anna(&s, "Аварійна заміна").await;
            let t = delegated(&s, &anna, 300).await;
            result(counterparties(&s, &t).await);
            let agent = stored(&s, &anna).await;
            let old_kid = kid_of(&t);

            let rotated = rotate(dir.path(), Rotation::DropOld);
            assert_eq!(rotated.dropped, vec![old_kid.clone()]);
            assert!(rotated.retired.is_empty());
            // The process looks at the file within `KEYS_RECHECK`.
            s.services().set_clock_offset(recheck());
            assert_eq!(s.services().keys().kids(), vec![rotated.active.as_str()]);

            assert_eq!(
                refusal(counterparties(&s, &t).await),
                (1007, "TOKEN_STALE".to_string())
            );
            // The people and the stored agent tokens do not depend on the keys.
            result(call(&s, Some(&anna), "auth.status.get", json!({})).await);
            result(counterparties(&s, &anna).await);
            result(counterparties(&s, &agent).await);
            // A token issued now is signed and opened with the new key (channel confirmations
            // likewise, tested by the build that mounts a channel).
            let fresh = delegated(&s, &anna, 300).await;
            assert_eq!(kid_of(&fresh), rotated.active);
            result(counterparties(&s, &fresh).await);

            // The server journal holds the console, the mode and the kids, never a key.
            let rows = rotations(dir.path());
            assert_eq!(rows.len(), 1, "{rows:?}");
            let row = &rows[0];
            assert_eq!((row.outcome, row.via), (Outcome::Done, Via::Console));
            let details = row.details.clone().unwrap();
            assert_eq!(details["dropOld"], true);
            assert_eq!(details["kid"], rotated.active);
            assert_eq!(details["dropped"], json!([old_kid]));
            let secrets = std::fs::read_to_string(dir.path().join("secrets.json")).unwrap();
            let stored_key: Value = serde_json::from_str(&secrets).unwrap();
            let key = stored_key["signingKeys"][0]["key"].as_str().unwrap();
            assert!(!format!("{rows:?}").contains(key));
            assert!(!rotated.report().contains(key));

            // The orchestrator's keys are refused with the reason and a `REFUSED` row, and nothing
            // changes.
            let layout = Layout::new(dir.path());
            let catalog = Catalog::open_existing(&layout).unwrap();
            for (name, value) in [
                ("OBLIK_SIGNING_KEYS", "[]"),
                ("OBLIK_SIGNING_KEYS_FILE", "/run/secrets/oblik_signing_keys"),
            ] {
                let env = move |n: &str| (n == name).then(|| value.to_string());
                let said = rotate_from_console(
                    &layout.secrets_file(),
                    catalog.as_ref(),
                    Rotation::DropOld,
                    &env,
                    &mut |_| {},
                )
                .unwrap_err();
                assert!(said.contains(name), "{said}");
                assert!(said.contains("Нічого не змінено"), "{said}");
            }
            assert_eq!(
                std::fs::read_to_string(dir.path().join("secrets.json")).unwrap(),
                secrets
            );
            let rows = rotations(dir.path());
            assert_eq!(rows.len(), 3);
            for row in &rows[1..] {
                assert_eq!(row.outcome, Outcome::Refused);
                assert_eq!(row.details.as_ref().unwrap()["reason"], "ENVIRONMENT");
            }

            // With a broken file the current set stays, and the server keeps working with it.
            std::fs::write(dir.path().join("secrets.json"), "{broken").unwrap();
            for n in 2..6 {
                s.services().set_clock_offset(recheck() * n);
                assert_eq!(s.services().keys().kids(), vec![rotated.active.as_str()]);
                result(counterparties(&s, &fresh).await);
            }
            // Mended (the operator puts the file back): read again.
            std::fs::write(dir.path().join("secrets.json"), &secrets).unwrap();
            s.services().set_clock_offset(recheck() * 7);
            assert_eq!(s.services().keys().kids(), vec![rotated.active.as_str()]);
            result(counterparties(&s, &fresh).await);
        })
    });
    let errors: Vec<&Value> = log
        .iter()
        .filter(|l| {
            l["level"] == "ERROR"
                && l["msg"]
                    .as_str()
                    .is_some_and(|m| m.contains("ключі підпису не перечитано"))
        })
        .collect();
    assert_eq!(errors.len(), 1, "one error for one event: {errors:#?}");
    assert!(
        log.iter().any(|l| l["msg"]
            .as_str()
            .is_some_and(|m| m.contains("ключі підпису знову прочитано"))),
        "the mending is told"
    );
    // No key and no token in the log.
    let text = log
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    let secrets: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("secrets.json")).unwrap())
            .unwrap();
    for k in secrets["signingKeys"].as_array().unwrap() {
        assert!(
            !text.contains(k["key"].as_str().unwrap()),
            "a key in the log"
        );
    }
    assert!(!text.contains("agd_v2~"), "a token in the log");
}

/// A normal rotation keeps live tokens and confirmations: a delegated token and a channel
/// confirmation issued before it pass until their own term, and a new token is sealed with the new
/// key. Once the retired key is past its term (`RETIRED_KEY_TERM`, by the test clock), it is
/// dropped from the process memory; the file is left as it is.
#[tokio::test]
async fn a_rotation_without_drop_old_keeps_the_live_tokens() {
    let dir = data_dir();
    let s = start(dir.path());
    let (_, anna) = base_with_anna(&s, "Звичайна заміна").await;
    let longest = delegated(&s, &anna, 600).await;
    let old_kid = kid_of(&longest);

    let rotated = rotate(dir.path(), Rotation::Normal);
    let rotated_at = std::time::Instant::now();
    s.services().set_clock_offset(recheck());
    assert_eq!(
        s.services().keys().kids(),
        vec![rotated.active.as_str(), old_kid.as_str()]
    );
    // The token issued before the rotation still passes (and the confirmation of a channel: the
    // tests of the build that mounts one).
    result(counterparties(&s, &longest).await);
    let fresh = delegated(&s, &anna, 300).await;
    assert_eq!(kid_of(&fresh), rotated.active);

    // The longest token lives its full term with the retired key: 590 s after the rotation (however
    // long this test has taken so far).
    let taken = i64::try_from(rotated_at.elapsed().as_secs()).unwrap();
    s.services().set_clock_offset(590 - taken);
    result(counterparties(&s, &longest).await);
    assert_eq!(s.services().keys().kids().len(), 2);
    // Past the term of the retired key: dropped from the memory, not from the file.
    let past = i64::try_from(RETIRED_KEY_TERM.as_secs()).unwrap() + recheck() + 2;
    s.services().set_clock_offset(past);
    assert_eq!(s.services().keys().kids(), vec![rotated.active.as_str()]);
    assert_eq!(
        refusal(counterparties(&s, &longest).await).0,
        1007,
        "expired by then"
    );
    let secrets: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("secrets.json")).unwrap())
            .unwrap();
    assert_eq!(secrets["signingKeys"].as_array().unwrap().len(), 2);
    // A token issued now is sealed with the active key and passes.
    let now = delegated(&s, &anna, 300).await;
    assert_eq!(kid_of(&now), rotated.active);
    result(counterparties(&s, &now).await);
}
