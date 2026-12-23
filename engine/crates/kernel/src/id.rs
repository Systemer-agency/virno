use std::fmt;
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

use crate::KernelError;

/// Identifier of any stored object (catalog item, document, …): a UUIDv7.
///
/// UUIDv7 values are time-ordered, so `Ord` on `Id` follows creation order. Serialized as a
/// lowercase hyphenated string.
///
/// The type itself is not `#[must_use]`: creating an object returns its `Id`, and a caller that
/// needs only the effect may ignore it. The constructors and readers are `#[must_use]`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct Id(Uuid);

impl Id {
    /// Generates a new time-ordered identifier.
    #[expect(
        clippy::new_without_default,
        reason = "`Id::default()` would hide that every call makes a new identifier"
    )]
    #[must_use]
    pub fn new() -> Self {
        match SEQUENCE_MILLIS.load(Ordering::Relaxed) {
            0 => Id(Uuid::now_v7()),
            millis => Id::of_sequence(millis, SEQUENCE_NEXT.fetch_add(1, Ordering::Relaxed)),
        }
    }

    /// Switches [`Id::new`] of the whole process to a deterministic sequence: UUIDv7 of the fixed
    /// moment `millis` (Unix milliseconds, not 0) with a counter from 0 in place of the random
    /// bits. Identifiers stay time-ordered in creation order, and the same steps give the same
    /// identifiers in every run.
    ///
    /// Use it only in a one-shot process whose output must be reproducible byte for byte, on its
    /// own database (`ledgerd print-samples`: the ledger fingerprint on the statements hashes the
    /// identifiers of documents and items). Never use it in a server or on a database with data
    /// from another process: identifiers would repeat between runs.
    pub fn use_sequence(millis: u64) {
        SEQUENCE_NEXT.store(0, Ordering::Relaxed);
        SEQUENCE_MILLIS.store(millis, Ordering::Relaxed);
    }

    /// The identifier number `n` of the deterministic sequence of the moment `millis`.
    fn of_sequence(millis: u64, n: u64) -> Self {
        // The counter in the last 7 bytes: they follow the variant bits of the 9th byte, so the
        // order of the identifiers is the order of the counter (2^56 identifiers).
        let mut bits = [0u8; 10];
        bits[2..].copy_from_slice(&n.to_be_bytes());
        bits[2] = 0;
        Id(uuid::Builder::from_unix_timestamp_millis(millis, &bits).into_uuid())
    }

    /// Wraps an existing UUID.
    #[must_use]
    pub const fn from_uuid(uuid: Uuid) -> Self {
        Id(uuid)
    }

    /// Deterministic identifier built from a 128-bit number (for fixtures and well-known rows).
    #[must_use]
    pub const fn from_u128(value: u128) -> Self {
        Id(Uuid::from_u128(value))
    }

    #[must_use]
    pub fn as_uuid(&self) -> &Uuid {
        &self.0
    }

    /// Parses an identifier, accepting any UUID text form.
    pub fn parse(input: &str) -> Result<Self, KernelError> {
        Uuid::parse_str(input.trim())
            .map(Id)
            .map_err(|_| KernelError::InvalidId {
                input: input.to_string(),
            })
    }
}

/// The moment of the deterministic sequence of [`Id::use_sequence`]; 0 means the clock and random
/// bits.
static SEQUENCE_MILLIS: AtomicU64 = AtomicU64::new(0);
/// The next number of the deterministic sequence.
static SEQUENCE_NEXT: AtomicU64 = AtomicU64::new(0);

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0.hyphenated(), f)
    }
}

impl fmt::Debug for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Id({})", self.0.hyphenated())
    }
}

impl FromStr for Id {
    type Err = KernelError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Id::parse(s)
    }
}

impl Serialize for Id {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Id {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Id::parse(&s).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_ids_are_v7_unique_and_ordered() {
        let a = Id::new();
        let b = Id::new();
        assert_ne!(a, b);
        assert!(a < b);
        assert_eq!(a.as_uuid().get_version_num(), 7);
    }

    #[test]
    fn sequence_ids_are_v7_repeatable_and_ordered() {
        // `Id::use_sequence` switches the whole process: the unit tests run in threads of one
        // process, so they check the pure construction only
        let millis = 1_767_225_600_000;
        let ids: Vec<Id> = [0, 1, 255, 256, (1 << 56) - 1]
            .into_iter()
            .map(|n| Id::of_sequence(millis, n))
            .collect();
        assert!(ids.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(Id::of_sequence(millis, 1), ids[1]);
        assert_eq!(ids[0].as_uuid().get_version_num(), 7);
        assert_eq!(ids[4].as_uuid().get_variant(), uuid::Variant::RFC4122);
        assert_eq!(ids[0].to_string(), "019b76da-a800-7000-8000-000000000000");
    }

    #[test]
    fn parse_and_display_round_trip() {
        let id = Id::new();
        let s = id.to_string();
        assert_eq!(s.len(), 36);
        assert_eq!(Id::parse(&s).unwrap(), id);
        assert_eq!(Id::parse(&s.to_uppercase()).unwrap(), id);
        assert_eq!(s.parse::<Id>().unwrap(), id);
        assert!(Id::parse("not-an-id").is_err());
        assert_eq!(
            Id::parse("x").unwrap_err().to_string(),
            "Некоректний ідентифікатор «x»"
        );
    }

    #[test]
    fn serde_string() {
        let id = Id::from_u128(1);
        let v = serde_json::to_value(id).unwrap();
        assert_eq!(v, serde_json::json!("00000000-0000-0000-0000-000000000001"));
        let back: Id = serde_json::from_value(v).unwrap();
        assert_eq!(back, id);
        assert!(serde_json::from_value::<Id>(serde_json::json!("zzz")).is_err());
    }
}
