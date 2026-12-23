//! The pack store of an installation: every pack the server found, checked once, with its outcome
//! (accepted, needs a newer program, or rejected with the reason), and the newest version of each
//! set among the accepted packs. The core does not know the file system: the server reads the
//! locations and passes in the files ([`PackStore::from_files`]), and the tests provide their own
//! store.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::keys::TrustedKeys;
use super::manifest::{CalVer, SetEntry, semver};
use super::pack::{PackFile, SetRow, Unsigned};

/// What became of a file of the store.
#[derive(Debug, Clone)]
pub enum Outcome {
    /// Read and checked: its sets may be applied.
    Ready(Arc<PackFile>),
    /// Read, but made for a newer program (`requires.ledgerd`): kept, not applied.
    NeedsProgram {
        pack: Arc<PackFile>,
        version: String,
    },
    /// Not read: the reason.
    Refused(String),
}

/// A file of the store.
#[derive(Debug, Clone)]
pub struct StoreEntry {
    /// Where it came from: the file name.
    pub origin: String,
    pub outcome: Outcome,
}

/// The newest version of a set among the packs taken.
#[derive(Debug, Clone, Copy)]
pub struct LatestSet<'a> {
    pub pack: &'a Arc<PackFile>,
    pub entry: &'a SetEntry,
    pub version: CalVer,
    pub rows: &'a [SetRow],
}

/// The packs of an installation.
#[derive(Debug, Clone, Default)]
pub struct PackStore {
    entries: Vec<StoreEntry>,
}

impl PackStore {
    /// No pack.
    pub fn empty() -> Self {
        PackStore::default()
    }

    /// The store of the files `(name, bytes)`: each read with `keys` ([`PackFile::open`]) and
    /// compared with `program` (the version of this build, `requires.ledgerd`).
    pub fn from_files(
        files: impl IntoIterator<Item = (String, Vec<u8>)>,
        keys: &TrustedKeys,
        unsigned: Unsigned,
        program: &str,
    ) -> Self {
        let mut entries = Vec::new();
        for (origin, bytes) in files {
            let outcome = match PackFile::open(&bytes, keys, unsigned) {
                Err(e) => {
                    tracing::warn!(%origin, "пакет довідкових даних відхилено: {e}");
                    Outcome::Refused(e.0)
                }
                Ok(pack) => {
                    let needs = &pack.manifest.requires.ledgerd;
                    if semver(needs) > semver(program) {
                        Outcome::NeedsProgram {
                            version: needs.clone(),
                            pack: Arc::new(pack),
                        }
                    } else {
                        Outcome::Ready(Arc::new(pack))
                    }
                }
            };
            entries.push(StoreEntry { origin, outcome });
        }
        PackStore { entries }
    }

    /// Every file of the store, in the order given.
    pub fn entries(&self) -> &[StoreEntry] {
        &self.entries
    }

    /// Whether no pack was accepted.
    pub fn is_empty(&self) -> bool {
        !self
            .entries
            .iter()
            .any(|e| matches!(e.outcome, Outcome::Ready(_)))
    }

    /// The newest version of every set among the accepted packs, by set code; of two packs with the
    /// same set version, the newer pack wins.
    pub fn latest(&self) -> BTreeMap<&str, LatestSet<'_>> {
        let mut out: BTreeMap<&str, LatestSet<'_>> = BTreeMap::new();
        for e in &self.entries {
            let Outcome::Ready(pack) = &e.outcome else {
                continue;
            };
            for entry in &pack.manifest.sets {
                let Some(version) = CalVer::parse(&entry.version) else {
                    continue;
                };
                let newer = out
                    .get(entry.code.as_str())
                    .is_none_or(|have| (version, pack.version) > (have.version, have.pack.version));
                if newer {
                    out.insert(
                        entry.code.as_str(),
                        LatestSet {
                            pack,
                            entry,
                            version,
                            rows: pack.rows(&entry.code),
                        },
                    );
                }
            }
        }
        out
    }

    /// The store an application gets when its builder is given none
    /// (`AppBuilder::reference_packs`): in a test build (`test-stubs`) the crate's test pack (or
    /// the packs of `OBLIK_DATA_PACKS`), otherwise no pack. The server always gives its own.
    pub fn fallback() -> Arc<PackStore> {
        #[cfg(any(test, feature = "test-stubs"))]
        {
            Self::test()
        }
        #[cfg(not(any(test, feature = "test-stubs")))]
        {
            Arc::new(PackStore::empty())
        }
    }

    /// The store for tests: the packs in the folder `OBLIK_DATA_PACKS` if it is set (the full pack
    /// can be given there; unsigned packs are accepted with `OBLIK_ALLOW_UNSIGNED_PACKS=1`),
    /// otherwise the crate's test pack (`testdata/ua-classifiers-test.oblikdata`, signed with the
    /// test key). Read once per process.
    #[cfg(any(test, feature = "test-stubs"))]
    pub fn test() -> Arc<PackStore> {
        static STORE: std::sync::OnceLock<Arc<PackStore>> = std::sync::OnceLock::new();
        Arc::clone(STORE.get_or_init(|| {
            let keys = TrustedKeys::with_test_key();
            let program = env!("CARGO_PKG_VERSION");
            if let Some(dir) = std::env::var_os("OBLIK_DATA_PACKS").filter(|d| !d.is_empty()) {
                let unsigned = if std::env::var("OBLIK_ALLOW_UNSIGNED_PACKS").as_deref() == Ok("1")
                {
                    Unsigned::Allow
                } else {
                    Unsigned::Refuse
                };
                let files = read_dir(std::path::Path::new(&dir));
                return Arc::new(PackStore::from_files(files, &keys, unsigned, program));
            }
            Arc::new(PackStore::from_files(
                [(TEST_PACK_NAME.to_string(), TEST_PACK.to_vec())],
                &keys,
                Unsigned::Refuse,
                program,
            ))
        }))
    }
}

/// The file name of the crate's test pack.
pub const TEST_PACK_NAME: &str = "ua-classifiers-test.oblikdata";

/// The bytes of the test pack (`testdata/ua-classifiers-test.oblikdata`).
#[cfg(any(test, feature = "test-stubs"))]
pub const TEST_PACK: &[u8] = include_bytes!("../../../testdata/ua-classifiers-test.oblikdata");

/// The `*.oblikdata` files of a folder as `(name, bytes)`, sorted by name; a missing folder or an
/// unreadable file contributes nothing.
pub fn read_dir(dir: &std::path::Path) -> Vec<(String, Vec<u8>)> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<(String, Vec<u8>)> = read
        .filter_map(std::result::Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "oblikdata"))
        .filter_map(|p| {
            let bytes = std::fs::read(&p).ok()?;
            Some((p.file_name()?.to_string_lossy().into_owned(), bytes))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}
