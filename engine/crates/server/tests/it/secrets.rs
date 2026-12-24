//! The lock on secrets in responses, by their substance (requirement 5): a string the server
//! accepts as a credential, as the token check does (`server::auth::bearer`, after which
//! `auth.status.get` with it says `authenticated`), appears in no server response that is not
//! marked as carrying a secret, nor in a compressed one. It does not go by a list of names: the
//! test runs methods on a demo database in app mode and reads every string of every response.
//!
//! * **The methods that issue a credential**: the registry says which (a result marked `x-secret`,
//!   the schema of `engine::usecase::Secret`), and the test fails on one it has no call for;
//! * **every read-only method** (`x-effect: NONE` in `rpc.discover`), called as the database owner
//!   with no params, which shows what a method returns without being asked for anything.
//!
//! The probe of the lock itself is a test module with a method that puts a live token into free
//! JSON without the wrapper, which the lock names. With the wrapper, serialization marks the
//! response and the lock stays quiet.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read as _;
use std::sync::Mutex;

use axum::body::Body;
use axum::http::Request;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use server::app_mode::open_state;
use server::compress::{Answered, Policy};
use server::paths::Layout;
use server::{AppState, OriginPolicy, router};
use tower::ServiceExt;

use crate::app_client::{ADMIN_PASSWORD, PASSWORD};

const PORT: u16 = 17382;

/// A data directory under `$TMPDIR` (never `/tmp`).
fn data_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("oblik-secrets-")
        .tempdir()
        .expect("temporary data directory")
}

fn start(app: engine::App, dir: &std::path::Path) -> AppState {
    crate::app_client::with_admin(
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

/// One answer as the lock reads it.
struct Seen {
    method: String,
    answered: Option<Answered>,
    coding: Option<String>,
    body: Value,
}

/// `POST /rpc` of one request through the router, `Accept-Encoding: gzip, br`.
async fn call(s: &AppState, token: Option<&str>, method: &str, params: Value) -> Seen {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let mut request = Request::builder()
        .method("POST")
        .uri("/rpc")
        .header("content-type", "application/json")
        .header("accept-encoding", "gzip, br");
    if let Some(t) = token {
        request = request.header("authorization", format!("Bearer {t}"));
    }
    let resp = router(s.clone())
        .oneshot(request.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let answered = resp.extensions().get::<Answered>().cloned();
    let coding = resp
        .headers()
        .get("content-encoding")
        .map(|v| v.to_str().unwrap().to_string());
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let mut plain = Vec::new();
    match coding.as_deref() {
        None => plain.extend_from_slice(&bytes),
        Some("gzip") => {
            flate2::read::GzDecoder::new(&bytes[..])
                .read_to_end(&mut plain)
                .unwrap();
        }
        Some("br") => {
            brotli::Decompressor::new(&bytes[..], 4096)
                .read_to_end(&mut plain)
                .unwrap();
        }
        Some(other) => panic!("unexpected coding {other}"),
    }
    Seen {
        method: method.to_string(),
        answered,
        coding,
        body: serde_json::from_slice(&plain).unwrap_or(Value::Null),
    }
}

/// The result of `seen`; fails with the error if it answered one.
#[track_caller]
fn result(seen: &Seen) -> &Value {
    assert!(
        seen.body.get("error").is_none(),
        "{}: {:#}",
        seen.method,
        seen.body
    );
    &seen.body["result"]
}

/// Every string of a value.
fn strings<'v>(v: &'v Value, out: &mut Vec<&'v str>) {
    match v {
        Value::String(s) => out.push(s),
        Value::Array(items) => items.iter().for_each(|x| strings(x, out)),
        Value::Object(map) => map.values().for_each(|x| strings(x, out)),
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

/// The lock: the credentials it found and the answers that carried one unmarked.
struct Lock {
    policy: Policy,
    /// A string matching the token grammar → whether the server accepts it.
    checked: BTreeMap<String, bool>,
    found: usize,
    unmarked: Vec<String>,
}

impl Lock {
    fn of(s: &AppState) -> Lock {
        Lock {
            policy: Policy::of(s.app()),
            checked: BTreeMap::new(),
            found: 0,
            unmarked: Vec::new(),
        }
    }

    /// Whether the server accepts `candidate` as a credential: the token grammar first, then the
    /// check of the token itself.
    async fn accepts(&mut self, s: &AppState, candidate: &str) -> bool {
        if server::auth::bearer(candidate).is_none() {
            return false;
        }
        if let Some(known) = self.checked.get(candidate) {
            return *known;
        }
        let status = call(s, Some(candidate), "auth.status.get", json!({})).await;
        let accepted = status.body["result"]["authenticated"] == true;
        self.checked.insert(candidate.to_string(), accepted);
        accepted
    }

    /// Reads one response: any credential in it must come marked and uncompressed.
    async fn read(&mut self, s: &AppState, seen: &Seen) {
        let mut all = Vec::new();
        strings(&seen.body, &mut all);
        let mut carries = false;
        for candidate in all {
            if self.accepts(s, candidate).await {
                carries = true;
            }
        }
        if !carries {
            return;
        }
        self.found += 1;
        let marked = seen
            .answered
            .as_ref()
            .is_some_and(|a| !self.policy.may_compress(a));
        if !marked || seen.coding.is_some() {
            self.unmarked.push(format!(
                "{} (the mark: {:?}, coding: {:?})",
                seen.method, seen.answered, seen.coding
            ));
        }
    }
}

/// A live token for the probe module (set by the test that builds it).
static LEAKED: Mutex<Option<String>> = Mutex::new(None);

fn leaked() -> String {
    LEAKED.lock().unwrap().clone().unwrap_or_default()
}

/// A module method that puts a live token into free JSON without the wrapper.
struct Leak;

impl engine::usecase::Query for Leak {
    const NAME: &'static str = "secretProbe.leak";
    const DESCRIPTION: &'static str = "Пробний метод: токен у довільному JSON без обгортки";
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    type Speed = engine::usecase::Fast;
    type Input = engine::usecase::NoInput;
    type Output = Value;

    fn execute(
        &self,
        _: engine::usecase::NoInput,
        _: &dyn engine::InteractiveReads,
    ) -> engine::Result<Value> {
        Ok(json!({"note": {"value": leaked()}}))
    }
}

/// The same with the wrapper: serialization marks the response.
struct Wrapped;

impl engine::usecase::Query for Wrapped {
    const NAME: &'static str = "secretProbe.wrapped";
    const DESCRIPTION: &'static str = "Пробний метод: токен у довільному JSON з обгорткою";
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    type Speed = engine::usecase::Fast;
    type Input = engine::usecase::NoInput;
    type Output = Value;

    fn execute(
        &self,
        _: engine::usecase::NoInput,
        _: &dyn engine::InteractiveReads,
    ) -> engine::Result<Value> {
        Ok(json!({"note": {"value": engine::usecase::Secret::new(leaked())}}))
    }
}

struct SecretProbe;

impl engine::Module for SecretProbe {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("secret_probe", "Пробний модуль секретів")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
            .owns_rpc_prefix("secretProbe")
    }

    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        m.usecase(Leak);
        m.usecase(Wrapped);
    }
}

/// An app-mode demo database with its first user: `(base, token of the person, her id)`.
async fn demo_base(
    s: &AppState,
    lock: &mut Lock,
    issued: &mut BTreeSet<String>,
) -> (String, String, String) {
    let created = call(
        s,
        None,
        "infobase.create",
        json!({"name": "Секрети", "template": "demo_trade", "serverPassword": ADMIN_PASSWORD,
               "firstUser": {"name": "Анна Коваль", "password": PASSWORD}}),
    )
    .await;
    lock.read(s, &created).await;
    issued.insert(created.method.clone());
    let r = result(&created);
    (
        r["id"].as_str().unwrap().to_string(),
        r["token"].as_str().unwrap().to_string(),
        r["session"]["user"]["id"].as_str().unwrap().to_string(),
    )
}

/// Calls every method the registry says issues a credential, and every read-only method: each
/// credential the server accepts that a response carries comes marked and uncompressed.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_credential_in_an_answer_is_marked() {
    let dir = data_dir();
    let s = start(crate::build_app(None).expect("app"), dir.path());
    let mut lock = Lock::of(&s);
    let mut issued = BTreeSet::new();
    let (base, token, anna) = demo_base(&s, &mut lock, &mut issued).await;

    // The methods the registry says issue a credential.
    let issuers: BTreeSet<String> = server::compress::described(s.app())
        .iter()
        .filter(|m| m.result.is_some_and(engine::usecase::schema_has_secret))
        .map(|m| m.name.to_string())
        .collect();
    let run = |seen: Seen, issued: &mut BTreeSet<String>| {
        issued.insert(seen.method.clone());
        seen
    };
    let login = run(
        call(
            &s,
            None,
            "auth.login",
            json!({"baseId": base, "userId": anna, "password": PASSWORD}),
        )
        .await,
        &mut issued,
    );
    lock.read(&s, &login).await;
    let by_name = run(
        call(
            &s,
            None,
            "auth.name.login",
            json!({"base": "Секрети", "user": "Анна Коваль", "password": PASSWORD}),
        )
        .await,
        &mut issued,
    );
    lock.read(&s, &by_name).await;
    let person = call(
        &s,
        Some(&token),
        "user.create",
        json!({"name": "Петро Іваненко", "password": "тимчасовий-пароль-9", "mustChangePassword": true, "roles": ["administrator"]}),
    )
    .await;
    lock.read(&s, &person).await;
    let petro = result(&person)["id"].as_str().unwrap().to_string();
    let own = run(
        call(
            &s,
            None,
            "auth.password.set",
            json!({"baseId": base, "userId": petro, "password": "свій-пароль-петра",
                   "currentPassword": "тимчасовий-пароль-9"}),
        )
        .await,
        &mut issued,
    );
    lock.read(&s, &own).await;
    let empty = call(
        &s,
        None,
        "infobase.create",
        json!({"name": "Порожня", "template": "empty", "serverPassword": ADMIN_PASSWORD}),
    )
    .await;
    lock.read(&s, &empty).await;
    let empty = result(&empty)["id"].as_str().unwrap().to_string();
    let first = run(
        call(
            &s,
            None,
            "auth.firstUser.create",
            json!({"baseId": empty, "name": "Олег Петренко", "password": PASSWORD,
                   "serverPassword": ADMIN_PASSWORD}),
        )
        .await,
        &mut issued,
    );
    lock.read(&s, &first).await;
    let stored = run(
        call(
            &s,
            Some(&token),
            "user.agentToken.create",
            json!({"access": "READ", "label": "проба"}),
        )
        .await,
        &mut issued,
    );
    lock.read(&s, &stored).await;
    let delegated = run(
        call(
            &s,
            Some(&token),
            "session.agentToken.create",
            json!({"access": "READ", "label": "probe"}),
        )
        .await,
        &mut issued,
    );
    lock.read(&s, &delegated).await;
    for seen in [&login, &own, &first, &stored, &delegated] {
        result(seen);
    }
    let uncovered: Vec<&String> = issuers.difference(&issued).collect();
    assert!(
        uncovered.is_empty(),
        "a method that issues a credential (a result marked x-secret) has no call in this lock: {uncovered:?}"
    );
    assert!(
        lock.found >= issuers.len(),
        "the lock saw {} answers with a credential for {} methods that issue one",
        lock.found,
        issuers.len()
    );

    // Calls every read-only method as the database owner.
    let discover = call(&s, Some(&token), "rpc.discover", json!({})).await;
    let reads: Vec<String> = result(&discover)["methods"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["x-effect"] == "NONE")
        .map(|m| m["name"].as_str().unwrap().to_string())
        .collect();
    assert!(reads.len() > 150, "{}", reads.len());
    for method in &reads {
        let seen = call(&s, Some(&token), method, json!({})).await;
        lock.read(&s, &seen).await;
    }
    assert!(
        lock.unmarked.is_empty(),
        "a credential in an answer without the mark of a secret: {:?}",
        lock.unmarked
    );
    eprintln!(
        "credentials: {} answers, {} distinct strings checked; methods that only read: {}",
        lock.found,
        lock.checked.len(),
        reads.len()
    );
}

/// The probe of the lock: the lock names a module method that puts a live token into free JSON
/// without the wrapper (red). With `engine::usecase::Secret`, serialization marks the response and
/// the lock stays quiet.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_lock_names_a_token_in_free_json_without_the_wrapper() {
    let dir = data_dir();
    let app = crate::app_builder()
        .module(SecretProbe)
        .build()
        .expect("the application with the probe builds");
    let s = start(app, dir.path());
    let mut lock = Lock::of(&s);
    let mut issued = BTreeSet::new();
    let (_, token, _) = demo_base(&s, &mut lock, &mut issued).await;
    *LEAKED.lock().unwrap() = Some(token.clone());
    let leak = call(&s, Some(&token), "secretProbe.leak", json!({})).await;
    assert_eq!(result(&leak)["note"]["value"], json!(token));
    lock.read(&s, &leak).await;
    assert_eq!(lock.unmarked.len(), 1, "{:?}", lock.unmarked);
    assert!(lock.unmarked[0].starts_with("secretProbe.leak"));
    let wrapped = call(&s, Some(&token), "secretProbe.wrapped", json!({})).await;
    assert_eq!(result(&wrapped)["note"]["value"], json!(token));
    assert!(wrapped.answered.as_ref().unwrap().carries_secret());
    lock.read(&s, &wrapped).await;
    assert_eq!(lock.unmarked.len(), 1, "{:?}", lock.unmarked);
}

/// A message the dispatcher rejects before running anything is answered without a method, so the
/// response may be compressed. Such a response quotes nothing from the body (a body that is not
/// JSON, an element that is not a request, a batch over the limit for a message without a session,
/// a method the server does not have): the params text (`MARK`) appears in none.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_answer_refused_before_the_run_quotes_nothing_of_the_body() {
    const MARK: &str = "вигаданий-маркер-тіла-7f3a";
    let dir = data_dir();
    let s = start(crate::build_app(None).expect("app"), dir.path());
    let element = |id: u64, method: &str| json!({"jsonrpc": "2.0", "id": id, "method": method, "params": {"password": MARK, "note": MARK}});
    let bodies = [
        // Not JSON: the body breaks off inside the params.
        format!(r#"{{"jsonrpc":"2.0","id":1,"method":"auth.login","params":{{"password":"{MARK}""#),
        // Params that are not an object, a version that is not 2.0, a method this server has not.
        json!({"jsonrpc": "2.0", "id": 1, "method": "auth.login", "params": MARK}).to_string(),
        json!({"jsonrpc": "1.0", "id": 1, "method": "auth.login", "params": {"password": MARK}})
            .to_string(),
        element(1, "no.such.method").to_string(),
        // A batch past the bound of a message without a session: refused as a whole.
        Value::Array((0..40).map(|i| element(i, "auth.login")).collect()).to_string(),
        // An empty batch, a batch of scalars.
        "[]".to_string(),
        format!(r#"[1, "{MARK}", null]"#),
    ];
    for body in bodies {
        let resp = router(s.clone())
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/rpc")
                    .header("content-type", "application/json")
                    .header("accept-encoding", "gzip, br")
                    .body(Body::from(body.clone()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let answered = resp.extensions().get::<Answered>().cloned();
        let coding = resp
            .headers()
            .get("content-encoding")
            .map(|v| v.to_str().unwrap().to_string());
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let mut plain = Vec::new();
        match coding.as_deref() {
            None => plain.extend_from_slice(&bytes),
            Some("gzip") => {
                flate2::read::GzDecoder::new(&bytes[..])
                    .read_to_end(&mut plain)
                    .unwrap();
            }
            Some(_) => {
                brotli::Decompressor::new(&bytes[..], 4096)
                    .read_to_end(&mut plain)
                    .unwrap();
            }
        }
        let text = String::from_utf8(plain).unwrap();
        assert!(!text.contains(MARK), "{body}: {text}");
        // The methods that ran include only ones the dispatcher found.
        if let Some(a) = answered {
            assert!(
                a.methods().iter().all(|m| m != "no.such.method"),
                "{body}: {a:?}"
            );
        }
    }
}

/// A secret param (requirement 2): the response to a call with one is never compressed, and its
/// error never shows the value, whether a validation error for a value that breaks the field's
/// rules or a business error for a wrong one, in a batch with a long response that would otherwise
/// be compressed.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_error_of_a_secret_param_never_shows_it() {
    let dir = data_dir();
    let s = start(crate::build_app(None).expect("app"), dir.path());
    let mut lock = Lock::of(&s);
    let mut issued = BTreeSet::new();
    let (base, token, anna) = demo_base(&s, &mut lock, &mut issued).await;
    let long = "вигаданий-пароль-що-задовгий-".repeat(10);
    // An agent token: its `user.setPassword` is refused before it runs, on a read connection.
    let agent = result(
        &call(
            &s,
            Some(&token),
            "user.agentToken.create",
            json!({"label": "секрети", "access": "WRITE"}),
        )
        .await,
    )["token"]
        .as_str()
        .expect("an agent token")
        .to_string();
    let cases = [
        // Changing one's own password (the transaction of the password and of ending the sessions):
        // too long, or a wrong current one.
        (
            Some(token.as_str()),
            "user.setPassword",
            json!({"id": anna, "password": long, "currentPassword": long}),
        ),
        (
            Some(token.as_str()),
            "user.setPassword",
            json!({"id": anna, "password": "вигаданий-новий-пароль-1",
                   "currentPassword": "вигаданий-хибний-поточний"}),
        ),
        // An agent sets the password: refused before the run.
        (
            Some(agent.as_str()),
            "user.setPassword",
            json!({"id": anna, "password": "вигаданий-пароль-агента-1"}),
        ),
        // Too long for the field (`max_length`).
        (
            None,
            "auth.password.set",
            json!({"baseId": base, "userId": anna, "password": long, "currentPassword": long}),
        ),
        // a wrong password
        (
            None,
            "auth.login",
            json!({"baseId": base, "userId": anna, "password": long}),
        ),
        // A bug-report token in a form the rule rejects (`like`).
        (
            Some(token.as_str()),
            "bug.token.check",
            json!({"issuesToken": format!("{long}!")}),
        ),
        (
            Some(token.as_str()),
            "user.create",
            json!({"name": "Хтось", "password": long, "roles": ["administrator"]}),
        ),
        // Non-strings (a number, an object, a list) and a string with spaces at its ends. LIVR's
        // `string` takes a number as its text, so it is a wrong password.
        (
            None,
            "auth.login",
            json!({"baseId": base, "userId": anna, "password": 987_654_321_987_u64}),
        ),
        (
            None,
            "auth.login",
            json!({"baseId": base, "userId": anna, "password": {"inside": "вигаданий-пароль-в-об'єкті"}}),
        ),
        (
            None,
            "auth.login",
            json!({"baseId": base, "userId": anna, "password": ["вигаданий-пароль-у-списку"]}),
        ),
        (
            Some(token.as_str()),
            "user.create",
            json!({"name": "Хтось", "password": format!("   {long}   "), "roles": ["administrator"]}),
        ),
    ];
    for (who, method, params) in cases {
        // Collects every text a secret value could be quoted as.
        fn texts(v: &Value, out: &mut Vec<String>) {
            match v {
                Value::String(s) => out.push(s.trim().to_string()),
                Value::Number(n) => out.push(n.to_string()),
                Value::Array(items) => items.iter().for_each(|x| texts(x, out)),
                Value::Object(map) => map.values().for_each(|x| texts(x, out)),
                Value::Null | Value::Bool(_) => {}
            }
        }
        let mut secret_values = Vec::new();
        for k in ["password", "currentPassword", "issuesToken"] {
            texts(&params[k], &mut secret_values);
        }
        let body = json!([
            {"jsonrpc": "2.0", "id": 1, "method": "meta.sections"},
            {"jsonrpc": "2.0", "id": 2, "method": method, "params": params},
        ]);
        let mut request = Request::builder()
            .method("POST")
            .uri("/rpc")
            .header("content-type", "application/json")
            .header("accept-encoding", "gzip, br");
        if let Some(t) = who {
            request = request.header("authorization", format!("Bearer {t}"));
        }
        let resp = router(s.clone())
            .oneshot(request.body(Body::from(body.to_string())).unwrap())
            .await
            .unwrap();
        assert!(resp.headers().get("content-encoding").is_none(), "{method}");
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(text.len() > server::compress::MIN_BYTES, "{method}");
        let v: Value = serde_json::from_str(&text).unwrap();
        assert!(v[1]["error"].is_object(), "{method}: {:#}", v[1]);
        for secret in &secret_values {
            assert!(!text.contains(secret.as_str()), "{method}: {:#}", v[1]);
        }
    }
}
