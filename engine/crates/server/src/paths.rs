//! The per-user data directory of the desktop (app) mode and its layout.
//!
//! ```text
//! <data dir>/
//!   settings.json        {"schema":1,"port":17380,"openBrowser":true}
//!   catalog.db           the catalog: the registry of databases ("бази", like 1C infobases),
//!                        the outbox state, the marks of the daily copies, the journal of the
//!                        server (`crate::catalog`; `bases.json` of older versions moves into it)
//!   secrets.json         the person's own GitHub tokens of bug reports (0600, `crate::secrets`)
//!   ledgerd.lock         single-instance lock: {"pid":…,"port":…,"instanceId":"…","dataDir":"…"}
//!   ledgerd.instance.json  a copy of that record, readable while the lock is held (Windows)
//!   bases/<id>/oblik.db  one SQLite database per base (+ -wal, -shm while open)
//!   backups/<id>/        YYYY-MM-DD_HH-MM-SS_<reason>.db copies made with VACUUM INTO
//!   backups/_catalog/    the daily copies of catalog.db
//!   trash/<id>-<time>/   deleted bases (removed for good after 30 days)
//!   logs/                ledgerd-YYYY-MM-DD.log, kept for 14 days
//!   client/              preferences.json, artifacts.json of the desktop window `chekchek` — only
//!                        in the portable mode (otherwise they are in the folders of the OS user)
//!   packs/               signed packs of reference data (*.oblikdata) loaded from a file
//!                        (`crate::reference_data`)
//! ```
//!
//! Location: `--data-dir` → the portable mode (`chekchek.portable.json` next to the executable,
//! `crate::portable`) → `OBLIK_DATA_DIR` → the platform directory: Windows
//! `%LOCALAPPDATA%\chekchek` (Local, not Roaming: a roaming profile would copy a live SQLite
//! database over the network at logon/logoff), macOS `~/Library/Application Support/chekchek`,
//! Linux `${XDG_DATA_HOME:-~/.local/share}/chekchek`.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Environment variable with the data directory (lower priority than `--data-dir`).
pub const DATA_DIR_ENV: &str = "OBLIK_DATA_DIR";
/// Environment variable with the port (lower priority than `--port`).
pub const PORT_ENV: &str = "OBLIK_PORT";
/// `OBLIK_NO_BROWSER=1` disables opening the browser.
pub const NO_BROWSER_ENV: &str = "OBLIK_NO_BROWSER";
/// Default port of the app mode; when taken, the next [`PORT_ATTEMPTS`]` - 1` ports are tried.
pub const DEFAULT_PORT: u16 = 17380;
/// How many consecutive ports are tried, starting with the configured one.
pub const PORT_ATTEMPTS: u16 = 10;

/// Operating system family, for [`platform_data_dir_for`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Windows,
    MacOs,
    Linux,
}

impl Os {
    /// The OS this binary runs on (other Unix systems follow the XDG rules of Linux).
    pub fn current() -> Os {
        if cfg!(windows) {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::MacOs
        } else {
            Os::Linux
        }
    }
}

/// The platform data directory computed from environment variables, by the rules the
/// `directories` crate applies. `env` looks a variable up.
/// `None` when the variables it needs are missing.
pub fn platform_data_dir_for(os: Os, env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let non_empty = |name: &str| env(name).filter(|v| !v.trim().is_empty());
    match os {
        Os::Windows => non_empty("LOCALAPPDATA").map(|d| join_native(&d, &["chekchek"], '\\')),
        Os::MacOs => non_empty("HOME")
            .map(|h| join_native(&h, &["Library", "Application Support", "chekchek"], '/')),
        Os::Linux => {
            // XDG Base Directory: a relative XDG_DATA_HOME is invalid and ignored.
            let xdg = non_empty("XDG_DATA_HOME").filter(|d| d.starts_with('/'));
            match xdg {
                Some(d) => Some(join_native(&d, &["chekchek"], '/')),
                None => non_empty("HOME")
                    .map(|h| join_native(&h, &[".local", "share", "chekchek"], '/')),
            }
        }
    }
}

/// The folder `data/` of the program itself (the reference data packs in `packs/`, the prebuilt demo
/// databases in `demo/`): `None` when the OS does not report the executable's path.
pub fn program_data_dir() -> Option<PathBuf> {
    // saturate: if the program's own file is unknown, there is no folder beside it
    program_data_dir_of(&std::env::current_exe().ok()?)
}

/// The program's `data/` for the executable `exe`: next to it, and inside a macOS application
/// (`chekchek.app/Contents/MacOS/ledgerd`) in `Contents/Resources`, because the signature of an
/// application takes every file in `Contents/MacOS` for code.
fn program_data_dir_of(exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    let root = if dir.ends_with("Contents/MacOS") {
        dir.with_file_name("Resources")
    } else {
        dir.to_path_buf()
    };
    Some(root.join("data"))
}

/// Joins path segments with the separator of the target OS (so a Windows path can be computed
/// and tested on Linux).
fn join_native(base: &str, parts: &[&str], sep: char) -> PathBuf {
    let mut s = base.trim_end_matches(['/', '\\']).to_string();
    for p in parts {
        s.push(sep);
        s.push_str(p);
    }
    PathBuf::from(s)
}

/// The platform data directory of the current user: `directories::BaseDirs` (Windows
/// `data_local_dir`, i.e. `%LOCALAPPDATA%`; elsewhere `data_dir`) plus `chekchek`.
pub fn platform_data_dir() -> Option<PathBuf> {
    let dirs = directories::BaseDirs::new()?;
    Some(match Os::current() {
        Os::Windows => dirs.data_local_dir().join("chekchek"),
        Os::MacOs => dirs.data_dir().join("chekchek"),
        Os::Linux => dirs.data_dir().join("chekchek"),
    })
}

/// Where the data directory came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataDirSource {
    /// `--data-dir` of the command line.
    Flag,
    /// The portable mode: the configuration file next to the executable (`crate::portable`).
    Portable(PathBuf),
    /// [`DATA_DIR_ENV`].
    Env,
    /// The OS user's platform directory.
    Platform,
}

/// The data directory and where it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataDir {
    pub path: PathBuf,
    pub source: DataDirSource,
}

/// Resolves the data directory: `--data-dir`, else the portable mode (`portable` reads the
/// configuration next to the executable: `crate::portable::of_current_exe`), else `OBLIK_DATA_DIR`,
/// else the platform directory. The portable configuration wins over the variable: it belongs to
/// this copy of the program, the variable to the computer, and a portable copy started on a
/// computer that has the variable must still keep its data with itself. An unreadable configuration
/// is an error (saying what to do); `Ok(None)` means no directory is known.
pub fn resolve_data_dir(
    flag: Option<&Path>,
    portable: impl FnOnce() -> Result<Option<crate::portable::Portable>, String>,
    env: &dyn Fn(&str) -> Option<String>,
    platform: impl FnOnce() -> Option<PathBuf>,
) -> Result<Option<DataDir>, String> {
    if let Some(p) = flag {
        return Ok(Some(DataDir {
            path: p.to_path_buf(),
            source: DataDirSource::Flag,
        }));
    }
    if let Some(p) = portable()? {
        return Ok(Some(DataDir {
            path: p.data_dir,
            source: DataDirSource::Portable(p.config),
        }));
    }
    if let Some(d) = env(DATA_DIR_ENV).filter(|d| !d.trim().is_empty()) {
        return Ok(Some(DataDir {
            path: PathBuf::from(d),
            source: DataDirSource::Env,
        }));
    }
    Ok(platform().map(|path| DataDir {
        path,
        source: DataDirSource::Platform,
    }))
}

/// A path for display: the home directory replaced with `~`, so screenshots and bug reports
/// do not carry the OS user name.
pub fn display_path(path: &Path) -> String {
    let home = directories::BaseDirs::new().map(|d| d.home_dir().to_path_buf());
    display_path_with_home(path, home.as_deref())
}

fn display_path_with_home(path: &Path, home: Option<&Path>) -> String {
    if let Some(home) = home
        && let Ok(rest) = path.strip_prefix(home)
    {
        let sep = std::path::MAIN_SEPARATOR;
        return if rest.as_os_str().is_empty() {
            "~".to_string()
        } else {
            format!("~{sep}{}", rest.display())
        };
    }
    path.display().to_string()
}

/// The files and directories of a data directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    root: PathBuf,
}

impl Layout {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Layout { root: root.into() }
    }

    /// Creates the directory and its subdirectories. The directory holds the books, the password
    /// hashes and the copies, so one that the program creates is closed to other users of the
    /// computer (Unix `0700`; on Windows it has the rights of its parent folder, by default the
    /// user's profile). An existing directory keeps the rights it was given, because whoever set up
    /// a server decides them ([`Layout::close_to_others`] for the one nobody chose).
    pub fn create(&self) -> std::io::Result<()> {
        create_private_dir(&self.root)?;
        for dir in [
            self.bases_dir(),
            self.backups_root(),
            self.trash_dir(),
            self.logs_dir(),
        ] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
    }

    /// Closes the directory to the other users of the computer (Unix): the data directory of the
    /// user made by a version that left it as the system does. `true`: the rights changed.
    pub fn close_to_others(&self) -> std::io::Result<bool> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&self.root)?.permissions().mode();
            if mode & 0o077 != 0 {
                std::fs::set_permissions(
                    &self.root,
                    std::fs::Permissions::from_mode(mode & 0o700),
                )?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn settings_file(&self) -> PathBuf {
        self.root.join("settings.json")
    }
    /// `secrets.json`: the secrets of the program's user (`crate::secrets`).
    pub fn secrets_file(&self) -> PathBuf {
        self.root.join(crate::secrets::SECRETS_FILE)
    }
    /// `catalog.db`: the catalog of the data directory (`crate::catalog`).
    pub fn catalog_file(&self) -> PathBuf {
        self.root.join(crate::catalog::CATALOG_FILE)
    }
    /// `bases.json`: the database registry of versions before the catalog, read once when it is
    /// transferred into the catalog (`crate::catalog::transfer`).
    pub fn legacy_registry_file(&self) -> PathBuf {
        self.root.join("bases.json")
    }
    pub fn lock_file(&self) -> PathBuf {
        self.root.join("ledgerd.lock")
    }
    /// A copy of the [`lock_file`](Self::lock_file) record that can be read while the lock is held
    /// (`crate::instance`).
    pub fn instance_file(&self) -> PathBuf {
        self.root.join("ledgerd.instance.json")
    }
    pub fn bases_dir(&self) -> PathBuf {
        self.root.join("bases")
    }
    pub fn base_dir(&self, id: &str) -> PathBuf {
        self.bases_dir().join(id)
    }
    /// `bases/<id>/oblik.db`, relative to the data directory, with `/` (as stored in the
    /// catalog and shown to the user).
    pub fn base_file_relative(id: &str) -> String {
        format!("bases/{id}/oblik.db")
    }
    /// Absolute path of a file stored relative to the data directory with `/` separators.
    pub fn resolve(&self, relative: &str) -> PathBuf {
        relative
            .split('/')
            .filter(|p| !p.is_empty())
            .fold(self.root.clone(), |acc, p| acc.join(p))
    }
    pub fn base_file(&self, id: &str) -> PathBuf {
        self.base_dir(id).join("oblik.db")
    }
    pub fn backups_root(&self) -> PathBuf {
        self.root.join("backups")
    }
    pub fn backups_dir(&self, id: &str) -> PathBuf {
        self.backups_root().join(id)
    }
    pub fn trash_dir(&self) -> PathBuf {
        self.root.join("trash")
    }
    pub fn logs_dir(&self) -> PathBuf {
        self.root.join("logs")
    }
    /// The outbox of bug reports.
    pub fn bug_reports_dir(&self) -> PathBuf {
        self.root.join("bug-reports")
    }
}

/// Creates `dir` and its missing parents, open to their owner alone on Unix.
fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.create(dir)
}

/// Writes a file atomically (a temporary file next to it, `fsync`, `rename`, then `fsync` of the
/// directory on Unix), so a crash leaves either the old or the new content. Each writer has its own
/// temporary name (`<file>.tmp-<pid>-<n>`), so two concurrent writers (two threads, or a service
/// command alongside the server) never write into the same temporary file, and the last rename wins
/// with its whole content. A failed write removes its temporary file.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".tmp-{}-{n}", std::process::id()));
    let tmp = PathBuf::from(tmp);
    let written = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    if let Err(e) = written {
        discard_file(&tmp);
        return Err(e);
    }
    sync_parent(path);
    Ok(())
}

/// Removes a temporary or leftover file when removing it is only cleanup, because the operation has
/// already succeeded or failed. A missing file is fine; any other failure is logged with the name
/// of the file left behind.
pub fn discard_file(path: &Path) {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => tracing::warn!("файл {} не видалено: {e}", path.display()),
    }
}

/// [`discard_file`] for a directory and everything in it, such as what a failed database creation
/// leaves behind.
pub fn discard_dir(path: &Path) {
    match std::fs::remove_dir_all(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => tracing::warn!("каталог {} не видалено: {e}", path.display()),
    }
}

/// Runs `fsync` on the directory a file was just renamed into (Unix), so the new name survives a
/// crash. Best effort, since the rename is already done: if a file system cannot sync a directory
/// (some network ones), that is logged at debug level.
pub fn sync_parent(path: &Path) {
    #[cfg(unix)]
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty())
        && let Err(e) = std::fs::File::open(dir).and_then(|d| d.sync_all())
    {
        tracing::debug!("каталог {} не синхронізовано: {e}", dir.display());
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// `settings.json` of the data directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub schema: u32,
    /// The port of the last successful start: the browser origin (bookmarks, the client's
    /// local storage) depends on it, so the next start tries it first.
    pub port: u16,
    pub open_browser: bool,
    /// Access from the local network; schema 2. A file of schema 1 has none: the defaults (switched
    /// off) apply.
    pub network: NetworkSettings,
    /// The first-start consent of a downloadable build (`crate::consent`): the number of the
    /// accepted text; `None` if not accepted yet (or the build asks for none).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub consent: Option<crate::consent::ConsentRecord>,
    /// The check for new versions of a build for download (`crate::update_check`).
    pub update_check: UpdateCheckSettings,
}

/// `settings.json` → `updateCheck`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UpdateCheckSettings {
    /// The user's switch, on by default (a build without a source of new versions checks nothing
    /// regardless).
    pub enabled: bool,
}

impl Default for UpdateCheckSettings {
    fn default() -> Self {
        UpdateCheckSettings { enabled: true }
    }
}

/// `settings.json` → `network`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NetworkSettings {
    /// Listen on all interfaces after a restart.
    pub enabled: bool,
    /// The address to listen on when enabled.
    pub bind: String,
    /// Extra `Host` names allowed besides IP literals (`buh-pc`).
    pub hostnames: Vec<String>,
    /// Session idle timeout, 1..168 hours.
    pub idle_hours: u32,
}

impl Default for NetworkSettings {
    fn default() -> Self {
        NetworkSettings {
            enabled: false,
            bind: "0.0.0.0".into(),
            hostnames: Vec::new(),
            idle_hours: 12,
        }
    }
}

/// The schema of `settings.json` this version writes.
pub const SETTINGS_SCHEMA: u32 = 2;

impl Default for Settings {
    fn default() -> Self {
        Settings {
            schema: SETTINGS_SCHEMA,
            port: DEFAULT_PORT,
            open_browser: true,
            network: NetworkSettings::default(),
            consent: None,
            update_check: UpdateCheckSettings::default(),
        }
    }
}

impl Settings {
    /// Reads the settings; a missing file gives the defaults, an unreadable one too, with a warning
    /// in the log.
    pub fn load(layout: &Layout) -> Settings {
        let path = layout.settings_file();
        match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                tracing::warn!("settings.json не прочитано ({e}); використано типові налаштування");
                Settings::default()
            }),
            // A missing file gives the default settings; so does an unreadable one, which is logged
            // (see the doc of `load`).
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Settings::default(),
            Err(e) => {
                tracing::warn!("settings.json не прочитано ({e}); використано типові налаштування");
                Settings::default()
            }
        }
    }

    /// Applies `change` to the settings in the file under a single process-wide lock, so two
    /// writers of different settings (the consent, the check for new versions) do not lose each
    /// other's changes.
    pub fn update(layout: &Layout, change: impl FnOnce(&mut Settings)) -> std::io::Result<()> {
        static WRITER: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _held = WRITER.lock().unwrap_or_else(|p| p.into_inner());
        let mut settings = Settings::load(layout);
        change(&mut settings);
        settings.save(layout)
    }

    pub fn save(&self, layout: &Layout) -> std::io::Result<()> {
        let mut s = self.clone();
        s.schema = SETTINGS_SCHEMA;
        let mut bytes = serde_json::to_vec_pretty(&s).map_err(std::io::Error::other)?;
        bytes.push(b'\n');
        write_atomic(&layout.settings_file(), &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k| map.get(k).cloned()
    }

    /// A data directory the program creates is closed to other users of the computer; an existing
    /// one keeps its rights until it is asked to close.
    #[cfg(unix)]
    #[test]
    fn a_new_data_directory_is_of_its_owner_alone() {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let dir = tempfile::tempdir().unwrap();
        let made = Layout::new(dir.path().join("made"));
        made.create().unwrap();
        assert_eq!(mode(made.root()), 0o700);
        assert!(!made.close_to_others().unwrap());

        let given = Layout::new(dir.path().join("given"));
        std::fs::create_dir(given.root()).unwrap();
        std::fs::set_permissions(given.root(), std::fs::Permissions::from_mode(0o755)).unwrap();
        given.create().unwrap();
        assert_eq!(mode(given.root()), 0o755);
        assert!(given.close_to_others().unwrap());
        assert_eq!(mode(given.root()), 0o700);
        given.create().unwrap();
    }

    /// The data directory on each OS.
    #[test]
    fn data_directory_per_platform() {
        let win = env_of(&[("LOCALAPPDATA", r"C:\Users\alice\AppData\Local")]);
        assert_eq!(
            platform_data_dir_for(Os::Windows, &win).unwrap(),
            PathBuf::from(r"C:\Users\alice\AppData\Local\chekchek")
        );
        let mac = env_of(&[("HOME", "/Users/alice")]);
        assert_eq!(
            platform_data_dir_for(Os::MacOs, &mac).unwrap(),
            PathBuf::from("/Users/alice/Library/Application Support/chekchek")
        );
        let linux = env_of(&[("HOME", "/home/alice")]);
        assert_eq!(
            platform_data_dir_for(Os::Linux, &linux).unwrap(),
            PathBuf::from("/home/alice/.local/share/chekchek")
        );
        let xdg = env_of(&[("HOME", "/home/alice"), ("XDG_DATA_HOME", "/data/xdg")]);
        assert_eq!(
            platform_data_dir_for(Os::Linux, &xdg).unwrap(),
            PathBuf::from("/data/xdg/chekchek")
        );
        // A relative XDG_DATA_HOME is invalid by the XDG specification.
        let rel = env_of(&[("HOME", "/home/alice"), ("XDG_DATA_HOME", "data")]);
        assert_eq!(
            platform_data_dir_for(Os::Linux, &rel).unwrap(),
            PathBuf::from("/home/alice/.local/share/chekchek")
        );
        assert_eq!(platform_data_dir_for(Os::Linux, &env_of(&[])), None);
    }

    /// The program's own data: next to the executable, in the resources of a macOS application.
    #[test]
    fn program_data_next_to_the_executable_or_in_the_bundle() {
        let of = |exe: &str| program_data_dir_of(Path::new(exe)).unwrap();
        assert_eq!(
            of("/opt/chekchek/ledgerd"),
            PathBuf::from("/opt/chekchek/data")
        );
        assert_eq!(
            of("/Applications/chekchek.app/Contents/MacOS/ledgerd"),
            PathBuf::from("/Applications/chekchek.app/Contents/Resources/data")
        );
    }

    /// `--data-dir` wins over the portable mode, which wins over `OBLIK_DATA_DIR`, which
    /// wins over the platform directory; a broken portable file stops the resolution unless
    /// `--data-dir` is given.
    #[test]
    fn data_directory_priority() {
        use crate::portable::Portable;
        let env = env_of(&[(DATA_DIR_ENV, "/srv/o")]);
        let platform = || Some(PathBuf::from("/home/alice/.local/share/chekchek"));
        let none = || Ok(None);
        let stick = || {
            Ok(Some(Portable {
                config: PathBuf::from("/media/stick/chekchek/chekchek.portable.json"),
                data_dir: PathBuf::from("/media/stick/chekchek/chekchek-data"),
            }))
        };
        let broken = || Err("файл зламано".to_string());
        let path = |d: Result<Option<DataDir>, String>| d.unwrap().unwrap().path;
        assert_eq!(
            path(resolve_data_dir(
                Some(Path::new("/x/y")),
                broken,
                &env,
                platform
            )),
            PathBuf::from("/x/y")
        );
        let portable = resolve_data_dir(None, stick, &env, platform)
            .unwrap()
            .unwrap();
        assert_eq!(
            portable.path,
            PathBuf::from("/media/stick/chekchek/chekchek-data")
        );
        assert_eq!(
            portable.source,
            DataDirSource::Portable(PathBuf::from(
                "/media/stick/chekchek/chekchek.portable.json"
            ))
        );
        assert_eq!(
            resolve_data_dir(None, broken, &env, platform).unwrap_err(),
            "файл зламано"
        );
        assert_eq!(
            resolve_data_dir(None, none, &env, platform).unwrap(),
            Some(DataDir {
                path: PathBuf::from("/srv/o"),
                source: DataDirSource::Env
            })
        );
        assert_eq!(
            resolve_data_dir(None, none, &env_of(&[]), platform).unwrap(),
            Some(DataDir {
                path: PathBuf::from("/home/alice/.local/share/chekchek"),
                source: DataDirSource::Platform
            })
        );
        assert_eq!(
            resolve_data_dir(None, none, &env_of(&[]), || None).unwrap(),
            None
        );
    }

    /// On the machine running the tests, `directories` follows the same rules.
    #[test]
    fn platform_directory_matches_the_environment_rules() {
        let real = |k: &str| std::env::var(k).ok();
        if let (Some(a), Some(b)) = (
            platform_data_dir(),
            platform_data_dir_for(Os::current(), &real),
        ) && Os::current() != Os::Windows
        {
            assert_eq!(a, b);
        }
    }

    #[test]
    fn home_is_hidden_in_displayed_paths() {
        let home = Path::new("/home/alice");
        assert_eq!(
            display_path_with_home(Path::new("/home/alice/.local/share/chekchek"), Some(home)),
            format!("~{}.local/share/chekchek", std::path::MAIN_SEPARATOR)
        );
        assert_eq!(display_path_with_home(home, Some(home)), "~");
        assert_eq!(
            display_path_with_home(Path::new("/srv/o"), Some(home)),
            "/srv/o"
        );
    }

    #[test]
    fn layout_paths() {
        let l = Layout::new("/d");
        assert_eq!(
            Layout::base_file_relative("x-1a2b"),
            "bases/x-1a2b/oblik.db"
        );
        assert_eq!(l.resolve("bases/x-1a2b/oblik.db"), l.base_file("x-1a2b"));
        assert_eq!(l.backups_dir("x"), PathBuf::from("/d/backups/x"));
    }

    /// Concurrent writers never tear the file or leave temporary files behind.
    #[test]
    fn atomic_writes_at_once_leave_one_whole_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bases.json");
        std::thread::scope(|s| {
            for t in 0..8u8 {
                let path = &path;
                s.spawn(move || {
                    for i in 0..25u8 {
                        let body = vec![b'a' + t; 4096 + usize::from(i)];
                        write_atomic(path, &body).unwrap();
                    }
                });
            }
        });
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.len() >= 4096);
        assert!(
            bytes.iter().all(|b| *b == bytes[0]),
            "one writer's content, whole"
        );
        let names: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["bases.json"]);
    }

    #[test]
    fn settings_round_trip_and_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let l = Layout::new(dir.path());
        assert_eq!(Settings::load(&l), Settings::default());
        let s = Settings {
            port: 17383,
            ..Settings::default()
        };
        s.save(&l).unwrap();
        assert_eq!(Settings::load(&l), s);
        let text = std::fs::read_to_string(l.settings_file()).unwrap();
        assert!(text.contains("\"openBrowser\": true"), "{text}");
        std::fs::write(l.settings_file(), "{broken").unwrap();
        assert_eq!(Settings::load(&l), Settings::default());
    }
}
