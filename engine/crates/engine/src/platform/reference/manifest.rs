//! The manifest of a reference data pack (`manifest.json`): what the pack is, who signed it, and,
//! for every set, its version, file, hash, number of rows and the sources it was made from. The
//! JSON Schema of the manifest is the schema of [`PackManifest`] (the crate's
//! `docs/oblikdata.schema.json`, which a test keeps equal to it).

use std::cmp::Ordering;
use std::fmt;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// The format marker expected in `format`.
pub const FORMAT: &str = "oblikdata";

/// The version of the container and of the manifest this build reads (`formatVersion`).
pub const FORMAT_VERSION: u32 = 1;

/// The manifest of a pack (`manifest.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(title = "Маніфест пакета довідкових даних (.oblikdata)")]
pub struct PackManifest {
    /// The format marker: `oblikdata`.
    pub format: String,
    /// The version of the container and of the manifest; this build reads `1`.
    pub format_version: u32,
    /// The code of the pack: `ua-classifiers` (`^[a-z0-9]+(-[a-z0-9]+)*$`).
    pub pack: String,
    /// The version of the pack, `YYYY.MM.N` ([`CalVer`]).
    pub version: String,
    /// The title of the pack on the screen «Довідкові дані».
    pub title: String,
    /// When the pack was made, UTC (`2026-12-20T10:00:00Z`).
    pub created: String,
    /// The data were checked against their sources as of this date.
    pub checked_through: NaiveDate,
    /// What the pack needs of the program.
    pub requires: Requires,
    /// The key that signed the manifest (`manifest.sig`, [`super::keys`]).
    pub key_id: String,
    /// The licence of the pack, an SPDX expression.
    pub license: String,
    /// The sets of the pack, at least one.
    pub sets: Vec<SetEntry>,
}

/// What a pack needs of the program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Requires {
    /// The least version of `ledgerd` that reads the pack (semver `X.Y.Z`).
    pub ledgerd: String,
}

/// A set of a pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetEntry {
    /// The code of the set, `<module>.<snake_case>`: the one a module declares
    /// (`ModuleBuilder::reference_sets`).
    pub code: String,
    /// The version of the set's row schema.
    pub schema: u32,
    /// The version of the set's content, `YYYY.MM.N`, raised only when the content changes.
    pub version: String,
    /// The title of the set.
    pub title: String,
    /// The part of the set: `sets/<code>.jsonl`.
    pub file: String,
    /// SHA-256 of the bytes of the part, hex.
    pub sha256: String,
    /// The number of rows in the part.
    pub rows: u64,
    /// Where the data come from, at least one.
    pub sources: Vec<Source>,
}

/// A source of a set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Source {
    /// The title of the source.
    pub title: String,
    /// The act that approved the classifier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub act: Option<String>,
    /// Where it was taken.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// When it was taken.
    pub retrieved: NaiveDate,
    /// SHA-256 of the primary file, hex.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// How it was normalized.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// A version `YYYY.MM.N` of a pack or of a set: compared component by component as numbers
/// (`2026.12.10` is newer than `2026.12.9`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CalVer {
    pub year: u32,
    pub month: u32,
    pub n: u32,
}

impl CalVer {
    /// The version of a text `YYYY.MM.N`; `None` for any other text.
    pub fn parse(text: &str) -> Option<CalVer> {
        let mut parts = text.split('.');
        let (Some(year), Some(month), Some(n), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return None;
        };
        let num = |p: &str| -> Option<u32> {
            if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            // saturate: a part out of range is no version
            p.parse().ok()
        };
        let v = CalVer {
            year: num(year)?,
            month: num(month)?,
            n: num(n)?,
        };
        // not-a-norm: technical: the four digits of a year and the twelve months of a calendar version
        (year.len() == 4 && (1..=12).contains(&v.month)).then_some(v)
    }
}

impl Ord for CalVer {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.year, self.month, self.n).cmp(&(other.year, other.month, other.n))
    }
}

impl PartialOrd for CalVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for CalVer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{:02}.{}", self.year, self.month, self.n)
    }
}

/// Whether `code` is a code of a pack: `^[a-z0-9]+(-[a-z0-9]+)*$`.
pub fn is_pack_code(code: &str) -> bool {
    !code.is_empty()
        && code.split('-').all(|p| {
            !p.is_empty()
                && p.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

/// Whether `code` is a code of a set: `<module>.<snake_case>`.
pub fn is_set_code(code: &str) -> bool {
    let snake = |p: &str| {
        !p.is_empty()
            && p.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            && p.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
    };
    code.split_once('.')
        .is_some_and(|(module, name)| snake(module) && snake(name))
}

/// The version `X.Y.Z` of a program as numbers (a suffix after `-` or `+` is dropped); `None`
/// when it is not one.
pub fn semver(text: &str) -> Option<(u64, u64, u64)> {
    // saturate: a version without a suffix is the whole text
    // saturate: `split` gives at least one part
    let core = text.split(['-', '+']).next().unwrap_or_default();
    let mut parts = core.split('.');
    let (Some(a), Some(b), Some(c), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    Some((a.parse().ok()?, b.parse().ok()?, c.parse().ok()?))
}

/// The JSON Schema of the manifest (`docs/oblikdata.schema.json` of the crate).
pub fn schema() -> serde_json::Value {
    // saturate: a schema of schemars always converts to JSON
    serde_json::to_value(schemars::schema_for!(PackManifest)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_versions_compare_as_numbers() {
        let v = |t| CalVer::parse(t).unwrap();
        assert!(v("2026.12.10") > v("2026.12.9"));
        assert!(v("2027.01.1") > v("2026.12.9"));
        assert_eq!(v("2026.12.1").to_string(), "2026.12.1");
        for bad in [
            "2026.12",
            "2026.13.1",
            "26.12.1",
            "2026.12.1.1",
            "2026.12.x",
            "",
        ] {
            assert!(CalVer::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn codes_of_packs_and_sets() {
        assert!(is_pack_code("ua-classifiers"));
        assert!(!is_pack_code("ua--classifiers"));
        assert!(!is_pack_code("UA"));
        assert!(is_set_code("engine.kved"));
        assert!(is_set_code("statements.kved_nace"));
        assert!(!is_set_code("kved"));
        assert!(!is_set_code("engine.Kved"));
        assert_eq!(semver("0.23.0"), Some((0, 23, 0)));
        assert_eq!(semver("0.23.0-dev"), Some((0, 23, 0)));
        assert_eq!(semver("0.23"), None);
    }

    /// The schema published next to the crate is the schema of the type.
    #[test]
    fn the_published_schema_is_the_schema_of_the_type() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/docs/oblikdata.schema.json");
        let want = serde_json::to_string_pretty(&schema()).unwrap() + "\n";
        if std::env::var_os("SCHEMA_UPDATE").is_some() {
            std::fs::create_dir_all(concat!(env!("CARGO_MANIFEST_DIR"), "/docs")).unwrap();
            std::fs::write(path, &want).unwrap();
        }
        let have = std::fs::read_to_string(path).unwrap_or_default();
        assert_eq!(
            have, want,
            "docs/oblikdata.schema.json differs: SCHEMA_UPDATE=1 cargo test -p engine --lib reference"
        );
    }
}
