//! The access check of a server method reads the params before their validation, which turns a
//! number into a text: a param of another type is refused, never passed over as «not given».

use serde_json::{Value, json};
use server::usecases::{ServerAccess, methods};

use crate::without_session::{app_mode, caller, request};

/// The fields the answer names, with the code of the error.
fn refused(
    state: &server::AppState,
    token: &str,
    method: &str,
    params: Value,
) -> (i64, Vec<String>) {
    let out = state
        .dispatch_blocking(
            &request(1, method, params).to_string(),
            &caller(Some(token)),
        )
        .response
        .expect("a response");
    let e = &out["error"];
    let fields = e["data"]["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["field"].as_str())
        .map(str::to_string)
        .collect();
    (e["code"].as_i64().unwrap_or_default(), fields)
}

/// Every method of a database (`ServerAccess::InBase`) names it in `id`: without it, or with one
/// that is not a text, the call is 1001 on `id` alone, before anything of it runs.
#[test]
fn a_database_named_by_anything_but_a_text_is_refused() {
    let dir = tempfile::tempdir().expect("dir");
    let (state, _, token, _) = app_mode(dir.path());
    let mut seen = 0;
    for m in methods() {
        if !matches!(
            m.ext().access,
            ServerAccess::InBase(..) | ServerAccess::InBaseOrServerAdmin(_)
        ) {
            continue;
        }
        seen += 1;
        for id in [json!(12345), json!(true), json!(["x"]), json!({"a": 1})] {
            assert_eq!(
                refused(&state, &token, m.name(), json!({"id": id})),
                (1001, vec!["id".to_string()]),
                "{} {id}",
                m.name()
            );
        }
        for params in [json!({}), json!({"id": null})] {
            let (code, fields) = refused(&state, &token, m.name(), params);
            assert_eq!(code, 1001, "{}", m.name());
            assert!(
                fields.contains(&"id".to_string()),
                "{}: {fields:?}",
                m.name()
            );
        }
    }
    assert!(seen >= 8, "{seen}");
}
