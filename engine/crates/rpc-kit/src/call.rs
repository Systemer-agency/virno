//! Repeated calls: the `requestId` of a call as a value, the fingerprint of its params and the pure
//! decision on a repeat. The service chooses where to keep answers (a table, a store): it reads the
//! row of the first call, asks [`repeat`] what to do, and stores the answer of a new call as
//! [`kept`] says.
//!
//! * the same `requestId` with the same method and params: the answer of the first call;
//! * the same `requestId` for a different call (another method or other params): 1001 on the field
//!   `requestId` with the code [`REQUEST_ID_REUSED`];
//! * an answer that contains a secret is never kept ([`Keep::Secret`]): its row records only the
//!   call ([`NOT_STORED`]), and the service rejects a repeat with its own message.

use std::fmt;

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::field::FieldError;

/// The `requestId` of a call: a non-empty string of at most [`RequestId::MAX_CHARS`] characters
/// chosen by the caller (a UUID), trimmed. Made only by [`RequestId::parse`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct RequestId(String);

impl RequestId {
    /// The longest `requestId`, in characters.
    pub const MAX_CHARS: usize = 128;

    /// Parses the `requestId` of a call's params (the value of the key, taken out of them). Absent
    /// or `null` gives none; a string that after trimming is not empty and has at most
    /// [`RequestId::MAX_CHARS`] characters gives the trimmed string; anything else is
    /// [`NotARequestId`] (1001 on the field `requestId`).
    pub fn parse(value: Option<Value>) -> Result<Option<RequestId>, NotARequestId> {
        match value {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s))
                if !s.trim().is_empty() && s.trim().chars().count() <= Self::MAX_CHARS =>
            {
                Ok(Some(RequestId(s.trim().to_string())))
            }
            Some(_) => Err(NotARequestId),
        }
    }

    /// The identifier.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RequestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A value of `requestId` that is not one ([`RequestId::parse`]): on the wire, 1001 on the field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotARequestId;

impl From<NotARequestId> for FieldError {
    fn from(_: NotARequestId) -> FieldError {
        FieldError::new(
            "requestId",
            "Ідентифікатор запиту (requestId) — непорожній рядок до 128 символів, наприклад UUID",
        )
    }
}

/// The fingerprint of a call's params: SHA-256 of their canonical JSON (the keys of every object
/// sorted), in lowercase hex. These are the params the method receives, without those of the
/// dispatcher.
#[derive(Debug, Clone, PartialEq, Eq)]
#[repr(transparent)]
pub struct Fingerprint(String);

impl Fingerprint {
    /// The fingerprint of `params`.
    pub fn of(params: &Value) -> Fingerprint {
        let digest = Sha256::digest(canonical(params).as_bytes());
        let mut hex = String::with_capacity(64);
        for b in digest {
            hex.push(char::from(HEX[usize::from(b >> 4)]));
            hex.push(char::from(HEX[usize::from(b & 0x0f)]));
        }
        Fingerprint(hex)
    }

    /// The hex digits.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

const HEX: &[u8; 16] = b"0123456789abcdef";

/// The canonical JSON of a value, with the keys of every object sorted.
fn canonical(v: &Value) -> String {
    fn sorted(v: &Value) -> Value {
        match v {
            Value::Object(m) => {
                let mut keys: Vec<&String> = m.keys().collect();
                keys.sort();
                Value::Object(
                    keys.into_iter()
                        .filter_map(|k| m.get(k).map(|x| (k.clone(), sorted(x))))
                        .collect(),
                )
            }
            Value::Array(a) => Value::Array(a.iter().map(sorted).collect()),
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => v.clone(),
        }
    }
    sorted(v).to_string()
}

/// The code of the 1001 error for a `requestId` that was used for a different call.
pub const REQUEST_ID_REUSED: &str = "REQUEST_ID_REUSED";

/// The pinned error object, as sent by the API, for a `requestId` used for a different call: one
/// line of JSON (`tests/data/request_id_reused.json`) with `<REQUEST_ID>` and `<METHOD>` for the
/// identifier and the method of the first call. The kit's test compares it with the 1001 that
/// [`repeat`] produces; the tests of the program's dispatcher and of the service next to it compare
/// it with their responses. All three share one sample, so none of them can change the error on its
/// own. It is a sample for tests, not part of the engine, and is hidden from its documentation.
#[doc(hidden)]
pub const REQUEST_ID_REUSED_SAMPLE: &str = include_str!("../tests/data/request_id_reused.json");

/// What a service stores for a call with a `requestId` in place of an answer that contains a secret
/// ([`Keep::Secret`]).
pub const NOT_STORED: &str = r#"{"replay":"NOT_STORED"}"#;

/// What the method lets the service keep of its answer for a repeat. `S` is the message the service
/// gives when it rejects a repeat of an answer with a secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep<S> {
    /// The answer: a repeat gets it.
    Answer,
    /// No part of the answer is kept (it holds a secret, a token): the row records only the call,
    /// and a repeat is rejected with `S`.
    Secret(S),
}

/// The kept row of the first call with a `requestId`, as the service reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stored<'a> {
    /// The method of the first call.
    pub method: &'a str,
    /// The fingerprint of its params ([`Fingerprint::as_str`]).
    pub fingerprint: &'a str,
    /// What was kept of its answer ([`kept`]).
    pub answer: &'a str,
}

/// What a call with a `requestId` does ([`repeat`]).
#[derive(Debug, Clone, PartialEq)]
pub enum Repeat<'a, S> {
    /// No call had the `requestId`: the call runs, and the service keeps its answer.
    First,
    /// The same call repeated: the stored answer of the first one (its JSON text).
    Answer(&'a str),
    /// The `requestId` named another call: 1001 on the field `requestId`
    /// ([`REQUEST_ID_REUSED`]).
    Reused(Box<FieldError>),
    /// The same call repeated, but its answer holds a secret: there is nothing to return, and the
    /// service rejects it with the value of its [`Keep::Secret`].
    Secret(S),
}

/// The pure decision on a repeated call. `stored` is the row of the first call with `request` (none
/// if no call had it), `method` and `fingerprint` are those of this call, and `keep` is what the
/// method keeps of its answer. A different method or different params mean a reused `requestId`,
/// regardless of what the method keeps.
pub fn repeat<'a, S>(
    stored: Option<Stored<'a>>,
    request: &RequestId,
    method: &str,
    fingerprint: &Fingerprint,
    keep: Keep<S>,
) -> Repeat<'a, S> {
    let Some(stored) = stored else {
        return Repeat::First;
    };
    if stored.method != method || stored.fingerprint != fingerprint.as_str() {
        let mut e = FieldError::new(
            "requestId",
            format!(
                "Ідентифікатор запиту «{request}» уже використано для іншого виклику («{}» з іншими параметрами): для нового виклику дайте новий requestId",
                stored.method
            ),
        );
        e.code = Some(REQUEST_ID_REUSED.into());
        return Repeat::Reused(Box::new(e));
    }
    // This also covers a row stored before the method stopped keeping its answer: its secret is not
    // returned.
    match keep {
        Keep::Answer => Repeat::Answer(stored.answer),
        Keep::Secret(refusal) => Repeat::Secret(refusal),
    }
}

/// What the service stores for a call with a `requestId`: the answer as JSON, or [`NOT_STORED`] for
/// an answer with a secret.
pub fn kept<S>(answer: &Value, keep: &Keep<S>) -> String {
    match keep {
        Keep::Answer => answer.to_string(),
        Keep::Secret(_) => NOT_STORED.to_string(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic, reason = "tests")]

    use serde_json::json;

    use super::*;

    fn id(s: &str) -> RequestId {
        RequestId::parse(Some(json!(s))).unwrap().unwrap()
    }

    /// The `requestId` of the params: what is one, what is none, what is refused.
    #[test]
    fn a_request_id_is_a_short_string_that_is_not_empty() {
        let cases: &[(Option<Value>, Option<Option<&str>>)] = &[
            (None, Some(None)),
            (Some(Value::Null), Some(None)),
            (Some(json!("r-1")), Some(Some("r-1"))),
            (Some(json!("  r-1 ")), Some(Some("r-1"))),
            (Some(json!("ї".repeat(128))), Some(Some(&"ї".repeat(128)))),
            (Some(json!("ї".repeat(129))), None),
            (Some(json!("")), None),
            (Some(json!("   ")), None),
            (Some(json!(1)), None),
            (Some(json!(true)), None),
            (Some(json!({"id": "r"})), None),
        ];
        for (given, want) in cases {
            let got = RequestId::parse(given.clone());
            match (want, got) {
                (Some(want), Ok(got)) => {
                    assert_eq!(got.as_ref().map(RequestId::as_str), *want, "{given:?}");
                }
                (None, Err(e)) => {
                    let e = FieldError::from(e);
                    assert_eq!(e.field, "requestId");
                    assert_eq!(
                        e.message,
                        "Ідентифікатор запиту (requestId) — непорожній рядок до 128 символів, наприклад UUID"
                    );
                    assert_eq!(e.code, None);
                }
                (want, got) => panic!("{given:?}: want {want:?}, got {got:?}"),
            }
        }
    }

    /// The fingerprint does not depend on the order of the keys and is SHA-256 of the canonical
    /// JSON in lowercase hex (rows stored earlier stay comparable).
    #[test]
    fn the_fingerprint_is_of_the_canonical_params() {
        let a = Fingerprint::of(&json!({"b": 1, "a": {"y": [1, {"d": 2, "c": 3}], "x": null}}));
        let b = Fingerprint::of(&json!({"a": {"x": null, "y": [1, {"c": 3, "d": 2}]}, "b": 1}));
        assert_eq!(a, b);
        assert_ne!(a, Fingerprint::of(&json!({"b": 2})));
        // sha256("{}")
        assert_eq!(
            Fingerprint::of(&json!({})).as_str(),
            "44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a"
        );
        assert_eq!(a.as_str().len(), 64);
    }

    /// The decision on a repeated call, case by case.
    #[test]
    fn a_repeat_gives_the_first_answer_and_refuses_another_call() {
        let rid = id("r-1");
        let mine = Fingerprint::of(&json!({"a": 1}));
        let other = Fingerprint::of(&json!({"a": 2}));
        let row = |method, fingerprint| Stored {
            method,
            fingerprint,
            answer: r#"{"ok":true}"#,
        };
        const SECRET: Keep<&str> = Keep::Secret("Відповідь містить секрет");
        /// (stored row, method of the call, its fingerprint, what the method keeps, the decision)
        type Case<'a> = (
            Option<Stored<'a>>,
            &'a str,
            &'a Fingerprint,
            Keep<&'a str>,
            &'a str,
        );
        let cases: &[Case<'_>] = &[
            (None, "m.save", &mine, Keep::Answer, "first"),
            (None, "m.save", &mine, SECRET, "first"),
            (
                Some(row("m.save", mine.as_str())),
                "m.save",
                &mine,
                Keep::Answer,
                "answer",
            ),
            (
                Some(row("m.save", mine.as_str())),
                "m.save",
                &mine,
                SECRET,
                "secret",
            ),
            (
                Some(row("m.save", other.as_str())),
                "m.save",
                &mine,
                Keep::Answer,
                "reused",
            ),
            (
                Some(row("m.save", other.as_str())),
                "m.save",
                &mine,
                SECRET,
                "reused",
            ),
            (
                Some(row("m.post", mine.as_str())),
                "m.save",
                &mine,
                Keep::Answer,
                "reused",
            ),
        ];
        for (stored, method, fingerprint, keep, want) in cases {
            let got = repeat(*stored, &rid, method, fingerprint, *keep);
            let kind = match &got {
                Repeat::First => "first",
                Repeat::Answer(text) => {
                    assert_eq!(*text, r#"{"ok":true}"#);
                    "answer"
                }
                Repeat::Reused(e) => {
                    assert_eq!(e.field, "requestId");
                    assert_eq!(e.code.as_deref(), Some(REQUEST_ID_REUSED));
                    let first = stored.map(|s| s.method).unwrap_or_default();
                    assert_eq!(
                        e.message,
                        format!(
                            "Ідентифікатор запиту «r-1» уже використано для іншого виклику («{first}» з іншими параметрами): для нового виклику дайте новий requestId"
                        )
                    );
                    "reused"
                }
                Repeat::Secret(refusal) => {
                    assert_eq!(*refusal, "Відповідь містить секрет");
                    "secret"
                }
            };
            assert_eq!(kind, *want, "{stored:?} {method} {keep:?}");
        }
    }

    /// The error for a `requestId` used for a different call, as the API sends it, is the pinned
    /// sample `tests/data/request_id_reused.json` (`<REQUEST_ID>` and `<METHOD>` stand for the
    /// identifier and the method of the first call). The tests of the program's dispatcher and of
    /// the service next to it read the same file, so changing any one of the three sides alone
    /// fails a test.
    #[test]
    fn the_error_of_a_reused_request_id_is_the_pinned_sample() {
        let sample = REQUEST_ID_REUSED_SAMPLE;
        assert!(sample.contains("<REQUEST_ID>") && sample.contains("<METHOD>"));
        let sample = sample
            .trim()
            .replace("<REQUEST_ID>", "r-3")
            .replace("<METHOD>", "m.save");
        let first = Stored {
            method: "m.save",
            fingerprint: "the params of the first call",
            answer: "{}",
        };
        let fingerprint = Fingerprint::of(&json!({}));
        let field = match repeat(
            Some(first),
            &id("r-3"),
            "m.save",
            &fingerprint,
            Keep::<()>::Answer,
        ) {
            Repeat::Reused(field) => *field,
            other @ (Repeat::First | Repeat::Answer(_) | Repeat::Secret(())) => {
                panic!("{other:?}")
            }
        };
        let wire = crate::failure(crate::Id::null(), &crate::WireError::validation(&[field]));
        assert_eq!(wire["error"].to_string(), sample);
    }

    /// An answer with a secret is never kept.
    #[test]
    fn a_secret_is_not_kept() {
        let answer = json!({"token": "s3cr3t"});
        assert_eq!(kept(&answer, &Keep::<()>::Answer), r#"{"token":"s3cr3t"}"#);
        assert_eq!(kept(&answer, &Keep::Secret(())), NOT_STORED);
        assert!(!kept(&answer, &Keep::Secret(())).contains("s3cr3t"));
    }
}
