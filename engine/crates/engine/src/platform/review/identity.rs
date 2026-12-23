//! The identity of a remark and of a deadline: `rk_` / `dl_` and 26 base32 characters of the
//! SHA-256 of the canonical JSON of what makes the remark the same one, `[org, check, code, key]`,
//! never its text. The adapter builds the key from the table of keys. [`canonical_json`] is the
//! core's only canonical JSON form (for the hash of the API description and the fingerprint of a
//! stored response's params): the workspace builds `serde_json` with `preserve_order`, so
//! `Value::to_string` alone keeps the insertion order.

use std::collections::BTreeMap;

use kernel::{Decimal, Id};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// Canonical JSON: the keys of every object sorted, no whitespace.
pub fn canonical_json(v: &Value) -> String {
    fn sorted(v: &Value) -> Value {
        match v {
            Value::Object(m) => {
                let ordered: BTreeMap<&String, Value> =
                    m.iter().map(|(k, v)| (k, sorted(v))).collect();
                Value::Object(ordered.into_iter().map(|(k, v)| (k.clone(), v)).collect())
            }
            Value::Array(a) => Value::Array(a.iter().map(sorted).collect()),
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => v.clone(),
        }
    }
    // `Display` of a value is its compact JSON and does not fail
    sorted(v).to_string()
}

/// The canonical text of an amount in a key or an essence, without trailing zeros (`12000.5`,
/// `12000`); a module uses it to put an amount into a key or into the facts of an essence.
pub fn amount_text(d: Decimal) -> String {
    d.normalize().to_string()
}

/// The RFC 4648 alphabet of base32, lowercase.
const ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

/// The number of characters in an identity after its prefix.
const LEN: usize = 26;

/// `prefix` + 26 base32 characters of the SHA-256 of the canonical JSON of `parts`.
pub(crate) fn id_of(prefix: &str, parts: &Value) -> String {
    let digest = Sha256::digest(canonical_json(parts).as_bytes());
    let bits: Vec<bool> = digest
        .iter()
        .flat_map(|b| (0..8).rev().map(move |i| (b >> i) & 1 == 1))
        .collect();
    let mut out = String::with_capacity(prefix.len() + LEN);
    out.push_str(prefix);
    for chunk in bits.chunks(5).take(LEN) {
        let index = chunk.iter().fold(0usize, |n, b| n * 2 + usize::from(*b));
        if let Some(c) = ALPHABET.get(index) {
            out.push(char::from(*c));
        }
    }
    out
}

/// The organization of an identity: a remark about the whole database has the zero `Id` (as in
/// `led_core_integrity_findings`).
fn org_text(org: Option<Id>) -> String {
    match org {
        Some(o) => o.to_string(),
        None => Id::from_u128(0).to_string(),
    }
}

/// Whether `s` is an identity with `prefix`: the prefix and 26 characters of the alphabet.
pub(crate) fn is_id(s: &str, prefix: &str) -> bool {
    s.strip_prefix(prefix)
        .is_some_and(|rest| rest.len() == LEN && rest.bytes().all(|b| ALPHABET.contains(&b)))
}

/// The identity of a remark: `[org, check, code, key]`; for a remark about the whole database, the
/// organization is the zero `Id` (as in `led_core_integrity_findings`).
pub(crate) fn remark_id(org: Option<Id>, check: &str, code: &str, key: &Value) -> String {
    id_of(
        super::RemarkId::PREFIX,
        &json!([org_text(org), check, code, key]),
    )
}

/// The identity of a deadline: `[org, source, code, key, period]`.
pub(crate) fn deadline_id(
    org: Option<Id>,
    source: &str,
    code: &str,
    key: &Value,
    period: Option<&str>,
) -> String {
    id_of(
        super::DeadlineId::PREFIX,
        &json!([org_text(org), source, code, key, period]),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_canonical_json_sorts_the_keys_and_has_no_whitespace() {
        let v = json!({"b": 1, "a": {"d": [1, {"z": 0, "y": null}], "c": "x"}});
        assert_eq!(
            canonical_json(&v),
            r#"{"a":{"c":"x","d":[1,{"y":null,"z":0}]},"b":1}"#
        );
    }

    #[test]
    fn an_identity_is_the_prefix_and_26_characters_and_depends_on_the_parts_only() {
        let a = remark_id(
            None,
            "engine.rules",
            "x.y",
            &json!({"document": "1", "key": null}),
        );
        let b = remark_id(
            None,
            "engine.rules",
            "x.y",
            &json!({"key": null, "document": "1"}),
        );
        assert_eq!(a, b, "the order of the keys does not change the identity");
        assert!(is_id(&a, "rk_"), "{a}");
        assert_eq!(a.len(), 29);
        let c = remark_id(
            None,
            "engine.rules",
            "x.y",
            &json!({"document": "2", "key": null}),
        );
        assert_ne!(a, c);
        assert!(!is_id(&a, "dl_"));
        assert!(!is_id("rk_short", "rk_"));
    }

    #[test]
    fn an_amount_of_a_key_has_no_trailing_zeros() {
        assert_eq!(amount_text(Decimal::new(1_200_000, 2)), "12000");
        assert_eq!(amount_text(Decimal::new(1_200_050, 2)), "12000.5");
    }
}
