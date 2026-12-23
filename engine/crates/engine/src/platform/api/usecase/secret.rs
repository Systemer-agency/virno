//! A secret in a method's answer: a value a caller authenticates with, such as a session token or a
//! stored or delegated agent token. The output of a use case holds it as [`Secret`], and it
//! serializes only through this wrapper:
//!
//! * **serialization itself marks the answer.** Every time a [`Secret`] serializes, it increments a
//!   counter on its thread. The server's dispatcher watches the counter around each call
//!   ([`Witness`]) and tells the answer compression that the answer carries a secret (BREACH: such
//!   an answer is never compressed, `server::compress`). There is no list of methods: a method that
//!   returns a [`Secret`] cannot forget to say so, and a value that is not wrapped is not a secret
//!   by definition. The server tests' lock «a string the server accepts as a credential is in no
//!   answer without the mark» catches a value that should have been wrapped;
//! * **the description says it too:** the schema of the field is the schema of the value plus
//!   [`X_SECRET`]` : true`, the only marker `rpc.discover` adds. So the method's description tells
//!   a client and an agent «do not log it, do not keep it», and the compression rule knows about
//!   the method before it runs (a stored answer, a call through a channel);
//! * `Debug` and `Display` print `***`, so formatting never puts a secret into a log.
//!
//! Over the API the answer carries the value as it was: a [`Secret`] serializes exactly as its
//! value.

use crate::platform::api::openrpc::extensions::Ext;
use std::borrow::Cow;
use std::cell::Cell;
use std::fmt;
use std::marker::PhantomData;

use serde::{Serialize, Serializer};

/// The keyword of the schema of a field that is a [`Secret`] (`"x-secret": true`).
pub const X_SECRET: &str = Ext::Secret.key();

thread_local! {
    /// How many [`Secret`]s this thread has serialized: only ever grows (a [`Witness`] compares).
    static SERIALIZED: Cell<u64> = const { Cell::new(0) };
}

/// A value a caller authenticates with, in the output of a use case. It has no `PartialEq` / `Eq`:
/// a secret is compared only in a credential check, which does it in constant time. A test
/// explicitly compares what [`Secret::expose`] returns.
#[derive(Clone)]
pub struct Secret<T>(T);

impl<T> Secret<T> {
    pub const fn new(value: T) -> Secret<T> {
        Secret(value)
    }

    /// The value, for the code that uses it (a test, a client of the server that sends it on).
    pub const fn expose(&self) -> &T {
        &self.0
    }

    /// The value, taken out of the wrapper.
    pub fn into_inner(self) -> T {
        self.0
    }
}

impl<T> From<T> for Secret<T> {
    fn from(value: T) -> Secret<T> {
        Secret(value)
    }
}

impl<T> fmt::Debug for Secret<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(***)")
    }
}

impl<T> fmt::Display for Secret<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}

impl<T: Serialize> Serialize for Secret<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        SERIALIZED.with(|n| n.set(n.get().wrapping_add(1)));
        self.0.serialize(serializer)
    }
}

impl<T: schemars::JsonSchema> schemars::JsonSchema for Secret<T> {
    // The field keeps its value's schema inline, with no separate shared component.
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        format!("Secret_{}", T::schema_name()).into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        let mut schema = T::json_schema(generator);
        schema.insert(X_SECRET.into(), true.into());
        schema
    }
}

/// Whether a [`Secret`] was serialized on this thread since [`Witness::start`]. It is not `Send`:
/// it is read on the thread that did the serializing, which is the call's thread in the dispatcher.
#[derive(Debug)]
#[repr(transparent)]
pub struct Witness {
    at: u64,
    _here: PhantomData<*const ()>,
}

impl Witness {
    pub fn start() -> Witness {
        Witness {
            at: SERIALIZED.with(Cell::get),
            _here: PhantomData,
        }
    }

    /// A [`Secret`] serialized on this thread since the start.
    pub fn saw_secret(&self) -> bool {
        SERIALIZED.with(Cell::get) != self.at
    }
}

/// Whether a result schema (including its definitions) has a field marked [`X_SECRET`].
pub fn schema_has_secret(schema: &serde_json::Value) -> bool {
    match schema {
        serde_json::Value::Object(map) => map.iter().any(|(k, v)| {
            (k == X_SECRET && v == &serde_json::Value::Bool(true)) || schema_has_secret(v)
        }),
        serde_json::Value::Array(items) => items.iter().any(schema_has_secret),
        serde_json::Value::Null
        | serde_json::Value::Bool(_)
        | serde_json::Value::Number(_)
        | serde_json::Value::String(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Serialize, schemars::JsonSchema)]
    struct Issued {
        /// The token.
        token: Secret<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        again: Option<Secret<String>>,
        label: String,
    }

    #[derive(Serialize, schemars::JsonSchema)]
    struct Plain {
        /// The token.
        token: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        again: Option<String>,
        label: String,
    }

    /// The wire is the value as it was, and only the serialization of a secret is seen.
    #[test]
    fn a_secret_serializes_as_its_value_and_is_seen() {
        let issued = Issued {
            token: Secret::new("вигаданий-токен".into()),
            again: None,
            label: "x".into(),
        };
        let plain = Plain {
            token: "вигаданий-токен".into(),
            again: None,
            label: "x".into(),
        };
        let w = Witness::start();
        assert_eq!(
            serde_json::to_value(&plain).unwrap(),
            json!({"token": "вигаданий-токен", "label": "x"})
        );
        assert!(!w.saw_secret());
        assert_eq!(
            serde_json::to_string(&issued).unwrap(),
            serde_json::to_string(&plain).unwrap()
        );
        assert!(w.saw_secret());
        // A witness started later sees only what came after it.
        let later = Witness::start();
        assert!(!later.saw_secret());
        let _ = json!({"inside": Secret::new(1)});
        assert!(later.saw_secret());
        // Another thread has its own count.
        let other = std::thread::spawn(|| {
            let w = Witness::start();
            w.saw_secret()
        });
        assert!(!other.join().unwrap());
    }

    #[test]
    fn a_secret_is_never_printed() {
        let s = Secret::new("вигаданий-токен".to_string());
        assert_eq!(format!("{s:?}"), "Secret(***)");
        assert_eq!(format!("{s}"), "***");
        assert_eq!(s.expose(), "вигаданий-токен");
    }

    /// A secret field's schema is its value's schema plus that one marker.
    #[test]
    fn the_schema_is_that_of_the_value_with_one_sign() {
        let secret = rpc_kit::result_schema_of::<Issued>().unwrap();
        let plain = rpc_kit::result_schema_of::<Plain>().unwrap();
        let mut marked = plain.clone();
        marked["properties"]["token"]["x-secret"] = json!(true);
        marked["properties"]["again"]["x-secret"] = json!(true);
        marked["title"] = json!("Issued");
        assert_eq!(secret, marked, "{secret:#}");
        assert!(schema_has_secret(&secret));
        assert!(!schema_has_secret(&plain));
        assert_eq!(secret["properties"]["token"]["description"], "The token.");
    }
}
