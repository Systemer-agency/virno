//! One envelope on every level: the engine dispatcher (`App::handle_message`) and the server
//! (`AppState::dispatch_blocking`) in `ledgerd app` with and without a session, and in
//! `ledgerd serve --auth required`, answer whatever the envelope rejects with the same bytes,
//! before any login. The expected behaviour is JSON-RPC 2.0; the full «message → response» table
//! covers the rest.

use crate::build_app;
use serde_json::{Value, json};
use server::app_mode::open_state;
use server::paths::Layout;
use server::{AppState, AuthMode, Caller, OriginPolicy};

/// The `Host` port of the app-mode state (nothing listens on it).
const PORT: u16 = 17381;

const NOT_OBJECT: &str = "Некоректні параметри: параметри мають бути об'єктом з іменованими полями";

struct Levels {
    engine: engine::App,
    conn: rusqlite::Connection,
    app: AppState,
    token: String,
    serve: AppState,
    _dir: tempfile::TempDir,
}

impl Levels {
    fn new() -> Levels {
        let engine = build_app(Some(":memory:")).expect("app");
        let conn = engine.open_in_memory().expect("engine base");
        let dir = tempfile::Builder::new()
            .prefix("oblik-envelope-once-")
            .tempdir()
            .expect("data directory");
        let app = crate::app_client::with_admin(
            open_state(
                build_app(None).expect("app"),
                Layout::new(dir.path()),
                None,
                OriginPolicy::own_origin(PORT),
                PORT,
            )
            .expect("app mode state"),
        )
        .with_auth(AuthMode::Required);
        let created = app
            .dispatch_blocking(
                &json!({"jsonrpc": "2.0", "id": 1, "method": "infobase.create", "params": {
                    "serverPassword": crate::app_client::ADMIN_PASSWORD,
                    "name": "Конверт",
                    "template": "empty",
                    "firstUser": {"name": "Анна Коваль", "password": crate::app_client::PASSWORD},
                }})
                .to_string(),
                &Caller::local(),
            )
            .response
            .expect("a response");
        let token = created["result"]["token"]
            .as_str()
            .unwrap_or_else(|| panic!("infobase.create: {created:#}"))
            .to_string();
        let serve_app = build_app(Some(":memory:")).expect("app");
        let serve_conn = serve_app.open_in_memory().expect("serve base");
        let serve = crate::app_client::with_admin(AppState::new(serve_app, serve_conn))
            .with_auth(AuthMode::Required);
        Levels {
            engine,
            conn,
            app,
            token,
            serve,
            _dir: dir,
        }
    }

    /// The responses of the server levels: app with the session, app without it, serve.
    fn server(&self, body: &str) -> [Option<Value>; 3] {
        let session = Caller {
            token: Some(self.token.clone()),
            ..Caller::local()
        };
        [
            self.app.dispatch_blocking(body, &session).response,
            self.app.dispatch_blocking(body, &Caller::local()).response,
            self.serve
                .dispatch_blocking(body, &Caller::local())
                .response,
        ]
    }

    /// The responses of all four levels.
    fn all(&mut self, body: &str) -> [Option<Value>; 4] {
        let [app, anon, serve] = self.server(body);
        [
            self.engine.handle_message(&mut self.conn, body).response,
            app,
            anon,
            serve,
        ]
    }
}

fn not_object(id: Value) -> Value {
    json!({"jsonrpc": "2.0", "error": {"code": -32602, "message": NOT_OBJECT, "data": {"kind": "INVALID_PARAMS"}}, "id": id})
}

fn invalid(id: Value) -> Value {
    json!({"jsonrpc": "2.0", "error": {"code": -32600, "message": "Некоректний запит JSON-RPC"}, "id": id})
}

/// The bytes of a response (the order of the keys is part of them).
fn bytes(v: &Option<Value>) -> Option<String> {
    v.as_ref().map(Value::to_string)
}

#[test]
fn what_the_envelope_refuses_is_the_same_bytes_on_every_level() {
    let mut l = Levels::new();
    let cases: Vec<(&str, Option<Value>)> = vec![
        // Params that are not an object: one answer for a method of the engine (also one that needs
        // a login) …
        (
            r#"{"jsonrpc":"2.0","method":"system.info.get","params":[1,2],"id":1}"#,
            Some(not_object(json!(1))),
        ),
        (
            r#"{"jsonrpc":"2.0","method":"system.info.get","params":"x","id":2}"#,
            Some(not_object(json!(2))),
        ),
        (
            r#"{"jsonrpc":"2.0","method":"system.info.get","params":7,"id":3}"#,
            Some(not_object(json!(3))),
        ),
        (
            r#"{"jsonrpc":"2.0","method":"system.info.get","params":true,"id":"t"}"#,
            Some(not_object(json!("t"))),
        ),
        (
            r#"{"jsonrpc":"2.0","method":"user.list","params":[],"id":4}"#,
            Some(not_object(json!(4))),
        ),
        // … while a notification of it gets no response.
        (
            r#"{"jsonrpc":"2.0","method":"system.info.get","params":"x"}"#,
            None,
        ),
        // The envelope before the login: an invalid request of a method that needs one.
        (
            r#"{"method":"user.list","params":{},"id":5}"#,
            Some(invalid(json!(5))),
        ),
        (r#"{"method":"user.list"}"#, Some(invalid(json!(null)))),
        (
            r#"{"jsonrpc":"2.0","method":"user.list","id":{"a":1}}"#,
            Some(invalid(json!(null))),
        ),
        // A batch is not nested: an array element is invalid, not a batch run by «Система».
        ("[[]]", Some(json!([invalid(json!(null))]))),
        (
            r#"[[{"jsonrpc":"2.0","method":"user.list","params":{},"id":1}]]"#,
            Some(json!([invalid(json!(null))])),
        ),
        (
            "[1,2]",
            Some(json!([invalid(json!(null)), invalid(json!(null))])),
        ),
        // the body
        (
            "{not json",
            Some(
                json!({"jsonrpc":"2.0","error":{"code":-32700,"message":"Помилка розбору JSON"},"id":null}),
            ),
        ),
        (
            "[]",
            Some(
                json!({"jsonrpc":"2.0","error":{"code":-32600,"message":"Порожній пакет запитів"},"id":null}),
            ),
        ),
    ];
    let names = ["engine", "app", "app-anon", "serve"];
    let mut wrong = Vec::new();
    for (body, expected) in cases {
        for (name, got) in names.iter().zip(l.all(body)) {
            if bytes(&got) != bytes(&expected) {
                wrong.push(format!(
                    "{name} {body}\n  чекали {expected:?}\n  маємо  {got:?}"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A server method answers `params` that are not an object the same way an engine method does, and
/// a mixed batch combines envelope errors with calls. It has four elements, the limit for a message
/// without a session: the levels without one would reject a longer message as a whole.
#[test]
fn a_method_of_the_server_takes_its_params_by_name_too() {
    let l = Levels::new();
    for params in ["[1, 2]", "[]", "\"x\"", "7", "false"] {
        let body =
            format!(r#"{{"jsonrpc":"2.0","method":"auth.status.get","params":{params},"id":9}}"#);
        for (n, got) in l.server(&body).into_iter().enumerate() {
            assert_eq!(
                bytes(&got),
                bytes(&Some(not_object(json!(9)))),
                "{n} {body}"
            );
        }
    }
    let batch = r#"[
        {"jsonrpc":"2.0","method":"auth.status.get","id":1},
        {"jsonrpc":"2.0","method":"auth.status.get","params":[1]},
        {"jsonrpc":"2.0","method":"auth.status.get","params":"x","id":2},
        {"jsonrpc":"1.0","method":"auth.status.get","id":3}
    ]"#;
    for (n, got) in l.server(batch).into_iter().enumerate() {
        let got = got.expect("a response");
        let items = got.as_array().expect("an array");
        assert_eq!(items.len(), 3, "{n}: {got:#}");
        assert_eq!(items[0]["id"], 1, "{n}: {got:#}");
        assert!(items[0].get("result").is_some(), "{n}: {got:#}");
        assert_eq!(items[1], not_object(json!(2)), "{n}");
        assert_eq!(items[2], invalid(json!(3)), "{n}");
    }
}

/// The request log: an element the dispatcher answers before the session (an invalid request, an
/// unknown method, `params` that are not an object) still names the caller of a valid token
/// (`userId`, `sessionId`, `actor`), and a notification that changed the database reports what it
/// changed.
#[test]
fn the_log_keeps_the_caller_and_the_changes_of_a_notification() {
    let l = Levels::new();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let session = Caller {
        token: Some(l.token.clone()),
        ..Caller::local()
    };
    let body = r#"[
        {"method":"user.list","params":{},"id":1},
        {"jsonrpc":"2.0","method":"nope.thing.get","id":2},
        {"jsonrpc":"2.0","method":"user.list","params":[1],"id":3},
        {"jsonrpc":"2.0","method":"user.list","id":{"a":1}},
        {"jsonrpc":"2.0","method":"user.list","params":{},"id":5}
    ]"#;
    let (out, calls) = runtime.block_on(l.app.dispatch_logged(body.to_string(), session.clone()));
    let answers = out.response.expect("answers");
    let codes: Vec<&Value> = answers
        .as_array()
        .expect("an array")
        .iter()
        .map(|a| &a["error"]["code"])
        .collect();
    assert_eq!(
        codes,
        [
            &json!(-32600),
            &json!(-32601),
            &json!(-32602),
            &json!(-32600),
            &Value::Null
        ],
        "{answers:#}"
    );
    assert_eq!(calls.len(), 5);
    let user = calls[4]
        .user_id
        .clone()
        .expect("the user of the valid call");
    for (i, c) in calls.iter().enumerate() {
        assert_eq!(c.user_id.as_ref(), Some(&user), "{i}: {c:?}");
        assert!(c.session_id.is_some(), "{i}: {c:?}");
        assert_eq!(c.actor, Some("PERSON"), "{i}: {c:?}");
    }
    // Without a token nobody is named.
    let (_, anon) = runtime.block_on(l.app.dispatch_logged(
        r#"{"method":"user.list","id":1}"#.to_string(),
        Caller::local(),
    ));
    assert_eq!(anon.len(), 1);
    assert_eq!(anon[0].user_id, None);
    // A notification that writes: no answer, its changes in the output and in the log.
    let save = r#"{"jsonrpc":"2.0","method":"catalog.save","params":{"type":"counterparty","item":{"name":"Сповіщення конверта"}}}"#;
    let (out, calls) = runtime.block_on(l.app.dispatch_logged(save.to_string(), session));
    assert_eq!(out.response, None);
    assert!(!out.changes.is_empty(), "{out:?}");
    assert_eq!(calls.len(), 1);
    assert!(!calls[0].changes.is_empty(), "{:?}", calls[0]);
}

/// A hash of every row of every table of a database, leaving nothing out (not even a session's
/// time).
fn every_row(conn: &rusqlite::Connection) -> String {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    let mut tables = conn
        .prepare("SELECT name FROM sqlite_schema WHERE type = 'table' ORDER BY name")
        .unwrap();
    let names: Vec<String> = tables
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    for name in names {
        hash.update(name.as_bytes());
        let mut rows = conn.prepare(&format!("SELECT * FROM \"{name}\"")).unwrap();
        let columns = rows.column_count();
        let mut q = rows.query([]).unwrap();
        while let Some(row) = q.next().unwrap() {
            for c in 0..columns {
                hash.update(format!("{:?}", row.get_ref(c).unwrap()).as_bytes());
            }
        }
    }
    hex::encode(hash.finalize())
}

/// An element answered before the session reads the session only for the log and writes nothing,
/// not even an agent token's last use (`last_used_at`), which the envelope table would not see
/// (none of its levels calls with an agent token). The database is unchanged row by row after such
/// elements, while a valid call with the same token does record its use, so the test would detect a
/// write.
#[test]
fn an_element_refused_before_the_session_leaves_no_trace_of_the_token() {
    let l = Levels::new();
    let session = Caller {
        token: Some(l.token.clone()),
        ..Caller::local()
    };
    let issued = l
        .app
        .dispatch_blocking(
            &json!({"jsonrpc": "2.0", "id": 1, "method": "user.agentToken.create", "params": {"label": "конверт", "access": "READ"}}).to_string(),
            &session,
        )
        .response
        .expect("a response");
    let agent = Caller {
        token: Some(
            issued["result"]["token"]
                .as_str()
                .unwrap_or_else(|| panic!("user.agentToken.create: {issued:#}"))
                .to_string(),
        ),
        ..Caller::local()
    };
    let base = issued["result"]["token"]
        .as_str()
        .and_then(|t| t.split_once('.'))
        .map(|(b, _)| b.to_string())
        .expect("the base of the token");
    let state = || l.app.with_base(&base, |c| Ok(every_row(c))).expect("state");
    let before = state();
    let refused = r#"[
        {"method":"system.info.get","id":1},
        {"jsonrpc":"2.0","method":"nope.thing.get","id":2},
        {"jsonrpc":"2.0","method":"system.info.get","params":[1],"id":3},
        {"jsonrpc":"2.0","method":"system.info.get","id":{"a":1}}
    ]"#;
    let out = l.app.dispatch_blocking(refused, &agent);
    let answers = out.response.expect("answers");
    assert_eq!(answers.as_array().map(Vec::len), Some(4), "{answers:#}");
    assert_eq!(
        state(),
        before,
        "an element refused before the session wrote into the base"
    );
    // The control: a call that runs records the use of the token.
    let ran = l.app.dispatch_blocking(
        r#"{"jsonrpc":"2.0","method":"system.info.get","id":5}"#,
        &agent,
    );
    assert!(ran.response.expect("an answer").get("result").is_some());
    assert_ne!(
        state(),
        before,
        "a valid call of an agent token records its use"
    );
}
