//! Where the server finds reference data packs. It reads every location, checks each pack once and
//! gives the store to the application (`App::set_reference_packs`) before any database is opened.
//! In order:
//!
//! 1. the folder of [`DIR_ENV`] (`OBLIK_DATA_PACKS`; `/packs` in the image of the stand, like
//!    `OBLIK_DEMO_IMAGES` of the demo databases);
//! 2. `data/packs/` of the program (the official archive, beside `data/demo/`): next to the
//!    executable, in the resources of a macOS application ([`crate::paths::program_data_dir`]);
//! 3. `<тека даних>/packs/`, where «Завантажити з файлу» puts packs ([`upload`]).
//!
//! A pack without a valid signature of a trusted key is rejected unless [`UNSIGNED_ENV`]
//! (`OBLIK_ALLOW_UNSIGNED_PACKS=1`, a setting of the server, never of the interface) admits it as
//! unsigned. With no pack at all the program still works, and the review says «Довідкові дані не
//! завантажено». In a test build with every location empty, the engine's test pack is used
//! ([`engine::platform::reference::PackStore::fallback`]).

use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use engine::platform::reference::{PackFile, PackStore, TrustedKeys, Unsigned, store::read_dir};

/// The variable that sets a pack folder (read before `data/packs` next to `ledgerd`).
pub const DIR_ENV: &str = "OBLIK_DATA_PACKS";
/// `OBLIK_ALLOW_UNSIGNED_PACKS=1`: a pack without a valid signature is taken as unsigned.
pub const UNSIGNED_ENV: &str = "OBLIK_ALLOW_UNSIGNED_PACKS";
/// The pack folder inside a data directory.
pub const PACKS_DIR: &str = "packs";
/// The largest file «Завантажити з файлу» accepts: its base64 (4/3 of it) fits in a call body
/// ([`crate::MAX_BODY_BYTES`], 32 MiB). The full pack is under a megabyte.
pub const MAX_UPLOAD: usize = 16 * 1024 * 1024;

/// The data directory of this process: its `packs/` is the third place.
static DATA_DIR: RwLock<Option<PathBuf>> = RwLock::new(None);

/// Makes `root` the data directory whose `packs/` is read ([`places`]).
pub fn use_data_dir(root: &Path) {
    if let Ok(mut d) = DATA_DIR.write() {
        *d = Some(root.to_path_buf());
    }
}

/// The pack folder of this process's data directory.
pub fn data_packs_dir() -> Option<PathBuf> {
    DATA_DIR
        .read()
        // saturate: a poisoned lock is no data directory set
        .ok()
        .and_then(|d| d.clone())
        .map(|d| d.join(PACKS_DIR))
}

/// Whether unsigned packs are taken.
pub fn unsigned() -> Unsigned {
    if std::env::var(UNSIGNED_ENV).as_deref() == Ok("1") {
        Unsigned::Allow
    } else {
        Unsigned::Refuse
    }
}

/// The pack locations in order (a missing one is skipped when read).
pub fn places() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(dir) = std::env::var_os(DIR_ENV).filter(|d| !d.is_empty()) {
        out.push(PathBuf::from(dir));
    }
    if let Some(data) = crate::paths::program_data_dir() {
        out.push(data.join(PACKS_DIR));
    }
    if let Some(dir) = data_packs_dir() {
        out.push(dir);
    }
    out
}

/// The official pack keys (plus the test key in a test build).
pub fn keys() -> TrustedKeys {
    TrustedKeys::of_build()
}

/// The store built from every location; if none is found, the engine's fallback (the test pack in a
/// test build, nothing in a release).
pub fn load() -> Arc<PackStore> {
    let mut files = Vec::new();
    for dir in places() {
        files.extend(read_dir(&dir));
    }
    if files.is_empty() {
        return PackStore::fallback();
    }
    Arc::new(PackStore::from_files(
        files,
        &keys(),
        unsigned(),
        env!("CARGO_PKG_VERSION"),
    ))
}

/// Gives `app` the current pack store (at startup and after an upload).
pub fn install(app: &engine::App) {
    app.set_reference_packs(load());
}

/// «Завантажити з файлу»: checks that the file is a pack, copies it to the data directory's
/// `packs/` as `<pack>-<version>.oblikdata` and gives the application a fresh store. Returns the
/// pack read.
pub fn upload(app: &engine::App, bytes: &[u8]) -> Result<PackFile, String> {
    if bytes.len() > MAX_UPLOAD {
        return Err(format!(
            "файл більший за {} МіБ",
            MAX_UPLOAD / (1024 * 1024)
        ));
    }
    let pack = PackFile::open(bytes, &keys(), unsigned()).map_err(|e| e.0)?;
    let dir = data_packs_dir().ok_or("тека даних сервера невідома: файл нікуди зберегти")?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("тека {}: {e}", dir.display()))?;
    let name = format!("{}-{}.oblikdata", pack.manifest.pack, pack.manifest.version);
    crate::paths::write_atomic(&dir.join(&name), bytes)
        .map_err(|e| format!("файл {name} не записано: {e}"))?;
    install(app);
    Ok(pack)
}
