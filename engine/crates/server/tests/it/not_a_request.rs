//! A message element that is not a request object (a nested array, a number, a string, `null`,
//! `true`, an object without a string `method`) gets the protocol response, −32600 «Некоректний
//! запит JSON-RPC», from the server and reaches no database. Otherwise a nested array would go to
//! the engine whole and run there as a batch of «Система» without a login. Other malformed elements
//! get the same bytes that the engine itself gives for them.

use crate::build_app;
use serde_json::{Value, json};
use server::app_mode::open_state;
use server::auth::SINGLE_BASE;
use server::paths::Layout;
use server::{AppState, AuthMode, Caller, OriginPolicy};

const PORT: u16 = 17380;

/// The protocol response to an element that is not a request, with `id`.
fn invalid(id: Value) -> Value {
    json!({"jsonrpc": "2.0", "error": {"code": -32600, "message": "Некоректний запит JSON-RPC"}, "id": id})
}

/// `ledgerd serve --db … --auth required`: one database, login required.
fn single() -> AppState {
    let app = build_app(Some(":memory:")).expect("app");
    let conn = app.open_in_memory().expect("db");
    AppState::new(app, conn).with_auth(AuthMode::Required)
}

/// `ledgerd app` / `serve --data-dir`: a database catalog (a call without a database reaches none).
fn catalog(dir: &std::path::Path) -> AppState {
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

fn data_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("oblik-not-a-request-")
        .tempdir()
        .expect("temporary data directory")
}

/// Sends the raw body without a token and returns the response (the bytes the HTTP response
/// carries) and the number of changes it reports.
async fn send(state: &AppState, body: &str) -> (Option<String>, usize) {
    let out = state.dispatch_as(body.to_string(), Caller::local()).await;
    (
        out.response.as_ref().map(Value::to_string),
        out.changes.len(),
    )
}

fn save(name: &str, id: Option<i64>) -> Value {
    let mut req = json!({"jsonrpc": "2.0", "method": "catalog.save",
        "params": {"type": "counterparty", "item": {"name": name, "data": {"kind": "LEGAL"}}}});
    if let Some(id) = id {
        req["id"] = json!(id);
    }
    req
}

/// The nested messages of the defect, each with a data change in its nested batch, and the expected
/// response for each (`None`: the mixed batch, checked item by item). None of them runs.
fn nested(marker: &str) -> Vec<(Value, Option<Value>)> {
    let name = |n: u32| format!("{marker}-{n}");
    vec![
        // The whole body is a batch of one element, the nested batch.
        (
            json!([[save(&name(1), Some(1))]]),
            Some(json!([invalid(Value::Null)])),
        ),
        // A nested batch among ordinary requests: they keep their own responses.
        (
            json!([
                {"jsonrpc": "2.0", "method": "user.list", "params": {}, "id": 1},
                [save(&name(2), Some(2)), {"jsonrpc": "2.0", "method": "user.list", "params": {}, "id": 22}],
                {"jsonrpc": "2.0", "method": "rpc.discover", "id": 3}
            ]),
            None,
        ),
        // A nested batch of notifications only: if it ran, it would give no response at all, so
        // only the database state would show it.
        (
            json!([[save(&name(3), None), save(&name(4), None)]]),
            Some(json!([invalid(Value::Null)])),
        ),
        // The same among ordinary notifications.
        (
            json!([
                {"jsonrpc": "2.0", "method": "user.list", "params": {}},
                [save(&name(5), None)]
            ]),
            Some(json!([invalid(Value::Null)])),
        ),
        // an empty nested batch
        (json!([[]]), Some(json!([invalid(Value::Null)]))),
        // deeper
        (
            json!([[[save(&name(6), Some(6))]]]),
            Some(json!([invalid(Value::Null)])),
        ),
    ]
}

/// Sends [`nested`] without a token and first checks the database state (`saved` returns the names
/// of its counterparties that start with `marker`; none may appear), then the responses: the mixed
/// batch answers 1007 to the request that needs a login, −32600 to the nested batch and the result
/// to the public method.
async fn nothing_runs(state: &AppState, marker: &str, saved: impl Fn() -> Vec<String>) {
    let mut answers = Vec::new();
    for (body, expected) in nested(marker) {
        let (response, changes) = send(state, &body.to_string()).await;
        answers.push((body, expected, response, changes));
    }
    let saved = saved();
    assert!(
        saved.is_empty(),
        "the nested batches without a login saved {saved:?}"
    );
    for (body, expected, response, changes) in answers {
        assert_eq!(changes, 0, "{body} changed something: {response:?}");
        let response: Value =
            serde_json::from_str(&response.unwrap_or_else(|| panic!("no answer to {body}")))
                .expect("JSON");
        match expected {
            Some(expected) => assert_eq!(response, expected, "{body}"),
            None => {
                let items = response.as_array().expect("a batch answer");
                assert_eq!(items.len(), 3, "{response}");
                assert_eq!(items[0]["id"], 1, "{response}");
                assert_eq!(items[0]["error"]["code"], 1007, "{response}");
                assert_eq!(items[1], invalid(Value::Null), "{response}");
                assert_eq!(items[2]["id"], 3, "{response}");
                assert!(items[2]["result"].is_object(), "{response}");
            }
        }
    }
}

/// The names of the counterparties in the database on `conn` that start with `marker` (read as
/// «Система», bypassing the RPC).
fn counterparties(state: &AppState, conn: &mut rusqlite::Connection, marker: &str) -> Vec<String> {
    fn names(v: &Value, marker: &str, out: &mut Vec<String>) {
        match v {
            Value::Object(map) => {
                for (k, item) in map {
                    match item.as_str() {
                        Some(name) if k == "name" && name.starts_with(marker) => {
                            out.push(name.to_string());
                        }
                        Some(_) | None => names(item, marker, out),
                    }
                }
            }
            Value::Array(items) => items.iter().for_each(|i| names(i, marker, out)),
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
        }
    }
    let (list, _) = state
        .app()
        .call(conn, "catalog.list", json!({"type": "counterparty"}))
        .expect("catalog.list");
    let mut out = Vec::new();
    names(&list, marker, &mut out);
    out
}

#[tokio::test]
async fn a_nested_batch_runs_nothing_on_the_one_base() {
    let s = single();
    let marker = "Вкладений-одна-база";
    nothing_runs(&s, marker, || {
        s.with_base(SINGLE_BASE, |conn| Ok(counterparties(&s, conn, marker)))
            .expect("the base")
    })
    .await;
    // The check sees an item a call saves.
    s.with_base(SINGLE_BASE, |conn| {
        s.app()
            .call(conn, "catalog.save", save(marker, None)["params"].clone())?;
        assert_eq!(counterparties(&s, conn, marker), [marker]);
        Ok(())
    })
    .expect("the base");
}

/// The malformed elements other than an array and the bytes of their answer, kept exactly.
const MALFORMED: &[(&str, &str)] = &[
    (
        r#"{"jsonrpc":"2.0","id":1}"#,
        r#"{"jsonrpc":"2.0","error":{"code":-32600,"message":"Некоректний запит JSON-RPC"},"id":1}"#,
    ),
    (
        r#"{"jsonrpc":"2.0","method":5,"id":2}"#,
        r#"{"jsonrpc":"2.0","error":{"code":-32600,"message":"Некоректний запит JSON-RPC"},"id":2}"#,
    ),
    (
        r#"{"jsonrpc":"2.0","method":null,"id":"x"}"#,
        r#"{"jsonrpc":"2.0","error":{"code":-32600,"message":"Некоректний запит JSON-RPC"},"id":"x"}"#,
    ),
    (
        r#"{"jsonrpc":"2.0","method":["user.list"],"id":3}"#,
        r#"{"jsonrpc":"2.0","error":{"code":-32600,"message":"Некоректний запит JSON-RPC"},"id":3}"#,
    ),
    (
        r#"{"jsonrpc":"2.0","id":{"a":1}}"#,
        r#"{"jsonrpc":"2.0","error":{"code":-32600,"message":"Некоректний запит JSON-RPC"},"id":null}"#,
    ),
    (
        r#"{"jsonrpc":"2.0","method":5,"id":[1]}"#,
        r#"{"jsonrpc":"2.0","error":{"code":-32600,"message":"Некоректний запит JSON-RPC"},"id":null}"#,
    ),
    (
        r#"{"id":7}"#,
        r#"{"jsonrpc":"2.0","error":{"code":-32600,"message":"Некоректний запит JSON-RPC"},"id":7}"#,
    ),
    (
        r#"{"jsonrpc":"2.0"}"#,
        r#"{"jsonrpc":"2.0","error":{"code":-32600,"message":"Некоректний запит JSON-RPC"},"id":null}"#,
    ),
    (
        r#"{}"#,
        r#"{"jsonrpc":"2.0","error":{"code":-32600,"message":"Некоректний запит JSON-RPC"},"id":null}"#,
    ),
    (
        "5",
        r#"{"jsonrpc":"2.0","error":{"code":-32600,"message":"Некоректний запит JSON-RPC"},"id":null}"#,
    ),
    (
        r#""текст""#,
        r#"{"jsonrpc":"2.0","error":{"code":-32600,"message":"Некоректний запит JSON-RPC"},"id":null}"#,
    ),
    (
        "null",
        r#"{"jsonrpc":"2.0","error":{"code":-32600,"message":"Некоректний запит JSON-RPC"},"id":null}"#,
    ),
    (
        "true",
        r#"{"jsonrpc":"2.0","error":{"code":-32600,"message":"Некоректний запит JSON-RPC"},"id":null}"#,
    ),
];

/// Each malformed element, as the whole message and as a batch element, in both modes, gets the
/// same bytes that the engine returns for it at its own level.
#[tokio::test]
async fn the_other_malformed_elements_keep_their_answer() {
    let dir = data_dir();
    let modes = [
        ("одна база", single()),
        ("каталог баз", catalog(dir.path())),
    ];
    let engine = build_app(Some(":memory:")).expect("app");
    let mut conn = engine.open_in_memory().expect("db");
    let mut table = Vec::new();
    for (item, expected) in MALFORMED {
        let batch = format!("[{item},{item}]");
        let expected_batch = format!("[{expected},{expected}]");
        let parsed = |text: &str| serde_json::from_str::<Value>(text).expect("JSON");
        let of_engine = |conn: &mut rusqlite::Connection, text: &str| {
            engine
                .handle_value(conn, parsed(text))
                .response
                .map(|r| r.to_string())
        };
        assert_eq!(
            of_engine(&mut conn, item).as_deref(),
            Some(*expected),
            "{item}"
        );
        assert_eq!(
            of_engine(&mut conn, &batch).as_deref(),
            Some(expected_batch.as_str()),
            "{batch}"
        );
        for (mode, state) in &modes {
            let (one, changes) = send(state, item).await;
            assert_eq!(changes, 0, "{mode}: {item}");
            assert_eq!(one.as_deref(), Some(*expected), "{mode}: {item}");
            let (two, changes) = send(state, &batch).await;
            assert_eq!(changes, 0, "{mode}: {batch}");
            assert_eq!(
                two.as_deref(),
                Some(expected_batch.as_str()),
                "{mode}: {batch}"
            );
            table.push(format!("{mode} | {item} | {}", one.unwrap_or_default()));
        }
    }
    eprintln!("{}", table.join("\n"));
}
