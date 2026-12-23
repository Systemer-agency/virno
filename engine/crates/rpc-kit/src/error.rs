//! API errors: the `error` object of a JSON-RPC 2.0 response (`code`, `message`, `data`), the codes
//! the kit owns and the table of taken numbers.
//!
//! The kit owns the protocol codes of JSON-RPC 2.0 (−32700 … −32603) and six general codes, each
//! with the shape of its `data` (1001, 1004, 1005, 1006, 1007, 1009). A service creates them only
//! through the constructors of [`WireError`], so the shape the client reads is written in one
//! place. A number that the application owns (1002, 1003, 1008, 1010 of the books) is a [`Code`]
//! made by [`Code::application`], which does not compile for a number that the table does not give
//! to the application. [`ToWire`] turns a service error into an API error.

use serde_json::{Map, Value, json};

use crate::field::FieldError;

/// Who a number of an error code belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// The protocol codes of JSON-RPC 2.0 (§5.1 of the specification).
    Protocol,
    /// A general code of the kit, the same for every service; the kit defines its `data`.
    Kit,
    /// A code of the application the kit serves: what it means is the application's.
    Application,
    /// A code the client makes itself and the server never sends (`engine/app/lib/core/rpc/
    /// rpc_exception.dart`: network, timeout, bad response, unconfirmed).
    Client,
}

/// A number from the table of taken codes, with its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Code {
    number: i64,
    owner: Owner,
}

impl Code {
    const fn taken(number: i64, owner: Owner) -> Code {
        Code { number, owner }
    }

    /// The number on the wire.
    pub const fn number(self) -> i64 {
        self.number
    }

    /// Who the number belongs to.
    pub const fn owner(self) -> Owner {
        self.owner
    }

    /// A code of the application: `N` must be in the table with [`Owner::Application`], or the
    /// service does not compile. The check is a constant of each generic instance, so it applies
    /// wherever the code is named; the kit's own numbers and the protocol numbers cannot be
    /// borrowed this way.
    ///
    /// ```
    /// let period_locked = rpc_kit::Code::application::<1002>();
    /// assert_eq!(period_locked.number(), 1002);
    /// ```
    ///
    /// A general code of the kit is not an application code, even outside a `const`:
    ///
    /// ```compile_fail,E0080
    /// let not_found = rpc_kit::Code::application::<1004>();
    /// ```
    ///
    /// A number that nobody has taken is not one either:
    ///
    /// ```compile_fail,E0080
    /// let new = rpc_kit::Code::application::<1011>();
    /// ```
    pub const fn application<const N: i64>() -> Code {
        const { Code::of_application(N) }
    }

    #[expect(
        clippy::panic,
        reason = "evaluated in a constant of `Code::application`: the failure is a compile error of the service, not a panic at run time"
    )]
    const fn of_application(number: i64) -> Code {
        let mut i = 0;
        while i < TAKEN.len() {
            let code = TAKEN[i];
            if code.number == number {
                assert!(
                    matches!(code.owner, Owner::Application),
                    "the code is not the application's: the table of rpc-kit gives it to another owner"
                );
                return code;
            }
            i += 1;
        }
        panic!("the code is not in the table of rpc-kit: take a number there first")
    }
}

// The protocol codes of JSON-RPC 2.0.
const PARSE_ERROR: Code = Code::taken(-32700, Owner::Protocol);
const INVALID_REQUEST: Code = Code::taken(-32600, Owner::Protocol);
const METHOD_NOT_FOUND: Code = Code::taken(-32601, Owner::Protocol);
const INVALID_PARAMS: Code = Code::taken(-32602, Owner::Protocol);
const INTERNAL: Code = Code::taken(-32603, Owner::Protocol);
// The general codes of the kit.
pub(crate) const VALIDATION: Code = Code::taken(1001, Owner::Kit);
pub(crate) const NOT_FOUND: Code = Code::taken(1004, Owner::Kit);
pub(crate) const CONFLICT: Code = Code::taken(1005, Owner::Kit);
pub(crate) const REFUSED: Code = Code::taken(1006, Owner::Kit);
pub(crate) const AUTH: Code = Code::taken(1007, Owner::Kit);
pub(crate) const BUSY: Code = Code::taken(1009, Owner::Kit);

/// All taken numbers with their owners, one owner per number (the client has a single table of
/// codes, `rpc_exception.dart`). A new rejection in a service is 1006 with its own `data.kind`, not
/// a new number; a new number must be added here first.
const TAKEN: &[Code] = &[
    PARSE_ERROR,
    INVALID_REQUEST,
    METHOD_NOT_FOUND,
    INVALID_PARAMS,
    INTERNAL,
    VALIDATION,
    // The period is closed (the books).
    Code::taken(1002, Owner::Application),
    // Not enough of the balance (the books).
    Code::taken(1003, Owner::Application),
    NOT_FOUND,
    CONFLICT,
    REFUSED,
    AUTH,
    // An integrity rule of the books is violated (the books).
    Code::taken(1008, Owner::Application),
    BUSY,
    // A value stored in the database cannot be read: the document (the card) is damaged (the
    // books).
    Code::taken(1010, Owner::Application),
    // The client's own codes: no network, a timeout, a response that is not JSON-RPC, a write left
    // unconfirmed after a timeout.
    Code::taken(-1, Owner::Client),
    Code::taken(-2, Owner::Client),
    Code::taken(-3, Owner::Client),
    Code::taken(-4, Owner::Client),
];

/// The first number taken twice in `table`, `None` when every number is taken once.
const fn first_repeat(table: &[Code]) -> Option<i64> {
    let mut i = 0;
    while i < table.len() {
        let mut j = i + 1;
        while j < table.len() {
            if table[i].number == table[j].number {
                return Some(table[i].number);
            }
            j += 1;
        }
        i += 1;
    }
    None
}

// Two owners of one number do not compile.
const _: () = assert!(
    first_repeat(TAKEN).is_none(),
    "a number of an error code is taken twice in the table of rpc-kit"
);

/// The owner of the number `code`, `None` for a number nobody has taken.
pub fn owner_of(code: i64) -> Option<Owner> {
    TAKEN.iter().find(|c| c.number == code).map(|c| c.owner)
}

/// The text of −32602 for `params` that are not an object: positional params are not taken.
const PARAMS_NOT_OBJECT: &str = "параметри мають бути об'єктом з іменованими полями";

/// The `error` object of a response: a code, the message shown to the user (in Ukrainian) and the
/// `data`. −32700 has no `data`, and −32600 has it only for a batch that is too large
/// ([`WireError::batch_too_large`]).
#[derive(Debug, Clone, PartialEq)]
pub struct WireError {
    code: i64,
    message: String,
    data: Option<Value>,
}

/// A service error that has an API form (`engine::Error`).
pub trait ToWire {
    /// The error as the client gets it.
    fn to_wire(&self) -> WireError;
}

impl ToWire for WireError {
    fn to_wire(&self) -> WireError {
        self.clone()
    }
}

/// A count with its thousands separated (`200 000`), the way people read numbers.
fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// `{kind}`.
fn kind_only(kind: &str) -> Option<Value> {
    Some(json!({ "kind": kind }))
}

impl WireError {
    fn new(code: Code, message: impl Into<String>, data: Option<Value>) -> WireError {
        WireError {
            code: code.number,
            message: message.into(),
            data,
        }
    }

    /// −32700: the body is not JSON.
    pub fn parse_error() -> WireError {
        WireError::new(PARSE_ERROR, "Помилка розбору JSON", None)
    }

    /// −32600: the value is not a request of JSON-RPC 2.0.
    pub fn invalid_request() -> WireError {
        WireError::new(INVALID_REQUEST, "Некоректний запит JSON-RPC", None)
    }

    /// −32600 with the transport's own explanation and no `data`, for a request rejected before it
    /// reaches the envelope (the content type of the body is not JSON, the body is too big, or it
    /// comes from another origin).
    pub fn refused_request(message: impl Into<String>) -> WireError {
        WireError::new(INVALID_REQUEST, message, None)
    }

    /// −32600 for a batch of more than `max_items` elements, with
    /// `data = {kind: "BATCH_TOO_LARGE", maxItems}`; nothing in the batch runs.
    pub fn batch_too_large(max_items: usize) -> WireError {
        WireError::new(
            INVALID_REQUEST,
            format!(
                "Пакет завеликий: щонайбільше {} запитів в одному повідомленні",
                grouped(max_items)
            ),
            Some(json!({ "kind": "BATCH_TOO_LARGE", "maxItems": max_items })),
        )
    }

    /// −32600: a batch without requests.
    pub fn empty_batch() -> WireError {
        WireError::new(INVALID_REQUEST, "Порожній пакет запитів", None)
    }

    /// −32601 of an unknown method, `data.kind = METHOD_NOT_FOUND`.
    pub fn method_not_found(method: &str) -> WireError {
        WireError::new(
            METHOD_NOT_FOUND,
            format!("Метод «{method}» не знайдено"),
            kind_only("METHOD_NOT_FOUND"),
        )
    }

    /// −32601 for a method that this mode of the service does not offer, with the service's own
    /// explanation. The method does not exist in this mode, so `data.kind = METHOD_NOT_FOUND`, as
    /// for an unknown method.
    pub fn method_unavailable(message: impl Into<String>) -> WireError {
        WireError::new(METHOD_NOT_FOUND, message, kind_only("METHOD_NOT_FOUND"))
    }

    /// −32602 «Некоректні параметри: …», `data.kind = INVALID_PARAMS`.
    pub fn invalid_params(detail: &str) -> WireError {
        WireError::new(
            INVALID_PARAMS,
            format!("Некоректні параметри: {detail}"),
            kind_only("INVALID_PARAMS"),
        )
    }

    /// −32602 for `params` that are not an object (an array or a scalar), the same at every level.
    pub fn params_not_object() -> WireError {
        WireError::invalid_params(PARAMS_NOT_OBJECT)
    }

    /// −32603 «Внутрішня помилка: …», `data.kind = INTERNAL`.
    pub fn internal(detail: &str) -> WireError {
        WireError::new(
            INTERNAL,
            format!("Внутрішня помилка: {detail}"),
            kind_only("INTERNAL"),
        )
    }

    /// 1001: the input failed its checks, all fields at once.
    /// `data = {kind: "VALIDATION", messages}` holds the details of each
    /// ([`FieldError::details_json`]); `message` joins the messages with «; » («Помилка валідації»
    /// if there are none).
    pub fn validation(messages: &[FieldError]) -> WireError {
        let message = match messages {
            [] => "Помилка валідації".to_string(),
            [one] => one.message.clone(),
            many => many
                .iter()
                .map(|m| m.message.as_str())
                .collect::<Vec<_>>()
                .join("; "),
        };
        let details: Vec<Value> = messages.iter().map(FieldError::details_json).collect();
        WireError::new(
            VALIDATION,
            message,
            Some(json!({ "kind": "VALIDATION", "messages": details })),
        )
    }

    /// 1004: `data = {kind: "NOT_FOUND", entity, id}`.
    pub fn not_found(entity: &str, id: &str, message: impl Into<String>) -> WireError {
        WireError::new(
            NOT_FOUND,
            message,
            Some(json!({ "kind": "NOT_FOUND", "entity": entity, "id": id })),
        )
    }

    /// 1005: a version conflict, with the service's `data` (who changed the object and when, with
    /// its own `kind`), or `{kind: "CONFLICT"}` if there is none.
    pub fn conflict(message: impl Into<String>, data: Option<Value>) -> WireError {
        WireError::new(CONFLICT, message, data.or_else(|| kind_only("CONFLICT")))
    }

    /// 1006: a business rule, with `data = {kind: "BUSINESS"}`.
    pub fn business(message: impl Into<String>) -> WireError {
        WireError::new(REFUSED, message, kind_only("BUSINESS"))
    }

    /// 1006 with the service's data: an object with its own `kind` (`OTHER_SESSIONS`).
    pub fn refused(message: impl Into<String>, data: Value) -> WireError {
        WireError::new(REFUSED, message, Some(data))
    }

    /// 1007: no login, an ended session, or a call that is not allowed. `data = {…extra, kind}`:
    /// the `extra` object of the kind (`reason`, `by`, `method`) with `kind` added, or just
    /// `{kind}` without one.
    pub fn auth(kind: &str, message: impl Into<String>, extra: Option<&Value>) -> WireError {
        let data = match extra {
            Some(Value::Object(extra)) => {
                let mut m: Map<String, Value> = extra.clone();
                m.insert("kind".into(), json!(kind));
                Value::Object(m)
            }
            Some(
                Value::Null
                | Value::Bool(_)
                | Value::Number(_)
                | Value::String(_)
                | Value::Array(_),
            )
            | None => json!({ "kind": kind }),
        };
        WireError::new(AUTH, message, Some(data))
    }

    /// 1009: the call did nothing and is to be repeated after `retry_after_ms`, with
    /// `data = {kind, retryAfterMs}` (`BUSY`, `UPGRADING`).
    pub fn busy(kind: &str, message: impl Into<String>, retry_after_ms: u64) -> WireError {
        WireError::new(
            BUSY,
            message,
            Some(json!({ "kind": kind, "retryAfterMs": retry_after_ms })),
        )
    }

    /// 1009 without a retry time: something the call needs is not set up (a service without the key
    /// of its model), nothing was changed, and retrying alone will not help. `data = {kind}` has no
    /// `retryAfterMs`, so a client does not retry on its own.
    pub fn unavailable(kind: &str, message: impl Into<String>) -> WireError {
        WireError::new(BUSY, message, kind_only(kind))
    }

    /// A code of the application ([`Code::application`]) with its message: `data = {kind,
    /// …extra}`, the kind first.
    pub fn application(
        code: Code,
        kind: &str,
        message: impl Into<String>,
        extra: Map<String, Value>,
    ) -> WireError {
        let mut data = Map::new();
        data.insert("kind".into(), json!(kind));
        data.extend(extra);
        WireError::new(code, message, Some(Value::Object(data)))
    }

    /// The code on the wire.
    pub fn code(&self) -> i64 {
        self.code
    }

    /// The user-facing message.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// `data`, `None` for the protocol errors without it.
    pub fn data(&self) -> Option<&Value> {
        self.data.as_ref()
    }

    /// The `error` object of a response: `{code, message, data?}`.
    pub(crate) fn to_json(&self) -> Value {
        match &self.data {
            Some(data) => json!({ "code": self.code, "message": self.message, "data": data }),
            None => json!({ "code": self.code, "message": self.message }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// One owner per number. The table is checked when the crate compiles, and the same check
    /// rejects a table with a duplicate.
    #[test]
    fn a_number_has_one_owner() {
        assert_eq!(first_repeat(TAKEN), None);
        let repeated = [
            Code::taken(1001, Owner::Kit),
            Code::taken(1002, Owner::Application),
            Code::taken(1001, Owner::Application),
        ];
        assert_eq!(first_repeat(&repeated), Some(1001));
    }

    #[test]
    fn the_table_names_the_owners_of_the_plan() {
        for n in [-32700, -32600, -32601, -32602, -32603] {
            assert_eq!(owner_of(n), Some(Owner::Protocol), "{n}");
        }
        for n in [1001, 1004, 1005, 1006, 1007, 1009] {
            assert_eq!(owner_of(n), Some(Owner::Kit), "{n}");
        }
        for n in [1002, 1003, 1008, 1010] {
            assert_eq!(owner_of(n), Some(Owner::Application), "{n}");
        }
        for n in [-1, -2, -3, -4] {
            assert_eq!(owner_of(n), Some(Owner::Client), "{n}");
        }
        assert_eq!(owner_of(1011), None);
        assert_eq!(owner_of(-32000), None);
        let period_locked = Code::application::<1002>();
        assert_eq!(period_locked.number(), 1002);
        assert_eq!(period_locked.owner(), Owner::Application);
    }

    /// The protocol errors: −32700 and −32600 without `data`, the other three
    /// with `data.kind`.
    #[test]
    fn protocol_errors_on_the_wire() {
        assert_eq!(
            WireError::parse_error().to_json(),
            json!({"code": -32700, "message": "Помилка розбору JSON"})
        );
        assert_eq!(
            WireError::invalid_request().to_json(),
            json!({"code": -32600, "message": "Некоректний запит JSON-RPC"})
        );
        assert_eq!(
            WireError::empty_batch().to_json(),
            json!({"code": -32600, "message": "Порожній пакет запитів"})
        );
        assert_eq!(
            WireError::method_not_found("x.y").to_json(),
            json!({"code": -32601, "message": "Метод «x.y» не знайдено", "data": {"kind": "METHOD_NOT_FOUND"}})
        );
        assert_eq!(
            WireError::params_not_object().to_json(),
            json!({"code": -32602, "message": "Некоректні параметри: параметри мають бути об'єктом з іменованими полями", "data": {"kind": "INVALID_PARAMS"}})
        );
        assert_eq!(
            WireError::internal("x").to_json(),
            json!({"code": -32603, "message": "Внутрішня помилка: x", "data": {"kind": "INTERNAL"}})
        );
        assert_eq!(
            WireError::refused_request("Запит має бути JSON").to_json(),
            json!({"code": -32600, "message": "Запит має бути JSON"})
        );
        assert_eq!(
            WireError::batch_too_large(1000).to_json(),
            json!({"code": -32600, "message": "Пакет завеликий: щонайбільше 1 000 запитів в одному повідомленні", "data": {"kind": "BATCH_TOO_LARGE", "maxItems": 1000}})
        );
        assert_eq!(grouped(7), "7");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(200_000), "200 000");
        assert_eq!(grouped(1_234_567), "1 234 567");
        assert_eq!(
            WireError::method_unavailable("недоступний").to_json(),
            json!({"code": -32601, "message": "недоступний", "data": {"kind": "METHOD_NOT_FOUND"}})
        );
    }

    /// The general codes with the shape of their `data`.
    #[test]
    fn general_errors_on_the_wire() {
        let v = WireError::validation(&[FieldError::new("a", "Перше")]);
        assert_eq!(
            v.to_json(),
            json!({"code": 1001, "message": "Перше", "data": {"kind": "VALIDATION", "messages": [
                {"field": "a", "message": "Перше", "code": "BUSINESS_RULE", "rule": null, "params": null, "pointer": "/a"}
            ]}})
        );
        let two = WireError::validation(&[
            FieldError::new("a", "Перше"),
            FieldError::new("b[1].c", "Друге").with_code("REQUIRED"),
        ]);
        assert_eq!(two.message(), "Перше; Друге");
        assert_eq!(two.data().unwrap()["messages"][1]["pointer"], "/b/1/c");
        assert_eq!(two.data().unwrap()["messages"][1]["code"], "REQUIRED");
        assert_eq!(WireError::validation(&[]).message(), "Помилка валідації");
        assert_eq!(
            WireError::not_found("document", "7", "Немає").data(),
            Some(&json!({"kind": "NOT_FOUND", "entity": "document", "id": "7"}))
        );
        assert_eq!(
            WireError::conflict("x", None).data(),
            Some(&json!({"kind": "CONFLICT"}))
        );
        let own = json!({"kind": "CONFLICT", "entity": "request", "id": "r"});
        assert_eq!(
            WireError::conflict("x", Some(own.clone())).data(),
            Some(&own)
        );
        assert_eq!(WireError::business("x").code(), 1006);
        assert_eq!(
            WireError::business("x").data(),
            Some(&json!({"kind": "BUSINESS"}))
        );
        let sessions = json!({"kind": "OTHER_SESSIONS", "sessions": []});
        assert_eq!(
            WireError::refused("x", sessions.clone()).data(),
            Some(&sessions)
        );
        assert_eq!(
            WireError::busy("BUSY", "x", 1000).data(),
            Some(&json!({"kind": "BUSY", "retryAfterMs": 1000}))
        );
        assert_eq!(WireError::busy("BUSY", "x", 1000).code(), 1009);
    }

    /// 1009 «unavailable» is the code of «busy» without a retry time: the client has no time to
    /// retry by (a service that is not set up).
    #[test]
    fn unavailable_is_1009_without_a_time_to_repeat() {
        let e = WireError::unavailable("MODEL_NOT_CONFIGURED", "x");
        assert_eq!(e.code(), 1009);
        assert_eq!(e.message(), "x");
        assert_eq!(e.data(), Some(&json!({"kind": "MODEL_NOT_CONFIGURED"})));
    }

    /// 1007 keeps the key order of its extra data and puts `kind` after those keys.
    #[test]
    fn auth_data_takes_the_extra_keys_first() {
        let extra = json!({"method": "server.network.set", "reason": "LOCAL_ONLY"});
        let e = WireError::auth("FORBIDDEN", "x", Some(&extra));
        assert_eq!(e.code(), 1007);
        assert_eq!(
            serde_json::to_string(&e.to_json()).ok(),
            Some(
                r#"{"code":1007,"message":"x","data":{"method":"server.network.set","reason":"LOCAL_ONLY","kind":"FORBIDDEN"}}"#
                    .to_string()
            )
        );
        assert_eq!(
            WireError::auth("NOT_LOGGED_IN", "x", None).data(),
            Some(&json!({"kind": "NOT_LOGGED_IN"}))
        );
        assert_eq!(
            WireError::auth("NOT_LOGGED_IN", "x", Some(&json!("not an object"))).data(),
            Some(&json!({"kind": "NOT_LOGGED_IN"}))
        );
    }

    #[test]
    fn a_code_of_the_application_carries_its_data() {
        let mut extra = Map::new();
        extra.insert("violations".into(), json!([]));
        let e = WireError::application(Code::application::<1008>(), "INTEGRITY", "x", extra);
        assert_eq!(
            serde_json::to_string(&e.to_json()).ok().as_deref(),
            Some(r#"{"code":1008,"message":"x","data":{"kind":"INTEGRITY","violations":[]}}"#)
        );
    }
}
