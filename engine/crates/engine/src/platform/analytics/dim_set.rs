//! A set of dimensions and its key: the pairs «analytic type → value» of an entry side, stored once
//! in `led_core_dim_sets` / `led_core_dim_set_items` (append-only) and referenced by the key from
//! the books (`dr_dims`, `cr_dims`, `origin_dims`).
//!
//! **The key is a pure function of the pairs** (no rowid, no time, no counter), so the same pairs
//! give the same key in any database. The key is part of the canonical line of the books (the
//! journal, the digest of a document, the period lock), so its format is frozen with the release of
//! epoch 9.
//!
//! ```text
//! pairs     = a set of (type, value): type — the code of the analytic type ([a-z0-9_.]),
//!             value — a kernel::Id in its canonical text (lowercase, with hyphens, 36 characters)
//! empty set → NULL (no row of a set)
//! canonical = for (type, value) in the byte order of type: type ‖ 0x1F ‖ value ‖ 0x1E
//! set_key   = lowercase hex of the first 16 bytes of SHA-256(canonical)     -- 32 characters
//! ```
//!
//! Only the core builds a key ([`DimSet::key`]) and reads the pairs: a module never builds or
//! parses one, since [`DimSetKey`] has no public constructor.

use std::collections::BTreeMap;

use kernel::Id;
use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef};
use sha2::{Digest as _, Sha256};

use super::codes::AnalyticTypeCode;
use crate::error::{Error, Result};

/// The key of a set of dimensions: the first 16 bytes of the SHA-256 of its canonical pairs (see
/// the module documentation). Stored as 32 lowercase hex digits (logical type `hash`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(transparent)]
pub struct DimSetKey([u8; 16]);

impl DimSetKey {
    /// A key from the given bytes (for the tests of the side readers).
    #[cfg(test)]
    pub(crate) const fn from_bytes(bytes: [u8; 16]) -> Self {
        DimSetKey(bytes)
    }

    /// Reads the key from its stored text: 32 lowercase hex digits, nothing else.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        if text.len() != 32
            || !text
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return None;
        }
        let mut out = [0u8; 16];
        hex::decode_to_slice(text, &mut out).ok()?;
        Some(DimSetKey(out))
    }

    /// The stored text: 32 lowercase hex digits.
    pub fn text(&self) -> String {
        hex::encode(self.0)
    }
}

impl std::fmt::Display for DimSetKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text())
    }
}

impl ToSql for DimSetKey {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::from(self.text()))
    }
}

impl FromSql for DimSetKey {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let text = value.as_str()?;
        DimSetKey::parse(text).ok_or_else(|| {
            FromSqlError::Other(format!("not a key of a set of dimensions: {text:?}").into())
        })
    }
}

/// A set of dimensions: one value per analytic type, at least one pair. Only the core builds it,
/// when it decomposes a side of an entry ([`super::resolve`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DimSet {
    /// The pairs in byte order of the type codes (the order of `String`).
    pairs: BTreeMap<String, Id>,
}

impl DimSet {
    /// The set of `pairs`, or `None` if there are none (the column is `NULL`). A type given twice
    /// is an internal error: one value per type.
    pub(crate) fn new(
        pairs: impl IntoIterator<Item = (AnalyticTypeCode, Id)>,
    ) -> Result<Option<Self>> {
        let mut out = BTreeMap::new();
        for (ty, value) in pairs {
            if out.insert(ty.as_str().to_string(), value).is_some() {
                return Err(Error::internal(format!(
                    "набір вимірів: вид «{}» має два значення",
                    ty.as_str()
                )));
            }
        }
        Ok((!out.is_empty()).then_some(DimSet { pairs: out }))
    }

    /// The key of the pairs.
    pub(crate) fn key(&self) -> DimSetKey {
        key_of(&self.pairs)
    }

    /// The pairs, in the byte order of the types.
    pub(crate) fn pairs(&self) -> impl Iterator<Item = (&str, &Id)> {
        self.pairs.iter().map(|(t, v)| (t.as_str(), v))
    }
}

/// The canonical bytes of the pairs (the module doc).
fn canonical(pairs: &BTreeMap<String, Id>) -> Vec<u8> {
    let mut out = Vec::new();
    for (ty, value) in pairs {
        out.extend_from_slice(ty.as_bytes());
        out.push(0x1f);
        out.extend_from_slice(value.to_string().as_bytes());
        out.push(0x1e);
    }
    out
}

/// The key of a map of pairs ([`DimSet::key`]; the check of a stored set recomputes it so).
fn key_of(pairs: &BTreeMap<String, Id>) -> DimSetKey {
    let digest = Sha256::digest(canonical(pairs));
    let mut out = [0u8; 16];
    out.copy_from_slice(&digest[..16]);
    DimSetKey(out)
}

/// Writes a set into `led_core_dim_sets` / `led_core_dim_set_items` once and returns its key
/// (append-only: a set with its key is never rewritten). A stored set under the same key but with
/// other pairs (a 128-bit collision, unreachable in practice) is an internal error of the write.
pub(crate) fn store(conn: &rusqlite::Connection, set: &DimSet) -> Result<DimSetKey> {
    let key = set.key();
    let count = i64::try_from(set.pairs.len())
        .map_err(|_| Error::internal("набір вимірів: забагато пар"))?;
    crate::platform::write_guard::platform_write(|| {
        conn.prepare(
            "INSERT INTO led_core_dim_sets(set_key, pair_count) VALUES (?1, ?2)
             ON CONFLICT DO NOTHING",
        )?
        .execute(rusqlite::params![key, count])?;
        let mut item = conn.prepare(
            "INSERT INTO led_core_dim_set_items(set_key, type, value) VALUES (?1, ?2, ?3)
             ON CONFLICT DO NOTHING",
        )?;
        for (ty, value) in set.pairs() {
            item.execute(rusqlite::params![key, ty, value])?;
        }
        Ok::<(), rusqlite::Error>(())
    })?;
    let stored = pairs_of(conn, &key)?;
    if stored != set.pairs {
        return Err(Error::internal(format!(
            "набір вимірів {key}: збережені пари інші — колізія ключа"
        )));
    }
    Ok(key)
}

/// The pairs of a stored set; empty if there is no such set.
pub(crate) fn pairs_of(
    conn: &rusqlite::Connection,
    key: &DimSetKey,
) -> Result<BTreeMap<String, Id>> {
    let mut stmt = conn.prepare_cached(
        "SELECT type, value FROM led_core_dim_set_items WHERE set_key = ?1 ORDER BY type",
    )?;
    let rows = stmt.query_map([key], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Id>(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// What [`check_stored`] found in a stored set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StoredSetProblem {
    /// The key is not the hash of the pairs (`computed` is what they give, or `None` if there are
    /// no pairs).
    KeyNotHash {
        stored: String,
        computed: Option<String>,
    },
    /// `pair_count` is not the number of the pairs.
    Count {
        key: String,
        declared: i64,
        actual: i64,
    },
}

/// Recomputes the key of every stored set from its pairs and counts the pairs (the rule
/// `engine.dim_set_key_matches`).
pub(crate) fn check_stored(conn: &rusqlite::Connection) -> Result<Vec<StoredSetProblem>> {
    let mut sets: Vec<(String, i64)> = Vec::new();
    {
        let mut stmt = conn
            .prepare_cached("SELECT set_key, pair_count FROM led_core_dim_sets ORDER BY set_key")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        for r in rows {
            sets.push(r?);
        }
    }
    let mut out = Vec::new();
    for (stored, declared) in sets {
        let mut pairs: BTreeMap<String, Id> = BTreeMap::new();
        let mut stmt = conn
            .prepare_cached("SELECT type, value FROM led_core_dim_set_items WHERE set_key = ?1")?;
        let rows = stmt.query_map([&stored], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut bad_value = false;
        for r in rows {
            let (ty, value) = r?;
            match Id::parse(&value) {
                Ok(id) if id.to_string() == value => {
                    pairs.insert(ty, id);
                }
                _ => bad_value = true,
            }
        }
        // saturate: the pairs of one set are a few types of the analytics, far below i64::MAX
        let actual = i64::try_from(pairs.len()).unwrap_or(i64::MAX);
        let computed = (!pairs.is_empty() && !bad_value).then(|| key_of(&pairs).text());
        if computed.as_deref() != Some(stored.as_str()) {
            out.push(StoredSetProblem::KeyNotHash {
                stored: stored.clone(),
                computed,
            });
        }
        if declared != actual {
            out.push(StoredSetProblem::Count {
                key: stored,
                declared,
                actual,
            });
        }
    }
    Ok(out)
}

/// The value of type `code` in the set whose key is the SQL piece `set_key` (a column of a side of
/// the books or of the fold `BY_ANALYTICS`): a subquery of the set pairs by key. It is the only
/// place where a query plan read reaches the pairs (`Expr::Analytic`; the sets belong to the core,
/// `analytics-decomposition`).
pub(crate) fn value_in_set(
    set_key: &crate::platform::sql::Sql,
    code: &crate::platform::analytics::AnalyticTypeCode,
    p: &mut crate::platform::sql::SqlParams,
) -> crate::platform::sql::Sql {
    let ty = p.push(code.as_str().to_string());
    crate::sql!(
        "(SELECT i.value FROM led_core_dim_set_items i WHERE i.set_key = {} AND i.type = {ty})",
        set_key.sql_text()
    )
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn code(s: &str) -> AnalyticTypeCode {
        AnalyticTypeCode::parse(s).unwrap()
    }

    fn id(s: &str) -> Id {
        Id::parse(s).unwrap()
    }

    /// The committed keys pin the algorithm: they were computed apart from this code (SHA-256 of
    /// the canonical pairs in Python); a change of the format changes them.
    #[test]
    fn the_dim_set_key_is_a_pure_function_of_its_pairs() {
        let one = DimSet::new([(code("division"), id("0a1b2c3d-0000-4000-8000-000000000001"))])
            .unwrap()
            .unwrap();
        assert_eq!(one.key().text(), "2ac2756040cafea051934f9107f20b42");
        let three = DimSet::new([
            (
                code("projects.project"),
                id("0a1b2c3d-0000-4000-8000-000000000002"),
            ),
            (code("division"), id("0a1b2c3d-0000-4000-8000-000000000001")),
            (code("user.t1"), id("0a1b2c3d-0000-4000-8000-000000000003")),
        ])
        .unwrap()
        .unwrap();
        assert_eq!(three.key().text(), "95541cdc4a0423de1b6f1e1c9350c6d3");
        assert_eq!(DimSetKey::parse(&three.key().text()), Some(three.key()));
        assert_eq!(DimSet::new([]).unwrap(), None);
        assert!(
            DimSet::new([
                (code("division"), id("0a1b2c3d-0000-4000-8000-000000000001")),
                (code("division"), id("0a1b2c3d-0000-4000-8000-000000000002")),
            ])
            .is_err()
        );
        // Not a key: upper case, short, not hex.
        assert_eq!(DimSetKey::parse("2AC2756040CAFEA051934F9107F20B42"), None);
        assert_eq!(DimSetKey::parse("2ac2"), None);
        assert_eq!(DimSetKey::parse("zz c2756040cafea051934f9107f20b4"), None);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        /// A permutation of the pairs does not change the key; different sets give different keys.
        #[test]
        fn a_permutation_keeps_the_key_and_another_set_changes_it(
            types in prop::collection::btree_set("[a-z][a-z0-9]{0,6}", 1..6),
            seed in any::<u64>(),
        ) {
            let pairs: Vec<(String, Id)> = types
                .iter()
                .enumerate()
                .map(|(i, t)| (t.clone(), Id::from_u128(u128::from(seed) + i as u128)))
                .collect();
            let make = |p: &[(String, Id)]| {
                DimSet::new(p.iter().map(|(t, v)| (code(t), *v))).unwrap().unwrap().key()
            };
            let key = make(&pairs);
            let mut reversed = pairs.clone();
            reversed.reverse();
            prop_assert_eq!(make(&reversed), key);
            let mut other = pairs.clone();
            other[0].1 = Id::from_u128(u128::from(seed).wrapping_add(1000));
            prop_assert_ne!(make(&other), key);
            let fewer = &pairs[..pairs.len() - 1];
            if !fewer.is_empty() {
                prop_assert_ne!(make(fewer), key);
            }
        }
    }
}
