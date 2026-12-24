//! Pack signing keys. A pack's manifest is signed with Ed25519 (`manifest.sig` = the signature of
//! the bytes of `manifest.json`), and the program verifies it with `verify_strict` against the
//! trusted public key that its `keyId` names. The public keys are in the code; the private keys are
//! never in git: the official pack is signed at release time.

use ed25519_dalek::{Signature, SigningKey, VerifyingKey};

/// The public keys of the official packs: `(keyId, key)`. They are the keys of chekchek, the program
/// virno is a fork of: its packs of reference data name them, so the ids stay as they are. There are two from the first day, a
/// working key and a reserve one, so that if the working key is lost, programs already released
/// still accept packs signed with the reserve key. A key is revoked by a release that omits it.
///
/// The keys were generated with `oblikdata-builder keygen`; their private halves are kept outside
/// this repository.
pub const TRUSTED_KEYS: &[(&str, [u8; 32])] = &[
    (
        "chekchek-2026-a",
        [
            102, 56, 39, 163, 195, 156, 162, 60, 100, 240, 138, 181, 9, 217, 144, 14, 110, 8, 191,
            188, 221, 97, 33, 0, 209, 233, 9, 43, 20, 234, 88, 13,
        ],
    ),
    (
        "chekchek-2026-b",
        [
            56, 231, 252, 200, 151, 95, 186, 237, 113, 181, 95, 199, 226, 76, 85, 169, 177, 181,
            39, 91, 243, 84, 209, 120, 109, 137, 144, 4, 167, 64, 212, 241,
        ],
    ),
];

/// The id of the test key (`testdata/keys/test-2026.key` of the crate): not trusted by the
/// program, only by the tests ([`TrustedKeys::with_test_key`]).
pub const TEST_KEY_ID: &str = "test-2026";

/// The keys a reader of packs trusts.
#[derive(Clone)]
pub struct TrustedKeys {
    keys: Vec<(String, VerifyingKey)>,
}

impl std::fmt::Debug for TrustedKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let ids: Vec<&str> = self.keys.iter().map(|(id, _)| id.as_str()).collect();
        f.debug_struct("TrustedKeys").field("keys", &ids).finish()
    }
}

impl TrustedKeys {
    /// The keys of the official packs ([`TRUSTED_KEYS`]); a key that is not a point of the curve
    /// is left out.
    pub fn official() -> Self {
        Self::of(TRUSTED_KEYS)
    }

    /// The keys `(keyId, public key)`: the builder of the packs checks what it signed with the
    /// key it signed with.
    pub fn of(keys: &[(&str, [u8; 32])]) -> Self {
        TrustedKeys {
            keys: keys
                .iter()
                .filter_map(|(id, bytes)| {
                    VerifyingKey::from_bytes(bytes)
                        // saturate: a slot whose bytes are not a point on the curve (a placeholder
                        // not yet filled) trusts nothing
                        .ok()
                        .map(|k| ((*id).to_string(), k))
                })
                .collect(),
        }
    }

    /// No keys: every pack is unsigned for this reader.
    pub fn none() -> Self {
        TrustedKeys { keys: Vec::new() }
    }

    /// The keys of this build: the official ones, and in a test build (`test-stubs`) the test key
    /// too. The test server accepts the test pack; a release never does.
    pub fn of_build() -> Self {
        #[cfg(any(test, feature = "test-stubs"))]
        {
            Self::with_test_key()
        }
        #[cfg(not(any(test, feature = "test-stubs")))]
        {
            Self::official()
        }
    }

    /// The official keys and the test key: for the tests only (the build of the tests,
    /// `test-stubs`), so a release never trusts the test key.
    #[cfg(any(test, feature = "test-stubs"))]
    pub fn with_test_key() -> Self {
        let mut keys = Self::official();
        keys.keys
            .push((TEST_KEY_ID.to_string(), test_signing_key().verifying_key()));
        keys
    }

    /// Whether the signature `sig` of `message` is of the key `key_id` (`verify_strict`).
    pub fn verify(&self, key_id: &str, message: &[u8], sig: &[u8]) -> Result<(), String> {
        let Some((_, key)) = self.keys.iter().find(|(id, _)| id == key_id) else {
            return Err(format!("ключ підпису «{key_id}» програмі невідомий"));
        };
        let bytes: [u8; 64] = sig
            .try_into()
            .map_err(|_| format!("підпис має {} байтів замість 64", sig.len()))?;
        key.verify_strict(message, &Signature::from_bytes(&bytes))
            .map_err(|_| format!("підпис ключем «{key_id}» не збігається з маніфестом"))
    }
}

/// The signing key of a secret of 32 bytes.
pub fn signing_key(secret: &[u8; 32]) -> SigningKey {
    SigningKey::from_bytes(secret)
}

/// The public key of a secret of 32 bytes.
pub fn public_key(secret: &[u8; 32]) -> [u8; 32] {
    signing_key(secret).verifying_key().to_bytes()
}

/// The secret of a key file: 64 hex digits (spaces and line ends around them are ignored).
pub fn secret_of_hex(text: &str) -> Result<[u8; 32], String> {
    let bytes = hex::decode(text.trim()).map_err(|e| format!("ключ не у hex: {e}"))?;
    bytes
        .try_into()
        .map_err(|b: Vec<u8>| format!("ключ має {} байтів замість 32", b.len()))
}

/// The signing key of the tests (`testdata/keys/test-2026.key`, public with the test pack).
#[cfg(any(test, feature = "test-stubs"))]
pub fn test_signing_key() -> SigningKey {
    const TEXT: &str = include_str!("../../../testdata/keys/test-2026.key");
    // saturate: the crate's file is 64 hex digits; a broken file gives a key of zeros, and then
    // every test signature fails loudly
    signing_key(&secret_of_hex(TEXT).unwrap_or([0; 32]))
}

#[cfg(test)]
mod tests {
    use ed25519_dalek::Signer as _;

    use super::*;

    /// Both official keys are points on the curve and not weak: neither is a placeholder, so a
    /// release accepts a pack signed with either ([`TrustedKeys::of`] leaves out anything that is
    /// not a key).
    #[test]
    fn both_official_keys_are_valid_keys() {
        assert_eq!(TRUSTED_KEYS.len(), 2);
        for (id, bytes) in TRUSTED_KEYS {
            assert_ne!(bytes, &[0; 32], "{id}: a placeholder");
            let key = VerifyingKey::from_bytes(bytes)
                .unwrap_or_else(|e| panic!("{id}: not a point of the curve: {e}"));
            assert!(!key.is_weak(), "{id}: a weak key");
        }
        assert_eq!(TrustedKeys::official().keys.len(), 2);
        assert_ne!(TRUSTED_KEYS[0].1, TRUSTED_KEYS[1].1, "two different keys");
    }

    #[test]
    fn the_test_key_is_not_trusted_by_the_program() {
        let message = b"manifest";
        let sig = test_signing_key().sign(message).to_bytes();
        assert!(
            TrustedKeys::with_test_key()
                .verify(TEST_KEY_ID, message, &sig)
                .is_ok()
        );
        let refused = TrustedKeys::official().verify(TEST_KEY_ID, message, &sig);
        assert!(refused.unwrap_err().contains("невідомий"));
        // The official keys reject a signature of the test key.
        for (id, _) in TRUSTED_KEYS {
            assert!(TrustedKeys::official().verify(id, message, &sig).is_err());
        }
    }

    #[test]
    fn a_changed_message_or_a_short_signature_is_refused() {
        let keys = TrustedKeys::with_test_key();
        let sig = test_signing_key().sign(b"a").to_bytes();
        assert!(
            keys.verify(TEST_KEY_ID, b"b", &sig)
                .unwrap_err()
                .contains("не збігається")
        );
        assert!(
            keys.verify(TEST_KEY_ID, b"a", &sig[..10])
                .unwrap_err()
                .contains("64")
        );
    }
}
