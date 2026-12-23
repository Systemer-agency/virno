//! Tests of the envelope against JSON-RPC 2.0 (https://www.jsonrpc.org/specification, §4–§6 and the
//! examples of §7): the expected results come from the specification. A stand-in service «runs»
//! every well-formed request by answering with its method and params, so the tables show what
//! reaches the service.

use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use super::*;

const NOT_OBJECT: &str = "Некоректні параметри: параметри мають бути об'єктом з іменованими полями";

/// The stand-in service has every method but `nope`.
fn lookup(method: &str) -> Result<(), WireError> {
    if method == "nope" {
        Err(WireError::method_not_found(method))
    } else {
        Ok(())
    }
}

/// The response to `text`: a request is answered `{"method": …, "params": …}`.
fn respond(text: &str) -> Option<Value> {
    match Message::parse(text) {
        Ok(m) => m.respond(|item| match item {
            Item::Request(r) => {
                let (id, method, params) = r.into_parts();
                answer(id, Ok(json!({"method": method, "params": params})))
            }
            Item::Invalid(i) => i.answer(lookup),
        }),
        Err(e) => Some(failure(Id::null(), &e)),
    }
}

fn invalid(id: Value) -> Value {
    json!({"jsonrpc": "2.0", "error": {"code": -32600, "message": "Некоректний запит JSON-RPC"}, "id": id})
}

fn not_object(id: Value) -> Value {
    json!({"jsonrpc": "2.0", "error": {"code": -32602, "message": NOT_OBJECT, "data": {"kind": "INVALID_PARAMS"}}, "id": id})
}

fn ran(id: Value, method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "result": {"method": method, "params": params}, "id": id})
}

#[test]
fn a_body_that_is_not_json_is_a_parse_error_with_a_null_id() {
    // §7: rpc call with invalid JSON
    let parse = json!({"jsonrpc": "2.0", "error": {"code": -32700, "message": "Помилка розбору JSON"}, "id": null});
    assert_eq!(
        respond(r#"{"jsonrpc": "2.0", "method": "foobar, "params": "bar", "baz]"#),
        Some(parse.clone())
    );
    // §7: rpc call batch, invalid JSON
    assert_eq!(
        respond(
            r#"[{"jsonrpc": "2.0", "method": "sum", "params": [1,2,4], "id": "1"},{"jsonrpc": "2.0", "method""#
        ),
        Some(parse.clone())
    );
    assert_eq!(respond(""), Some(parse));
}

#[test]
fn an_empty_batch_is_one_invalid_request_not_an_array() {
    // §7: rpc call with an empty Array
    assert_eq!(
        respond("[]"),
        Some(
            json!({"jsonrpc": "2.0", "error": {"code": -32600, "message": "Порожній пакет запитів"}, "id": null})
        )
    );
}

#[test]
fn a_batch_of_invalid_elements_answers_each() {
    // §7: rpc call with an invalid Batch (but not empty) and with invalid Batch
    assert_eq!(respond("[1]"), Some(json!([invalid(json!(null))])));
    assert_eq!(
        respond("[1,2,3]"),
        Some(json!([
            invalid(json!(null)),
            invalid(json!(null)),
            invalid(json!(null))
        ]))
    );
    // A batch is not nested: an array element is an invalid request, not a batch to run.
    assert_eq!(respond("[[]]"), Some(json!([invalid(json!(null))])));
    assert_eq!(
        respond(r#"[[{"jsonrpc": "2.0", "method": "a", "id": 1}]]"#),
        Some(json!([invalid(json!(null))]))
    );
}

#[test]
fn a_batch_of_notifications_only_is_answered_with_nothing() {
    // §7: rpc call batch (all notifications)
    assert_eq!(
        respond(
            r#"[{"jsonrpc": "2.0", "method": "notify_sum", "params": {"a": 1}},
                {"jsonrpc": "2.0", "method": "notify_hello", "params": {"b": 7}}]"#
        ),
        None
    );
    // A notification whose params are not an object is not answered either.
    assert_eq!(
        respond(r#"[{"jsonrpc": "2.0", "method": "a", "params": [1]}]"#),
        None
    );
}

#[test]
fn a_mixed_batch_is_answered_in_order_without_the_notifications() {
    // §7: rpc call Batch, with the params by name (the kit takes no positional params)
    let r = respond(
        r#"[
        {"jsonrpc": "2.0", "method": "sum", "params": {"a": 1}, "id": "1"},
        {"jsonrpc": "2.0", "method": "notify_hello", "params": {"b": 7}},
        {"jsonrpc": "2.0", "method": "subtract", "params": [42, 23], "id": "2"},
        {"foo": "boo"},
        {"jsonrpc": "2.0", "method": "foo.get", "params": {"name": "myself"}, "id": "5"},
        {"jsonrpc": "1.0", "method": "get_data", "id": "9"}
    ]"#,
    );
    assert_eq!(
        r,
        Some(json!([
            ran(json!("1"), "sum", json!({"a": 1})),
            not_object(json!("2")),
            invalid(json!(null)),
            ran(json!("5"), "foo.get", json!({"name": "myself"})),
            invalid(json!("9")),
        ]))
    );
}

#[test]
fn an_element_that_is_not_an_object_is_invalid() {
    for text in ["1", "\"a.b\"", "null", "true", "1.5"] {
        assert_eq!(respond(text), Some(invalid(json!(null))), "{text}");
    }
}

#[test]
fn jsonrpc_must_be_the_string_2_0() {
    for text in [
        r#"{"method": "a", "id": 1}"#,
        r#"{"jsonrpc": "1.0", "method": "a", "id": 1}"#,
        r#"{"jsonrpc": 2.0, "method": "a", "id": 1}"#,
        r#"{"jsonrpc": null, "method": "a", "id": 1}"#,
        r#"{"jsonrpc": "2.0 ", "method": "a", "id": 1}"#,
    ] {
        assert_eq!(respond(text), Some(invalid(json!(1))), "{text}");
    }
    // Without an id: still an invalid request, not a notification (§5.1 example: id null).
    assert_eq!(respond(r#"{"method": "a"}"#), Some(invalid(json!(null))));
    assert_eq!(
        respond(r#"{"jsonrpc": "1.0", "method": "a"}"#),
        Some(invalid(json!(null)))
    );
}

#[test]
fn every_kind_of_id() {
    // A string, a number (also a fraction, which a client SHOULD NOT send), null: echoed.
    for (id, text) in [
        (
            json!("abc"),
            r#"{"jsonrpc": "2.0", "method": "a", "id": "abc"}"#,
        ),
        (json!(""), r#"{"jsonrpc": "2.0", "method": "a", "id": ""}"#),
        (json!(7), r#"{"jsonrpc": "2.0", "method": "a", "id": 7}"#),
        (json!(-3), r#"{"jsonrpc": "2.0", "method": "a", "id": -3}"#),
        (
            json!(1.5),
            r#"{"jsonrpc": "2.0", "method": "a", "id": 1.5}"#,
        ),
        // Id null is a request, not a notification: answered with id null.
        (
            json!(null),
            r#"{"jsonrpc": "2.0", "method": "a", "id": null}"#,
        ),
    ] {
        assert_eq!(respond(text), Some(ran(id, "a", json!(null))), "{text}");
    }
    // An object, an array or a boolean is not an id: invalid, answered with id null.
    for text in [
        r#"{"jsonrpc": "2.0", "method": "a", "id": {"a": 1}}"#,
        r#"{"jsonrpc": "2.0", "method": "a", "id": [1]}"#,
        r#"{"jsonrpc": "2.0", "method": "a", "id": true}"#,
        r#"{"jsonrpc": "2.0", "method": "a", "params": [1], "id": {}}"#,
    ] {
        assert_eq!(respond(text), Some(invalid(json!(null))), "{text}");
    }
    // no id: a notification
    assert_eq!(respond(r#"{"jsonrpc": "2.0", "method": "a"}"#), None);
}

#[test]
fn the_method_must_be_a_string() {
    for text in [
        r#"{"jsonrpc": "2.0", "id": 1}"#,
        r#"{"jsonrpc": "2.0", "method": 5, "id": 1}"#,
        r#"{"jsonrpc": "2.0", "method": null, "id": 1}"#,
        r#"{"jsonrpc": "2.0", "method": ["a"], "id": 1}"#,
        r#"{"jsonrpc": "2.0", "method": {"a": 1}, "id": 1}"#,
    ] {
        assert_eq!(respond(text), Some(invalid(json!(1))), "{text}");
    }
    // §7: a request with method 1 and params "bar"
    assert_eq!(
        respond(r#"{"jsonrpc": "2.0", "method": 1, "params": "bar"}"#),
        Some(invalid(json!(null)))
    );
}

#[test]
fn every_kind_of_params() {
    // Absent or null: none (the method takes {}); an object: as it is.
    assert_eq!(
        respond(r#"{"jsonrpc": "2.0", "method": "a", "id": 1}"#),
        Some(ran(json!(1), "a", json!(null)))
    );
    assert_eq!(
        respond(r#"{"jsonrpc": "2.0", "method": "a", "params": null, "id": 1}"#),
        Some(ran(json!(1), "a", json!(null)))
    );
    assert_eq!(
        respond(r#"{"jsonrpc": "2.0", "method": "a", "params": {"x": [1]}, "id": 1}"#),
        Some(ran(json!(1), "a", json!({"x": [1]})))
    );
    // An array (by position) or a scalar: −32602 with the text `NOT_OBJECT`.
    for params in ["[]", "[1, 2]", "\"x\"", "7", "true", "false"] {
        let text = format!(r#"{{"jsonrpc": "2.0", "method": "a", "params": {params}, "id": 1}}"#);
        assert_eq!(respond(&text), Some(not_object(json!(1))), "{text}");
    }
}

/// The method is looked up before its params are judged: a method the service does not have is
/// −32601 regardless of its params; `lookup` is not called for an invalid request.
#[test]
fn an_unknown_method_is_not_found_before_its_params_are_judged() {
    let unknown = json!({"jsonrpc": "2.0", "error": {"code": -32601, "message": "Метод «nope» не знайдено", "data": {"kind": "METHOD_NOT_FOUND"}}, "id": 1});
    for params in ["[1]", "\"x\"", "7"] {
        let text =
            format!(r#"{{"jsonrpc": "2.0", "method": "nope", "params": {params}, "id": 1}}"#);
        assert_eq!(respond(&text), Some(unknown.clone()), "{text}");
    }
    assert_eq!(
        respond(r#"{"jsonrpc": "2.0", "method": "nope", "params": [1]}"#),
        None
    );
    let m = Message::parse(r#"{"method": "nope", "id": 1}"#).unwrap();
    let [Item::Invalid(i)] = m.items() else {
        panic!("{m:?}")
    };
    assert_eq!(
        i.answer(|_| panic!("not asked about an invalid request")),
        Some(invalid(json!(1)))
    );
}

#[test]
fn a_notification_with_an_error_is_not_answered() {
    for text in [
        r#"{"jsonrpc": "2.0", "method": "a", "params": [1]}"#,
        r#"{"jsonrpc": "2.0", "method": "a", "params": "x"}"#,
    ] {
        assert_eq!(respond(text), None, "{text}");
    }
    // An error of the service for a notification is not sent either.
    let m = Message::parse(r#"{"jsonrpc": "2.0", "method": "nope"}"#).unwrap();
    let r = m.respond(|item| match item {
        Item::Request(r) => answer(
            r.id().cloned(),
            Err(WireError::method_not_found(r.method())),
        ),
        Item::Invalid(i) => i.answer(lookup),
    });
    assert_eq!(r, None);
}

#[test]
fn the_bytes_of_the_responses_keep_their_order() {
    let ok = success(Id::null(), json!({"b": 1, "a": 2}));
    assert_eq!(
        serde_json::to_string(&ok).unwrap(),
        r#"{"jsonrpc":"2.0","result":{"b":1,"a":2},"id":null}"#
    );
    let bad = failure(Id::null(), &WireError::method_not_found("x"));
    assert_eq!(
        serde_json::to_string(&bad).unwrap(),
        r#"{"jsonrpc":"2.0","error":{"code":-32601,"message":"Метод «x» не знайдено","data":{"kind":"METHOD_NOT_FOUND"}},"id":null}"#
    );
}

#[test]
fn a_request_gives_its_parts_and_its_params_to_change() {
    let m = Message::parse(
        r#"{"jsonrpc": "2.0", "method": "a.b", "params": {"x": 1, "background": true}, "id": "r"}"#,
    )
    .unwrap();
    let [Item::Request(r)] = m.items() else {
        panic!("one request expected: {m:?}")
    };
    assert_eq!(r.method(), "a.b");
    assert_eq!(r.id().map(Id::as_value), Some(&json!("r")));
    let mut r = r.clone();
    r.params_mut().unwrap().remove("background");
    assert_eq!(r.params(), &json!({"x": 1}));
    let (id, method, params) = r.into_parts();
    assert_eq!(id.map(Id::into_value), Some(json!("r")));
    assert_eq!(method, "a.b");
    assert_eq!(params, json!({"x": 1}));
    let mut none = match Message::parse(r#"{"jsonrpc": "2.0", "method": "a", "id": 1}"#)
        .unwrap()
        .items()
    {
        [Item::Request(r)] => r.clone(),
        other => panic!("{other:?}"),
    };
    assert!(none.params_mut().is_none());
}

#[test]
fn an_invalid_element_keeps_its_method_and_error() {
    let m = Message::parse(
        r#"[{"method": "a.b", "id": 1}, {"jsonrpc": "2.0", "method": "c", "params": 1}]"#,
    )
    .unwrap();
    let methods: Vec<Option<&str>> = m.items().iter().map(Item::method).collect();
    assert_eq!(methods, [Some("a.b"), Some("c")]);
    let [Item::Invalid(first), Item::Invalid(second)] = m.items() else {
        panic!("two invalid elements expected: {m:?}")
    };
    assert_eq!(first.answer(lookup), Some(invalid(json!(1))));
    assert_eq!(second.answer(lookup), None, "a notification");
    // Rejecting the whole message answers each element that has an id.
    let busy = WireError::busy("BUSY", "Зайнято", 1000);
    let all = Message::parse(
        r#"[{"jsonrpc": "2.0", "method": "a", "id": 1}, {"jsonrpc": "2.0", "method": "a"}, 5]"#,
    )
    .unwrap()
    .respond_ref(|item| match item {
        Item::Request(r) => r.id().map(|id| failure(id.clone(), &busy)),
        Item::Invalid(i) => i.answer(lookup),
    });
    assert_eq!(
        all,
        Some(json!([
            {"jsonrpc": "2.0", "error": {"code": 1009, "message": "Зайнято", "data": {"kind": "BUSY", "retryAfterMs": 1000}}, "id": 1},
            invalid(json!(null)),
        ]))
    );
}

/// §5: the id of the answer is the id of the request. An integer below −2^63, or of 2^64 and more,
/// is read as an `f64` and cannot be repeated: −32600 with `id: null`, even for a notification (it
/// is not a valid request). Within the bounds, and for a fraction, the value read is repeated.
#[test]
fn an_id_the_server_cannot_repeat_is_refused() {
    for big in [
        "18446744073709551616",
        "-18446744073709551616",
        "123456789012345678901234567890",
        "1e30",
        "-9223372036854775809",
        "-123456789012345678901234567890",
    ] {
        for text in [
            format!(r#"{{"jsonrpc": "2.0", "method": "a", "id": {big}}}"#),
            format!(r#"{{"jsonrpc": "2.0", "method": "nope", "params": [1], "id": {big}}}"#),
        ] {
            assert_eq!(respond(&text), Some(invalid(json!(null))), "{text}");
        }
    }
    for (id, bytes) in [
        ("18446744073709551615", "18446744073709551615"),
        ("-9223372036854775808", "-9223372036854775808"),
        ("-9223372036854775807", "-9223372036854775807"),
        ("1e3", "1000.0"),
        ("-0", "-0.0"),
        ("1.0", "1.0"),
        ("1.5", "1.5"),
        // A fraction past 17 significant digits: approximated, a known remainder.
        ("12345678901234567.5", "1.2345678901234568e+16"),
    ] {
        let text = format!(r#"{{"jsonrpc": "2.0", "method": "a", "id": {id}}}"#);
        let got = respond(&text).unwrap();
        assert_eq!(got["id"].to_string(), bytes, "{text}");
        assert!(got.get("result").is_some(), "{text}");
    }
}

/// A batch over the service's limit gets a single −32600 with the limit, and none of its elements
/// is answered individually; at the limit, every element is kept; the limit does not affect a
/// single request.
#[test]
fn a_batch_past_its_bound_is_one_refusal() {
    let batch = |n: usize| {
        let items: Vec<String> = (0..n)
            .map(|i| format!(r#"{{"jsonrpc": "2.0", "method": "a", "id": {i}}}"#))
            .collect();
        format!("[{}]", items.join(","))
    };
    let at = Message::parse_limited(&batch(3), 3).unwrap();
    assert_eq!(at.items().len(), 3);
    let past = Message::parse_limited(&batch(4), 3).unwrap_err();
    assert_eq!(past, WireError::batch_too_large(3));
    assert_eq!(past.code(), -32600);
    // The elements past the limit are not read: a syntax error there gets the same rejection.
    assert_eq!(
        Message::parse_limited(&format!("{}, {{oops", batch(4).trim_end_matches(']')), 3),
        Err(WireError::batch_too_large(3))
    );
    // A syntax error within the bound, trailing text, an empty batch, a single request.
    assert_eq!(
        Message::parse_limited(r#"[{"jsonrpc": "2.0", "method": "a", "id": 1}, {oops"#, 3),
        Err(WireError::parse_error())
    );
    assert_eq!(
        Message::parse_limited(r#" [1] x"#, 3),
        Err(WireError::parse_error())
    );
    assert_eq!(
        Message::parse_limited(" \n[]", 3),
        Err(WireError::empty_batch())
    );
    assert_eq!(
        Message::parse_limited(r#"{"jsonrpc": "2.0", "method": "a", "id": 1}"#, 0)
            .unwrap()
            .items()
            .len(),
        1
    );
    assert_eq!(
        Message::parse_limited("{oops", 3),
        Err(WireError::parse_error())
    );
    // Within the limit, the same message as `parse`.
    assert_eq!(
        Message::parse_limited(&batch(2), 3),
        Message::parse(&batch(2))
    );
    // Within the limit, nested arrays are still invalid elements.
    let nested = Message::parse_limited("[[1,2,3,4,5]]", 1).unwrap();
    assert!(matches!(nested.items(), [Item::Invalid(_)]));
}
