//! The envelope of JSON-RPC 2.0 (https://www.jsonrpc.org/specification): a message is one request
//! or a batch; each element is either a request that the service runs or an invalid one that the
//! envelope answers itself.
//!
//! What the envelope decides, the same at every level of every service:
//! - a body that is not JSON: −32700 with `id: null`; an empty batch: a single −32600, not an
//!   array;
//! - an element that is not an object, an `id` that is not a string, a number or `null`, a
//!   `jsonrpc` other than `"2.0"`, or a `method` that is not a string: −32600 with the `id` of the
//!   request if it can be read, else `null`; such an element is answered even without an `id` (it
//!   is not a notification);
//! - `params` absent or `null`: none (the method takes them as `{}`). An array or a scalar: −32602
//!   «Некоректні параметри: параметри мають бути об'єктом з іменованими полями», because only
//!   by-name params are accepted. The method is looked up first, though: a method the service does
//!   not have is −32601 regardless of its params ([`Invalid::answer`]);
//! - an `id` that is an integer the server cannot repeat exactly (below −2^63, or 2^64 and more):
//!   −32600 with `id: null`. Without the text of the number (serde_json keeps it as an `f64`) the
//!   server cannot repeat it, and an approximate `id` is a different value. A fraction, and an
//!   integer within the bounds, are repeated as the `f64` they were read as (the value is the same;
//!   a fraction is a SHOULD NOT of §4 anyway). A fraction of more than 17 significant digits is
//!   approximated too and cannot be detected without its text, which is a known gap;
//! - a batch of more elements than the service allows ([`Message::parse_limited`]): a single −32600
//!   with the limit in `data`, not an array, and nothing in it runs; the elements past the limit
//!   are not read into values;
//! - a request without `id` is a notification: nothing is answered, not even its error; a batch of
//!   only notifications gets no answer at all.
//!
//! The envelope runs nothing: the service takes each [`Request`] and answers it with [`answer`].

use std::cell::Cell;
use std::fmt;

use serde::de::{self, DeserializeSeed, SeqAccess, Visitor};
use serde_json::{Map, Value, json};

use crate::error::WireError;

/// 2^64: serde_json keeps an integer exactly below it (`u64`); this and more is an `f64`.
const EXACT_ID_ABOVE: f64 = 18_446_744_073_709_551_616.0;
/// −2^63: from this value up, serde_json keeps an integer exactly (`i64`). An integer read as an
/// `f64` that is at or below it came from the text of a number below `i64::MIN` (−2^63 − 1 rounds
/// to −2^63).
const EXACT_ID_BELOW: f64 = -9_223_372_036_854_775_808.0;

/// Whether the server can repeat a numeric `id`: an integer serde_json kept exactly (`i64`, `u64`),
/// or a number read as an `f64` that is a fraction or an integer strictly between −2^63 and 2^64
/// (the same value, possibly written differently: `1e3` → `1000.0`).
fn repeatable(n: &serde_json::Number) -> bool {
    if n.is_i64() || n.is_u64() {
        return true;
    }
    n.as_f64()
        .is_none_or(|f| f.trunc() != f || (f > EXACT_ID_BELOW && f < EXACT_ID_ABOVE))
}

/// The `id` of a request: a string, a number or `null`.
#[derive(Debug, Clone, PartialEq)]
pub struct Id(Value);

impl Id {
    /// `id: null`, for the answer to a request whose `id` cannot be read.
    pub fn null() -> Id {
        Id(Value::Null)
    }

    /// The `id` as JSON.
    pub fn as_value(&self) -> &Value {
        &self.0
    }

    /// The `id` as JSON.
    pub fn into_value(self) -> Value {
        self.0
    }
}

/// A well-formed request: `id` (`None` for a notification), `method` and `params`, which is `null`
/// or an object.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    id: Option<Id>,
    method: String,
    params: Value,
}

impl Request {
    /// The `id`, `None` for a notification.
    pub fn id(&self) -> Option<&Id> {
        self.id.as_ref()
    }

    /// The method name.
    pub fn method(&self) -> &str {
        &self.method
    }

    /// `params`: `null` when the request has none, else an object.
    pub fn params(&self) -> &Value {
        &self.params
    }

    /// The `params` object, from which the service removes its own keys (`requestId`,
    /// `background`); `None` if the request has none.
    pub fn params_mut(&mut self) -> Option<&mut Map<String, Value>> {
        match &mut self.params {
            Value::Object(map) => Some(map),
            Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::String(_)
            | Value::Array(_) => None,
        }
    }

    /// `(id, method, params)`.
    pub fn into_parts(self) -> (Option<Id>, String, Value) {
        (self.id, self.method, self.params)
    }
}

/// An element the envelope refused, with its answer ([`Invalid::answer`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Invalid {
    /// The `id` of the answer; `None` for a notification, which gets no answer.
    id: Option<Id>,
    error: WireError,
    method: Option<String>,
    /// The request is well formed but its `params` are not an object: the method is looked up
    /// before the params are judged.
    params: bool,
}

impl Invalid {
    /// The answer to the element (`None` for a notification). `lookup` is the service's method
    /// search: it returns `Err` with a rejection if the service does not have the method (−32601,
    /// or the service's own answer for a method that this mode lacks). The method is looked up
    /// first, so a request whose `params` are not an object gets that rejection, and −32602
    /// otherwise. `lookup` is not called for an invalid request (−32600).
    pub fn answer(&self, lookup: impl FnOnce(&str) -> Result<(), WireError>) -> Option<Value> {
        let id = self.id.clone()?;
        // For a request whose params are not an object, the rejection of its method comes first.
        if let Some(method) = self.method.as_deref().filter(|_| self.params)
            && let Err(refusal) = lookup(method)
        {
            return Some(failure(id, &refusal));
        }
        Some(failure(id, &self.error))
    }

    /// The method name, when the element had a string `method`.
    pub fn method(&self) -> Option<&str> {
        self.method.as_deref()
    }
}

/// One element of a message.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// A request to run.
    Request(Request),
    /// An element the envelope refused (answered by [`Invalid::answer`]).
    Invalid(Invalid),
}

impl Item {
    fn of(value: Value) -> Item {
        let Value::Object(mut obj) = value else {
            return Item::invalid(Some(Id::null()), WireError::invalid_request(), None);
        };
        let id = match obj.remove("id") {
            None => None,
            Some(Value::Number(n)) if !repeatable(&n) => {
                return Item::invalid(Some(Id::null()), WireError::invalid_request(), None);
            }
            Some(id @ (Value::Null | Value::Number(_) | Value::String(_))) => Some(Id(id)),
            Some(Value::Bool(_) | Value::Array(_) | Value::Object(_)) => {
                return Item::invalid(Some(Id::null()), WireError::invalid_request(), None);
            }
        };
        let method = match obj.remove("method") {
            Some(Value::String(m)) => Some(m),
            Some(
                Value::Null
                | Value::Bool(_)
                | Value::Number(_)
                | Value::Array(_)
                | Value::Object(_),
            )
            | None => None,
        };
        let version = obj.get("jsonrpc").and_then(Value::as_str) == Some("2.0");
        let method = match method {
            Some(m) if version => m,
            other @ (Some(_) | None) => {
                // Not a notification: an invalid request is answered.
                let id = id.unwrap_or_else(Id::null);
                return Item::invalid(Some(id), WireError::invalid_request(), other);
            }
        };
        let params = match obj.remove("params") {
            None => Value::Null,
            Some(p @ (Value::Null | Value::Object(_))) => p,
            Some(Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_)) => {
                return Item::Invalid(Invalid {
                    id,
                    error: WireError::params_not_object(),
                    method: Some(method),
                    params: true,
                });
            }
        };
        Item::Request(Request { id, method, params })
    }

    /// An invalid request (−32600).
    fn invalid(id: Option<Id>, error: WireError, method: Option<String>) -> Item {
        Item::Invalid(Invalid {
            id,
            error,
            method,
            params: false,
        })
    }

    /// The method name of the element, if it has one.
    pub fn method(&self) -> Option<&str> {
        match self {
            Item::Request(r) => Some(r.method()),
            Item::Invalid(i) => i.method(),
        }
    }
}

/// A message: one element or a non-empty batch of them.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    items: Vec<Item>,
    batch: bool,
}

impl Message {
    /// The message of a body: −32700 when it is not JSON, −32600 for an empty batch.
    pub fn parse(text: &str) -> Result<Message, WireError> {
        let value = serde_json::from_str::<Value>(text).map_err(|_| WireError::parse_error())?;
        Message::from_value(value)
    }

    /// [`Message::parse`] for a service that accepts at most `max_items` elements in a batch. A
    /// longer batch gets a single −32600 ([`WireError::batch_too_large`]), and the elements past
    /// the limit are not read into values: the body is read once, element by element, and reading
    /// stops at the first element past the limit. A body with a syntax error after that element
    /// gets the same −32600.
    pub fn parse_limited(text: &str, max_items: usize) -> Result<Message, WireError> {
        let json_space = [' ', '\t', '\n', '\r'];
        if !text.trim_start_matches(json_space).starts_with('[') {
            return Message::parse(text);
        }
        let too_many = Cell::new(false);
        let mut de = serde_json::Deserializer::from_str(text);
        let items = Bounded {
            max: max_items,
            too_many: &too_many,
        }
        .deserialize(&mut de);
        match items {
            Ok(items) => {
                de.end().map_err(|_| WireError::parse_error())?;
                Message::from_value(Value::Array(items))
            }
            Err(_) if too_many.get() => Err(WireError::batch_too_large(max_items)),
            Err(_) => Err(WireError::parse_error()),
        }
    }

    /// Builds the message from a parsed body; an empty batch is −32600.
    pub fn from_value(value: Value) -> Result<Message, WireError> {
        match value {
            Value::Array(items) if items.is_empty() => Err(WireError::empty_batch()),
            Value::Array(items) => Ok(Message {
                items: items.into_iter().map(Item::of).collect(),
                batch: true,
            }),
            one @ (Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::String(_)
            | Value::Object(_)) => Ok(Message {
                items: vec![Item::of(one)],
                batch: false,
            }),
        }
    }

    /// Whether the message is a batch (its answer is an array).
    pub fn is_batch(&self) -> bool {
        self.batch
    }

    /// The elements in the order of the message.
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// The response of the message: `answer` of each element in order; a batch is an array of
    /// the answers, `None` when there is none.
    pub fn respond(self, answer: impl FnMut(Item) -> Option<Value>) -> Option<Value> {
        let batch = self.batch;
        assemble(batch, self.items.into_iter().filter_map(answer))
    }

    /// [`Message::respond`] that borrows the message instead of consuming it (used to reject the
    /// whole message).
    pub fn respond_ref(&self, answer: impl FnMut(&Item) -> Option<Value>) -> Option<Value> {
        assemble(self.batch, self.items.iter().filter_map(answer))
    }
}

/// The elements of a batch, at most `max`: one more sets `too_many` and stops the reading.
struct Bounded<'a> {
    max: usize,
    too_many: &'a Cell<bool>,
}

impl<'de> DeserializeSeed<'de> for Bounded<'_> {
    type Value = Vec<Value>;

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<Vec<Value>, D::Error> {
        d.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for Bounded<'_> {
    type Value = Vec<Value>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a batch of JSON-RPC requests")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<Value>, A::Error> {
        let mut items = Vec::new();
        while let Some(item) = seq.next_element::<Value>()? {
            if items.len() == self.max {
                self.too_many.set(true);
                return Err(de::Error::custom("the batch is longer than its bound"));
            }
            items.push(item);
        }
        Ok(items)
    }
}

fn assemble(batch: bool, mut answers: impl Iterator<Item = Value>) -> Option<Value> {
    if batch {
        let all: Vec<Value> = answers.collect();
        (!all.is_empty()).then_some(Value::Array(all))
    } else {
        answers.next()
    }
}

/// The response to a successful request.
pub fn success(id: Id, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "result": result, "id": id.0})
}

/// The response to a failed request.
pub fn failure(id: Id, error: &WireError) -> Value {
    json!({"jsonrpc": "2.0", "error": error.to_json(), "id": id.0})
}

/// The response to a request, built from its outcome; `None` for a notification.
pub fn answer(id: Option<Id>, outcome: Result<Value, WireError>) -> Option<Value> {
    let id = id?;
    Some(match outcome {
        Ok(result) => success(id, result),
        Err(e) => failure(id, &e),
    })
}

#[cfg(test)]
mod tests;
