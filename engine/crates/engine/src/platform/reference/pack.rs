//! The `.oblikdata` file: a ZIP of exactly `manifest.json`, `manifest.sig` and the
//! `sets/<code>.jsonl` parts that the manifest names. One function reads it ([`PackFile::open`])
//! and checks the container against `DATA_PACK_LIMITS`, then the manifest, the signature, the hash
//! and row count of every part, and the rows themselves (their envelope, their order,
//! non-overlapping dates for one key). A module's own checks of the rows of its set run when the
//! set is applied ([`super::admit`]).
//!
//! [`write_pack`] makes the file, for the builder of a release's reference data and for the tests.

use std::collections::BTreeMap;
use std::io::{Cursor, Write as _};

use chrono::NaiveDate;
use ed25519_dalek::Signer as _;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::keys::TrustedKeys;
use super::manifest::{self, CalVer, FORMAT, FORMAT_VERSION, PackManifest};
use crate::platform::zip::{Limits, read_zip};

/// The limits of a pack: at most 64 parts, each part ≤ 32 MiB, all together ≤ 128 MiB.
pub const DATA_PACK_LIMITS: Limits = Limits {
    entries: 64,
    entry_bytes: 32 * 1024 * 1024,
    total_bytes: 128 * 1024 * 1024,
    ratio: 200,
    ratio_from: 1024 * 1024,
};

/// The name of the manifest in the container.
pub const MANIFEST: &str = "manifest.json";
/// The name of the signature in the container.
pub const SIGNATURE: &str = "manifest.sig";

/// A row of a set; every set uses the same envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetRow {
    /// The stable key: the code of the classifier, the alpha-2 of a country, the МФО …; with
    /// [`SetRow::valid_from`] for a table of several rows of a key.
    pub key: String,
    /// The first day the row is in force (`None`: no lower bound).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_from: Option<NaiveDate>,
    /// The last day the row is in force (`None`: still in force).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_to: Option<NaiveDate>,
    /// The name (of the card, for a catalog).
    #[serde(default)]
    pub name: String,
    /// The fields of the set's row type.
    #[serde(default)]
    pub data: serde_json::Map<String, serde_json::Value>,
}

impl SetRow {
    /// A row with the key `key`, the name `name` and the data of the typed row `data` of the set
    /// (the type of [`super::ReferenceSetDef::rows`]), always in force. A row whose data is not an
    /// object (not a struct) is an error.
    pub fn of<T: serde::Serialize>(key: &str, name: &str, data: &T) -> crate::Result<Self> {
        let serde_json::Value::Object(data) = serde_json::to_value(data)? else {
            return Err(crate::Error::internal(format!(
                "рядок «{key}» набору довідкових даних — не об'єкт"
            )));
        };
        Ok(Self {
            key: key.into(),
            valid_from: None,
            valid_to: None,
            name: name.into(),
            data,
        })
    }

    /// Whether the row is in force on `on`.
    pub fn in_force(&self, on: NaiveDate) -> bool {
        self.valid_from.is_none_or(|f| f <= on) && self.valid_to.is_none_or(|t| on <= t)
    }

    /// The value of the data field `name` as text (`""` if it is missing or not text).
    pub fn text(&self, name: &str) -> &str {
        self.data
            .get(name)
            .and_then(|v| v.as_str())
            // saturate: a field the set does not fill reads as no text
            .unwrap_or_default()
    }
}

/// Why a pack cannot be read; the text is meant for the administrator.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
#[repr(transparent)]
pub struct PackError(pub String);

fn err(text: impl Into<String>) -> PackError {
    PackError(text.into())
}

/// Whether a pack without a valid signature is taken: only by a setting of the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unsigned {
    Refuse,
    Allow,
}

/// A pack that has been read: its manifest, the key that signed it (`None` for an unsigned pack
/// accepted by a server setting) and the rows of every set.
#[derive(Debug, Clone)]
pub struct PackFile {
    pub manifest: PackManifest,
    /// The version of the pack.
    pub version: CalVer,
    /// The `keyId` of the valid signature; `None` if unsigned.
    pub signed_by: Option<String>,
    /// The rows of each set by its code, in file order.
    pub sets: BTreeMap<String, Vec<SetRow>>,
}

impl PackFile {
    /// Reads and checks the pack of `bytes` (the container, the manifest, the signature, the
    /// parts and the rows).
    pub fn open(
        bytes: &[u8],
        keys: &TrustedKeys,
        unsigned: Unsigned,
    ) -> Result<PackFile, PackError> {
        let mut zip = read_zip(bytes, DATA_PACK_LIMITS).map_err(|e| err(e.to_string()))?;
        let manifest_bytes = zip
            .part(MANIFEST)
            .map_err(|e| err(e.to_string()))?
            .ok_or_else(|| err("у пакеті немає manifest.json"))?;
        let manifest = parse_manifest(&manifest_bytes)?;
        let version = CalVer::parse(&manifest.version).ok_or_else(|| {
            err(format!(
                "версія пакета «{}» не у формі РРРР.ММ.N",
                manifest.version
            ))
        })?;
        // The parts: exactly the manifest, its signature and the sets it names.
        let mut expected: Vec<&str> = vec![MANIFEST, SIGNATURE];
        expected.extend(manifest.sets.iter().map(|s| s.file.as_str()));
        let files = zip.files().map_err(|e| err(e.to_string()))?;
        for (name, _) in &files {
            if !expected.contains(&name.as_str()) {
                return Err(err(format!("у пакеті зайва частина «{name}»")));
            }
        }
        let part = |name: &str| files.iter().find(|(n, _)| n == name).map(|(_, b)| b);
        let signed_by = match part(SIGNATURE) {
            Some(sig) => match keys.verify(&manifest.key_id, &manifest_bytes, sig) {
                Ok(()) => Some(manifest.key_id.clone()),
                Err(why) if unsigned == Unsigned::Allow => {
                    tracing::warn!(pack = %manifest.pack, "непідписаний пакет довідкових даних: {why}");
                    None
                }
                Err(why) => return Err(err(format!("підпис пакета недійсний: {why}"))),
            },
            None if unsigned == Unsigned::Allow => None,
            None => return Err(err("у пакеті немає підпису manifest.sig")),
        };
        let mut sets = BTreeMap::new();
        for entry in &manifest.sets {
            let bytes = part(&entry.file)
                .ok_or_else(|| err(format!("у пакеті немає частини «{}»", entry.file)))?;
            if sha256_hex(bytes) != entry.sha256 {
                return Err(err(format!(
                    "хеш частини «{}» не збігається з маніфестом",
                    entry.file
                )));
            }
            let rows = parse_rows(&entry.code, bytes)?;
            // saturate: more rows than u64 can hold differ from any count in the manifest
            if u64::try_from(rows.len()).ok() != Some(entry.rows) {
                return Err(err(format!(
                    "набір «{}»: рядків {} замість {} за маніфестом",
                    entry.code,
                    rows.len(),
                    entry.rows
                )));
            }
            sets.insert(entry.code.clone(), rows);
        }
        Ok(PackFile {
            manifest,
            version,
            signed_by,
            sets,
        })
    }

    /// The rows of the set `code`.
    pub fn rows(&self, code: &str) -> &[SetRow] {
        // saturate: a set that is not in the pack has no rows
        self.sets.get(code).map_or(&[], Vec::as_slice)
    }
}

/// The manifest of `bytes`: its form, the format, the codes, the versions, the parts.
fn parse_manifest(bytes: &[u8]) -> Result<PackManifest, PackError> {
    // The format first: a newer pack may have fields this build does not know.
    let raw: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|e| err(format!("маніфест пакета пошкоджений: {e}")))?;
    if raw.get("format").and_then(|v| v.as_str()) != Some(FORMAT) {
        return Err(err("це не пакет довідкових даних (format ≠ oblikdata)"));
    }
    match raw.get("formatVersion").and_then(serde_json::Value::as_u64) {
        Some(v) if v > u64::from(FORMAT_VERSION) => {
            return Err(err("Пакет новішого формату: оновіть програму"));
        }
        Some(_) | None => {}
    }
    let m: PackManifest = serde_json::from_value(raw)
        .map_err(|e| err(format!("маніфест пакета пошкоджений: {e}")))?;
    if m.format_version == 0 {
        return Err(err("маніфест пакета: версія формату має бути ≥ 1"));
    }
    if !manifest::is_pack_code(&m.pack) {
        return Err(err(format!("код пакета «{}» недопустимий", m.pack)));
    }
    if manifest::semver(&m.requires.ledgerd).is_none() {
        return Err(err(format!(
            "маніфест пакета: requires.ledgerd «{}» не є версією X.Y.Z",
            m.requires.ledgerd
        )));
    }
    if m.sets.is_empty() {
        return Err(err("у пакеті немає жодного набору"));
    }
    let mut seen = std::collections::BTreeSet::new();
    for s in &m.sets {
        if !manifest::is_set_code(&s.code) {
            return Err(err(format!("код набору «{}» недопустимий", s.code)));
        }
        if !seen.insert(s.code.as_str()) {
            return Err(err(format!("набір «{}» у маніфесті двічі", s.code)));
        }
        if s.file != format!("sets/{}.jsonl", s.code) {
            return Err(err(format!(
                "набір «{}»: частина має бути sets/{}.jsonl",
                s.code, s.code
            )));
        }
        if CalVer::parse(&s.version).is_none() {
            return Err(err(format!(
                "набір «{}»: версія «{}» не у формі РРРР.ММ.N",
                s.code, s.version
            )));
        }
        if s.schema == 0 || s.sources.is_empty() {
            return Err(err(format!(
                "набір «{}»: потрібні schema ≥ 1 і хоча б одне джерело",
                s.code
            )));
        }
    }
    Ok(m)
}

/// The rows of a part (JSON Lines): each parses, sorted by `key`, then by `validFrom`; the dates
/// of one key do not overlap.
pub fn parse_rows(set: &str, bytes: &[u8]) -> Result<Vec<SetRow>, PackError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| err(format!("набір «{set}»: частина не в UTF-8")))?;
    let mut rows: Vec<SetRow> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if line.is_empty() {
            continue;
        }
        let row: SetRow = serde_json::from_str(line)
            .map_err(|e| err(format!("набір «{set}», рядок {}: {e}", i + 1)))?;
        rows.push(row);
    }
    check_order(set, &rows)?;
    Ok(rows)
}

/// The rows are sorted by key and date, and the dates of one key do not overlap.
pub fn check_order(set: &str, rows: &[SetRow]) -> Result<(), PackError> {
    for r in rows {
        if let (Some(from), Some(to)) = (r.valid_from, r.valid_to)
            && to < from
        {
            return Err(err(format!(
                "набір «{set}»: рядок «{}» діє до дати, ранішої за початок",
                r.key
            )));
        }
    }
    for pair in rows.windows(2) {
        let [a, b] = pair else { continue };
        if a.key > b.key {
            return Err(err(format!(
                "набір «{set}»: рядки не впорядковано за ключем («{}» перед «{}»)",
                a.key, b.key
            )));
        }
        if a.key == b.key {
            // Two rows of one key: the earlier must end before the later starts.
            let ends_before = match (a.valid_to, b.valid_from) {
                (Some(to), Some(from)) => to < from,
                (None, Some(_)) | (Some(_), None) | (None, None) => false,
            };
            if a.valid_from >= b.valid_from || !ends_before {
                return Err(err(format!(
                    "набір «{set}»: дати дії рядків ключа «{}» перетинаються",
                    a.key
                )));
            }
        }
    }
    Ok(())
}

/// SHA-256 of `bytes`, hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// The bytes of a part: one row per line, in the order given.
pub fn rows_bytes(rows: &[SetRow]) -> Result<Vec<u8>, PackError> {
    let mut out = Vec::new();
    for r in rows {
        let line = serde_json::to_string(r).map_err(|e| err(e.to_string()))?;
        out.extend_from_slice(line.as_bytes());
        out.push(b'\n');
    }
    Ok(out)
}

/// Makes a pack: `manifest` with its sets in the order of `sets` (the `file`, `sha256` and `rows`
/// of each are written here), the parts, and the signature made with `signer` (`None`: an unsigned
/// pack). The same input gives the same bytes, since the parts carry no time.
pub fn write_pack(
    mut manifest: PackManifest,
    sets: &[(String, Vec<SetRow>)],
    signer: Option<&ed25519_dalek::SigningKey>,
) -> Result<Vec<u8>, PackError> {
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    for (code, rows) in sets {
        check_order(code, rows)?;
        let bytes = rows_bytes(rows)?;
        let entry = manifest
            .sets
            .iter_mut()
            .find(|s| &s.code == code)
            .ok_or_else(|| err(format!("набору «{code}» немає в маніфесті")))?;
        entry.file = format!("sets/{code}.jsonl");
        entry.sha256 = sha256_hex(&bytes);
        entry.rows = u64::try_from(rows.len()).map_err(|e| err(e.to_string()))?;
        parts.push((entry.file.clone(), bytes));
    }
    let manifest_bytes = serde_json::to_vec_pretty(&manifest).map_err(|e| err(e.to_string()))?;
    let mut w = ::zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = ::zip::write::SimpleFileOptions::default()
        .compression_method(::zip::CompressionMethod::Deflated)
        .last_modified_time(::zip::DateTime::default());
    let mut put = |name: &str, bytes: &[u8]| -> Result<(), PackError> {
        w.start_file(name, opts).map_err(|e| err(e.to_string()))?;
        w.write_all(bytes).map_err(|e| err(e.to_string()))
    };
    put(MANIFEST, &manifest_bytes)?;
    if let Some(key) = signer {
        put(SIGNATURE, &key.sign(&manifest_bytes).to_bytes())?;
    }
    for (name, bytes) in &parts {
        put(name, bytes)?;
    }
    Ok(w.finish().map_err(|e| err(e.to_string()))?.into_inner())
}

#[cfg(test)]
mod tests {
    use super::super::keys::{TEST_KEY_ID, test_signing_key};
    use super::super::manifest::{Requires, SetEntry, Source};
    use super::*;

    fn row(key: &str, from: Option<&str>, to: Option<&str>) -> SetRow {
        SetRow {
            key: key.into(),
            valid_from: from.map(|d| d.parse().unwrap()),
            valid_to: to.map(|d| d.parse().unwrap()),
            name: format!("назва {key}"),
            data: serde_json::Map::new(),
        }
    }

    fn manifest(codes: &[&str]) -> PackManifest {
        PackManifest {
            format: FORMAT.into(),
            format_version: 1,
            pack: "ua-test".into(),
            version: "2026.12.1".into(),
            title: "Тест".into(),
            created: "2026-12-20T10:00:00Z".into(),
            checked_through: "2026-12-15".parse().unwrap(),
            requires: Requires {
                ledgerd: "0.1.0".into(),
            },
            key_id: TEST_KEY_ID.into(),
            license: "LicenseRef-Test".into(),
            sets: codes
                .iter()
                .map(|c| SetEntry {
                    code: (*c).into(),
                    schema: 1,
                    version: "2026.12.1".into(),
                    title: (*c).into(),
                    file: String::new(),
                    sha256: String::new(),
                    rows: 0,
                    sources: vec![Source {
                        title: "джерело".into(),
                        act: None,
                        url: None,
                        retrieved: "2026-12-01".parse().unwrap(),
                        sha256: None,
                        note: None,
                    }],
                })
                .collect(),
        }
    }

    fn sets() -> Vec<(String, Vec<SetRow>)> {
        vec![(
            "engine.x".into(),
            vec![
                row("A", None, None),
                row("B", Some("2020-01-01"), Some("2025-12-31")),
                row("B", Some("2026-01-01"), None),
            ],
        )]
    }

    fn signed() -> Vec<u8> {
        write_pack(manifest(&["engine.x"]), &sets(), Some(&test_signing_key())).unwrap()
    }

    fn open(bytes: &[u8]) -> Result<PackFile, PackError> {
        PackFile::open(bytes, &TrustedKeys::with_test_key(), Unsigned::Refuse)
    }

    /// The parts of a pack, to tamper with.
    fn parts(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
        read_zip(bytes, DATA_PACK_LIMITS).unwrap().files().unwrap()
    }

    fn zip_of(parts: &[(String, Vec<u8>)]) -> Vec<u8> {
        let mut w = ::zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts = ::zip::write::SimpleFileOptions::default();
        for (name, bytes) in parts {
            w.start_file(name.as_str(), opts).unwrap();
            w.write_all(bytes).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    #[test]
    fn a_signed_pack_reads_back() {
        let bytes = signed();
        assert_eq!(bytes, signed(), "the same input makes the same bytes");
        let p = open(&bytes).unwrap();
        assert_eq!(p.signed_by.as_deref(), Some(TEST_KEY_ID));
        assert_eq!(p.version.to_string(), "2026.12.1");
        assert_eq!(p.rows("engine.x"), sets()[0].1.as_slice());
        assert_eq!(p.manifest.sets[0].rows, 3);
        assert!(p.rows("engine.y").is_empty());
    }

    #[test]
    fn a_pack_signed_by_another_key_or_unsigned_is_refused() {
        let other = crate::platform::reference::keys::signing_key(&[7; 32]);
        let bytes = write_pack(manifest(&["engine.x"]), &sets(), Some(&other)).unwrap();
        assert!(open(&bytes).unwrap_err().0.contains("недійсний"));
        let unsigned = write_pack(manifest(&["engine.x"]), &sets(), None).unwrap();
        assert!(open(&unsigned).unwrap_err().0.contains("manifest.sig"));
        // The server setting that allows unsigned packs accepts both, as unsigned.
        for b in [&bytes, &unsigned] {
            let p = PackFile::open(b, &TrustedKeys::with_test_key(), Unsigned::Allow).unwrap();
            assert_eq!(p.signed_by, None);
        }
        // an unknown key
        let mut m = manifest(&["engine.x"]);
        m.key_id = "nobody".into();
        let bytes = write_pack(m, &sets(), Some(&test_signing_key())).unwrap();
        assert!(open(&bytes).unwrap_err().0.contains("невідомий"));
    }

    #[test]
    fn a_changed_part_or_manifest_is_refused() {
        let mut p = parts(&signed());
        let set = p
            .iter_mut()
            .find(|(n, _)| n == "sets/engine.x.jsonl")
            .unwrap();
        set.1.extend_from_slice(b"{\"key\":\"C\"}\n");
        assert!(open(&zip_of(&p)).unwrap_err().0.contains("хеш"));
        let mut p = parts(&signed());
        let m = p.iter_mut().find(|(n, _)| n == MANIFEST).unwrap();
        m.1 = String::from_utf8(m.1.clone())
            .unwrap()
            .replace("Тест", "Інше")
            .into_bytes();
        assert!(open(&zip_of(&p)).unwrap_err().0.contains("підпис"));
        // an extra part
        let mut p = parts(&signed());
        p.push(("extra.txt".into(), b"x".to_vec()));
        assert!(open(&zip_of(&p)).unwrap_err().0.contains("зайва"));
        // not a zip
        assert!(open(b"not a zip").is_err());
        // a broken manifest
        let mut p = parts(&signed());
        p.iter_mut().find(|(n, _)| n == MANIFEST).unwrap().1 = b"{".to_vec();
        assert!(open(&zip_of(&p)).unwrap_err().0.contains("пошкоджений"));
    }

    #[test]
    fn the_rows_of_the_manifest_are_counted() {
        let mut m = manifest(&["engine.x"]);
        let bytes = write_pack(m.clone(), &sets(), Some(&test_signing_key())).unwrap();
        let mut good = parts(&bytes);
        // The manifest says 2 rows: re-sign a manifest with the wrong count.
        m.sets[0].file = "sets/engine.x.jsonl".into();
        m.sets[0].sha256 = sha256_hex(&rows_bytes(&sets()[0].1).unwrap());
        m.sets[0].rows = 2;
        let mb = serde_json::to_vec_pretty(&m).unwrap();
        let sig = test_signing_key().sign(&mb).to_bytes().to_vec();
        for (n, b) in good.iter_mut() {
            if n == MANIFEST {
                *b = mb.clone();
            }
            if n == SIGNATURE {
                *b = sig.clone();
            }
        }
        assert!(
            open(&zip_of(&good))
                .unwrap_err()
                .0
                .contains("рядків 3 замість 2")
        );
    }

    #[test]
    fn a_newer_format_asks_to_update_the_program() {
        let mut p = parts(&signed());
        let m = p.iter_mut().find(|(n, _)| n == MANIFEST).unwrap();
        m.1 = String::from_utf8(m.1.clone())
            .unwrap()
            .replace(
                "\"formatVersion\": 1",
                "\"formatVersion\": 2, \"newField\": 1",
            )
            .into_bytes();
        assert_eq!(
            open(&zip_of(&p)).unwrap_err().0,
            "Пакет новішого формату: оновіть програму"
        );
    }

    #[test]
    fn overlapping_dates_or_unsorted_rows_are_refused() {
        let bad = [
            vec![row("B", None, None), row("A", None, None)],
            vec![
                row("B", Some("2020-01-01"), None),
                row("B", Some("2026-01-01"), None),
            ],
            vec![
                row("B", Some("2020-01-01"), Some("2026-06-30")),
                row("B", Some("2026-01-01"), None),
            ],
            vec![
                row("A", Some("2026-01-01"), Some("2025-01-01")),
                row("B", None, None),
            ],
        ];
        for rows in bad {
            assert!(check_order("engine.x", &rows).is_err(), "{rows:?}");
        }
        // An unknown field of the envelope.
        assert!(parse_rows("engine.x", b"{\"key\":\"A\",\"extra\":1}\n").is_err());
    }

    #[test]
    fn the_part_has_the_name_of_the_set() {
        let mut m = manifest(&["engine.x"]);
        m.sets[0].code = "Engine.X".into();
        let bytes = write_pack(
            m,
            &[("Engine.X".into(), Vec::new())],
            Some(&test_signing_key()),
        );
        assert!(
            open(&bytes.unwrap())
                .unwrap_err()
                .0
                .contains("недопустимий")
        );
    }
}
