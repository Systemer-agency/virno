//! A built artifact: its bytes, their `etag` and the compressed forms for the transport
//! ([`Baked`]). Only the artifact cache bakes one ([`Baked::bake`] is private to the module), so
//! the response of an artifact is always the cached one.

use std::fmt;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::cache::Weighed;
use crate::error::Result;

/// The tag of an artifact's bytes: `e1:` followed by the first 16 bytes of their SHA-256 in hex.
/// Equal bytes have equal tags, and `ifNoneMatch` names this tag.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct Etag(String);

impl Etag {
    /// The tag of `bytes`.
    pub fn of(bytes: &[u8]) -> Etag {
        let digest = Sha256::digest(bytes);
        Etag(format!(
            "e1:{}",
            hex::encode(digest.iter().take(16).copied().collect::<Vec<u8>>())
        ))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Etag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One compressed form of an artifact made by the transport ([`Encoder`]): the bytes and what the
/// transport needs to finish the response around them (for gzip, the CRC-32 and the length of the
/// input it compressed).
#[derive(Debug, Clone, Default)]
pub struct Encoded {
    pub bytes: Vec<u8>,
    pub crc32: u32,
    pub input_len: u64,
}

/// The compressed forms of an artifact, made once when it is baked.
#[derive(Debug, Clone, Default)]
pub struct Encodings {
    pub gzip: Option<Encoded>,
    pub br: Option<Encoded>,
}

impl Encodings {
    /// The size in bytes of the forms made so far.
    fn bytes(&self) -> usize {
        self.gzip
            .iter()
            .chain(self.br.iter())
            .map(|e| e.bytes.len())
            .sum()
    }
}

/// The function that compresses a baked artifact for the transport. The server installs one
/// (`App::set_artifact_encoder`); without it (the core tests, the console) nothing is compressed.
pub type Encoder = fn(&Etag, &[u8]) -> Encodings;

/// A built artifact: the JSON of its value, its tag and its compressed forms. The forms are made
/// once, when the transport first needs them ([`Baked::encoded`]): `buildId` needs only tags, and
/// an artifact nobody requests over HTTP is never compressed.
#[derive(Debug)]
pub struct Baked {
    etag: Etag,
    json: Vec<u8>,
    encoder: Option<Encoder>,
    encoded: std::sync::OnceLock<Encodings>,
}

impl Baked {
    /// Serializes `value` once and tags it; `encoder` compresses it on the first use.
    pub(super) fn bake(value: &impl serde::Serialize, encoder: Option<Encoder>) -> Result<Baked> {
        let json = serde_json::to_vec(value)?;
        let etag = Etag::of(&json);
        Ok(Baked {
            etag,
            json,
            encoder,
            encoded: std::sync::OnceLock::new(),
        })
    }

    pub fn etag(&self) -> &Etag {
        &self.etag
    }

    /// The value's JSON, as the plain response carries it.
    pub fn json(&self) -> &[u8] {
        &self.json
    }

    /// The compressed forms ([`Encoder`]), made once, on the first call: a second caller waits for
    /// the result of the first.
    pub fn encoded(&self) -> &Encodings {
        self.encoded.get_or_init(|| match self.encoder {
            Some(e) => e(&self.etag, &self.json),
            None => Encodings::default(),
        })
    }

    /// The value, read back from the JSON (a caller that needs a tree, not the bytes).
    pub fn value(&self) -> Result<Value> {
        Ok(serde_json::from_slice(&self.json)?)
    }
}

/// The size of the compressed forms of JSON relative to the JSON itself, reserved when an artifact
/// is cached (the forms come later, [`Baked::encoded`]). Gzip and brotli of the model and of the
/// API document are 15–18 % each (`server::compress`, «Рівні»), a third for both.
const ENCODED_SHARE: usize = 3;

impl Weighed for Baked {
    fn bytes(&self) -> usize {
        let encoded = match self.encoded.get() {
            Some(e) => e.bytes(),
            None if self.encoder.is_some() => self.json.len() / ENCODED_SHARE,
            None => 0,
        };
        self.json.len() + encoded + self.etag.0.len()
    }
}

/// The response of an artifact call. Without `ifNoneMatch`, it is the value as it is; with it, the
/// conditional form: `{etag, value}`, or `{notModified: true, etag}` when the caller's tag is
/// current.
#[derive(Debug, Clone)]
pub enum Served {
    NotModified(Etag),
    Fresh {
        baked: std::sync::Arc<Baked>,
        /// The call named `ifNoneMatch`: the answer is `{etag, value}`.
        conditional: bool,
    },
}

impl Served {
    /// The response for a caller holding `tag` (`None` if the call had no `ifNoneMatch`).
    pub(super) fn of(baked: std::sync::Arc<Baked>, tag: Option<&str>) -> Served {
        match tag {
            Some(t) if t == baked.etag.as_str() => Served::NotModified(baked.etag.clone()),
            Some(_) => Served::Fresh {
                baked,
                conditional: true,
            },
            None => Served::Fresh {
                baked,
                conditional: false,
            },
        }
    }

    /// The response as a JSON tree (for every caller except the HTTP route, which sends the cached
    /// bytes).
    pub fn into_value(self) -> Result<Value> {
        Ok(match self {
            Served::NotModified(etag) => json!({"notModified": true, "etag": etag.0}),
            Served::Fresh {
                baked,
                conditional: true,
            } => json!({"etag": baked.etag.0, "value": baked.value()?}),
            Served::Fresh {
                baked,
                conditional: false,
            } => baked.value()?,
        })
    }
}

/// The opening bytes of the conditional form `{etag, value}`, before the JSON of the value:
/// `{"etag":"<tag>","value":`. The transport compresses them together with the value once; the
/// answer closes the object.
pub fn conditional_prefix(etag: &Etag) -> String {
    format!("{{\"etag\":\"{}\",\"value\":", etag.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_conditional_answer_carries_the_tag_and_the_value() {
        let baked = std::sync::Arc::new(Baked::bake(&json!({"a": 1}), None).unwrap());
        let tag = baked.etag().clone();
        let fresh = Served::of(baked.clone(), Some("e1:other"))
            .into_value()
            .ok();
        assert_eq!(
            fresh,
            Some(json!({"etag": tag.as_str(), "value": {"a": 1}}))
        );
        let same = Served::of(baked.clone(), Some(tag.as_str()))
            .into_value()
            .ok();
        assert_eq!(
            same,
            Some(json!({"notModified": true, "etag": tag.as_str()}))
        );
        let plain = Served::of(baked, None).into_value().ok();
        assert_eq!(plain, Some(json!({"a": 1})));
    }

    static ENCODED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    fn counting(_: &Etag, json: &[u8]) -> Encodings {
        ENCODED.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Encodings {
            gzip: Some(Encoded {
                bytes: json.to_vec(),
                crc32: 0,
                input_len: 0,
            }),
            br: None,
        }
    }

    /// The forms are made once, on first use, however many responses there are.
    #[test]
    fn an_artifact_is_compressed_once_on_its_first_use() {
        let baked = Baked::bake(&json!({"a": 1}), Some(counting)).unwrap();
        assert_eq!(
            ENCODED.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "not at the bake"
        );
        for _ in 0..3 {
            assert!(baked.encoded().gzip.is_some());
        }
        assert_eq!(ENCODED.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn the_prefix_and_the_json_make_the_conditional_form() {
        let baked = Baked::bake(&json!([1, 2]), None).unwrap();
        let text = format!(
            "{}{}}}",
            conditional_prefix(baked.etag()),
            String::from_utf8_lossy(baked.json())
        );
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["value"], json!([1, 2]));
        assert_eq!(v["etag"], baked.etag().as_str());
    }
}
