//! Prebuilt images of demo databases with volume.
//!
//! A full demo database takes minutes to seed live, so the release ships it ready-made:
//! `ledgerd demo-image build` seeds every template month by month into a scratch database and
//! writes `data/demo/<template>.oblikdemo` next to `ledgerd`. `infobase.create {volume}` copies a
//! matching image and continues it with `demo.extend` from its cutoff to yesterday; without one it
//! seeds live.
//!
//! The file is a zstd stream of two frames:
//!
//! 1. a skippable frame (magic `0x184D2A5E`) with the [`Manifest`] as JSON;
//! 2. the SQLite database, compressed.
//!
//! So `zstd -d x.oblikdemo -o x.db` gives the database (decoders skip the manifest), and the
//! manifest can be read without decompressing anything. An image is used only when its manifest
//! matches this build ([`Manifest::mismatch`]): the template and the volume, the generator version
//! of the demo module, the format of the stored data (`store::FORMAT_EPOCH`) and the application
//! version. While the database is unpacked, it is checked against the size and SHA-256 in the
//! manifest.
//!
//! The images hold only the synthetic data of the generators (no personal data, no paths of the
//! machine that built them): the release script `privacy_check.py` checks them along with the
//! archives.

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use engine::App;
use engine::demo::{Cutoff, DemoSessions, DemoState, Volume};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// The extension of an image.
pub const EXTENSION: &str = "oblikdemo";
/// The version of the container described in the module documentation.
pub const CONTAINER: u32 = 1;
/// Environment variable with the directory of the images (instead of `data/demo` next to the
/// executable): development, tests, an install that keeps them elsewhere.
pub const DIR_ENV: &str = "OBLIK_DEMO_IMAGES";
/// The page cache of the scratch database of `demo-image build`, KiB (256 MiB: a template database
/// is 20–400 MB, and the release machine has the memory).
pub const BUILD_CACHE_KIB: u32 = 256 * 1024;
/// The zstd level of `demo-image build` (19 gives 2.8 MB for a 56 MB database; this one is several
/// times faster for output a few per cent larger).
pub const LEVEL: i32 = 15;

/// The skippable frame of the manifest (any of `0x184D2A50…5F`).
const MANIFEST_MAGIC: u32 = 0x184D_2A5E;
/// A manifest is a few hundred bytes: anything larger is not one.
const MANIFEST_MAX: u32 = 64 * 1024;

/// What an image holds and for which build.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    /// [`CONTAINER`].
    pub container: u32,
    pub template: String,
    /// `SMOKE` or `FULL`.
    pub volume: String,
    /// The first month of the calendar (`YYYY-MM`).
    pub from: String,
    /// The cutoff the image is seeded to (`YYYY-MM` or `YYYY-MM-DD`).
    pub through: String,
    /// `engine::demo::GEN_VERSION` of the build that made it.
    pub gen_version: u32,
    /// `store::FORMAT_EPOCH` of the build that made it.
    pub format_epoch: i64,
    /// The application version of the build that made it.
    pub app_version: String,
    /// The build (commit and date) that made it.
    pub build: String,
    pub counts: Counts,
    /// Size of the database, bytes.
    pub bytes: u64,
    /// SHA-256 of the database, hex.
    pub sha256: String,
}

/// What the database holds (`DemoSeedSummary.counts`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub documents: i64,
    pub counterparties: i64,
    pub items: i64,
    pub employees: i64,
}

impl Counts {
    fn of(summary: &Value) -> Counts {
        // saturate: a summary without a count has zero of it
        let n = |k: &str| summary["counts"][k].as_i64().unwrap_or(0);
        Counts {
            documents: n("documents"),
            counterparties: n("counterparties"),
            items: n("items"),
            employees: n("employees"),
        }
    }
}

impl Manifest {
    /// The cutoff of the image.
    pub fn cutoff(&self) -> Option<Cutoff> {
        Cutoff::parse(&self.through)
    }

    /// Why this build cannot use the image for `template` with `volume` (`None` if it can).
    pub fn mismatch(&self, template: &str, volume: Volume) -> Option<String> {
        if self.container != CONTAINER {
            return Some(format!("формат образу {}", self.container));
        }
        if self.template != template || self.volume != volume.code() {
            return Some(format!("образ шаблону {} ({})", self.template, self.volume));
        }
        if self.gen_version != engine::demo::GEN_VERSION {
            return Some(format!(
                "генератор версії {}, а програма має {}",
                self.gen_version,
                engine::demo::GEN_VERSION
            ));
        }
        if self.format_epoch != store::FORMAT_EPOCH {
            return Some(format!(
                "формат даних {}, а програма має {}",
                self.format_epoch,
                store::FORMAT_EPOCH
            ));
        }
        if self.app_version != env!("CARGO_PKG_VERSION") {
            return Some(format!(
                "образ версії {}, а програма — {}",
                self.app_version,
                env!("CARGO_PKG_VERSION")
            ));
        }
        if self.cutoff().is_none() {
            return Some(format!("некоректна межа «{}»", self.through));
        }
        None
    }
}

/// The image file name for `template`: `<template>.oblikdemo` for the full volume,
/// `<template>.smoke.oblikdemo` for the small one.
pub fn file_name(template: &str, volume: Volume) -> String {
    match volume {
        Volume::Full => format!("{template}.{EXTENSION}"),
        other @ (Volume::Off | Volume::Smoke) => {
            format!(
                "{template}.{}.{EXTENSION}",
                other.code().to_ascii_lowercase()
            )
        }
    }
}

/// The directory given by [`use_images_dir`] (`ledgerd app --demo-images`, tests).
static IMAGES_DIR: std::sync::RwLock<Option<PathBuf>> = std::sync::RwLock::new(None);

/// Makes `dir` the image directory of this process (it takes precedence over [`DIR_ENV`] and
/// `data/demo`).
pub fn use_images_dir(dir: PathBuf) {
    if let Ok(mut d) = IMAGES_DIR.write() {
        *d = Some(dir);
    }
}

/// The image directory: the one set by [`use_images_dir`], else [`DIR_ENV`], else `data/demo` of
/// the program (the layout of the release archives, [`crate::paths::program_data_dir`]); `None`
/// when none exists.
pub fn images_dir() -> Option<PathBuf> {
    // saturate: a poisoned lock of the image directory counts as no directory set, and the other
    // places are tried
    if let Some(dir) = IMAGES_DIR.read().ok().and_then(|d| d.clone()) {
        return dir.is_dir().then_some(dir);
    }
    if let Some(dir) = std::env::var_os(DIR_ENV).filter(|d| !d.is_empty()) {
        let dir = PathBuf::from(dir);
        return dir.is_dir().then_some(dir);
    }
    let dir = crate::paths::program_data_dir()?.join("demo");
    dir.is_dir().then_some(dir)
}

/// The image of `template` with `volume` that this build can use for a database seeded to `target`
/// (its cutoff not after the target), with its manifest. A file that exists but does not match is
/// logged and skipped, and the database is then seeded live.
pub fn find(template: &str, volume: Volume, target: Cutoff) -> Option<(PathBuf, Manifest)> {
    let path = images_dir()?.join(file_name(template, volume));
    if !path.is_file() {
        return None;
    }
    let manifest = match read_manifest(&path) {
        Ok(m) => m,
        Err(e) => {
            tracing::warn!(image = %path.display(), "демо-образ не прочитано: {e}");
            return None;
        }
    };
    if let Some(why) = manifest.mismatch(template, volume) {
        tracing::info!(
            template,
            "демо-образ не підходить ({why}): базу заповнюю наживо"
        );
        return None;
    }
    let cutoff = manifest.cutoff()?;
    if cutoff.last_date() > target.last_date() {
        tracing::info!(
            template,
            "демо-образ заповнено до {cutoff}, пізніше за межу {target}: базу заповнюю наживо"
        );
        return None;
    }
    Some((path, manifest))
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

/// Reads the manifest of an image (the first frame only).
pub fn read_manifest(path: &Path) -> io::Result<Manifest> {
    let mut file = BufReader::new(File::open(path)?);
    read_manifest_from(&mut file)
}

fn read_manifest_from(r: &mut impl Read) -> io::Result<Manifest> {
    let mut head = [0u8; 8];
    r.read_exact(&mut head)?;
    let magic = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
    let size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
    if magic != MANIFEST_MAGIC {
        return Err(invalid("це не демо-образ chekchek (немає маніфесту)"));
    }
    if size > MANIFEST_MAX {
        return Err(invalid(format!(
            "завеликий маніфест демо-образу ({size} байтів)"
        )));
    }
    let len = usize::try_from(size)
        .map_err(|_| invalid(format!("завеликий маніфест демо-образу ({size} байтів)")))?;
    let mut text = vec![0u8; len];
    r.read_exact(&mut text)?;
    serde_json::from_slice(&text).map_err(|e| invalid(format!("маніфест демо-образу: {e}")))
}

/// Size and SHA-256 of a file.
fn digest(path: &Path) -> io::Result<(u64, String)> {
    let mut file = BufReader::new(File::open(path)?);
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut bytes = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        bytes += u64::try_from(n).map_err(io::Error::other)?;
    }
    Ok((bytes, hex::encode(hasher.finalize())))
}

/// Writes the image of the database `db` to `out` (through `out.part`, renamed at the end):
/// the manifest with the size and SHA-256 of `db`, then `db` compressed at `level`.
pub fn write(db: &Path, mut manifest: Manifest, out: &Path, level: i32) -> io::Result<Manifest> {
    let (bytes, sha256) = digest(db)?;
    manifest.bytes = bytes;
    manifest.sha256 = sha256;
    let text = serde_json::to_vec(&manifest).map_err(|e| invalid(e.to_string()))?;
    let size = u32::try_from(text.len())
        // saturate: a manifest over u32 bytes has no size, and the error below says it is too large
        .ok()
        .filter(|s| *s <= MANIFEST_MAX)
        .ok_or_else(|| invalid("завеликий маніфест"))?;
    let part = out.with_extension(format!("{EXTENSION}.part"));
    {
        let mut w = BufWriter::new(File::create(&part)?);
        w.write_all(&MANIFEST_MAGIC.to_le_bytes())?;
        w.write_all(&size.to_le_bytes())?;
        w.write_all(&text)?;
        let mut encoder = zstd::stream::Encoder::new(w, level)?;
        encoder.include_contentsize(true)?;
        encoder.set_pledged_src_size(Some(bytes))?;
        io::copy(&mut BufReader::new(File::open(db)?), &mut encoder)?;
        encoder
            .finish()?
            .into_inner()
            .map_err(|e| e.into_error())?
            .sync_all()?;
    }
    std::fs::rename(&part, out)?;
    Ok(manifest)
}

/// Unpacks the database of the image `path` to `dest` (through `dest.part`) and checks its size and
/// SHA-256 against the manifest; on failure nothing is left at `dest`.
pub fn unpack(path: &Path, dest: &Path) -> io::Result<Manifest> {
    let mut file = BufReader::new(File::open(path)?);
    let manifest = read_manifest_from(&mut file)?;
    let part = dest.with_extension("db.part");
    let result = (|| {
        let mut decoder = zstd::stream::Decoder::with_buffer(file)?;
        let mut out = BufWriter::new(File::create(&part)?);
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; 1 << 20];
        let mut bytes = 0u64;
        loop {
            let n = decoder.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            out.write_all(&buf[..n])?;
            bytes += u64::try_from(n).map_err(io::Error::other)?;
        }
        out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        if bytes != manifest.bytes || hex::encode(hasher.finalize()) != manifest.sha256 {
            return Err(invalid(
                "демо-образ пошкоджено: база не збігається з контрольною сумою маніфесту",
            ));
        }
        std::fs::rename(&part, dest)
    })();
    if result.is_err() {
        crate::paths::discard_file(&part);
    }
    result.map(|()| manifest)
}

/// The demo session of a database seeded with volume (its plan and cursor), read by the demo data
/// module that keeps it (the extension point `engine::demo::DemoSessions`). `None` for a database
/// without a volume seeding (also without the demo module, or when its row cannot be read).
pub fn session_state(app: &App, conn: &Connection) -> Option<DemoState> {
    let sessions = app.port::<dyn DemoSessions>()?;
    sessions
        .first(&engine::ReadCtx::new(app, conn))
        // saturate: a row of the demo session that cannot be read is no demo session (the doc of the function)
        .ok()
        .flatten()
}

/// The default cutoff of a seeding: the last finished month (an image is built to a whole month and
/// continued by `demo.extend` up to yesterday).
pub fn last_finished_month(today: chrono::NaiveDate) -> Cutoff {
    Cutoff::Month(engine::kernel::Period::of(today).prev())
}

/// What one step of a seeding did, for the progress of the CLI.
pub struct Step<'a> {
    /// The answer of `demo.seed` / `demo.extend` (`DemoSeedSummary`).
    pub summary: &'a Value,
    pub seconds: f64,
}

/// Seeds the volume database of `template` into the initialized database `conn` month by month:
/// `demo.seed {template, volume, through, months: 0}` (the setup), then
/// `demo.extend {through, months: 1}` until the cutoff. Each month is one transaction, so an
/// interrupted seeding keeps the months it finished. `progress` sees every step. Returns the last
/// summary.
pub fn seed_by_months(
    app: &App,
    conn: &mut Connection,
    template: &str,
    volume: Volume,
    through: Option<&str>,
    mut progress: impl FnMut(Step<'_>),
) -> Result<Value, engine::Error> {
    let mut params = json!({"template": template, "volume": volume.code(), "months": 0});
    if let Some(t) = through {
        params["through"] = json!(t);
    }
    let started = Instant::now();
    let (mut summary, _) = app.call(conn, crate::templates::seed_method(app)?, params)?;
    progress(Step {
        summary: &summary,
        seconds: started.elapsed().as_secs_f64(),
    });
    while summary["complete"] != json!(true) {
        let mut params = json!({"months": 1});
        if let Some(t) = through {
            params["through"] = json!(t);
        }
        let started = Instant::now();
        summary = app
            .call(conn, crate::templates::extend_method(app)?, params)?
            .0;
        progress(Step {
            summary: &summary,
            seconds: started.elapsed().as_secs_f64(),
        });
    }
    Ok(summary)
}

/// What [`build`] made.
#[derive(Debug, Clone)]
pub struct Built {
    pub path: PathBuf,
    pub manifest: Manifest,
    /// Milliseconds of the seeding and of the compression.
    pub seed_ms: u64,
    pub pack_ms: u64,
    /// Size of the image file, bytes.
    pub image_bytes: u64,
}

/// Builds the image of `template` with `volume` seeded to `through` (the last finished month by
/// default) into `out_dir`. It seeds a scratch database `.<file>.build.db` there with
/// [`seed_by_months`], compacts it (`VACUUM`), packs it with [`write`] and removes it. `progress`
/// sees every month. `app` is the application of the build (of its composition,
/// `crate::Composition::build_app`).
pub fn build(
    app: &App,
    template: &str,
    volume: Volume,
    through: Option<&str>,
    out_dir: &Path,
    progress: impl FnMut(Step<'_>),
) -> Result<Built, crate::ServerError> {
    std::fs::create_dir_all(out_dir)?;
    let name = file_name(template, volume);
    let path = out_dir.join(&name);
    let scratch = out_dir.join(format!(".{name}.build.db"));
    for stale in [
        scratch.clone(),
        wal_of(&scratch, "-wal"),
        wal_of(&scratch, "-shm"),
    ] {
        if stale.exists() {
            std::fs::remove_file(stale)?;
        }
    }
    let through = through
        .map(str::to_string)
        .unwrap_or_else(|| last_finished_month(app.today()).to_string());
    let started = Instant::now();
    let seeded = (|| -> Result<Value, engine::Error> {
        // The scratch file is thrown away on a failure: no durability needed while seeding.
        let mut conn = store::open_with(&scratch, store::OpenOptions::durable())?;
        store::set_synchronous_off(&conn)?;
        // A month is one transaction: with the default page cache (2 MB) its changed pages go to
        // the WAL and are read back from it; a seeding of `demo_trade` to June 2025 took 126 s of
        // CPU, with this cache 93 s.
        store::set_cache_size(&conn, BUILD_CACHE_KIB)?;
        app.prepare_connection(&mut conn)?;
        app.init(&mut conn)?;
        let summary = seed_by_months(app, &mut conn, template, volume, Some(&through), progress);
        let summary = summary.and_then(|s| {
            store::checkpoint(&conn)?;
            conn.execute_batch("VACUUM;")?;
            Ok(s)
        });
        crate::pool::close(conn);
        summary
    })();
    let summary = match seeded {
        Ok(s) => s,
        Err(e) => {
            remove_scratch(&scratch)?;
            return Err(e.into());
        }
    };
    // saturate: a duration beyond u64 milliseconds is the largest count of milliseconds
    let seed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let started = Instant::now();
    let manifest = Manifest {
        container: CONTAINER,
        template: template.to_string(),
        volume: volume.code().to_string(),
        // saturate: a summary without the first date has an empty one in the manifest
        from: summary["from"].as_str().unwrap_or_default().to_string(),
        // saturate: a summary without the last date takes the cutoff the image was built to
        through: summary["through"].as_str().unwrap_or(&through).to_string(),
        gen_version: engine::demo::GEN_VERSION,
        format_epoch: store::FORMAT_EPOCH,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        build: crate::BUILD.to_string(),
        counts: Counts::of(&summary),
        bytes: 0,
        sha256: String::new(),
    };
    let manifest = write(&scratch, manifest, &path, LEVEL)?;
    // saturate: a duration beyond u64 milliseconds is the largest count of milliseconds
    let pack_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    for f in [
        scratch.clone(),
        wal_of(&scratch, "-wal"),
        wal_of(&scratch, "-shm"),
    ] {
        if f.exists() {
            std::fs::remove_file(f)?;
        }
    }
    let image_bytes = std::fs::metadata(&path)?.len();
    Ok(Built {
        path,
        manifest,
        seed_ms,
        pack_ms,
        image_bytes,
    })
}

/// Removes the scratch database of [`build`] with its WAL files.
fn remove_scratch(scratch: &Path) -> io::Result<()> {
    for f in [
        scratch.to_path_buf(),
        wal_of(scratch, "-wal"),
        wal_of(scratch, "-shm"),
    ] {
        if f.exists() {
            std::fs::remove_file(f)?;
        }
    }
    Ok(())
}

fn wal_of(db: &Path, suffix: &str) -> PathBuf {
    let mut p = db.as_os_str().to_owned();
    p.push(suffix);
    PathBuf::from(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest() -> Manifest {
        Manifest {
            container: CONTAINER,
            template: "demo_trade".into(),
            volume: "FULL".into(),
            from: "2025-01".into(),
            through: "2026-10".into(),
            gen_version: engine::demo::GEN_VERSION,
            format_epoch: store::FORMAT_EPOCH,
            app_version: env!("CARGO_PKG_VERSION").into(),
            build: "test".into(),
            counts: Counts::default(),
            bytes: 0,
            sha256: String::new(),
        }
    }

    #[test]
    fn an_image_matches_only_its_template_volume_and_build() {
        let m = manifest();
        assert_eq!(m.mismatch("demo_trade", Volume::Full), None);
        assert!(m.mismatch("demo_fop3", Volume::Full).is_some());
        assert!(m.mismatch("demo_trade", Volume::Smoke).is_some());
        let mut old = manifest();
        old.gen_version += 1;
        assert!(
            old.mismatch("demo_trade", Volume::Full)
                .unwrap()
                .contains("генератор")
        );
        let mut old = manifest();
        old.format_epoch -= 1;
        assert!(
            old.mismatch("demo_trade", Volume::Full)
                .unwrap()
                .contains("формат")
        );
        let mut old = manifest();
        old.app_version = "0.0.1".into();
        assert!(
            old.mismatch("demo_trade", Volume::Full)
                .unwrap()
                .contains("0.0.1")
        );
        assert_eq!(
            file_name("demo_trade", Volume::Full),
            "demo_trade.oblikdemo"
        );
        assert_eq!(
            file_name("demo_fop3", Volume::Smoke),
            "demo_fop3.smoke.oblikdemo"
        );
    }

    /// An image is built up to the end of the month before the build day (`demo-image build`
    /// without `--through`, the `package` step of the release), so a database made from it in the
    /// program has less than a month left to yesterday, even on the last day of a month.
    #[test]
    fn an_image_is_built_to_the_end_of_the_previous_month() {
        let day = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        for (today, cutoff) in [
            ("2026-11-24", "2026-10"),
            ("2026-12-01", "2026-11"),
            ("2026-11-30", "2026-10"),
            ("2027-01-01", "2026-12"),
        ] {
            let c = last_finished_month(day(today));
            assert_eq!(c.to_string(), cutoff, "{today}");
            // The database continues from the day after the cutoff to yesterday: at most a month.
            let days = (day(today) - c.last_date()).num_days() - 1;
            assert!((0..=30).contains(&days), "{today}: {days} days");
        }
    }

    #[test]
    fn an_image_round_trips_and_a_damaged_one_is_refused() {
        let dir = tempfile::Builder::new()
            .prefix("oblik-demo-image-")
            .tempdir()
            .unwrap();
        let db = dir.path().join("src.db");
        let data: Vec<u8> = (0..200_000u32)
            .flat_map(|i| (i % 251).to_le_bytes())
            .collect();
        std::fs::write(&db, &data).unwrap();
        let image = dir.path().join("demo_trade.oblikdemo");
        let written = write(&db, manifest(), &image, 3).unwrap();
        assert_eq!(written.bytes, data.len() as u64);
        assert_eq!(read_manifest(&image).unwrap(), written);
        assert!(std::fs::metadata(&image).unwrap().len() < data.len() as u64 / 4);
        let out = dir.path().join("out.db");
        assert_eq!(unpack(&image, &out).unwrap(), written);
        assert_eq!(std::fs::read(&out).unwrap(), data);
        // A plain zstd decoder skips the manifest and gives the database.
        let plain = zstd::stream::decode_all(File::open(&image).unwrap()).unwrap();
        assert_eq!(plain, data);

        let mut bad = written.clone();
        bad.sha256 = "0".repeat(64);
        let damaged = dir.path().join("bad.oblikdemo");
        write(&db, bad.clone(), &damaged, 3).unwrap();
        // `write` recomputes the hash: forge it in the file itself
        let mut bytes = std::fs::read(&damaged).unwrap();
        let text = serde_json::to_vec(&written).unwrap();
        let start = 8;
        let forged = String::from_utf8(text)
            .unwrap()
            .replace(&written.sha256, &"0".repeat(64));
        bytes.splice(start..start + forged.len(), forged.bytes());
        std::fs::write(&damaged, &bytes).unwrap();
        let out = dir.path().join("bad.db");
        let err = unpack(&damaged, &out).unwrap_err();
        assert!(err.to_string().contains("пошкоджено"), "{err}");
        assert!(!out.exists());
        assert!(!out.with_extension("db.part").exists());
        assert!(read_manifest(&db).is_err());
    }
}
