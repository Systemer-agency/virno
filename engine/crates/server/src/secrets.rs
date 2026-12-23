//! `secrets.json` holds the secret settings of the program's user (not of a database): the user's
//! own GitHub tokens for bug reports, the server's signing keys ([`ServerKeys`]) and the access
//! token of the local clients of `ledgerd app` (`crate::local_token`).
//!
//! Location: the program's data directory, next to `settings.json` and `catalog.db` (`ledgerd app`:
//! [`crate::paths::Layout::secrets_file`]; `ledgerd serve`: the database file's directory, next to
//! the outbox `bug-reports/`). So the file
//! - survives a program update (a new version uses the same data directory);
//! - is not part of any database: resetting, deleting, copying, backing up or restoring a database
//!   never reads or writes it, and a database export (`bases/<id>/oblik.db`, `backups/<id>/…`)
//!   never carries it.
//!
//! It is a separate file rather than a section of `settings.json` so that the permissions apply
//! only to the secrets (the user may show or send `settings.json` when something does not start),
//! and a broken or rewritten `settings.json` never loses the tokens.
//!
//! Protection: plain JSON under the OS user's permissions: `0600` on Unix (the temporary file is
//! created with them before anything is written); on Windows, the ACL of `%LOCALAPPDATA%` (the
//! user, SYSTEM and the administrators) that the file inherits. There is no encryption: an OS key
//! (DPAPI, Secret Service, Keychain) would need a platform crate per OS, and a key kept next to the
//! file would add nothing. Writes are atomic: a temporary file with its own name (two writers never
//! share one), `fsync`, `rename`, `fsync` of the directory. Every load-modify-save runs under
//! [`lock`], which combines a process mutex with the `secrets.json.lock` file lock across the
//! processes of the data directory (`crate::directory::FileLock`), so two concurrent writers (a
//! rotation during a start, a token set from two tabs) never lose each other's change.
//!
//! The values never leave the server: [`StoredToken`]'s `Debug` prints `***`, RPC responses carry
//! only [`StoredToken::last4`] and the login, and a signing key is never shown at all.
//!
//! **Signing keys** ([`ServerKeys`]): a set `{kid → 32 bytes}`, of which the first is active. They
//! sign the states of the channels (a channel's confirmations) with a key derived per channel
//! (`channel::Signer`, `crate::channels`), so a confirmation issued by one process passes on
//! another with the same keys, and after a restart. They also seal the delegated agent tokens
//! (`crate::auth_delegated`: a key derived per database). This makes them part of a login, although
//! alone they give none: a token also needs its code `k`, keyed by the secret of the binding, which
//! lives only in process memory and never in this file (`OBLIK_DELEGATION_SECRET` where several
//! processes serve a database). The keys come from ([`ServerKeys::resolve`]):
//! - `OBLIK_SIGNING_KEYS`, JSON `[{"kid": "…", "key": "<32 bytes in base64>"}, …]`, the same on
//!   every process (on several hosts, a secret of the orchestrator), or the file named by
//!   `OBLIK_SIGNING_KEYS_FILE` (`crate::config`). It takes precedence over the file `secrets.json`;
//! - otherwise `signingKeys` in this file: for `ledgerd app` in the data directory, for
//!   `ledgerd serve --db` next to the database file. The first start writes one key, and later
//!   starts read it;
//! - for an in-memory database (tests), a key held only by the process.
//!
//! Rotation: `ledgerd server rotate-signing-keys` calls [`rotate_signing_keys`].
//! [`Rotation::Normal`] puts a new key first; the old ones stay and still verify until the new key
//! is older than [`RETIRED_KEY_TERM`], which is the lifetime of a state or a delegated token
//! ([`channel::MAX_STATE_TTL`]) plus the reread interval ([`KEYS_RECHECK`]). By then, whatever a
//! process sealed with an old key before it saw the new one has expired. [`Rotation::DropOld`] (an
//! emergency) keeps only the new key: every delegated token and every state of a confirmation
//! sealed before stops opening. The orchestrator's keys (`OBLIK_SIGNING_KEYS`,
//! `OBLIK_SIGNING_KEYS_FILE`) are rotated by the orchestrator, so the command refuses them
//! ([`rotation_refusal`]).
//!
//! Rereading: a process whose keys came from a file (`secrets.json`, or the file of
//! `OBLIK_SIGNING_KEYS_FILE`, a secret the orchestrator may replace in place) checks the file at
//! most once per [`KEYS_RECHECK`] ([`KeyWatch`], driven by `crate::services::Services::keys`) and
//! rereads it when its stamp has changed (the device, inode, size and change times: this module's
//! atomic write always produces a new inode, so a file system's coarse clock never hides a
//! rotation). A file that cannot be read or parsed, or holds no key, keeps the current set and logs
//! one `error` per event. The `OBLIK_SIGNING_KEYS` variable itself is never reread: a process sees
//! only its environment as it was at start.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The file name in the data directory.
pub const SECRETS_FILE: &str = "secrets.json";
/// The schema this version writes.
pub const SECRETS_SCHEMA: u32 = 1;

/// `secrets.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Secrets {
    pub schema: u32,
    /// The user's own bug report tokens.
    pub bug_report: BugReportTokens,
    /// The signing keys of the server, the active one first ([`ServerKeys`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub signing_keys: Vec<StoredSigningKey>,
    /// The access token of the local clients of `ledgerd app` (`crate::local_token`): created at
    /// the first start and kept across restarts. Its `Debug` prints `***`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_token: Option<crate::local_token::LocalToken>,
}

/// `secrets.json` → `signingKeys[]`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredSigningKey {
    pub kid: String,
    /// 32 bytes, base64url without padding.
    pub key: String,
    /// When the key was created; for the active key, when it began to sign (RFC 3339, UTC). Retired
    /// keys verify for [`RETIRED_KEY_TERM`] from the `createdAt` of the active one.
    pub created_at: String,
    /// A normal rotation's key that does not sign yet (the first phase of [`rotate_signing_keys`]):
    /// every process verifies with it, none signs with it, and no term retires it. An older version
    /// ignores the field and keeps the key as a retired one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pending: bool,
}

impl std::fmt::Debug for StoredSigningKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredSigningKey")
            .field("kid", &self.kid)
            .field("key", &"***")
            .field("created_at", &self.created_at)
            .field("pending", &self.pending)
            .finish()
    }
}

/// `secrets.json` → `bugReport`: each token separately; `None` means the program's own one is used.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BugReportTokens {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issues: Option<StoredToken>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<StoredToken>,
}

/// A user's token and what the last check learned.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredToken {
    pub token: String,
    /// RFC 3339, UTC.
    pub saved_at: String,
    /// The GitHub login of the owner (`GET /user` of the last successful check).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<String>,
    /// When the token was last checked (RFC 3339, UTC).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<String>,
    /// What the last check found wrong (`None` if it passed or never ran); never the token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_error: Option<String>,
}

impl std::fmt::Debug for StoredToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredToken")
            .field("token", &"***")
            .field("saved_at", &self.saved_at)
            .field("login", &self.login)
            .field("checked_at", &self.checked_at)
            .field("check_error", &self.check_error)
            .finish()
    }
}

impl StoredToken {
    /// A just-saved token, not checked yet.
    pub fn new(token: &str) -> StoredToken {
        StoredToken {
            token: token.trim().to_string(),
            saved_at: crate::registry::now_rfc3339(),
            login: None,
            checked_at: None,
            check_error: None,
        }
    }

    /// The last 4 characters: enough to recognize the token, useless to anyone else.
    pub fn last4(&self) -> String {
        last4(&self.token)
    }
}

/// The last 4 characters of `token` (all of a shorter one would be the token: `***`).
pub fn last4(token: &str) -> String {
    let chars: Vec<char> = token.trim().chars().collect();
    if chars.len() < 12 {
        return "***".into();
    }
    chars[chars.len() - 4..].iter().collect()
}

/// The lock of a load-modify-save of `secrets.json` at `path`, held until it is dropped.
pub struct SecretsLock {
    _file: crate::directory::FileLock,
    _process: std::sync::MutexGuard<'static, ()>,
}

/// Locks `secrets.json` at `path`: first the process mutex (so threads stay apart even on a file
/// system without file locks), then `<path>.lock` across processes. A change takes it before
/// [`Secrets::load`] and holds it until [`Secrets::save`].
///
/// Once the lock is held, the temporary files a killed writer left beside `path` are removed
/// ([`discard_stale_temporaries`]: every writer holds this lock, so none of them is alive now),
/// since they contain a copy of the keys and of the tokens. Every change takes the lock: the
/// rotation command, the server start (`ServerKeys::load_or_create`) and saving a bug report token.
pub fn lock(path: &Path) -> std::io::Result<SecretsLock> {
    static PROCESS: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let process = PROCESS.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let mut file = path.as_os_str().to_owned();
    file.push(".lock");
    let locked = SecretsLock {
        _file: crate::directory::FileLock::acquire(Path::new(&file))?,
        _process: process,
    };
    discard_stale_temporaries(path);
    Ok(locked)
}

/// Removes the [`write_private`] temporary files for `path` (exactly `<name>.<digits>-<digits>.tmp`
/// in the directory of `path`, nothing else) and logs each one (the name only).
fn discard_stale_temporaries(path: &Path) {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return;
    };
    let dir = match path.parent().filter(|d| !d.as_os_str().is_empty()) {
        Some(d) => d,
        None => Path::new("."),
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let file = entry.file_name();
        let Some(file) = file.to_str() else {
            continue;
        };
        if !is_temporary_of(name, file) {
            continue;
        }
        // A link or a directory of that name is not a file of ours.
        if !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        match std::fs::remove_file(entry.path()) {
            Ok(()) => tracing::warn!(
                file = %file,
                "прибрано тимчасовий файл перерваного запису {name}: у ньому була копія ключів підпису й токенів"
            ),
            Err(e) => tracing::error!(file = %file, "тимчасовий файл {name} не прибрано: {e}"),
        }
    }
}

/// Whether `file` is a temporary file of [`write_private`] for the file `name`:
/// `<name>.<process>-<n>.tmp`, both numbers decimal.
fn is_temporary_of(name: &str, file: &str) -> bool {
    let Some(rest) = file
        .strip_prefix(name)
        .and_then(|r| r.strip_prefix('.'))
        .and_then(|r| r.strip_suffix(".tmp"))
    else {
        return false;
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    rest.split_once('-')
        .is_some_and(|(pid, n)| digits(pid) && digits(n))
}

impl Secrets {
    /// Reads `path`; a missing file gives empty secrets. A file that cannot be read or parsed is an
    /// error, because writing over it would silently lose the tokens.
    ///
    /// A symbolic link in place of the file is rejected: the keys and tokens come from the file in
    /// the data directory itself, never from wherever a link points (the orchestrator's keys come
    /// through `OBLIK_SIGNING_KEYS_FILE` instead).
    pub fn load(path: &Path) -> std::io::Result<Secrets> {
        #[cfg(test)]
        tests::pause_in_load(path);
        match read_not_following(path) {
            Ok(Some(bytes)) => serde_json::from_slice(&bytes).map_err(|e| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("{SECRETS_FILE} не прочитано: {e}"),
                )
            }),
            Ok(None) => Ok(Secrets::default()),
            Err(e) => Err(e),
        }
    }

    /// Writes `path` atomically with the permissions of the user only; empty secrets (no
    /// token, no signing key) remove the file.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if self.bug_report.issues.is_none()
            && self.bug_report.files.is_none()
            && self.signing_keys.is_empty()
            && self.local_token.is_none()
        {
            return match std::fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        let mut s = self.clone();
        s.schema = SECRETS_SCHEMA;
        let mut bytes = serde_json::to_vec_pretty(&s).map_err(std::io::Error::other)?;
        bytes.push(b'\n');
        write_private(path, &bytes)
    }
}

/// The bytes of the regular file at `path`, never read through a symbolic link; `None` if there is
/// no file. The opened file is checked to be the one at `path` itself (comparing the device and
/// inode of the opened file and of the name, not followed). A name that is a link is rejected. If
/// the name points to another regular file by then (an atomic write renamed a new file over it
/// between opening and checking), it is read again, a few times before giving up with an error.
fn read_not_following(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    for _ in 0..8 {
        if let Some(read) = read_not_following_once(path)? {
            return Ok(read);
        }
    }
    Err(std::io::Error::other(format!(
        "{SECRETS_FILE} не прочитано: файл щоразу замінюють під час читання"
    )))
}

/// One attempt of [`read_not_following`]: `None` means the file was replaced meanwhile, so try
/// again.
fn read_not_following_once(path: &Path) -> std::io::Result<Option<Option<Vec<u8>>>> {
    use std::io::Read as _;
    let linked = || {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "{SECRETS_FILE} — символьне посилання, а не файл: ключі підпису й токени беруться лише з самого файла в теці даних; замініть посилання файлом"
            ),
        )
    };
    let mut file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            // A dangling link is still a link.
            let dangling =
                std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink());
            return if dangling {
                Err(linked())
            } else {
                Ok(Some(None))
            };
        }
        Err(e) => return Err(e),
    };
    let name = std::fs::symlink_metadata(path)?;
    if name.file_type().is_symlink() {
        return Err(linked());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        let opened = file.metadata()?;
        if (opened.dev(), opened.ino()) != (name.dev(), name.ino()) {
            // Replaced since the opening (or a link then): look again.
            return Ok(None);
        }
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(Some(Some(bytes)))
}

/// The variable holding the signing keys shared by several processes.
pub const SIGNING_KEYS_ENV: &str = "OBLIK_SIGNING_KEYS";

/// One signing key: its id and 32 bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct SigningKey {
    kid: String,
    bytes: [u8; 32],
    /// It verifies but does not sign yet: the first phase of a normal rotation
    /// ([`StoredSigningKey::pending`]); no term retires it.
    pending: bool,
}

impl std::fmt::Debug for SigningKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SigningKey({}, ***)", self.kid)
    }
}

impl SigningKey {
    /// A key with a valid `kid`: 1–64 of `A–Z a–z 0–9 _ -` (it travels inside a signed text
    /// separated by dots).
    pub fn new(kid: &str, bytes: [u8; 32]) -> Result<SigningKey, String> {
        let ok = !kid.is_empty()
            && kid.len() <= 64
            && kid
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        if !ok {
            return Err(format!(
                "kid «{kid}» має бути з 1–64 латинських літер, цифр, «_» чи «-»"
            ));
        }
        Ok(SigningKey {
            kid: kid.to_string(),
            bytes,
            pending: false,
        })
    }

    /// A key of known bytes under the kid `test` (tests that need a state of a known term).
    pub fn for_tests(bytes: [u8; 32]) -> SigningKey {
        SigningKey {
            kid: "test".to_string(),
            bytes,
            pending: false,
        }
    }

    /// A random key with a new `kid` (`k<UTC time>-<random>`).
    fn generate() -> std::io::Result<SigningKey> {
        let mut bytes = [0u8; 32];
        let mut tag = [0u8; 3];
        getrandom::fill(&mut bytes)
            .and_then(|()| getrandom::fill(&mut tag))
            .map_err(|e| {
                std::io::Error::other(format!("генератор випадкових чисел недоступний: {e}"))
            })?;
        let kid = format!(
            "k{}-{}",
            crate::clock::now().format("%Y%m%d%H%M%S"),
            hex::encode(tag)
        );
        Ok(SigningKey {
            kid,
            bytes,
            pending: false,
        })
    }

    pub fn kid(&self) -> &str {
        &self.kid
    }

    pub fn bytes(&self) -> &[u8; 32] {
        &self.bytes
    }

    /// It verifies but does not sign yet (the first phase of a normal rotation).
    pub fn is_pending(&self) -> bool {
        self.pending
    }

    fn stored(&self, created_at: String) -> StoredSigningKey {
        use base64::Engine as _;
        StoredSigningKey {
            kid: self.kid.clone(),
            key: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(self.bytes),
            created_at,
            pending: self.pending,
        }
    }
}

/// 32 bytes of a key in base64 (standard or URL-safe, with or without padding).
fn decode_key(kid: &str, text: &str) -> Result<[u8; 32], String> {
    use base64::Engine as _;
    use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
    let text = text.trim();
    let bytes = [URL_SAFE_NO_PAD, URL_SAFE, STANDARD, STANDARD_NO_PAD]
        .iter()
        // saturate: an alphabet that cannot decode the key is skipped; when none can, the error below says the key is not base64
        .find_map(|e| e.decode(text).ok())
        .ok_or_else(|| format!("ключ «{kid}» — не base64"))?;
    bytes
        .try_into()
        .map_err(|b: Vec<u8>| format!("ключ «{kid}» має 32 байти, а не {}", b.len()))
}

/// How often a process checks whether its key file has changed: a rotation reaches every process of
/// the data directory within this time, without a restart.
pub const KEYS_RECHECK: std::time::Duration = std::time::Duration::from_secs(5);

/// How long a key retired by a [`Rotation::Normal`] still verifies, counted from the creation of
/// the key that replaced it. It is the longest lifetime of anything a key seals (a confirmation
/// state or a delegated token: [`channel::MAX_STATE_TTL`], the bound of `channel::Ttl`), plus
/// [`KEYS_RECHECK`], during which a process that has not checked the file yet still seals with the
/// old key, plus the clock skew between processes that the delegated token check allows
/// (`crate::auth_delegated::SKEW`): a token issued by a process whose clock is ahead lives that
/// much longer on another one. One constant serves both the file ([`ServerKeys::load_or_create`],
/// [`rotate_signing_keys`]) and a process's memory ([`ServerKeys::pruned`]).
pub const RETIRED_KEY_TERM: std::time::Duration = channel::MAX_STATE_TTL
    .saturating_add(KEYS_RECHECK)
    .saturating_add(std::time::Duration::from_secs(crate::auth_delegated::SKEW));

/// How long the first phase of a normal rotation ([`rotate_signing_keys`]) waits before the new key
/// signs. By then every process that serves requests has checked the file ([`KEYS_RECHECK`] plus
/// two spare seconds for the check and the command itself).
pub const ROTATION_PAUSE: std::time::Duration =
    KEYS_RECHECK.saturating_add(std::time::Duration::from_secs(2));

/// Where the keys of a server come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeySource {
    /// [`SIGNING_KEYS_ENV`] itself: never reread.
    Env,
    /// The file named by `OBLIK_SIGNING_KEYS_FILE` (a secret of the orchestrator): reread when it
    /// changes, never written.
    EnvFile(PathBuf),
    /// `signingKeys` of a `secrets.json`: reread when it changes; `ledgerd server
    /// rotate-signing-keys` writes it.
    File(PathBuf),
    /// A key of this process only: a confirmation does not survive a restart and does not pass
    /// to another process.
    Process,
}

impl KeySource {
    /// Whether the keys come from the environment (the variable or its file): the orchestrator
    /// gives the same ones to several processes.
    pub fn is_environment(&self) -> bool {
        matches!(self, KeySource::Env | KeySource::EnvFile(_))
    }

    /// The file a process rereads, if any.
    pub fn watched_file(&self) -> Option<&Path> {
        match self {
            KeySource::File(p) | KeySource::EnvFile(p) => Some(p),
            KeySource::Env | KeySource::Process => None,
        }
    }
}

/// The server's signing keys: the first one signs, all of them verify. An empty set (a broken
/// `OBLIK_SIGNING_KEYS`, no randomness) signs nothing that verifies, so the server fails closed.
#[derive(Debug, Clone)]
pub struct ServerKeys {
    keys: std::sync::Arc<[SigningKey]>,
    source: KeySource,
    /// When the active key was created (`createdAt` of `secrets.json`); `None` if unknown (the
    /// environment, a process key), and then no key is retired by time.
    active_since: Option<chrono::DateTime<chrono::Utc>>,
}

impl ServerKeys {
    /// The given keys, the active one first.
    pub fn new(keys: Vec<SigningKey>, source: KeySource) -> ServerKeys {
        ServerKeys {
            keys: keys.into(),
            source,
            active_since: None,
        }
    }

    /// One random key of this process (a database in memory, a command of an edition, tests); none
    /// without a source of randomness.
    pub fn process() -> ServerKeys {
        let keys = match SigningKey::generate() {
            Ok(k) => vec![k],
            Err(e) => {
                tracing::error!(
                    error = %e,
                    "ключ підпису не створено: підтвердження дій агентів у каналах не працюватимуть"
                );
                Vec::new()
            }
        };
        ServerKeys::new(keys, KeySource::Process)
    }

    /// The keys of `OBLIK_SIGNING_KEYS`: a non-empty JSON array of `{kid, key}`, the kids
    /// distinct.
    pub fn parse_env(text: &str) -> Result<ServerKeys, String> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Entry {
            kid: String,
            key: String,
        }
        let entries: Vec<Entry> = serde_json::from_str(text).map_err(|e| {
            format!("{SIGNING_KEYS_ENV}: очікується JSON [{{\"kid\": …, \"key\": …}}]: {e}")
        })?;
        if entries.is_empty() {
            return Err(format!("{SIGNING_KEYS_ENV}: порожній перелік ключів"));
        }
        let mut keys: Vec<SigningKey> = Vec::with_capacity(entries.len());
        for e in entries {
            let key = SigningKey::new(e.kid.trim(), decode_key(&e.kid, &e.key)?)
                .map_err(|m| format!("{SIGNING_KEYS_ENV}: {m}"))?;
            if keys.iter().any(|k| k.kid == key.kid) {
                return Err(format!(
                    "{SIGNING_KEYS_ENV}: kid «{}» повторюється",
                    key.kid
                ));
            }
            keys.push(key);
        }
        Ok(ServerKeys::new(keys, KeySource::Env))
    }

    /// The keys of `signingKeys` in `path`; the first start writes one. Keys retired by a
    /// rotation are dropped once every state they signed has expired.
    pub fn load_or_create(path: &Path) -> std::io::Result<ServerKeys> {
        let _locked = lock(path)?;
        let mut secrets = Secrets::load(path)?;
        let now = crate::clock::now();
        let mut changed = prune_retired(&mut secrets.signing_keys, now);
        if secrets.signing_keys.is_empty() {
            secrets
                .signing_keys
                .push(SigningKey::generate()?.stored(crate::registry::now_rfc3339()));
            changed = true;
        }
        if changed {
            secrets.save(path)?;
        }
        warn_of_forgotten_pending(&secrets.signing_keys, path, now);
        keys_of(&secrets.signing_keys, path)
    }

    /// A server's keys: [`SIGNING_KEYS_ENV`] (`env`) takes precedence over the file; without a
    /// file, a process key is used. A broken variable gives no keys (fail closed: a confirmation
    /// never passes with a key the administrator did not intend). A file that cannot be read gives
    /// a process key (the file is not overwritten, because it holds the tokens too).
    pub fn resolve(env: Option<&str>, file: Option<&Path>) -> ServerKeys {
        if let Some(text) = env.filter(|t| !t.trim().is_empty()) {
            return ServerKeys::parse_env(text).unwrap_or_else(|e| {
                tracing::error!("{e}; підтвердження дій агентів у каналах не працюватимуть");
                ServerKeys::new(Vec::new(), KeySource::Env)
            });
        }
        match file {
            Some(path) => ServerKeys::load_or_create(path).unwrap_or_else(|e| {
                tracing::error!(
                    file = %path.display(),
                    "ключі підпису не прочитано: {e}; підтвердження дій агентів у каналах діятимуть лише до перезапуску"
                );
                ServerKeys::process()
            }),
            None => ServerKeys::process(),
        }
    }

    /// [`Self::resolve`] with this process's variable, or the keys from the file of
    /// `OBLIK_SIGNING_KEYS_FILE` (a secret of the orchestrator, `crate::config`). The latter's
    /// source is [`KeySource::EnvFile`], and the process rereads it when the file changes.
    pub fn from_env_or_file(file: Option<&Path>) -> ServerKeys {
        let env = crate::config::process_env;
        let direct = env(SIGNING_KEYS_ENV).filter(|v| !v.trim().is_empty());
        let secret_file = env(&signing_keys_file_env()).filter(|v| !v.trim().is_empty());
        if let (None, Some(path)) = (direct, secret_file) {
            return ServerKeys::from_secret_file(Path::new(path.trim()));
        }
        let value = crate::config::process_value(SIGNING_KEYS_ENV);
        ServerKeys::resolve(value.as_deref(), file)
    }

    /// The keys from the file of `OBLIK_SIGNING_KEYS_FILE` at `path`. A file that cannot be read or
    /// parsed gives no keys (fail closed, like a broken variable), and rereading picks the file up
    /// once it is fixed.
    pub fn from_secret_file(path: &Path) -> ServerKeys {
        let source = KeySource::EnvFile(path.to_path_buf());
        ServerKeys::reread(&source).unwrap_or_else(|e| {
            tracing::error!(
                "{e}; делеговані токени агентів і підтвердження дій агентів у каналах не працюватимуть, доки файл не виправлять"
            );
            ServerKeys::new(Vec::new(), source)
        })
    }

    /// The current keys of a source, writing nothing: from `secrets.json` (no lock needed: its
    /// writes are atomic, so a reader sees the whole old or new file) or from the file of
    /// `OBLIK_SIGNING_KEYS_FILE`. Returns `Err` if the file cannot be read or parsed, it holds no
    /// key, or the source is not a file. The error text never contains a key.
    pub fn reread(source: &KeySource) -> Result<ServerKeys, String> {
        let (keys, path) = match source {
            KeySource::File(path) => {
                let secrets = Secrets::load(path).map_err(|e| e.to_string())?;
                let keys = keys_of(&secrets.signing_keys, path).map_err(|e| e.to_string())?;
                warn_of_forgotten_pending(&secrets.signing_keys, path, crate::clock::now());
                (keys, path)
            }
            KeySource::EnvFile(path) => {
                let var = signing_keys_file_env();
                // Followed through links, unlike `secrets.json`: the orchestrator names the path,
                // and a secret of Kubernetes is a link into `..data/` by its design.
                let text = std::fs::read_to_string(path)
                    .map_err(|e| format!("{var}={}: файл не прочитано ({e})", path.display()))?;
                let text = text.trim_end_matches(['\n', '\r']);
                if text.trim().is_empty() {
                    return Err(format!("{var}={}: файл порожній", path.display()));
                }
                let parsed = ServerKeys::parse_env(text)
                    .map_err(|e| format!("{var}={}: {e}", path.display()))?;
                let keys = ServerKeys {
                    source: source.clone(),
                    ..parsed
                };
                (keys, path)
            }
            KeySource::Env | KeySource::Process => {
                return Err("ці ключі не перечитуються: вони не з файла".into());
            }
        };
        if keys.keys.is_empty() {
            return Err(format!("{}: немає жодного ключа підпису", path.display()));
        }
        Ok(keys)
    }

    /// [`Self::pruned`], or the same keys if no retired key has expired.
    fn without_retired_over(self, now: chrono::DateTime<chrono::Utc>) -> ServerKeys {
        match self.pruned(now) {
            Some(pruned) => pruned,
            None => self,
        }
    }

    /// The same keys without the retired ones, once the active key is older than
    /// [`RETIRED_KEY_TERM`] at `now` (a key that does not sign yet, [`SigningKey::is_pending`],
    /// stays). `None` if there is nothing to drop: no retired key, or the time of the active key is
    /// unknown (environment keys, which the orchestrator retires itself).
    pub fn pruned(&self, now: chrono::DateTime<chrono::Utc>) -> Option<ServerKeys> {
        let since = self.active_since?;
        let retired = self.keys.iter().skip(1).any(|k| !k.pending);
        (retired && retired_are_over(since, now)).then(|| ServerKeys {
            keys: self
                .keys
                .iter()
                .enumerate()
                .filter(|(i, k)| *i == 0 || k.pending)
                .map(|(_, k)| k.clone())
                .collect::<Vec<_>>()
                .into(),
            source: self.source.clone(),
            active_since: self.active_since,
        })
    }

    /// Describes the problem if a key of `self` has the kid of a key of `current` but different
    /// bytes (a key swapped under the same name): a token sealed with the old bytes would then look
    /// forged rather than stale, so the file is treated as broken. `None` if there is no such key.
    fn swapped_from(&self, current: &ServerKeys) -> Option<String> {
        let swapped: Vec<&str> = self
            .keys
            .iter()
            .filter(|k| current.get(&k.kid).is_some_and(|c| c.bytes != k.bytes))
            .map(|k| k.kid.as_str())
            .collect();
        (!swapped.is_empty()).then(|| {
            format!(
                "під kid {} у файлі інший ключ, ніж той, що вже діє: новий ключ потребує нового kid",
                swapped.join(", ")
            )
        })
    }

    /// Whether the keys are the same, in the same order and from the same source, meaning a
    /// rereading changed nothing.
    pub fn same_as(&self, other: &ServerKeys) -> bool {
        self.keys == other.keys && self.source == other.source
    }

    /// The key that signs.
    pub fn active(&self) -> Option<&SigningKey> {
        self.keys.first()
    }

    /// The key `kid`, active or retired.
    pub fn get(&self, kid: &str) -> Option<&SigningKey> {
        self.keys.iter().find(|k| k.kid == kid)
    }

    /// The kids, the active one first.
    pub fn kids(&self) -> Vec<&str> {
        self.keys.iter().map(|k| k.kid.as_str()).collect()
    }

    pub fn source(&self) -> &KeySource {
        &self.source
    }
}

/// The keys of the stored entries. A repeated `kid` makes the file broken (as in
/// `OBLIK_SIGNING_KEYS`): two keys under one name would let a token open with either. The retired
/// keys are taken only if the `createdAt` of the active key parses, since it ends their term; with
/// an unreadable date they would verify forever, so they are left out (one `error` is logged; the
/// keys that do not sign yet stay, because they retire nothing).
fn keys_of(stored: &[StoredSigningKey], path: &Path) -> std::io::Result<ServerKeys> {
    let invalid = |m: String| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("{SECRETS_FILE} → signingKeys: {m}"),
        )
    };
    let mut keys: Vec<SigningKey> = Vec::with_capacity(stored.len());
    for s in stored {
        let mut key = SigningKey::new(&s.kid, decode_key(&s.kid, &s.key).map_err(invalid)?)
            .map_err(invalid)?;
        if keys.iter().any(|k| k.kid == key.kid) {
            return Err(invalid(format!("kid «{}» повторюється", key.kid)));
        }
        key.pending = s.pending;
        keys.push(key);
    }
    let active_since = match stored.first().map(created_at) {
        Some(Ok(since)) => Some(since),
        Some(Err(unread)) => {
            let retired: Vec<String> = keys
                .iter()
                .skip(1)
                .filter(|k| !k.pending)
                .map(|k| k.kid.clone())
                .collect();
            if !retired.is_empty() {
                tracing::error!(
                    file = %path.display(),
                    "дата створення активного ключа підпису не читається ({unread}): відставлені ключі ({}) не беруться — їхній строк не порахувати",
                    retired.join(", ")
                );
                let mut first = true;
                keys.retain(|k| std::mem::take(&mut first) || k.pending);
            }
            None
        }
        None => None,
    };
    Ok(ServerKeys {
        active_since,
        ..ServerKeys::new(keys, KeySource::File(path.to_path_buf()))
    })
}

/// The kids of the pending keys of `stored` older than [`RETIRED_KEY_TERM`] at `now`. They are left
/// by a normal rotation interrupted during its pause and never run again: such a key verifies
/// forever and signs nothing.
fn forgotten_pending(stored: &[StoredSigningKey], now: chrono::DateTime<chrono::Utc>) -> Vec<&str> {
    stored
        .iter()
        .filter(|k| k.pending && created_at(k).is_ok_and(|at| retired_are_over(at, now)))
        .map(|k| k.kid.as_str())
        .collect()
}

/// Logs one `warn` per reading of the file (the start, a rereading after a change: one per event,
/// like the `error` for a broken file) when [`forgotten_pending`] finds a key, saying what to do.
fn warn_of_forgotten_pending(
    stored: &[StoredSigningKey],
    path: &Path,
    now: chrono::DateTime<chrono::Utc>,
) {
    let forgotten = forgotten_pending(stored, now);
    if !forgotten.is_empty() {
        tracing::warn!(
            file = %path.display(),
            "ключ підпису {} чекає вже понад строк відставленого ключа: його заміну перервали в паузі й більше не запускали, тож він лише перевіряє й нічого не підписує. Запустіть «ledgerd server rotate-signing-keys» ще раз (вона продовжить цю заміну) або з --drop-old",
            forgotten.join(", ")
        );
    }
}

/// A stored key's `createdAt`; `Err` holds the text that does not parse as a date.
fn created_at(key: &StoredSigningKey) -> Result<chrono::DateTime<chrono::Utc>, String> {
    chrono::DateTime::parse_from_rfc3339(&key.created_at)
        .map(|t| t.with_timezone(&chrono::Utc))
        .map_err(|_| format!("«{}»", key.created_at))
}

/// Whether the keys retired when the active one was made at `since` have expired by `now`
/// ([`RETIRED_KEY_TERM`] has passed).
fn retired_are_over(
    since: chrono::DateTime<chrono::Utc>,
    now: chrono::DateTime<chrono::Utc>,
) -> bool {
    // saturate: a term beyond the range of chrono is the longest one, so the key never counts as expired
    let term = chrono::Duration::from_std(RETIRED_KEY_TERM).unwrap_or(chrono::Duration::MAX);
    now.signed_duration_since(since) > term
}

/// Drops the retired keys (all but the first and those that do not sign yet) once the first is
/// older than [`RETIRED_KEY_TERM`]; returns `true` if anything was dropped. With an unreadable
/// date, the file is left as is ([`keys_of`] leaves such retired keys out of the set).
fn prune_retired(keys: &mut Vec<StoredSigningKey>, now: chrono::DateTime<chrono::Utc>) -> bool {
    let retired = keys.iter().skip(1).any(|k| !k.pending);
    let over = keys
        .first()
        .map(created_at)
        .is_some_and(|since| since.is_ok_and(|since| retired_are_over(since, now)));
    if !(retired && over) {
        return false;
    }
    let mut first = true;
    keys.retain(|k| std::mem::take(&mut first) || k.pending);
    true
}

/// How [`rotate_signing_keys`] replaces the keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rotation {
    /// A planned replacement: the new key signs and the old ones still verify for
    /// [`RETIRED_KEY_TERM`], so tokens and states issued earlier stay valid until their term ends.
    Normal,
    /// An emergency (`--drop-old`): only the new key remains, so every delegated token and
    /// confirmation state sealed earlier stops opening.
    DropOld,
}

/// What [`rotate_signing_keys`] did: the kids only, never a key.
#[derive(Debug, Clone)]
pub struct Rotated {
    pub rotation: Rotation,
    /// The kid of the new active key.
    pub active: String,
    /// The kids that still verify (a [`Rotation::Normal`]).
    pub retired: Vec<String>,
    /// The kids dropped now: all the old ones ([`Rotation::DropOld`]) or the retired ones whose
    /// term had expired.
    pub dropped: Vec<String>,
    /// Whether an interrupted normal rotation was finished: its pending key now signs.
    pub continued: bool,
    /// The keys now in the file.
    pub keys: ServerKeys,
}

impl Rotated {
    /// The `details` of the server journal row `SIGNING_KEYS_ROTATED`: the mode and the kids.
    pub fn journal_details(&self) -> serde_json::Value {
        serde_json::json!({
            "dropOld": self.rotation == Rotation::DropOld,
            "kid": self.active,
            "retired": self.retired,
            "dropped": self.dropped,
            "continued": self.continued,
        })
    }

    /// What the operator of the command reads: what was done and what follows.
    pub fn report(&self) -> String {
        let term = RETIRED_KEY_TERM.as_secs();
        let mut lines = Vec::new();
        match self.rotation {
            Rotation::Normal => {
                lines.push("Ключі підпису замінено: звичайна заміна.".to_string());
                if self.continued {
                    lines.push(format!(
                        "Продовжено заміну, перервану раніше: її новий ключ {} уже був у файлі, другого не створено.",
                        self.active
                    ));
                }
                lines.push(format!(
                    "Новий ключ: {} — ним сервер підписує нові делеговані токени агентів і підтвердження агентів.",
                    self.active
                ));
                if !self.retired.is_empty() {
                    lines.push(format!(
                        "Попередні ключі ({}) ще перевіряють видане до заміни й вилучаються самі через {} хв {} с: делеговані токени й незавершені підтвердження агентів доживають свій строк.",
                        self.retired.join(", "),
                        term / 60,
                        term % 60
                    ));
                }
                if !self.dropped.is_empty() {
                    lines.push(format!(
                        "Ключі, строк яких минув, вилучено: {}.",
                        self.dropped.join(", ")
                    ));
                }
                lines.push(format!(
                    "Спершу новий ключ лише перевіряв, а підписувати почав через {} с, коли всі запущені процеси сервера з цим файлом ключів його вже перечитали: жоден чинний токен не став застарілим.",
                    ROTATION_PAUSE.as_secs()
                ));
            }
            Rotation::DropOld => {
                lines.push(format!(
                    "Ключі підпису замінено аварійно: старі ключі ({}) вилучено.",
                    self.dropped.join(", ")
                ));
                lines.push(format!("Новий ключ: {}.", self.active));
                lines.push(format!(
                    "За ≤ {} с запущені процеси сервера з цим файлом ключів перестануть приймати підписане старими ключами: усі делеговані токени агентів і незавершені підтвердження агентів перестануть діяти. Помічник візьме новий токен сам; дію, що чекала підтвердження, агентові треба почати знову.",
                    KEYS_RECHECK.as_secs()
                ));
                lines.push(
                    "Людей аварійна заміна не виганяє: вхід людини й збережений токен агента ключами не підписані — щоб вигнати, завершіть сеанси (Адміністрування → Хто працює) чи змініть паролі."
                        .to_string(),
                );
            }
        }
        lines.join("\n")
    }
}

/// Loads the keys of `path` under its lock for a rotation. Rejected, writing nothing, if there are
/// none (the first start of the server creates them, so a mistyped data directory gets no new key
/// file) or the file is broken ([`keys_of`]: a repeated `kid` and the like).
fn load_for_rotation(path: &Path) -> std::io::Result<Secrets> {
    let secrets = Secrets::load(path)?;
    if secrets.signing_keys.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!(
                "у {} немає ключів підпису: їх створює перший запуск сервера з цією текою даних; нічого не змінено",
                path.display()
            ),
        ));
    }
    keys_of(&secrets.signing_keys, path)?;
    Ok(secrets)
}

/// A new key whose kid is not in `taken` (two keys created in the same second share the kid prefix,
/// so the random part could repeat).
fn new_key(taken: &[String]) -> std::io::Result<SigningKey> {
    let mut new = SigningKey::generate()?;
    while taken.contains(&new.kid) {
        new = SigningKey::generate()?;
    }
    Ok(new)
}

/// Replaces the signing keys of `path`; each write happens under [`lock`].
///
/// [`Rotation::Normal`] runs in two phases, so that no process ever gets a token of a key it does
/// not know: processes check the file at different moments, and a key that started signing
/// immediately would give `TOKEN_STALE` on a process that had not checked yet.
/// 1. Expired retired keys are dropped and the new key is written **second and pending**
///    ([`StoredSigningKey::pending`]): the active key keeps signing, and every process that checks
///    the file learns the new one and verifies with it.
/// 2. `wait(`[`ROTATION_PAUSE`]`)`: the lock is not held meanwhile (saving a bug report token does
///    not wait), and every process serving requests checks the file within [`KEYS_RECHECK`].
/// 3. The new key moves first (`createdAt` is now: its term as the active key begins), and the old
///    active key stays second to verify for [`RETIRED_KEY_TERM`].
///
/// A rotation interrupted between the phases (the command killed) is **continued** by the next
/// normal one: the pending key in the file is taken as the new key, so no second key is created and
/// none is lost, and it waits the pause again (processes may not have checked yet). Two concurrent
/// operators therefore make a single rotation, and both journal rows name its kid. If the pending
/// key is gone by the third step (an emergency rotation in between), it is an error and nothing is
/// written.
///
/// [`Rotation::DropOld`] is a single write with no pause, keeping only the new key (the pending one
/// is dropped too).
pub fn rotate_signing_keys(
    path: &Path,
    rotation: Rotation,
    wait: &mut dyn FnMut(std::time::Duration),
) -> std::io::Result<Rotated> {
    // Phase 1 (or the whole of an emergency).
    let (before, kid, continued) = {
        let _locked = lock(path)?;
        let mut secrets = load_for_rotation(path)?;
        let before: Vec<String> = secrets.signing_keys.iter().map(|k| k.kid.clone()).collect();
        prune_retired(&mut secrets.signing_keys, crate::clock::now());
        if rotation == Rotation::DropOld {
            let new = new_key(&before)?;
            secrets.signing_keys = vec![new.stored(crate::registry::now_rfc3339())];
            secrets.save(path)?;
            let keys = keys_of(&secrets.signing_keys, path)?;
            return Ok(Rotated {
                rotation,
                active: new.kid,
                retired: Vec::new(),
                dropped: before,
                continued: false,
                keys,
            });
        }
        let pending = secrets
            .signing_keys
            .iter()
            .skip(1)
            .find(|k| k.pending)
            .map(|k| k.kid.clone());
        match pending {
            Some(kid) => (before, kid, true),
            None => {
                let mut new = new_key(&before)?;
                new.pending = true;
                let at = secrets.signing_keys.len().min(1);
                secrets
                    .signing_keys
                    .insert(at, new.stored(crate::registry::now_rfc3339()));
                secrets.save(path)?;
                (before, new.kid, false)
            }
        }
    };
    // Phase 2: every process learns the new key before it signs.
    wait(ROTATION_PAUSE);
    // phase 3
    let _locked = lock(path)?;
    let mut secrets = load_for_rotation(path)?;
    let at = secrets.signing_keys.iter().position(|k| k.kid == kid);
    match at {
        Some(0) => {} // another operator finished this very rotation
        Some(i) => {
            let mut promoted = secrets.signing_keys.remove(i);
            promoted.pending = false;
            promoted.created_at = crate::registry::now_rfc3339();
            secrets.signing_keys.insert(0, promoted);
            secrets.save(path)?;
        }
        None => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!(
                    "новий ключ {kid} зник із файла, поки сервер його перечитував (його прибрала інша заміна — подивіться журнал серверних дій); нічого не змінено"
                ),
            ));
        }
    }
    let keys = keys_of(&secrets.signing_keys, path)?;
    let retired: Vec<String> = keys.kids()[1..].iter().map(|k| k.to_string()).collect();
    Ok(Rotated {
        rotation,
        dropped: before
            .into_iter()
            .filter(|k| *k != kid && !retired.contains(k))
            .collect(),
        active: kid,
        retired,
        continued,
        keys,
    })
}

/// `ledgerd server rotate-signing-keys` without its argument handling and printing (the command
/// line, `cli.rs`, finds `file` and `catalog` and prints [`Rotated::report`]). The orchestrator's
/// keys in `env` are rejected ([`rotation_refusal`]) with a `REFUSED` row in the server journal;
/// otherwise it runs [`rotate_signing_keys`] and writes a `SIGNING_KEYS_ROTATED` row (`CONSOLE`,
/// the mode and the kids). `catalog` is the data directory's catalog; with `None` (`serve --db`,
/// whose server journal lives in process memory), no row is written. `Err` is the text for the
/// operator, never a key.
///
/// `wait` is the pause between the phases of a normal rotation ([`rotate_signing_keys`]): the
/// binary tells the operator why it is waiting and sleeps; a test moves the clocks of its
/// processes.
pub fn rotate_from_console(
    file: &Path,
    catalog: Option<&crate::catalog::Catalog>,
    rotation: Rotation,
    env: crate::config::Env<'_>,
    wait: &mut dyn FnMut(std::time::Duration),
) -> Result<Rotated, String> {
    use crate::catalog::journal::{Action, Event, Via, record};
    let drop_old = rotation == Rotation::DropOld;
    if let Some(refusal) = rotation_refusal(env) {
        if let Some(catalog) = catalog {
            let event = Event::new(Action::SigningKeysRotated, Via::Console)
                .details(serde_json::json!({"dropOld": drop_old, "reason": "ENVIRONMENT"}))
                .refused();
            catalog.record(&event);
        }
        return Err(refusal);
    }
    let rotated = rotate_signing_keys(file, rotation, wait)
        .map_err(|e| format!("Ключі підпису не замінено: {e}"))?;
    if let Some(catalog) = catalog {
        let event =
            Event::new(Action::SigningKeysRotated, Via::Console).details(rotated.journal_details());
        catalog.write(|c| record(c, &event)).map_err(|e| {
            format!(
                "{}\n\nАле подію не записано в журнал серверних дій: {e}. Ключі вже замінено — повторювати команду не треба.",
                rotated.report()
            )
        })?;
    }
    Ok(rotated)
}

/// `OBLIK_SIGNING_KEYS_FILE`.
fn signing_keys_file_env() -> String {
    format!("{SIGNING_KEYS_ENV}{}", crate::config::names::FILE_SUFFIX)
}

/// Why `ledgerd server rotate-signing-keys` does not rotate the keys of `env`: they come from the
/// orchestrator (`OBLIK_SIGNING_KEYS` or its file), and the command writes only `secrets.json`.
/// `None` if the keys are in the file, so the command may rotate them.
pub fn rotation_refusal(env: crate::config::Env<'_>) -> Option<String> {
    let set = |name: &str| env(name).filter(|v| !v.trim().is_empty());
    let file_var = signing_keys_file_env();
    if set(SIGNING_KEYS_ENV).is_some() {
        return Some(format!(
            "Ключі підпису задано змінною {SIGNING_KEYS_ENV}: ця команда їх не змінює, а процес сервера змінну не перечитує. Замініть ключі в змінній — новий ключ першим і попередній другим (звичайна заміна) або лише новий ключ (аварійна) — і перезапустіть усі процеси сервера. Нічого не змінено."
        ));
    }
    if let Some(path) = set(&file_var) {
        return Some(format!(
            "Ключі підпису задано файлом секрету {file_var} ({}): ця команда його не змінює, файл належить оркестраторові. Замініть секрет — новий ключ першим і попередній другим (звичайна заміна) або лише новий ключ (аварійна). Процеси сервера перечитують цей файл за ≤ {} с після його зміни; у Docker Swarm секрет замінюють оновленням служби, яке перезапускає процеси. Нічого не змінено.",
            path.trim(),
            KEYS_RECHECK.as_secs()
        ));
    }
    None
}

/// A file stamp, to tell whether the file changed since the last check: the device and inode (a
/// rename over the file, as in this module's write or an orchestrator secret swapped via a link,
/// gives a new inode whatever the file system clock), the size and the last change times.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FileStamp {
    len: u64,
    modified: Option<std::time::SystemTime>,
    #[cfg(unix)]
    inode: (u64, u64),
    #[cfg(unix)]
    changed: (i64, i64),
}

impl FileStamp {
    /// The stamp of `path` (following links).
    fn of(path: &Path) -> std::io::Result<FileStamp> {
        let meta = std::fs::metadata(path)?;
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt as _;
        Ok(FileStamp {
            len: meta.len(),
            // saturate: a platform without the modification time; the other fields still detect a
            // file change
            modified: meta.modified().ok(),
            #[cfg(unix)]
            inode: (meta.dev(), meta.ino()),
            #[cfg(unix)]
            changed: (meta.ctime(), meta.ctime_nsec()),
        })
    }
}

/// What a process knows about its key file between two checks ([`KeyWatch::look`]). The caller
/// (`crate::services::Services::keys`) handles the timing: at most one check per [`KEYS_RECHECK`].
#[derive(Debug, Default)]
pub struct KeyWatch {
    /// The file stamp at the last successful read; `None` if not read since the keys were set (the
    /// first check reads the file).
    seen: Option<FileStamp>,
    /// The failure already logged, as the file stamp at that time (`Some(None)` if the file could
    /// not be examined). One `error` per event, not per check.
    told: Option<Option<FileStamp>>,
}

impl KeyWatch {
    /// Checks the file of `current` once at `now` and returns the set the process should use from
    /// now on, or `None` to keep `current`. The file is reread when its stamp has changed (or after
    /// a failure, until it reads again). A failed read keeps `current` and logs `error` once per
    /// stamp. Expired retired keys are dropped from memory ([`ServerKeys::pruned`]); the file is
    /// never written here.
    pub fn look(
        &mut self,
        current: &ServerKeys,
        now: chrono::DateTime<chrono::Utc>,
    ) -> Option<ServerKeys> {
        let path = current.source().watched_file()?.to_path_buf();
        let stamp = FileStamp::of(&path);
        let unchanged = self.told.is_none()
            && matches!((&stamp, &self.seen), (Ok(looked), Some(seen)) if looked == seen);
        if unchanged {
            return self.prune(current, now);
        }
        // The stamp of the read or of the failure (`None` if the file could not be examined).
        let checked = |fresh: ServerKeys| match fresh.swapped_from(current) {
            Some(problem) => Err(problem),
            None => Ok(fresh),
        };
        let read = match stamp {
            Ok(stamp) => match ServerKeys::reread(current.source()).and_then(checked) {
                Ok(fresh) => Ok((stamp, fresh)),
                Err(e) => Err((Some(stamp), e)),
            },
            Err(e) => Err((None, format!("{}: файл не прочитано ({e})", path.display()))),
        };
        match read {
            Ok((stamp, fresh)) => {
                self.seen = Some(stamp);
                if self.told.take().is_some() {
                    tracing::info!(file = %path.display(), "ключі підпису знову прочитано");
                }
                let fresh = fresh.without_retired_over(now);
                if fresh.same_as(current) {
                    return None;
                }
                if let Some(active) = fresh.active() {
                    tracing::info!(
                        file = %path.display(),
                        kids = %fresh.kids().join(", "),
                        "ключі підпису перечитано: підписує {}",
                        active.kid()
                    );
                }
                Some(fresh)
            }
            Err((at, e)) => {
                if self.told.as_ref() != Some(&at) {
                    tracing::error!(
                        file = %path.display(),
                        "ключі підпису не перечитано: {e}; сервер працює на попередньому наборі ({})",
                        current.kids().join(", ")
                    );
                    self.told = Some(at);
                }
                self.prune(current, now)
            }
        }
    }

    /// `current` without its expired retired keys; the drop is logged.
    fn prune(
        &self,
        current: &ServerKeys,
        now: chrono::DateTime<chrono::Utc>,
    ) -> Option<ServerKeys> {
        let pruned = current.pruned(now)?;
        tracing::info!(
            kids = %pruned.kids().join(", "),
            "відставлені ключі підпису вилучено з пам'яті процесу: їхній строк минув"
        );
        Some(pruned)
    }
}

/// Atomically writes a file that only the user can read. A uniquely named temporary file
/// (`<name>.<process>-<n>.tmp`, so a writer never removes or overwrites another's) is created with
/// mode `0600` (Unix) before the bytes are written, synced and renamed over `path`, then the
/// directory is synced. A crash leaves the old or the new content, never a readable half.
pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}-{n}.tmp", std::process::id()));
    let tmp = PathBuf::from(tmp);
    let written = write_new_private(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, path));
    if written.is_err() {
        crate::paths::discard_file(&tmp);
    }
    written?;
    crate::paths::sync_parent(path);
    Ok(())
}

/// Creates `tmp` (it must not exist) with the permissions of the user only and writes `bytes`.
fn write_new_private(tmp: &Path, bytes: &[u8]) -> std::io::Result<()> {
    {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        let mut f = options.open(tmp)?;
        #[cfg(unix)]
        {
            // The umask may only remove bits; make the mode exact.
            use std::os::unix::fs::PermissionsExt as _;
            f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        }
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Barrier, Mutex};

    /// [`rotate_signing_keys`] without its pause (a test of the file alone: no process looks).
    fn rotate(path: &Path, rotation: Rotation) -> std::io::Result<Rotated> {
        rotate_signing_keys(path, rotation, &mut |_| {})
    }

    /// A pause of a [`Secrets::load`] of one file: it meets the test at the barrier, then waits
    /// for it there again.
    static PAUSE: Mutex<Option<(PathBuf, Arc<Barrier>)>> = Mutex::new(None);

    pub(super) fn pause_in_load(path: &Path) {
        let pause = PAUSE.lock().unwrap_or_else(|p| p.into_inner()).clone();
        if let Some((at, barrier)) = pause
            && at == path
        {
            barrier.wait();
            barrier.wait();
        }
    }

    /// A load-modify-save of `secrets.json` holds the inter-process file lock from load to save, so
    /// a key rotation concurrent with a start (or a token save) loses neither change.
    #[test]
    fn a_change_of_the_secrets_holds_their_lock() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SECRETS_FILE);
        ServerKeys::load_or_create(&path).unwrap();
        let barrier = Arc::new(Barrier::new(2));
        *PAUSE.lock().unwrap() = Some((path.clone(), barrier.clone()));
        let lock_file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.path().join("secrets.json.lock"))
            .unwrap();
        std::thread::scope(|s| {
            let rotation = s.spawn(|| rotate(&path, Rotation::Normal));
            // The rotation is loading the file (and will save it).
            barrier.wait();
            *PAUSE.lock().unwrap() = None;
            let held = lock_file.try_lock();
            barrier.wait();
            assert!(
                matches!(held, Err(std::fs::TryLockError::WouldBlock)),
                "another process could change the file now: {held:?}"
            );
            assert_eq!(rotation.join().unwrap().unwrap().keys.kids().len(), 2);
        });
        lock_file
            .try_lock()
            .expect("the lock is free after the save");
    }

    fn token(s: &str) -> StoredToken {
        StoredToken::new(s)
    }

    #[test]
    fn a_missing_file_is_empty_and_empty_secrets_remove_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SECRETS_FILE);
        assert_eq!(Secrets::load(&path).unwrap(), Secrets::default());
        let mut s = Secrets::default();
        s.bug_report.issues = Some(token("ghp_ISSUES_SECRET_123456"));
        s.save(&path).unwrap();
        assert!(path.exists());
        let back = Secrets::load(&path).unwrap();
        assert_eq!(back.schema, SECRETS_SCHEMA);
        assert_eq!(back.bug_report, s.bug_report);
        Secrets::default().save(&path).unwrap();
        assert!(!path.exists());
        // Removing a file that is not there is fine.
        Secrets::default().save(&path).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn the_file_is_readable_by_the_user_only() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SECRETS_FILE);
        // An old file readable by everyone is replaced by a private one.
        std::fs::write(&path, "{}").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let mut s = Secrets::default();
        s.bug_report.files = Some(token("github_pat_FILES_SECRET_1234"));
        s.save(&path).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{mode:o}");
    }

    /// The write leaves no temporary file behind and never removes or overwrites another writer's
    /// temporary file (with a shared `<name>.tmp`, one writer could remove the other's half-written
    /// file or rename it over the secrets).
    #[test]
    fn the_write_is_atomic_and_leaves_no_temporary_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SECRETS_FILE);
        // The temporary file of another writer (or of an interrupted write of an older version).
        let other = dir.path().join("secrets.json.tmp");
        std::fs::write(&other, "half").unwrap();
        let mut s = Secrets::default();
        s.bug_report.issues = Some(token("ghp_ONE_SECRET_1234567890"));
        s.save(&path).unwrap();
        s.bug_report.issues = Some(token("ghp_TWO_SECRET_1234567890"));
        s.save(&path).unwrap();
        let mut names: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(
            names,
            vec![SECRETS_FILE.to_string(), "secrets.json.tmp".to_string()]
        );
        assert_eq!(std::fs::read_to_string(&other).unwrap(), "half");
        let back = Secrets::load(&path).unwrap();
        assert_eq!(
            back.bug_report.issues.unwrap().token,
            "ghp_TWO_SECRET_1234567890"
        );
    }

    #[test]
    fn a_broken_file_is_an_error_not_an_empty_store() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SECRETS_FILE);
        std::fs::write(&path, "{broken").unwrap();
        let e = Secrets::load(&path).unwrap_err();
        assert!(e.to_string().contains("secrets.json"), "{e}");
    }

    #[test]
    fn tokens_are_masked() {
        let t = token("  ghp_abcdefghijklmnopqrstuvwxyz0123  ");
        assert_eq!(t.token, "ghp_abcdefghijklmnopqrstuvwxyz0123");
        assert_eq!(t.last4(), "0123");
        let dbg = format!("{t:?}");
        assert!(!dbg.contains("ghp_abc"), "{dbg}");
        assert!(dbg.contains("***"));
        // A short value would be shown whole, so none of it is shown.
        assert_eq!(last4("abc"), "***");
        assert_eq!(last4("12345678901"), "***");
    }

    fn key_text(byte: u8) -> String {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode([byte; 32])
    }

    #[test]
    fn the_first_start_writes_a_key_and_later_starts_read_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SECRETS_FILE);
        let first = ServerKeys::load_or_create(&path).unwrap();
        assert_eq!(first.source(), &KeySource::File(path.clone()));
        assert_eq!(first.kids().len(), 1);
        let bytes = std::fs::read(&path).unwrap();
        let again = ServerKeys::load_or_create(&path).unwrap();
        assert_eq!(again.kids(), first.kids());
        assert_eq!(
            again.active().unwrap().bytes(),
            first.active().unwrap().bytes()
        );
        // reading writes nothing
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        // The key is never shown.
        let shown = format!("{first:?} {:?}", Secrets::load(&path).unwrap());
        let stored = &Secrets::load(&path).unwrap().signing_keys[0].key;
        assert!(!shown.contains(stored.as_str()), "{shown}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "{mode:o}");
        }
    }

    #[test]
    fn the_tokens_and_the_keys_share_the_file_without_losing_each_other() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SECRETS_FILE);
        let keys = ServerKeys::load_or_create(&path).unwrap();
        // A token saved as `bug.token.set` does: load, change, save.
        let mut s = Secrets::load(&path).unwrap();
        s.bug_report.issues = Some(token("ghp_ISSUES_SECRET_123456"));
        s.save(&path).unwrap();
        assert_eq!(
            ServerKeys::load_or_create(&path).unwrap().kids(),
            keys.kids()
        );
        // A reset of the tokens (`bug.token.reset`) keeps the file: the keys are in it.
        let mut s = Secrets::load(&path).unwrap();
        s.bug_report = BugReportTokens::default();
        s.save(&path).unwrap();
        assert!(path.exists());
        assert_eq!(
            ServerKeys::load_or_create(&path).unwrap().kids(),
            keys.kids()
        );
        // A file from an older version without keys keeps its tokens and gets a key.
        let old = dir.path().join("old.json");
        std::fs::write(
            &old,
            r#"{"schema": 1, "bugReport": {"issues": {"token": "ghp_OLD_SECRET_1234567", "savedAt": "2026-11-01T10:00:00Z"}}}"#,
        )
        .unwrap();
        ServerKeys::load_or_create(&old).unwrap();
        let s = Secrets::load(&old).unwrap();
        assert_eq!(s.bug_report.issues.unwrap().token, "ghp_OLD_SECRET_1234567");
        assert_eq!(s.signing_keys.len(), 1);
    }

    #[test]
    fn a_rotation_puts_the_new_key_first_and_drops_the_old_one_after_the_term() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SECRETS_FILE);
        let old = ServerKeys::load_or_create(&path).unwrap();
        let old_kid = old.active().unwrap().kid().to_string();
        let rotated = rotate(&path, Rotation::Normal).unwrap().keys;
        assert_eq!(rotated.kids().len(), 2);
        assert_ne!(
            rotated.active().unwrap().kid(),
            old_kid,
            "the new key signs"
        );
        assert_eq!(
            rotated.get(&old_kid).unwrap().bytes(),
            old.active().unwrap().bytes(),
            "the old key still verifies"
        );
        // The next start keeps both while a state of the old key may still be valid.
        assert_eq!(
            ServerKeys::load_or_create(&path).unwrap().kids(),
            rotated.kids()
        );
        // … and drops the old one once the new key is older than the term of a state
        let mut s = Secrets::load(&path).unwrap();
        s.signing_keys[0].created_at = "2026-01-01T00:00:00Z".into();
        s.save(&path).unwrap();
        let later = ServerKeys::load_or_create(&path).unwrap();
        assert_eq!(later.kids(), vec![rotated.active().unwrap().kid()]);
        assert_eq!(Secrets::load(&path).unwrap().signing_keys.len(), 1);
        // An unreadable date keeps every key.
        let mut keys = vec![
            SigningKey::new("a", [1; 32])
                .unwrap()
                .stored("not a date".into()),
            SigningKey::new("b", [2; 32])
                .unwrap()
                .stored("2026-01-01T00:00:00Z".into()),
        ];
        assert!(!prune_retired(&mut keys, chrono::Utc::now()));
        assert_eq!(keys.len(), 2);
    }

    #[test]
    fn the_variable_wins_over_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SECRETS_FILE);
        let env = format!(
            r#"[{{"kid": "k2", "key": "{}"}}, {{"kid": "k1", "key": "{}"}}]"#,
            key_text(2),
            key_text(1)
        );
        let keys = ServerKeys::resolve(Some(&env), Some(&path));
        assert_eq!(keys.source(), &KeySource::Env);
        assert_eq!(keys.kids(), vec!["k2", "k1"]);
        assert_eq!(keys.active().unwrap().bytes(), &[2; 32]);
        assert!(!path.exists(), "the file is neither read nor written");
        // With a file present the variable still wins.
        let from_file = ServerKeys::load_or_create(&path).unwrap();
        let keys = ServerKeys::resolve(Some(&env), Some(&path));
        assert_eq!(keys.kids(), vec!["k2", "k1"]);
        // An empty variable means «not set»: the file.
        let keys = ServerKeys::resolve(Some("  "), Some(&path));
        assert_eq!(keys.kids(), from_file.kids());
        // No file (a database in memory): a key of the process.
        let process = ServerKeys::resolve(None, None);
        assert_eq!(process.source(), &KeySource::Process);
        assert_eq!(process.kids().len(), 1);
    }

    #[test]
    fn a_broken_variable_gives_no_keys_and_a_broken_file_is_not_overwritten() {
        for (text, why) in [
            ("{", "JSON"),
            ("[]", "порожній"),
            (r#"[{"kid": "a", "key": "!!"}]"#, "base64"),
            (r#"[{"kid": "a", "key": "AAAA"}]"#, "32 байти"),
            (r#"[{"kid": "a.b", "key": "AAAA"}]"#, "32 байти"),
            (
                &format!(r#"[{{"kid": "a.b", "key": "{}"}}]"#, key_text(1)),
                "kid",
            ),
            (
                &format!(
                    r#"[{{"kid": "a", "key": "{0}"}}, {{"kid": "a", "key": "{0}"}}]"#,
                    key_text(1)
                ),
                "повторюється",
            ),
            (
                &format!(r#"[{{"kid": "a", "key": "{}", "extra": 1}}]"#, key_text(1)),
                "JSON",
            ),
        ] {
            let e = ServerKeys::parse_env(text).unwrap_err();
            assert!(e.contains(why), "{text}: {e}");
            let keys = ServerKeys::resolve(Some(text), None);
            assert!(keys.active().is_none(), "{text}: fails closed");
        }
        // URL-safe base64 without padding is accepted as well
        use base64::Engine as _;
        let url = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode([0xfb; 32]);
        let keys = ServerKeys::parse_env(&format!(r#"[{{"kid": "u", "key": "{url}"}}]"#)).unwrap();
        assert_eq!(keys.active().unwrap().bytes(), &[0xfb; 32]);

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SECRETS_FILE);
        std::fs::write(&path, "{broken").unwrap();
        let keys = ServerKeys::resolve(None, Some(&path));
        assert_eq!(keys.source(), &KeySource::Process);
        assert!(keys.active().is_some());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{broken");
    }

    /// The bytes of every key in `path`, in base64url as stored in the file.
    fn stored_keys(path: &Path) -> Vec<String> {
        Secrets::load(path)
            .unwrap()
            .signing_keys
            .into_iter()
            .map(|k| k.key)
            .collect()
    }

    /// A retired key verifies for the lifetime of what it sealed plus the reread interval: one
    /// constant for the file and memory, never shorter than a state or token lives.
    #[test]
    fn a_retired_key_outlives_whatever_it_sealed() {
        assert_eq!(
            RETIRED_KEY_TERM,
            channel::MAX_STATE_TTL
                + KEYS_RECHECK
                + std::time::Duration::from_secs(crate::auth_delegated::SKEW)
        );
        assert_eq!(RETIRED_KEY_TERM.as_secs(), 665);
        assert!(ROTATION_PAUSE > KEYS_RECHECK);
        assert!(channel::Ttl::new(RETIRED_KEY_TERM).is_err());
        assert!(channel::Ttl::new(channel::MAX_STATE_TTL).is_ok());
        let since = chrono::Utc::now();
        let term = chrono::Duration::from_std(RETIRED_KEY_TERM).unwrap();
        assert!(!retired_are_over(since, since + term));
        assert!(retired_are_over(
            since,
            since + term + chrono::Duration::seconds(1)
        ));
    }

    /// A normal rotation keeps the old key for verification; `--drop-old` keeps only the new key;
    /// the bug report tokens in the same file remain; what is reported (the journal, the console,
    /// `Debug`) names the kids and never a key.
    #[test]
    fn a_rotation_tells_the_kids_and_never_a_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SECRETS_FILE);
        let first = ServerKeys::load_or_create(&path).unwrap();
        let mut s = Secrets::load(&path).unwrap();
        s.bug_report.issues = Some(token("ghp_KEPT_SECRET_1234567890"));
        s.save(&path).unwrap();

        let normal = rotate(&path, Rotation::Normal).unwrap();
        let k0 = first.active().unwrap().kid().to_string();
        assert_eq!(normal.retired, vec![k0.clone()]);
        assert!(normal.dropped.is_empty());
        assert_eq!(normal.keys.active().unwrap().kid(), normal.active);
        assert_eq!(
            normal.journal_details(),
            serde_json::json!({"dropOld": false, "kid": normal.active, "retired": [k0], "dropped": [], "continued": false})
        );

        let emergency = rotate(&path, Rotation::DropOld).unwrap();
        assert!(emergency.retired.is_empty());
        assert_eq!(emergency.dropped, vec![normal.active.clone(), k0.clone()]);
        assert_eq!(emergency.keys.kids(), vec![emergency.active.as_str()]);
        assert_eq!(emergency.journal_details()["dropOld"], true);
        let back = Secrets::load(&path).unwrap();
        assert_eq!(back.signing_keys.len(), 1);
        assert_eq!(
            back.bug_report.issues.unwrap().token,
            "ghp_KEPT_SECRET_1234567890"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "{mode:o}");
        }
        // The texts: the kids, the mode, what follows; never a key.
        let normal_text = normal.report();
        assert!(normal_text.contains("звичайна заміна"), "{normal_text}");
        assert!(normal_text.contains("через 7 с"), "{normal_text}");
        assert!(normal_text.contains("11 хв 5 с"), "{normal_text}");
        let emergency_text = emergency.report();
        assert!(emergency_text.contains("аварійно"), "{emergency_text}");
        assert!(emergency_text.contains("≤ 5 с"), "{emergency_text}");
        assert!(
            emergency_text.contains("усі делеговані токени агентів"),
            "{emergency_text}"
        );
        assert!(
            emergency_text.contains("Людей аварійна заміна не виганяє"),
            "{emergency_text}"
        );
        let mut told = [
            normal_text,
            emergency_text,
            normal.journal_details().to_string(),
            emergency.journal_details().to_string(),
            format!("{normal:?} {emergency:?}"),
        ]
        .join("\n");
        told.push_str(&format!("{:?}", Secrets::load(&path).unwrap()));
        for key in stored_keys(&path) {
            assert!(!told.contains(&key), "a key is told");
        }
        use base64::Engine as _;
        for k in [&normal.keys, &emergency.keys] {
            for kid in k.kids() {
                let bytes = k.get(kid).unwrap().bytes();
                for engine in [
                    base64::engine::general_purpose::STANDARD,
                    base64::engine::general_purpose::URL_SAFE_NO_PAD,
                ] {
                    assert!(!told.contains(&engine.encode(bytes)), "a key is told");
                }
                assert!(!told.contains(&hex::encode(bytes)), "a key is told");
            }
        }
    }

    /// The command creates no key file: a data directory where no server has started (a mistyped
    /// path) or a file that cannot be read is rejected, and nothing is written.
    #[test]
    fn a_file_without_keys_is_not_rotated() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SECRETS_FILE);
        let e = rotate(&path, Rotation::Normal).unwrap_err();
        assert!(e.to_string().contains("немає ключів підпису"), "{e}");
        assert!(!path.exists());
        // A file with only tokens has no keys: rejected, the tokens untouched.
        let mut s = Secrets::default();
        s.bug_report.files = Some(token("github_pat_ONLY_TOKENS_1234"));
        s.save(&path).unwrap();
        let before = std::fs::read(&path).unwrap();
        assert!(rotate(&path, Rotation::DropOld).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        std::fs::write(&path, "{broken").unwrap();
        assert!(rotate(&path, Rotation::Normal).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{broken");
    }

    /// Writes are atomic for a reader: a process rereading the file in a loop while a hundred
    /// rotations (normal and emergency) replace it never gets a partial file, a parse error or an
    /// empty set.
    #[test]
    fn a_reader_never_sees_half_a_file_during_a_hundred_rotations() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SECRETS_FILE);
        ServerKeys::load_or_create(&path).unwrap();
        let source = KeySource::File(path.clone());
        let done = std::sync::atomic::AtomicBool::new(false);
        let reads = std::thread::scope(|s| {
            let reader = s.spawn(|| {
                let mut reads = 0u32;
                while !done.load(std::sync::atomic::Ordering::SeqCst) {
                    let keys = ServerKeys::reread(&source).expect("a whole file");
                    assert!(keys.active().is_some(), "never an empty set");
                    reads += 1;
                }
                reads
            });
            for n in 0..100 {
                let rotation = if n % 7 == 6 {
                    Rotation::DropOld
                } else {
                    Rotation::Normal
                };
                rotate(&path, rotation).unwrap();
            }
            done.store(true, std::sync::atomic::Ordering::SeqCst);
            reader.join().unwrap()
        });
        assert!(reads > 0);
        // No temporary file is left behind.
        let names: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".tmp"))
            .collect();
        assert!(names.is_empty(), "{names:?}");
    }

    /// Two concurrent operators: each write is under the lock, the second replaces what the first
    /// left, and a rotation that finds another's pending key continues it rather than creating a
    /// second. No key is lost (every key either operator was told about is in the file), no `kid`
    /// appears twice (the file reads) and nothing stays pending.
    #[test]
    fn two_operators_at_once_lose_no_rotation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SECRETS_FILE);
        let first = ServerKeys::load_or_create(&path).unwrap();
        let made: Vec<String> = std::thread::scope(|s| {
            let ops: Vec<_> = (0..2)
                .map(|_| {
                    s.spawn(|| {
                        (0..20)
                            .map(|_| rotate(&path, Rotation::Normal).unwrap().active)
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            ops.into_iter().flat_map(|o| o.join().unwrap()).collect()
        });
        let now = ServerKeys::load_or_create(&path).unwrap();
        let n = now.kids().len();
        assert!((21..=41).contains(&n), "{n}");
        assert!(made.iter().any(|k| k == now.active().unwrap().kid()));
        assert!(
            Secrets::load(&path)
                .unwrap()
                .signing_keys
                .iter()
                .all(|k| !k.pending)
        );
        for kid in made
            .iter()
            .chain([&first.active().unwrap().kid().to_string()])
        {
            assert!(now.get(kid).is_some(), "{kid} lost");
        }
    }

    /// Rereading `secrets.json`: the first check reads the file; checking an unchanged file reads
    /// nothing; a rotation is picked up; a broken, emptied or removed file keeps the current set
    /// and is reported once per event; a fixed file is picked up again; nothing is written.
    #[test]
    fn the_watch_takes_a_rotation_and_keeps_the_set_on_a_broken_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SECRETS_FILE);
        let start = ServerKeys::load_or_create(&path).unwrap();
        let now = chrono::Utc::now();
        let mut watch = KeyWatch::default();
        assert!(watch.look(&start, now).is_none(), "the same keys");
        assert!(watch.seen.is_some());
        let rotated = rotate(&path, Rotation::Normal).unwrap();
        let current = watch.look(&start, now).expect("the rotation is taken");
        assert_eq!(current.kids(), rotated.keys.kids());
        assert!(watch.look(&current, now).is_none());
        // broken: the set stays and one event is reported
        let good = std::fs::read(&path).unwrap();
        for broken in [&b"{broken"[..], b"", br#"{"schema": 1, "signingKeys": []}"#] {
            std::fs::write(&path, broken).unwrap();
            assert!(watch.look(&current, now).is_none());
            let told = watch.told.clone();
            assert!(told.is_some());
            // The same broken file raises no new event (one `error` per event, not per check).
            assert!(watch.look(&current, now).is_none());
            assert_eq!(watch.told, told);
        }
        std::fs::remove_file(&path).unwrap();
        assert!(watch.look(&current, now).is_none());
        assert_eq!(watch.told, Some(None));
        assert!(!path.exists(), "the rereading writes nothing");
        // Fixed (the same keys): picked up again, nothing to change.
        write_private(&path, &good).unwrap();
        assert!(watch.look(&current, now).is_none());
        assert!(watch.told.is_none());
        // An emergency rotation: the old keys are gone from the set.
        let dropped = rotate(&path, Rotation::DropOld).unwrap();
        let current = watch.look(&current, now).unwrap();
        assert_eq!(current.kids(), vec![dropped.active.as_str()]);
    }

    /// The memory of a process drops a retired key once its term is over, also when the file is
    /// not touched (the file itself is pruned by the next start or rotation).
    #[test]
    fn the_watch_drops_a_retired_key_after_its_term() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SECRETS_FILE);
        ServerKeys::load_or_create(&path).unwrap();
        let rotated = rotate(&path, Rotation::Normal).unwrap();
        let mut watch = KeyWatch::default();
        let now = chrono::Utc::now();
        assert!(watch.look(&rotated.keys, now).is_none());
        let term = chrono::Duration::from_std(RETIRED_KEY_TERM).unwrap();
        assert!(
            watch
                .look(&rotated.keys, now + term - chrono::Duration::seconds(5))
                .is_none(),
            "a retired key verifies for its term"
        );
        let later = watch
            .look(&rotated.keys, now + term + chrono::Duration::seconds(5))
            .expect("pruned");
        assert_eq!(later.kids(), vec![rotated.active.as_str()]);
        assert_eq!(Secrets::load(&path).unwrap().signing_keys.len(), 2);
        // Environment keys are never retired by time.
        let env = ServerKeys::new(
            vec![
                SigningKey::new("b", [2; 32]).unwrap(),
                SigningKey::new("a", [1; 32]).unwrap(),
            ],
            KeySource::Env,
        );
        assert!(env.pruned(now + term * 10).is_none());
        assert!(watch.look(&env, now + term * 10).is_none());
    }

    /// The file of `OBLIK_SIGNING_KEYS_FILE` (a secret the orchestrator replaces) is reread when it
    /// changes, even if rewritten in place. A broken file keeps the current set; at start, a broken
    /// one gives no keys (fail closed), and the fixed file is picked up.
    #[test]
    fn the_file_of_the_secret_is_reread() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("signing-keys");
        let one = format!(r#"[{{"kid": "s1", "key": "{}"}}]"#, key_text(1));
        let two = format!(
            r#"[{{"kid": "s2", "key": "{}"}}, {{"kid": "s1", "key": "{}"}}]"#,
            key_text(2),
            key_text(1)
        );
        std::fs::write(&path, format!("{one}\n")).unwrap();
        let start = ServerKeys::from_secret_file(&path);
        assert_eq!(start.source(), &KeySource::EnvFile(path.clone()));
        assert!(start.source().is_environment());
        assert_eq!(start.kids(), vec!["s1"]);
        let now = chrono::Utc::now();
        let mut watch = KeyWatch::default();
        assert!(watch.look(&start, now).is_none());
        // Rewritten in place (the same inode): the size and modification time reveal it.
        std::fs::write(&path, &two).unwrap();
        let current = watch.look(&start, now).unwrap();
        assert_eq!(current.kids(), vec!["s2", "s1"]);
        assert!(
            current.pruned(now + chrono::Duration::days(1)).is_none(),
            "the orchestrator retires its keys itself"
        );
        std::fs::write(&path, "[]").unwrap();
        assert!(watch.look(&current, now).is_none());
        assert!(watch.told.is_some());
        // Broken at the start: no keys; mended: taken.
        let broken = ServerKeys::from_secret_file(&path);
        assert!(broken.active().is_none());
        std::fs::write(&path, &one).unwrap();
        let mut watch = KeyWatch::default();
        assert_eq!(watch.look(&broken, now).unwrap().kids(), vec!["s1"]);
        // The variable itself is not a file: never reread.
        let env = ServerKeys::parse_env(&one).unwrap();
        assert!(watch.look(&env, now).is_none());
        assert!(ServerKeys::reread(&KeySource::Env).is_err());
    }

    /// Keys of the orchestrator are not the command's: it refuses them and tells how to rotate.
    #[test]
    fn the_command_refuses_the_keys_of_the_orchestrator() {
        let env_of = |pairs: &'static [(&'static str, &'static str)]| {
            move |name: &str| {
                pairs
                    .iter()
                    .find(|(n, _)| *n == name)
                    .map(|(_, v)| v.to_string())
            }
        };
        let none = env_of(&[]);
        assert_eq!(rotation_refusal(&none), None);
        let blank = env_of(&[
            ("OBLIK_SIGNING_KEYS", "  "),
            ("OBLIK_SIGNING_KEYS_FILE", ""),
        ]);
        assert_eq!(rotation_refusal(&blank), None);
        let variable = env_of(&[("OBLIK_SIGNING_KEYS", "[]")]);
        let said = rotation_refusal(&variable).unwrap();
        assert!(said.contains("OBLIK_SIGNING_KEYS"), "{said}");
        assert!(said.contains("перезапустіть усі процеси"), "{said}");
        assert!(said.contains("не перечитує"), "{said}");
        let file = env_of(&[("OBLIK_SIGNING_KEYS_FILE", "/run/secrets/oblik_signing_keys")]);
        let said = rotation_refusal(&file).unwrap();
        assert!(said.contains("/run/secrets/oblik_signing_keys"), "{said}");
        assert!(said.contains("перечитують цей файл"), "{said}");
        assert!(said.contains("Docker Swarm"), "{said}");
    }

    /// A normal rotation first writes the new key as verify-only (second, pending: the old key
    /// keeps signing and every process that checks verifies with the new one), waits
    /// [`ROTATION_PAUSE`] without the lock, and only then lets it sign. A pending key is never
    /// retired by time, in the file or in memory.
    #[test]
    fn a_normal_rotation_lets_the_new_key_sign_only_after_the_pause() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SECRETS_FILE);
        let start = ServerKeys::load_or_create(&path).unwrap();
        let old = start.active().unwrap().kid().to_string();
        let mut waited = Vec::new();
        let rotated = rotate_signing_keys(&path, Rotation::Normal, &mut |pause| {
            waited.push(pause);
            // Between the phases: the old key signs, the new one verifies.
            let keys = ServerKeys::reread(&KeySource::File(path.clone())).unwrap();
            assert_eq!(keys.active().unwrap().kid(), old);
            assert_eq!(keys.kids().len(), 2);
            let new = keys.get(keys.kids()[1]).unwrap();
            assert!(new.is_pending());
            // The lock is free meanwhile: a token of the bug reports is saved without waiting.
            let _free = lock(&path).unwrap();
            // Even long past the term, nothing pending is retired.
            let far = chrono::Utc::now() + chrono::Duration::days(1);
            assert!(keys.pruned(far).is_none());
            let mut stored = Secrets::load(&path).unwrap().signing_keys;
            assert!(!prune_retired(&mut stored, far));
        })
        .unwrap();
        assert_eq!(waited, vec![ROTATION_PAUSE]);
        assert!(!rotated.continued);
        assert_eq!(rotated.retired, vec![old.clone()]);
        let file = Secrets::load(&path).unwrap().signing_keys;
        assert_eq!(file[0].kid, rotated.active);
        assert!(file.iter().all(|k| !k.pending));
        assert_eq!(file[1].kid, old);
        // The emergency one has no pause.
        let mut waited = 0;
        rotate_signing_keys(&path, Rotation::DropOld, &mut |_| waited += 1).unwrap();
        assert_eq!(waited, 0);
    }

    /// A normal rotation interrupted between its phases (the command killed during the pause) is
    /// continued by the next one: the pending key becomes active, no second key is created and the
    /// old key still verifies, so nothing is lost. An emergency rotation after an interrupted one
    /// drops the pending key along with the others.
    #[test]
    fn a_rotation_broken_between_its_phases_is_continued() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SECRETS_FILE);
        let start = ServerKeys::load_or_create(&path).unwrap();
        let old = start.active().unwrap().kid().to_string();
        let broken = std::panic::catch_unwind(|| {
            rotate_signing_keys(&path, Rotation::Normal, &mut |_| {
                panic!("the command is killed in its pause")
            })
            .unwrap();
        });
        assert!(broken.is_err());
        let file = Secrets::load(&path).unwrap().signing_keys;
        assert_eq!(file.len(), 2);
        assert_eq!(file[0].kid, old, "the old key still signs");
        assert!(file[1].pending);
        let pending = file[1].kid.clone();
        // The processes meanwhile: the old key signs, the pending one verifies.
        let keys = ServerKeys::load_or_create(&path).unwrap();
        assert_eq!(keys.kids(), vec![old.as_str(), pending.as_str()]);
        // the next run continues
        let mut waited = 0;
        let continued = rotate_signing_keys(&path, Rotation::Normal, &mut |_| waited += 1).unwrap();
        assert_eq!(
            waited, 1,
            "it waits again: a process may not have looked yet"
        );
        assert!(continued.continued);
        assert_eq!(continued.active, pending);
        assert_eq!(continued.retired, vec![old.clone()]);
        assert!(continued.report().contains("Продовжено заміну"));
        assert_eq!(continued.journal_details()["continued"], true);
        // Interrupted again, then an emergency: the pending key is dropped with the others.
        let killed = std::panic::catch_unwind(|| {
            rotate_signing_keys(&path, Rotation::Normal, &mut |_| panic!("killed")).unwrap();
        });
        assert!(killed.is_err());
        let pending = Secrets::load(&path).unwrap().signing_keys[1].kid.clone();
        let emergency = rotate(&path, Rotation::DropOld).unwrap();
        assert!(emergency.dropped.contains(&pending));
        assert_eq!(emergency.keys.kids(), vec![emergency.active.as_str()]);
    }

    /// A killed writer's temporary file (`secrets.json.<pid>-<n>.tmp`, a copy of the keys and of
    /// the tokens) is removed by the next change under the lock, whether from the command or a
    /// server start; only that exact name is touched.
    #[test]
    fn the_temporary_file_of_a_killed_writer_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SECRETS_FILE);
        ServerKeys::load_or_create(&path).unwrap();
        let left = |name: &str| {
            std::fs::write(dir.path().join(name), "a copy of the keys").unwrap();
        };
        let kept = [
            "secrets.json.tmp",
            "secrets.json.12-3.tmp.bak",
            "secrets.json.x-3.tmp",
            "secrets.json.12-.tmp",
            "settings.json.12-3.tmp",
            "secrets.jsonx.12-3.tmp",
        ];
        for name in kept {
            left(name);
        }
        let names = || -> Vec<String> {
            let mut v: Vec<String> = std::fs::read_dir(dir.path())
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            v.sort();
            v
        };
        // The start of the server.
        left("secrets.json.4242-0.tmp");
        ServerKeys::load_or_create(&path).unwrap();
        assert!(!dir.path().join("secrets.json.4242-0.tmp").exists());
        // the command
        left("secrets.json.777-12.tmp");
        rotate(&path, Rotation::Normal).unwrap();
        assert!(!dir.path().join("secrets.json.777-12.tmp").exists());
        let mut expected: Vec<String> = kept.iter().map(|s| s.to_string()).collect();
        expected.extend([SECRETS_FILE.to_string(), "secrets.json.lock".to_string()]);
        expected.sort();
        assert_eq!(names(), expected);
        assert!(is_temporary_of("secrets.json", "secrets.json.1-0.tmp"));
        assert!(!is_temporary_of("secrets.json", "secrets.json.-0.tmp"));
    }

    /// A repeated `kid` in `secrets.json` makes it a broken file (as in the variable), and so does
    /// a file that puts another key under a `kid` the process already has: the current set stays
    /// and one event is reported (not one per check).
    #[test]
    fn a_kid_twice_or_a_key_swapped_under_its_kid_is_a_broken_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SECRETS_FILE);
        // Created now: a date older than a retired key's term would let the start drop the second
        // key before the check, making the test depend on the hour it runs.
        let stored = |kid: &str, byte: u8| {
            SigningKey::new(kid, [byte; 32])
                .unwrap()
                .stored(crate::registry::now_rfc3339())
        };
        let write = |keys: Vec<StoredSigningKey>| {
            let s = Secrets {
                signing_keys: keys,
                ..Secrets::default()
            };
            s.save(&path).unwrap();
        };
        write(vec![stored("a", 1), stored("a", 2)]);
        let e = ServerKeys::reread(&KeySource::File(path.clone())).unwrap_err();
        assert!(e.contains("повторюється"), "{e}");
        assert!(rotate(&path, Rotation::Normal).is_err(), "nothing written");
        // The start: not these keys.
        assert_eq!(
            ServerKeys::resolve(None, Some(&path)).source(),
            &KeySource::Process
        );

        write(vec![stored("a", 1)]);
        let current = ServerKeys::reread(&KeySource::File(path.clone())).unwrap();
        let now = chrono::Utc::now();
        let mut watch = KeyWatch::default();
        assert!(watch.look(&current, now).is_none());
        // The same kid, different bytes.
        write(vec![stored("b", 3), stored("a", 9)]);
        assert!(watch.look(&current, now).is_none(), "the set stays");
        let told = watch.told.clone();
        assert!(told.is_some());
        assert!(watch.look(&current, now).is_none());
        assert_eq!(watch.told, told, "one event");
        // A new kid with the old key kept is a rotation.
        write(vec![stored("b", 3), stored("a", 1)]);
        assert_eq!(watch.look(&current, now).unwrap().kids(), vec!["b", "a"]);
    }

    /// A symbolic link in place of `secrets.json` is a broken file with its own error text, and
    /// keys are never taken from its target; the same goes for a dangling link. The file of
    /// `OBLIK_SIGNING_KEYS_FILE` is followed through links, because a Kubernetes secret is by
    /// design a link into `..data/`.
    #[cfg(unix)]
    #[test]
    fn a_link_in_place_of_the_file_of_the_keys_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SECRETS_FILE);
        let elsewhere = dir.path().join("elsewhere.json");
        ServerKeys::load_or_create(&elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &path).unwrap();
        let e = Secrets::load(&path).unwrap_err();
        assert!(e.to_string().contains("символьне посилання"), "{e}");
        assert!(ServerKeys::reread(&KeySource::File(path.clone())).is_err());
        assert!(rotate(&path, Rotation::Normal).is_err());
        // A process on the real file keeps its set when the file is swapped for a link.
        std::fs::remove_file(&path).unwrap();
        let current = ServerKeys::load_or_create(&path).unwrap();
        let mut watch = KeyWatch::default();
        let now = chrono::Utc::now();
        assert!(watch.look(&current, now).is_none());
        std::fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &path).unwrap();
        assert!(watch.look(&current, now).is_none());
        assert!(watch.told.is_some());
        // A link that points nowhere.
        std::fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(dir.path().join("none.json"), &path).unwrap();
        assert!(Secrets::load(&path).is_err());
        // An orchestrator secret behind a link (Kubernetes) is followed.
        let target = dir.path().join("data-1");
        std::fs::write(
            &target,
            format!(r#"[{{"kid": "s1", "key": "{}"}}]"#, key_text(1)),
        )
        .unwrap();
        let secret = dir.path().join("oblik_signing_keys");
        std::os::unix::fs::symlink(&target, &secret).unwrap();
        assert_eq!(ServerKeys::from_secret_file(&secret).kids(), vec!["s1"]);
    }

    /// A pending key left by a rotation interrupted during its pause and never run again (it
    /// verifies forever) is reported once it is older than a retired key's term, not before.
    #[test]
    fn a_forgotten_pending_key_is_told() {
        let at = chrono::Utc::now();
        let stamp = at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        let active = SigningKey::new("a", [1; 32]).unwrap().stored(stamp.clone());
        let mut pending = SigningKey::new("p", [2; 32]).unwrap().stored(stamp);
        pending.pending = true;
        let stored = [active, pending];
        let term = chrono::Duration::from_std(RETIRED_KEY_TERM).unwrap();
        assert!(forgotten_pending(&stored, at + term - chrono::Duration::seconds(5)).is_empty());
        assert_eq!(
            forgotten_pending(&stored, at + term + chrono::Duration::seconds(5)),
            vec!["p"]
        );
    }

    /// Retired keys whose term cannot be determined (the `createdAt` of the active key does not
    /// parse) are left out of the set, since they would verify forever; the active key and a
    /// pending one are included.
    #[test]
    fn retired_keys_without_a_term_are_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SECRETS_FILE);
        let active = SigningKey::new("a", [1; 32])
            .unwrap()
            .stored("not a date".into());
        let retired = SigningKey::new("r", [2; 32])
            .unwrap()
            .stored("2026-11-27T10:00:00Z".into());
        let mut pending = SigningKey::new("p", [3; 32])
            .unwrap()
            .stored("2026-11-27T10:00:00Z".into());
        pending.pending = true;
        let keys = keys_of(&[active, retired, pending], &path).unwrap();
        assert_eq!(keys.kids(), vec!["a", "p"]);
        assert!(keys.get("p").unwrap().is_pending());
    }
}
