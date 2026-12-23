//! [`Signer`] signs what a channel hands to its client and later gets back (the state of a
//! confirmation that takes several rounds).
//!
//! The text is `v2.<kid>.<payload>.<tag>`: the payload is JSON `{"e": <term>, "v": <value>}` in
//! base64url, the tag is HMAC-SHA-256 of `v2.<kid>.<payload>`. The key behind `kid` is not a server
//! key but `HMAC(key of the server kid, "oblik/channel/" + name of the channel)`, so a channel
//! never holds a server key and the state of one channel does not open in another. The server keys
//! are the same in every process with the same data directory or `OBLIK_SIGNING_KEYS`, so a state
//! sealed by one process opens in another and after a restart, and a rotated key still opens what
//! it sealed. A state lives at most [`MAX_STATE_TTL`]: the server drops a retired key once that
//! time has passed. Nothing here is secret from the client; the client only cannot change it.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

/// The longest lifetime of a sealed state: ten minutes for the user to decide. The server keeps a
/// retired signing key for the same time after a rotation.
pub const MAX_STATE_TTL: Duration = Duration::from_secs(600);

const VERSION: &str = "v2";

/// The result of sealing without a key: a text no signer opens, so the server fails closed.
const NEVER: &str = "v2.-.-.-";

/// The lifetime of a state; the type guarantees it is at most [`MAX_STATE_TTL`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct Ttl(u64);

impl Ttl {
    /// [`MAX_STATE_TTL`].
    pub const MAX: Ttl = Ttl(MAX_STATE_TTL.as_secs());

    /// Returns `Err` if `term` is longer than [`MAX_STATE_TTL`].
    pub fn new(term: Duration) -> Result<Ttl, TermTooLong> {
        if term > MAX_STATE_TTL {
            return Err(TermTooLong);
        }
        Ok(Ttl(term.as_secs()))
    }

    pub fn seconds(self) -> u64 {
        self.0
    }
}

/// A term longer than [`MAX_STATE_TTL`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TermTooLong;

/// Not a state of this signer: made up, changed, or sealed with another key or for another
/// channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Forged;

/// A state shown after its term.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Expired;

/// What [`Signer::open`] found under a valid signature: the value and its expiry. The channel
/// checks the expiry with [`Sealed::live_at`] after it has checked the rest of the value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sealed<T> {
    pub value: T,
    /// The moment the state stops being valid, seconds of the Unix epoch.
    pub expires: u64,
}

impl<T> Sealed<T> {
    /// The value, if `now` is before its expiry.
    pub fn live_at(self, now: u64) -> Result<T, Expired> {
        if now >= self.expires {
            return Err(Expired);
        }
        Ok(self.value)
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Key {
    kid: String,
    bytes: [u8; 32],
}

/// The keys that seal and open the states of one channel: the first key seals, any of them opens.
/// Without keys (no randomness, a broken `OBLIK_SIGNING_KEYS`) nothing it seals ever opens.
#[derive(Clone)]
pub struct Signer {
    keys: Arc<[Key]>,
}

impl fmt::Debug for Signer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Signer(***)")
    }
}

#[derive(Serialize)]
struct Envelope<'a, T> {
    e: u64,
    v: &'a T,
}

#[derive(Deserialize)]
struct Opened<T> {
    e: u64,
    v: T,
}

/// Where a server key is used. The derived keys of two domains never coincide: the domain texts
/// begin with different prefixes, and a channel name (`[a-z][a-z0-9-]*`, `Mount::name_problem`) has
/// no `/`. The enum is exhaustive on purpose: a new use of the keys must add a domain here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Domain<'a> {
    /// The states of the channel `name`: `"oblik/channel/" + name`.
    Channel(&'a str),
    /// The delegated agent tokens of the database `base`: `"oblik/token/delegated/" + base`. Every
    /// database has its own key, so a token of one never opens with the seal of another.
    DelegatedToken { base: &'a str },
}

impl Domain<'_> {
    /// The text the server key is derived with.
    fn text(self) -> String {
        match self {
            Domain::Channel(name) => format!("oblik/channel/{name}"),
            Domain::DelegatedToken { base } => format!("oblik/token/delegated/{base}"),
        }
    }
}

impl Signer {
    /// The signer of `domain` over the server keys (`kid`, 32 bytes; the active one first): every
    /// key becomes `HMAC(key, <the text of the domain>)` under its `kid`.
    pub fn derive_for<'a>(
        keys: impl IntoIterator<Item = (&'a str, &'a [u8; 32])>,
        domain: Domain<'_>,
    ) -> Signer {
        let domain = domain.text();
        let keys: Vec<Key> = keys
            .into_iter()
            .map(|(kid, bytes)| Key {
                kid: kid.to_string(),
                bytes: hmac_sha256(bytes, domain.as_bytes()),
            })
            .collect();
        Signer { keys: keys.into() }
    }

    /// The signer of the channel `name` over the server keys: [`Signer::derive_for`] with
    /// [`Domain::Channel`]. Every key becomes `HMAC(key, "oblik/channel/" + name)` under its `kid`.
    pub fn derive<'a>(
        keys: impl IntoIterator<Item = (&'a str, &'a [u8; 32])>,
        name: &str,
    ) -> Signer {
        Signer::derive_for(keys, Domain::Channel(name))
    }

    /// A random key of this process, for a channel run as a separate command whose only session
    /// lives in that process. There is no key if there is no source of randomness.
    pub fn ephemeral() -> Signer {
        let mut bytes = [0u8; 32];
        let keys: Vec<Key> = match getrandom::fill(&mut bytes) {
            Ok(()) => vec![Key {
                kid: "process".into(),
                bytes,
            }],
            // saturate: without a source of randomness the signer has no keys, so it signs nothing
            // and verifies nothing (see `ephemeral`)
            Err(_) => Vec::new(),
        };
        Signer { keys: keys.into() }
    }

    /// Seals `value` for `ttl` from now.
    pub fn seal<T: Serialize>(&self, value: &T, ttl: Ttl) -> String {
        self.seal_at(value, ttl, unix_now())
    }

    /// Seals `value` for `ttl` from `now` (seconds of the Unix epoch).
    pub fn seal_at<T: Serialize>(&self, value: &T, ttl: Ttl, now: u64) -> String {
        let Some(key) = self.keys.first() else {
            return NEVER.to_string();
        };
        let envelope = Envelope {
            e: now.saturating_add(ttl.seconds()),
            v: value,
        };
        // A value that cannot be JSON (a map with non-string keys) seals to nothing.
        let Ok(payload) = serde_json::to_vec(&envelope) else {
            return NEVER.to_string();
        };
        let signed = format!("{VERSION}.{}.{}", key.kid, URL_SAFE_NO_PAD.encode(payload));
        let tag = hmac_sha256(&key.bytes, signed.as_bytes());
        format!("{signed}.{}", URL_SAFE_NO_PAD.encode(tag))
    }

    /// Opens what one of these keys sealed; anything else is [`Forged`]. The signature is checked
    /// before the payload is read.
    pub fn open<T: DeserializeOwned>(&self, text: &str) -> Result<Sealed<T>, Forged> {
        let (signed, tag) = text.rsplit_once('.').ok_or(Forged)?;
        let mut parts = signed.split('.');
        let (Some(VERSION), Some(kid), Some(payload), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(Forged);
        };
        let key = self.keys.iter().find(|k| k.kid == kid).ok_or(Forged)?;
        let tag = URL_SAFE_NO_PAD.decode(tag).map_err(|_| Forged)?;
        let expected = hmac_sha256(&key.bytes, signed.as_bytes());
        if !bool::from(expected.as_slice().ct_eq(&tag)) {
            return Err(Forged);
        }
        let payload = URL_SAFE_NO_PAD.decode(payload).map_err(|_| Forged)?;
        let opened: Opened<T> = serde_json::from_slice(&payload).map_err(|_| Forged)?;
        Ok(Sealed {
            value: opened.v,
            expires: opened.e,
        })
    }
}

/// The current time in seconds of the Unix epoch.
pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        // saturate: a clock before the Unix epoch reads as second 0, so every sealed value counts as long expired
        .map_or(0, |d| d.as_secs())
}

/// HMAC-SHA-256 (RFC 2104), checked against the test vectors of RFC 4231. It is public for the
/// server's other authentication code, the binding `k` of a delegated agent token, so that one
/// implementation of the primitive serves both.
pub fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    const BLOCK: usize = 64;
    let mut block = [0u8; BLOCK];
    if key.len() > BLOCK {
        block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(block.map(|b| b ^ 0x36));
    inner.update(message);
    let mut outer = Sha256::new();
    outer.update(block.map(|b| b ^ 0x5c));
    outer.update(inner.finalize());
    outer.finalize().into()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, reason = "test code")]
    use super::*;
    use serde_json::{Value, json};

    fn hmac_hex(key: &[u8], message: &[u8]) -> String {
        hex::encode(hmac_sha256(key, message))
    }

    /// RFC 4231, test cases 1, 2, 3 and 6 (a key longer than the block).
    #[test]
    fn hmac_matches_the_vectors_of_rfc_4231() {
        assert_eq!(
            hmac_hex(&[0x0b; 20], b"Hi There"),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
        assert_eq!(
            hmac_hex(b"Jefe", b"what do ya want for nothing?"),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        assert_eq!(
            hmac_hex(&[0xaa; 20], &[0xdd; 50]),
            "773ea91e36800e46854db8ebd09181a72959098b3ef8c122d9635514ced565fe"
        );
        assert_eq!(
            hmac_hex(
                &[0xaa; 131],
                b"Test Using Larger Than Block-Size Key - Hash Key First"
            ),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
    }

    fn signer(byte: u8, name: &str) -> Signer {
        Signer::derive([("test", &[byte; 32])], name)
    }

    #[test]
    fn a_state_opens_only_as_it_was_sealed() {
        let key = signer(7, "mcp");
        let value = json!({"p": "me", "r": "call"});
        let sealed = key.seal_at(&value, Ttl::MAX, 400);
        assert!(sealed.starts_with("v2.test."), "{sealed}");
        let opened: Sealed<Value> = key.open(&sealed).unwrap();
        assert_eq!(opened.expires, 1_000);
        assert_eq!(opened.value, value);

        // Every changed character breaks the signature, whether it is in the payload, the tag or
        // the version.
        for at in 0..sealed.len() {
            let mut bytes = sealed.clone().into_bytes();
            bytes[at] = if bytes[at] == b'A' { b'B' } else { b'A' };
            let changed = String::from_utf8(bytes).unwrap();
            assert_eq!(key.open::<Value>(&changed), Err(Forged), "at {at}");
        }
        // An attacker's payload with the tag of a real state.
        let (_, tag) = sealed.rsplit_once('.').unwrap();
        let payload = URL_SAFE_NO_PAD.encode(br#"{"e":99999999999,"v":{"p":"me"}}"#);
        assert_eq!(
            key.open::<Value>(&format!("v2.test.{payload}.{tag}")),
            Err(Forged)
        );
        // Another key, another channel, junk.
        assert_eq!(signer(8, "mcp").open::<Value>(&sealed), Err(Forged));
        assert_eq!(signer(7, "hook").open::<Value>(&sealed), Err(Forged));
        for junk in [
            "",
            "v2",
            "v2.test.e30",
            "v2.test.e30.",
            "v2..e30.x",
            "....",
            NEVER,
        ] {
            assert_eq!(key.open::<Value>(junk), Err(Forged), "{junk:?}");
        }
        // random keys differ
        assert_eq!(
            Signer::ephemeral().open::<Value>(&Signer::ephemeral().seal(&value, Ttl::MAX)),
            Err(Forged)
        );
        // With no key, nothing opens, not even the signer's own state.
        let none = Signer::derive([], "mcp");
        assert_eq!(none.seal(&value, Ttl::MAX), NEVER);
        assert_eq!(
            none.open::<Value>(&none.seal(&value, Ttl::MAX)),
            Err(Forged)
        );
        assert_eq!(none.open::<Value>(&sealed), Err(Forged));
        assert_eq!(format!("{key:?}"), "Signer(***)");
    }

    #[test]
    fn the_key_of_a_channel_is_not_the_key_of_the_server() {
        let server = [5u8; 32];
        let derived = Signer::derive([("k1", &server)], "mcp");
        assert_ne!(derived.keys[0].bytes, server);
        assert_eq!(derived.keys[0].kid, "k1");
        // The same keys and name give the same signer in every process.
        let again = Signer::derive([("k1", &server)], "mcp");
        let sealed = derived.seal(&1, Ttl::MAX);
        assert_eq!(again.open::<u8>(&sealed).map(|s| s.value), Ok(1));
    }

    /// `derive` gives exactly the channel domain, byte for byte. The delegated tokens of a database
    /// have their own key, different from any channel's and any other database's. So a channel
    /// state never opens as a token, a token never opens as a state, and a token of one database
    /// never opens with the seal of another.
    #[test]
    fn the_domains_of_the_keys_never_meet() {
        let server = [9u8; 32];
        let key = |d: Domain<'_>| Signer::derive_for([("k", &server)], d).keys[0].bytes;
        assert_eq!(
            Signer::derive([("k", &server)], "mcp").keys[0].bytes,
            key(Domain::Channel("mcp"))
        );
        assert_eq!(
            key(Domain::Channel("mcp")),
            hmac_sha256(&server, b"oblik/channel/mcp")
        );
        assert_eq!(
            key(Domain::DelegatedToken { base: "local" }),
            hmac_sha256(&server, b"oblik/token/delegated/local")
        );
        let all = [
            key(Domain::Channel("mcp")),
            key(Domain::Channel("local")),
            key(Domain::DelegatedToken { base: "local" }),
            key(Domain::DelegatedToken { base: "mcp" }),
            key(Domain::DelegatedToken { base: "other" }),
        ];
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(a, b);
            }
        }
        let state = Signer::derive([("k", &server)], "mcp").seal(&1, Ttl::MAX);
        let token = Signer::derive_for([("k", &server)], Domain::DelegatedToken { base: "mcp" })
            .seal(&1, Ttl::MAX);
        assert_eq!(
            Signer::derive_for([("k", &server)], Domain::DelegatedToken { base: "mcp" })
                .open::<u8>(&state),
            Err(Forged)
        );
        assert_eq!(
            Signer::derive([("k", &server)], "mcp").open::<u8>(&token),
            Err(Forged)
        );
        assert_eq!(
            Signer::derive_for([("k", &server)], Domain::DelegatedToken { base: "other" })
                .open::<u8>(&token),
            Err(Forged)
        );
    }

    #[test]
    fn a_term_is_at_most_ten_minutes_and_checked_after_the_rest() {
        assert_eq!(Ttl::new(Duration::from_secs(600)), Ok(Ttl::MAX));
        assert_eq!(Ttl::new(Duration::from_secs(30)).map(Ttl::seconds), Ok(30));
        assert_eq!(Ttl::new(Duration::from_secs(601)), Err(TermTooLong));
        let key = signer(7, "mcp");
        let opened: Sealed<u8> = key
            .open(&key.seal_at(&3, Ttl::new(Duration::from_secs(10)).unwrap(), 100))
            .unwrap();
        assert_eq!(opened.clone().live_at(109), Ok(3));
        // Valid strictly before its term.
        assert_eq!(opened.live_at(110), Err(Expired));
    }

    #[test]
    fn after_a_rotation_the_new_key_seals_and_the_old_one_still_opens() {
        let (old, new) = ([1u8; 32], [2u8; 32]);
        let before = Signer::derive([("old", &old)], "mcp");
        let after = Signer::derive([("new", &new), ("old", &old)], "mcp");
        let issued_before = before.seal(&1, Ttl::MAX);
        assert_eq!(after.open::<u8>(&issued_before).map(|s| s.value), Ok(1));
        let issued_after = after.seal(&2, Ttl::MAX);
        assert!(issued_after.starts_with("v2.new."), "{issued_after}");
        assert_eq!(before.open::<u8>(&issued_after), Err(Forged));
        let only_new = Signer::derive([("new", &new)], "mcp");
        assert_eq!(only_new.open::<u8>(&issued_before), Err(Forged));
        // A known kid does not let another key's tag pass.
        let (_, tag) = issued_before.rsplit_once('.').unwrap();
        let (signed, _) = issued_after.rsplit_once('.').unwrap();
        assert_eq!(after.open::<u8>(&format!("{signed}.{tag}")), Err(Forged));
    }
}
