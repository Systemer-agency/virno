//! The Flutter web client and the help pages served by `ledgerd`.
//!
//! * The web client is `engine/app/build/web` (`make build-web`), or the directory that
//!   `OBLIK_WEB_DIR` names at build time (the release script `build.sh`). Release builds embed it
//!   into the binary at compile time with `rust-embed`; debug builds read the same directory from
//!   disk, so rebuilding the client needs no server rebuild. If the directory was missing at build
//!   time, `/` answers with a page explaining how to get the client. `--web-dir` serves another
//!   directory from disk.
//! * The help «Можливості програми» is `engine/docs/help/`, always embedded (even without the
//!   client) and served as `GET /help/index.json` and `GET /help/<id>.md`.
//!
//! Every static response has `Cache-Control: no-cache` and a `Content-Type` by extension; `.wasm`
//! is `application/wasm`, which `WebAssembly.instantiateStreaming` requires. No hashed file names
//! are needed: the browser asks every time whether its copy is fresh, so a reload always gives the
//! running server's client (the release documentation «Оновлення веб-клієнта»).
//!
//! **Fewer bytes.**
//!
//! * `ETag`: from the SHA-256 of the file (computed by the build for an embedded file; computed
//!   once for a `--web-dir` file while its size and time stay the same), with `304 Not Modified`
//!   and no body on a matching `If-None-Match`. A repeated start downloads nothing, and `no-cache`
//!   stays.
//! * The variant for `Accept-Encoding`: a compressed copy that the build made next to the file
//!   (`<file>.br`, `<file>.gz`, `cargo xtask web-compress` in `make build-web`; used only if not
//!   older than the file by more than [`COPY_SLACK_SECS`]); otherwise, for a text or wasm file of
//!   at least [`crate::compress::MIN_BYTES`], a copy compressed here once and kept in memory by the
//!   file hash (at most [`PACKED_BYTES`]). Every file response has `Vary: Accept-Encoding` and the
//!   `Content-Length` of what is sent, and a compressed one also has `Content-Encoding`. A request
//!   without `Accept-Encoding` (or with only `identity`) gets the file as it is.
//! * **A release binary holds the copies instead of the files** (`build.rs`, `web_embed`): a file
//!   with a fresh `.gz` is embedded only as its `.gz` and `.br`; a client without compression gets
//!   it unpacked from the `.gz`, once per run, and kept with the files compressed here. `--web-dir`
//!   and a debug build (the folder read from disk) keep both the files and their copies.
//! * **The tags (RFC 9110 §8.8.3).** A content coding makes a different representation, so each has
//!   its own strong tag: the file's tag (the first 32 hex digits of the SHA-256 over the
//!   **uncompressed** bytes; for a file held only as `.gz`, of what it unpacks to, read once per
//!   run; the same in the binary and in `--web-dir`), unchanged for the file itself and with `-br`
//!   / `-gz` for its codings. `If-None-Match` is compared weakly (`W/` does not matter, §13.1.2),
//!   and only against the tag of the variant chosen for this request: the tag of another coding
//!   gets the whole variant, never a `304` that would leave the browser with the bytes of another
//!   coding.
//! * `Range` is not served: the response is the whole file with 200 and no `Accept-Ranges` (RFC
//!   9110 §14.2 lets a server ignore it); the client never asks for a part.
//! * `HEAD`: the headers of `GET` (the same `Content-Length`) without the body.
//!
//! Responses also carry `Cross-Origin-Opener-Policy: same-origin`: a window of another site that
//! opened the client, or that the client opened, keeps no hold on it. And
//! `Cross-Origin-Embedder-Policy: unsafe-none`: `require-corp` would block every frame of another
//! origin that does not send the header too, such as the support desk of a server that has one (an
//! extension, `crate::extension`). `unsafe-none` is what a page without the header has, but it is
//! sent, in a `304` too: earlier versions sent `require-corp`, a browser keeps it with the page it
//! stored, and a `304` replaces only the headers it names. The multi-threaded `skwasm` renderer
//! would need an isolated page; the client forces the single-threaded one
//! (`engine/app/web/flutter_bootstrap.js`: the multi-threaded one corrupted its memory and froze
//! the tab).

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use sha2::{Digest, Sha256};

use crate::compress::{self, Accepts, Coding};

/// The client's web build: `$OBLIK_WEB_EMBED_DIR`, which `build.rs` always sets. In a release build
/// it is the web build `$OBLIK_WEB_DIR` (`engine/app/build/web` unless the build environment names
/// another directory), with the compressed copies **instead of** the files that have a fresh `.gz`
/// (`build.rs`, `web_embed`). In a debug build it is `$OBLIK_WEB_DIR` itself, read from disk.
#[derive(rust_embed::Embed)]
#[folder = "$OBLIK_WEB_EMBED_DIR"]
#[allow_missing = true]
#[exclude = "*.symbols"]
#[exclude = ".last_build_id"]
struct EmbeddedWeb;

/// `engine/docs/help/`: the help pages.
#[derive(rust_embed::Embed)]
#[folder = "../../docs/help/"]
#[allow_missing = true]
#[include = "*.md"]
#[include = "*.yaml"]
pub(crate) struct EmbeddedHelp;

/// Where the web client comes from.
#[derive(Debug, Clone, Default)]
pub enum WebSource {
    /// Embedded into the binary (release) or read from the build directory (debug).
    #[default]
    Embedded,
    /// A directory on disk (`--web-dir`).
    Dir(PathBuf),
    /// The embedded folder of the tests (`tests/fixtures/web`): the code of [`WebSource::Embedded`]
    /// over files the tests know.
    #[cfg(test)]
    Fixture,
    /// The same as the folder of a release build (`tests/data/web-embedded`): `index.html` and
    /// `app.js` only as their `.br` and `.gz`.
    #[cfg(test)]
    FixtureCopies,
    /// The folder of a binary for a tester's computer (`tests/data/web-embedded-gz`): `index.html`
    /// and `app.js` only as their `.gz` (`OBLIK_WEB_COMPRESS=gz`).
    #[cfg(test)]
    FixtureGz,
}

/// What is known about a client file without its bytes: its tag (the first 32 hex digits of the
/// SHA-256 of its bytes), size and time (in seconds; `None` if unknown).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Stat {
    tag: String,
    len: u64,
    modified: Option<u64>,
}

/// Tags of the `--web-dir` files by path, size and time: a file is hashed once while it stays the
/// same, and again when a new build replaces it.
type Tags = HashMap<PathBuf, (u64, SystemTime, String)>;
static DIR_TAGS: LazyLock<Mutex<Tags>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// The maximum size of the store of bodies made here ([`made`]); beyond it the least recently used
/// bodies are evicted (bodies being sent keep their bytes until sent). The client bounds what the
/// store holds: per file at most the file itself (unpacked from its `.gz`, or read from
/// `--web-dir`), its copies read from `--web-dir`, and its brotli and gzip made here. For this
/// build's client (47.6 MB of files) that is ≈ 61 MB in a binary with `.gz` alone and ≈ 95 MB from
/// a `--web-dir` with both copies.
pub const PACKED_BYTES: usize = 128 * 1024 * 1024;

/// A file of `--web-dir` longer than this is read for each answer and not kept: a folder the
/// operator gave may hold anything, and one file must not take the store.
pub const KEPT_FILE_BYTES: usize = PACKED_BYTES / 4;

/// The kind of a stored body; the key is the file's tag and one of these.
const IDENTITY: &str = "identity";
const FILE: &str = "file";
const COPY_BR: &str = "copy.br";
const COPY_GZ: &str = "copy.gz";

type Key = (String, &'static str);

/// The bodies made here once and shared by all responses (`Bytes`: reference-counted, never copied
/// per response): files unpacked from their `.gz` ([`IDENTITY`]), files and copies read from
/// `--web-dir` ([`FILE`], [`COPY_BR`], [`COPY_GZ`]) and files compressed here (keyed by the coding
/// token). At most `cap` bytes: a new body evicts the least recently used ones until it fits (not
/// the whole store, so alternating requests do not remake the same bodies over and over); a body
/// larger than `cap` is not kept.
struct Packed {
    cap: usize,
    bytes: usize,
    /// The use counter of the store: the higher, the more recent.
    clock: u64,
    files: HashMap<Key, (Bytes, u64)>,
    /// How many bodies were pushed out (the tests).
    evicted: usize,
}

impl Packed {
    fn new(cap: usize) -> Packed {
        Packed {
            cap,
            bytes: 0,
            clock: 0,
            files: HashMap::new(),
            evicted: 0,
        }
    }

    /// The body `key`, marked as just used.
    fn get(&mut self, key: &Key) -> Option<Bytes> {
        self.clock += 1;
        let now = self.clock;
        let (bytes, used) = self.files.get_mut(key)?;
        *used = now;
        Some(bytes.clone())
    }

    /// Keeps `bytes` under `key`, pushing out the least recently used bodies until it fits.
    fn insert(&mut self, key: Key, bytes: Bytes) {
        if bytes.len() > self.cap {
            return;
        }
        if let Some((old, _)) = self.files.remove(&key) {
            self.bytes -= old.len();
        }
        while self.bytes + bytes.len() > self.cap {
            let Some(oldest) = self
                .files
                .iter()
                .min_by_key(|(_, (_, used))| *used)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            if let Some((old, _)) = self.files.remove(&oldest) {
                self.bytes -= old.len();
                self.evicted += 1;
            }
        }
        self.clock += 1;
        self.bytes += bytes.len();
        self.files.insert(key, (bytes, self.clock));
    }
}

static PACKED: LazyLock<Mutex<Packed>> = LazyLock::new(|| Mutex::new(Packed::new(PACKED_BYTES)));

/// One body being made: the responses that need it wait for its single maker.
#[derive(Default)]
struct Flight {
    result: Mutex<Option<Option<Bytes>>>,
    ready: std::sync::Condvar,
}
static FLIGHTS: LazyLock<Mutex<HashMap<Key, std::sync::Arc<Flight>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// How many times each body was made (for tests: one maker per file and kind, regardless of the
/// number of responses).
static WORKS: LazyLock<Mutex<HashMap<Key, usize>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// What the maker of a body does without a free turn of the big compressions
/// ([`compress::turns`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Turn {
    /// No turn needed (a read of a file).
    Free,
    /// Waits for a turn, because there is nothing else to send (a file the binary holds only as
    /// `.gz`, for a client without compression).
    Wait,
    /// Gives up instead of waiting: the response goes out as another variant (the file as it is).
    OrElse,
}

/// Returns the body `key` from the store, or makes it with `work`: one maker serves all the
/// responses that ask for it at the same time, taking a large-compression turn as `turn` says.
/// `None` if `work` failed, or no turn was free and `turn` is [`Turn::OrElse`] (nothing is kept,
/// and the next response tries again).
fn made(
    key: Key,
    turn: Turn,
    keep_it: bool,
    work: impl FnOnce() -> Option<Bytes>,
) -> Option<Bytes> {
    if let Some(done) = lock(&PACKED).get(&key) {
        return Some(done);
    }
    let (flight, maker) = {
        let mut flights = lock(&FLIGHTS);
        match flights.get(&key) {
            Some(f) => (f.clone(), false),
            None => {
                let f = std::sync::Arc::new(Flight::default());
                flights.insert(key.clone(), f.clone());
                (f, true)
            }
        }
    };
    if !maker {
        let mut result = lock(&flight.result);
        while result.is_none() {
            result = match flight.ready.wait(result) {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
        }
        return result.clone().flatten();
    }
    // A maker that panics still wakes the responses waiting for it (with nothing: they send what
    // they can, the file as it is or a 500) and leaves no flight behind, so the next response tries
    // again; the panic itself propagates to the maker's response
    let mut finish = Finish {
        key: &key,
        flight: &flight,
        done: false,
    };
    // The store again: a maker may have finished between the two looks.
    let done = lock(&PACKED).get(&key);
    let out = match done {
        Some(b) => Some(b),
        None => {
            let permit = match turn {
                Turn::Free => Some(None),
                Turn::Wait => Some(Some(wait_turn())),
                Turn::OrElse => match compress::turns().clone().try_acquire_owned() {
                    Ok(p) => Some(Some(p)),
                    // No turn free: the caller sends another variant.
                    Err(busy) => {
                        tracing::trace!(error = %busy, "місця стиснення зайняті");
                        None
                    }
                },
            };
            match permit {
                Some(_held) => {
                    *lock(&WORKS).entry(key.clone()).or_default() += 1;
                    let out = work();
                    if keep_it && let Some(b) = &out {
                        keep(key.clone(), b.clone());
                    }
                    out
                }
                None => {
                    tracing::debug!(
                        "усі місця стиснення зайняті: файл клієнта йде іншим варіантом"
                    );
                    None
                }
            }
        }
    };
    finish.end(out.clone());
    out
}

/// Ends one [`made`] flight: hands the result to the waiting responses and removes the flight. If
/// dropped without [`Finish::end`] (the maker panicked), it ends the flight with nothing.
struct Finish<'a> {
    key: &'a Key,
    flight: &'a std::sync::Arc<Flight>,
    done: bool,
}

impl Finish<'_> {
    fn end(&mut self, out: Option<Bytes>) {
        *lock(&self.flight.result) = Some(out);
        self.flight.ready.notify_all();
        lock(&FLIGHTS).remove(self.key);
        self.done = true;
    }
}

impl Drop for Finish<'_> {
    fn drop(&mut self) {
        if !self.done {
            tracing::error!(
                "файл клієнта не зроблено (збій): відповіді, що чекали, йдуть без нього"
            );
            self.end(None);
        }
    }
}

/// Waits on this blocking thread for a large-compression turn.
fn wait_turn() -> tokio::sync::OwnedSemaphorePermit {
    loop {
        if let Ok(p) = compress::turns().clone().try_acquire_owned() {
            return p;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// How many times the body `key` was made (the tests).
#[cfg(test)]
fn works(tag: &str, kind: &'static str) -> usize {
    lock(&WORKS)
        .get(&(tag.to_string(), kind))
        .copied()
        .unwrap_or_default()
}

/// Locks a store; a store whose lock holder panicked is still a valid map (each entry is written
/// whole).
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    match m.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn tag_of(hash: &[u8]) -> String {
    let mut hex = hex::encode(hash);
    hex.truncate(32);
    hex
}

fn seconds(t: SystemTime) -> Option<u64> {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => Some(d.as_secs()),
        Err(before_1970) => {
            tracing::debug!(error = %before_1970, "час файлу до 1970 року");
            None
        }
    }
}

impl WebSource {
    /// The bytes of a client file (`path` relative, with `/`), shared and never copied per call:
    /// what the binary holds is returned as it is (`Bytes::from_static`); a file unpacked from its
    /// `.gz` or read from `--web-dir` is produced once and kept ([`made`]).
    pub fn get(&self, path: &str) -> Option<Bytes> {
        let file = self.stat(path)?;
        self.bytes(path, &file)
    }

    /// [`WebSource::get`] of a file whose [`Stat`] is known.
    fn bytes(&self, path: &str, file: &Stat) -> Option<Bytes> {
        self.bytes_with(path, file, Turn::Wait)
    }

    /// [`WebSource::bytes`], where `unpack` says what unpacking a file held only as `.gz` does
    /// without a free turn ([`Turn::Free`]: the caller already holds one).
    fn bytes_with(&self, path: &str, file: &Stat, unpack: Turn) -> Option<Bytes> {
        match self {
            WebSource::Embedded => embedded_bytes::<EmbeddedWeb>(path, unpack),
            #[cfg(test)]
            WebSource::Fixture => embedded_bytes::<tests::Fixture>(path, unpack),
            #[cfg(test)]
            WebSource::FixtureCopies => embedded_bytes::<tests::FixtureCopies>(path, unpack),
            #[cfg(test)]
            WebSource::FixtureGz => embedded_bytes::<tests::FixtureGz>(path, unpack),
            WebSource::Dir(root) => {
                let full = safe_join(root, path)?;
                dir_bytes(&full, file, FILE)
            }
        }
    }

    /// Whether the client is there (`index.html` exists).
    pub fn is_available(&self) -> bool {
        self.stat("index.html").is_some()
    }

    /// The tag, size and time of a file; `None` if there is no such file.
    fn stat(&self, path: &str) -> Option<Stat> {
        match self {
            WebSource::Embedded => embedded_stat::<EmbeddedWeb>(path),
            #[cfg(test)]
            WebSource::Fixture => embedded_stat::<tests::Fixture>(path),
            #[cfg(test)]
            WebSource::FixtureCopies => embedded_stat::<tests::FixtureCopies>(path),
            #[cfg(test)]
            WebSource::FixtureGz => embedded_stat::<tests::FixtureGz>(path),
            WebSource::Dir(root) => {
                let full = safe_join(root, path)?;
                let meta = std::fs::metadata(&full).ok()?;
                if !meta.is_file() {
                    return None;
                }
                let modified = meta.modified().ok()?;
                let len = meta.len();
                if let Some((l, m, tag)) = lock(&DIR_TAGS).get(&full)
                    && *l == len
                    && *m == modified
                {
                    return Some(Stat {
                        tag: tag.clone(),
                        len,
                        modified: seconds(modified),
                    });
                }
                let bytes = std::fs::read(&full).ok()?;
                let tag = tag_of(&Sha256::digest(&bytes));
                // Take the size of what was read, since the file may have changed since its
                // metadata was read.
                let len = u64::try_from(bytes.len()).ok()?;
                let mut tags = lock(&DIR_TAGS);
                if tags.len() > 4096 {
                    tags.clear();
                }
                tags.insert(full, (len, modified, tag.clone()));
                Some(Stat {
                    tag,
                    len,
                    modified: seconds(modified),
                })
            }
        }
    }

    /// The compressed copy of `path` that the build made for `coding` (`<path>.br`, `<path>.gz`),
    /// if it is fresh ([`fresh`]); `None` if there is no copy or it is stale.
    fn copy_of(&self, path: &str, file: &Stat, coding: Coding) -> Option<Bytes> {
        let name = format!("{path}.{}", coding.extension());
        let data = match self {
            WebSource::Embedded => embedded_copy::<EmbeddedWeb>(&name, file)?,
            #[cfg(test)]
            WebSource::Fixture => embedded_copy::<tests::Fixture>(&name, file)?,
            #[cfg(test)]
            WebSource::FixtureCopies => embedded_copy::<tests::FixtureCopies>(&name, file)?,
            #[cfg(test)]
            WebSource::FixtureGz => embedded_copy::<tests::FixtureGz>(&name, file)?,
            WebSource::Dir(root) => {
                if !self.has_copy(path, file, coding) {
                    return None;
                }
                let kind = match coding {
                    Coding::Br => COPY_BR,
                    Coding::Gzip => COPY_GZ,
                };
                dir_bytes(&safe_join(root, &name)?, file, kind)?
            }
        };
        (!data.is_empty()).then_some(data)
    }

    /// Whether `path` has a fresh compressed copy for `coding` (without reading a copy from disk).
    fn has_copy(&self, path: &str, file: &Stat, coding: Coding) -> bool {
        let name = format!("{path}.{}", coding.extension());
        match self {
            WebSource::Embedded => self.copy_of(path, file, coding).is_some(),
            #[cfg(test)]
            WebSource::Fixture | WebSource::FixtureCopies | WebSource::FixtureGz => {
                self.copy_of(path, file, coding).is_some()
            }
            WebSource::Dir(root) => {
                let Some(full) = safe_join(root, &name) else {
                    return false;
                };
                let Ok(time) = std::fs::metadata(full).and_then(|m| m.modified()) else {
                    return false;
                };
                // A time unknown on disk: the copy is not trusted.
                match (seconds(time), file.modified) {
                    (Some(copy), Some(of)) => fresh(copy, of),
                    (None, _) | (_, None) => false,
                }
            }
        }
    }
}

/// How much older than its file a compressed copy may be: two seconds, the time one checkout or
/// folder copy takes, writing the files in any order. A client build takes minutes, so a copy left
/// over from the previous build is far older.
pub const COPY_SLACK_SECS: u64 = 2;

/// Whether a copy of time `copy` is the copy of a file of time `of` ([`COPY_SLACK_SECS`]).
fn fresh(copy: u64, of: u64) -> bool {
    copy.saturating_add(COPY_SLACK_SECS) >= of
}

/// Tags and sizes of the files a release binary holds only as `.gz` (`build.rs`, `web_embed`),
/// keyed by the SHA-256 of the `.gz`; each is unpacked and hashed once per run.
type UnpackedTags = HashMap<[u8; 32], (String, u64)>;
static UNPACKED_TAGS: LazyLock<Mutex<UnpackedTags>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// The tag and size of what `gz` unpacks to, read through without keeping the bytes; `None` if it
/// is not a gzip stream (a broken build).
fn unpacked_tag(gz: &[u8]) -> Option<(String, u64)> {
    use std::io::Read as _;
    let mut decoder = flate2::read::GzDecoder::new(gz);
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut len: u64 = 0;
    loop {
        let n = match decoder.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => {
                tracing::error!(error = %e, "стиснена копія файла клієнта не розпаковується");
                return None;
            }
        };
        hasher.update(buf.get(..n)?);
        len = len.saturating_add(u64::try_from(n).ok()?);
    }
    Some((tag_of(&hasher.finalize()), len))
}

/// [`Stat`] of a file in the embedded folder `E`: of the file itself, or, if the binary holds only
/// its `.gz`, of what the `.gz` unpacks to (the same tag and size as the file had, with no time).
fn embedded_stat<E: rust_embed::Embed>(path: &str) -> Option<Stat> {
    if let Some(f) = E::get(path) {
        return Some(Stat {
            tag: tag_of(&f.metadata.sha256_hash()),
            len: u64::try_from(f.data.len()).ok()?,
            modified: f.metadata.last_modified(),
        });
    }
    let gz = E::get(&format!("{path}.gz"))?;
    let key = gz.metadata.sha256_hash();
    if let Some((tag, len)) = lock(&UNPACKED_TAGS).get(&key) {
        return Some(Stat {
            tag: tag.clone(),
            len: *len,
            modified: None,
        });
    }
    let (tag, len) = unpacked_tag(&gz.data)?;
    lock(&UNPACKED_TAGS).insert(key, (tag.clone(), len));
    Some(Stat {
        tag,
        len,
        modified: None,
    })
}

/// The bytes of a file in the embedded folder `E`: the file itself (in a release binary, its bytes
/// in the binary, without copying), or its `.gz`, unpacked once per run by one maker for all
/// responses, taking a large-compression turn as `turn` says, and kept ([`made`],
/// [`PACKED_BYTES`]).
fn embedded_bytes<E: rust_embed::Embed>(path: &str, turn: Turn) -> Option<Bytes> {
    if let Some(f) = E::get(path) {
        return Some(bytes_of(f.data));
    }
    let gz = E::get(&format!("{path}.gz"))?;
    let key = (tag_of(&gz.metadata.sha256_hash()), IDENTITY);
    made(key, turn, true, || {
        use std::io::Read as _;
        let mut out = Vec::new();
        match flate2::read::GzDecoder::new(&gz.data[..]).read_to_end(&mut out) {
            Ok(_) => Some(Bytes::from(out)),
            Err(e) => {
                tracing::error!(error = %e, path, "стиснена копія файла клієнта не розпаковується");
                None
            }
        }
    })
}

/// The copy `name` of file `file` in the embedded folder `E`, if fresh. Unknown times (a build that
/// does not keep them) are trusted, because the whole folder came out of one build.
fn embedded_copy<E: rust_embed::Embed>(name: &str, file: &Stat) -> Option<Bytes> {
    let f = E::get(name)?;
    let trusted = match (f.metadata.last_modified(), file.modified) {
        (Some(copy), Some(of)) => fresh(copy, of),
        (None, _) | (_, None) => true,
    };
    trusted.then(|| bytes_of(f.data))
}

/// A file from `--web-dir` (file `file` itself or its copy, as `kind` says): read once and kept for
/// all responses ([`made`]); a file larger than [`KEPT_FILE_BYTES`] is read for each response. The
/// file itself is kept only if what was read is what was hashed (a new build may have replaced it
/// between the two reads).
fn dir_bytes(full: &Path, file: &Stat, kind: &'static str) -> Option<Bytes> {
    let read = || match std::fs::read(full) {
        Ok(b) => Some(b),
        Err(missing) => {
            tracing::trace!(error = %missing, "файла клієнта немає");
            None
        }
    };
    let len = std::fs::metadata(full).ok()?.len();
    let kept = matches!(usize::try_from(len), Ok(n) if n <= KEPT_FILE_BYTES);
    if !kept {
        return read().map(Bytes::from);
    }
    let key = (file.tag.clone(), kind);
    let mut unkept = None;
    let out = made(key, Turn::Free, true, || {
        let bytes = read()?;
        let same = kind != FILE || tag_of(&Sha256::digest(&bytes)) == file.tag;
        let bytes = Bytes::from(bytes);
        if same {
            Some(bytes)
        } else {
            unkept = Some(bytes);
            None
        }
    });
    match (out, unkept) {
        (Some(b), _) => Some(b),
        (None, Some(b)) => Some(b),
        // The maker of another answer read a file that changed meanwhile: read it here.
        (None, None) => read().map(Bytes::from),
    }
}

/// What the embedded client consists of (shown by `ledgerd --version`, so a stand shows what was
/// built): `файли` means only the files; `копії gz` / `копії br,gz` means compressed copies instead
/// of the files that have a `.gz` (a release binary, `build.rs`); `файли й копії …` means both (a
/// debug build, `OBLIK_WEB_EMBED_RAW=1`).
pub fn embedded_web_copies() -> String {
    let names: Vec<String> = EmbeddedWeb::iter().map(|n| n.to_string()).collect();
    let has = |ext: &str| names.iter().any(|n| n.ends_with(ext));
    let codings: Vec<&str> = [("br", ".br"), ("gz", ".gz")]
        .into_iter()
        .filter(|(_, ext)| has(ext))
        .map(|(c, _)| c)
        .collect();
    let replaced = names.iter().any(|n| {
        n.strip_suffix(".gz")
            .is_some_and(|file| !names.iter().any(|m| m == file))
    });
    match (codings.is_empty(), replaced) {
        (true, _) => "файли".to_string(),
        (false, true) => format!("копії {}", codings.join(",")),
        (false, false) => format!("файли й копії {}", codings.join(",")),
    }
}

/// Whether this binary has the web client (`ledgerd --version`).
pub fn embedded_web_available() -> bool {
    // A release binary may hold `index.html` only as its `.gz`.
    WebSource::Embedded.is_available()
}

/// `root/path`, if `path` has only normal components (no `..`, no absolute paths) and the file it
/// names really is inside `root`. A symbolic link in the folder that leads out of it is not
/// followed (the folder is the client, not a door to the disk); a link within the folder is. Also
/// `None` if the file does not exist.
fn safe_join(root: &Path, path: &str) -> Option<PathBuf> {
    let rel = Path::new(path);
    if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return None;
    }
    let full = root.join(rel);
    let real = std::fs::canonicalize(&full).ok()?;
    let real_root = std::fs::canonicalize(root).ok()?;
    real.starts_with(&real_root).then_some(full)
}

/// `Content-Type` by file extension.
pub fn content_type(path: &str) -> &'static str {
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    match ext.as_deref() {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("json") => "application/json",
        Some("wasm") => "application/wasm",
        Some("css") => "text/css; charset=utf-8",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("svg") => "image/svg+xml",
        Some("ico") => "image/x-icon",
        Some("webp") => "image/webp",
        Some("ttf") => "font/ttf",
        Some("otf") => "font/otf",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        Some("md") => "text/markdown; charset=utf-8",
        Some("txt") => "text/plain; charset=utf-8",
        Some("map") => "application/json",
        Some("frag" | "vert") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Whether a file of this kind is worth compressing on the fly: text, wasm and fonts that are
/// not compressed already (`.woff2`, images are).
pub fn compressible(path: &str) -> bool {
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    matches!(
        ext.as_deref(),
        Some(
            "html"
                | "htm"
                | "js"
                | "mjs"
                | "json"
                | "wasm"
                | "css"
                | "svg"
                | "ttf"
                | "otf"
                | "md"
                | "txt"
                | "map"
                | "frag"
                | "vert"
        )
    )
}

/// What is sent for a file: the file as it is, its compressed copy of the build, or its copy
/// compressed here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Variant {
    Identity,
    Copy(Coding),
    Packed(Coding),
}

impl Variant {
    fn coding(self) -> Option<Coding> {
        match self {
            Variant::Identity => None,
            Variant::Copy(c) | Variant::Packed(c) => Some(c),
        }
    }

    /// The `ETag` of this variant of a file with `tag`.
    fn etag(self, tag: &str) -> String {
        match self.coding() {
            None => format!("\"{tag}\""),
            Some(c) => format!("\"{tag}-{}\"", c.extension()),
        }
    }
}

/// The variant for `accepts`: a build copy in a coding the client accepts (preferred first),
/// otherwise a copy made here in its preferred coding (for a [`compressible`] file of at least
/// [`compress::MIN_BYTES`]), otherwise the file.
fn variant(source: &WebSource, path: &str, file: &Stat, accepts: Accepts) -> Variant {
    let preferred = accepts.preferred();
    if let Some(c) = preferred.iter().find(|c| source.has_copy(path, file, **c)) {
        return Variant::Copy(*c);
    }
    let long = usize::try_from(file.len).is_ok_and(|n| n >= compress::MIN_BYTES);
    match preferred.first() {
        Some(c) if long && compressible(path) => Variant::Packed(*c),
        Some(_) | None => Variant::Identity,
    }
}

/// The file compressed here for `coding`, once per file tag, under a large-compression turn; `None`
/// if no turn is free (or the encoder failed), and the caller then sends the file as it is.
fn packed(source: &WebSource, path: &str, file: &Stat, coding: Coding) -> Option<Bytes> {
    let key = (file.tag.clone(), coding.token());
    made(key, Turn::OrElse, true, || {
        // This work's turn also covers unpacking the file.
        let data = source.bytes_with(path, file, Turn::Free)?;
        let level = match coding {
            Coding::Br => compress::CACHED_BROTLI_QUALITY,
            Coding::Gzip => compress::CACHED_GZIP_LEVEL,
        };
        compress::encode(coding, &data, level).map(Bytes::from)
    })
}

/// Keeps `bytes` in [`PACKED`] under `key` (the least recently used bodies make room for it).
fn keep(key: Key, bytes: Bytes) {
    lock(&PACKED).insert(key, bytes);
}

/// A file's bytes, without copying what the binary already holds.
fn bytes_of(data: Cow<'static, [u8]>) -> Bytes {
    match data {
        Cow::Borrowed(b) => Bytes::from_static(b),
        Cow::Owned(v) => Bytes::from(v),
    }
}

/// Whether `If-None-Match` of `headers` names `etag` (the weak comparison of RFC 9110 §13.1.2:
/// `W/` does not matter) or is `*`.
fn not_modified(headers: &HeaderMap, etag: &str) -> bool {
    headers.get_all(header::IF_NONE_MATCH).iter().any(|v| {
        v.to_str().is_ok_and(|text| {
            text.split(',').map(str::trim).any(|t| {
                let strong = match t.strip_prefix("W/") {
                    Some(weak) => weak,
                    None => t,
                };
                t == "*" || strong == etag
            })
        })
    })
}

/// The headers of every file response.
fn file_headers(path: &str, etag: &str) -> HeaderMap {
    let mut h = HeaderMap::new();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(content_type(path)),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    h.insert(
        header::HeaderName::from_static("cross-origin-opener-policy"),
        HeaderValue::from_static("same-origin"),
    );
    // Said aloud: a page stored with the `require-corp` of an earlier version keeps it through a
    // `304` without this header, and the browser then blocks the support desk.
    h.insert(
        header::HeaderName::from_static("cross-origin-embedder-policy"),
        HeaderValue::from_static("unsafe-none"),
    );
    if let Ok(v) = HeaderValue::from_str(etag) {
        h.insert(header::ETAG, v);
    }
    compress::vary(&mut h);
    h
}

/// The response with a client file for `GET` or `HEAD`: `304` if `If-None-Match` names its variant,
/// otherwise the whole variant ([`variant`]); `None` if there is no such file.
fn file_answer(
    source: &WebSource,
    method: &Method,
    headers: &HeaderMap,
    path: &str,
) -> Option<Response> {
    // A compressed copy is a detail of how a file is sent, not a file of the client.
    if path.ends_with(".gz") || path.ends_with(".br") {
        return None;
    }
    let file = source.stat(path)?;
    let chosen = variant(source, path, &file, Accepts::of(headers));
    let etag = chosen.etag(&file.tag);
    let mut out = file_headers(path, &etag);
    if not_modified(headers, &etag) {
        let mut r = Response::new(Body::empty());
        *r.status_mut() = StatusCode::NOT_MODIFIED;
        // A 304 has no body and states no content type.
        out.remove(header::CONTENT_TYPE);
        *r.headers_mut() = out;
        return Some(r);
    }
    // Shared bytes: all responses for a file use one buffer, however many there are.
    let body: Bytes = match chosen {
        Variant::Identity => match source.bytes(path, &file) {
            Some(b) => b,
            // The file is there but could not be made (its maker failed): 500, not «not found».
            None => {
                let mut r =
                    Response::new(Body::from("Внутрішня помилка: файл клієнта не прочитано"));
                *r.status_mut() = StatusCode::INTERNAL_SERVER_ERROR;
                return Some(r);
            }
        },
        Variant::Copy(c) => match source.copy_of(path, &file, c) {
            Some(copy) => copy,
            // The copy disappeared between the two checks: send the file as it is, with its own
            // tag.
            None => return file_answer(source, method, &HeaderMap::new(), path),
        },
        Variant::Packed(c) => match packed(source, path, &file, c) {
            Some(p) => p,
            // No turn free for making it (or it failed): the file as it is, not a wait.
            None => return file_answer(source, method, &HeaderMap::new(), path),
        },
    };
    if let Some(c) = chosen.coding() {
        out.insert(
            header::CONTENT_ENCODING,
            HeaderValue::from_static(c.token()),
        );
    }
    out.insert(header::CONTENT_LENGTH, HeaderValue::from(body.len()));
    let body = if method == Method::HEAD {
        Body::empty()
    } else {
        Body::from(body)
    };
    let mut r = Response::new(body);
    *r.headers_mut() = out;
    Some(r)
}

/// The page served at `/` when the binary has no web client.
pub const NO_CLIENT_PAGE: &str = r#"<!doctype html>
<html lang="uk">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>virno — веб-клієнт не вбудовано</title>
<style>
  body { font-family: "Liberation Sans", Arial, sans-serif; max-width: 42rem; margin: 3rem auto;
         padding: 0 1rem; line-height: 1.5; color: #1f2933; background: #fff; }
  h1 { font-size: 1.4rem; }
  code { background: #f1f3f5; padding: 0.1rem 0.3rem; border-radius: 3px; }
</style>
</head>
<body>
<h1>Веб-клієнт не вбудовано в цю збірку</h1>
<p>Сервер virno працює: обліковий рушій і API доступні за цією адресою
(<code>/rpc</code>, <code>/health</code>, довідка <code>/help/index.json</code>).
Але інтерфейс користувача (Flutter web) у цю збірку не потрапив, бо під час збирання
не було теки <code>engine/app/build/web</code>.</p>
<p>Що зробити розробнику: зібрати клієнт і сервер разом — <code>make build</code> у корені
репозиторію програми, потім запустити <code>target/release/ledgerd</code>.</p>
<p>Бухгалтеру: завантажте повний архів програми — у ньому інтерфейс уже вбудовано.</p>
</body>
</html>
"#;

/// Answer of `GET <path>` (or `HEAD`) for the web client: the file ([`file_answer`]), the
/// explanation page for `/` when there is no client, or 404.
pub fn serve_static(
    source: &WebSource,
    method: &Method,
    headers: &HeaderMap,
    path: &str,
) -> Response {
    let path = path.trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    match file_answer(source, method, headers, path) {
        Some(answer) => answer,
        None if path == "index.html" => (
            [
                (
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("text/html; charset=utf-8"),
                ),
                (header::CACHE_CONTROL, HeaderValue::from_static("no-cache")),
            ],
            NO_CLIENT_PAGE,
        )
            .into_response(),
        None => (
            StatusCode::NOT_FOUND,
            [(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/plain; charset=utf-8"),
            )],
            "Не знайдено",
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt as _;
    use std::io::Read as _;

    /// `tests/data/web`: a client of the tests embedded as the real one is ([`WebSource::Fixture`]):
    /// `app.js` with its copies of the build, `plain.json` without, `tiny.js` shorter than
    /// [`compress::MIN_BYTES`].
    #[derive(rust_embed::Embed)]
    #[folder = "tests/data/web/"]
    pub(super) struct Fixture;

    struct Got {
        status: StatusCode,
        headers: HeaderMap,
        body: Vec<u8>,
    }

    impl Got {
        fn header(&self, name: &str) -> Option<&str> {
            self.headers.get(name).map(|v| v.to_str().unwrap())
        }

        fn decoded(&self) -> Vec<u8> {
            let mut out = Vec::new();
            match self.header("content-encoding") {
                None => out.extend_from_slice(&self.body),
                Some("gzip") => {
                    flate2::read::GzDecoder::new(&self.body[..])
                        .read_to_end(&mut out)
                        .unwrap();
                }
                Some("br") => {
                    brotli::Decompressor::new(&self.body[..], 4096)
                        .read_to_end(&mut out)
                        .unwrap();
                }
                Some(other) => panic!("{other}"),
            }
            out
        }
    }

    async fn ask(source: &WebSource, method: Method, path: &str, headers: &[(&str, &str)]) -> Got {
        let mut h = HeaderMap::new();
        for (n, v) in headers {
            h.append(
                header::HeaderName::from_bytes(n.as_bytes()).unwrap(),
                HeaderValue::from_str(v).unwrap(),
            );
        }
        let r = serve_static(source, &method, &h, path);
        let status = r.status();
        let headers = r.headers().clone();
        let body = r.into_body().collect().await.unwrap().to_bytes().to_vec();
        Got {
            status,
            headers,
            body,
        }
    }

    fn file(name: &str) -> Vec<u8> {
        std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/data/web")
                .join(name),
        )
        .unwrap()
    }

    /// The rules of the variants, on the embedded client and on `--web-dir` alike.
    async fn variants_of(source: &WebSource) {
        let app = file("app.js");
        // No `Accept-Encoding`: the file as it is, with its tag, `Vary` and `no-cache`.
        let plain = ask(source, Method::GET, "/app.js", &[]).await;
        assert_eq!(plain.status, StatusCode::OK);
        assert_eq!(plain.body, app);
        assert_eq!(plain.header("content-encoding"), None);
        assert_eq!(
            plain.header("content-length"),
            Some(app.len().to_string().as_str())
        );
        assert_eq!(plain.header("cache-control"), Some("no-cache"));
        assert_eq!(plain.header("vary"), Some("accept-encoding"));
        assert_eq!(
            plain.header("content-type"),
            Some("text/javascript; charset=utf-8")
        );
        let tag = plain.header("etag").unwrap().to_string();
        let digest = hex::encode(Sha256::digest(&app));
        assert_eq!(tag, format!("\"{}\"", &digest[..32]));
        // The build's copies, preferred coding first.
        let br = ask(
            source,
            Method::GET,
            "/app.js",
            &[("accept-encoding", "gzip, deflate, br, zstd")],
        )
        .await;
        assert_eq!(br.header("content-encoding"), Some("br"));
        assert_eq!(br.body, file("app.js.br"));
        assert_eq!(br.decoded(), app);
        assert_eq!(
            br.header("etag"),
            Some(format!("\"{}-br\"", &digest[..32]).as_str())
        );
        assert_eq!(
            br.header("content-length"),
            Some(br.body.len().to_string().as_str())
        );
        let gz = ask(
            source,
            Method::GET,
            "/app.js",
            &[("accept-encoding", "gzip, deflate")],
        )
        .await;
        assert_eq!(gz.header("content-encoding"), Some("gzip"));
        assert_eq!(gz.body, file("app.js.gz"));
        assert_eq!(gz.decoded(), app);
        assert_eq!(
            gz.header("etag"),
            Some(format!("\"{}-gz\"", &digest[..32]).as_str())
        );
        // 304 for the tag of the variant chosen, strong or weak; no body, no type
        let br_tag = br.header("etag").unwrap().to_string();
        for asked in [
            br_tag.clone(),
            format!("W/{br_tag}"),
            format!("\"x\", {br_tag}"),
            "*".into(),
        ] {
            let again = ask(
                source,
                Method::GET,
                "/app.js",
                &[("accept-encoding", "br"), ("if-none-match", &asked)],
            )
            .await;
            assert_eq!(again.status, StatusCode::NOT_MODIFIED, "{asked}");
            assert!(again.body.is_empty());
            assert_eq!(again.header("etag"), Some(br_tag.as_str()));
            assert_eq!(again.header("vary"), Some("accept-encoding"));
            assert_eq!(again.header("cache-control"), Some("no-cache"));
            assert_eq!(again.header("content-type"), None);
        }
        // Another variant's tag does not match this one, so the whole variant is sent.
        let other = ask(
            source,
            Method::GET,
            "/app.js",
            &[("accept-encoding", "br"), ("if-none-match", &tag)],
        )
        .await;
        assert_eq!(other.status, StatusCode::OK);
        assert_eq!(other.header("content-encoding"), Some("br"));
        // HEAD: the headers of GET without the body
        let head = ask(
            source,
            Method::HEAD,
            "/app.js",
            &[("accept-encoding", "br")],
        )
        .await;
        assert_eq!(head.status, StatusCode::OK);
        assert!(head.body.is_empty());
        assert_eq!(head.header("content-length"), br.header("content-length"));
        assert_eq!(head.header("etag"), br.header("etag"));
        assert_eq!(head.header("content-encoding"), Some("br"));
        // `Range`: the whole variant, no `Accept-Ranges`
        let part = ask(
            source,
            Method::GET,
            "/app.js",
            &[("accept-encoding", "br"), ("range", "bytes=0-9")],
        )
        .await;
        assert_eq!(part.status, StatusCode::OK);
        assert_eq!(part.body, br.body);
        assert_eq!(part.header("accept-ranges"), None);
        // No copies: compressed here, once, at the level of a kept copy.
        let json = file("plain.json");
        for (asked, coding) in [("gzip", "gzip"), ("br, gzip", "br")] {
            let fly = ask(
                source,
                Method::GET,
                "/plain.json",
                &[("accept-encoding", asked)],
            )
            .await;
            assert_eq!(fly.header("content-encoding"), Some(coding), "{asked}");
            assert_eq!(fly.decoded(), json);
            assert!(fly.body.len() < json.len() / 2);
            let again = ask(
                source,
                Method::GET,
                "/plain.json",
                &[("accept-encoding", asked)],
            )
            .await;
            assert_eq!(again.body, fly.body);
        }
        // A short file is never compressed.
        let tiny = ask(
            source,
            Method::GET,
            "/tiny.js",
            &[("accept-encoding", "gzip, br")],
        )
        .await;
        assert_eq!(tiny.header("content-encoding"), None);
        assert_eq!(tiny.body, file("tiny.js"));
        assert!(tiny.header("etag").is_some());
        // A file that is not there.
        let missing = ask(
            source,
            Method::GET,
            "/missing.js",
            &[("accept-encoding", "gzip")],
        )
        .await;
        assert_eq!(missing.status, StatusCode::NOT_FOUND);
        let root = ask(source, Method::GET, "/", &[]).await;
        assert_eq!(root.body, file("index.html"));
    }

    #[tokio::test]
    async fn the_embedded_client_gives_its_variants_and_tags() {
        variants_of(&WebSource::Fixture).await;
    }

    /// `tests/data/web-embedded-gz`: the folder of a binary for a tester's computer.
    #[derive(rust_embed::Embed)]
    #[folder = "tests/data/web-embedded-gz/"]
    pub(super) struct FixtureGz;

    /// In a binary with `.gz` alone, a client that asks for `br` (and `gzip`) gets the `.gz` with
    /// its own tag and `Vary`, and a client without compression gets the file unpacked. The file's
    /// tag is the same as in a binary with both copies and with the file itself.
    #[tokio::test]
    async fn a_binary_with_the_gz_alone_gives_gzip_to_a_client_of_brotli() {
        let source = WebSource::FixtureGz;
        assert!(source.is_available());
        let app = file("app.js");
        let digest = hex::encode(Sha256::digest(&app));
        // A client that takes only `br` does not take gzip, so brotli is made here, once.
        let only_br = ask(
            &source,
            Method::GET,
            "/app.js",
            &[("accept-encoding", "br")],
        )
        .await;
        assert_eq!(only_br.header("content-encoding"), Some("br"));
        assert_eq!(only_br.decoded(), app);
        assert_eq!(
            only_br.header("etag"),
            Some(format!("\"{}-br\"", &digest[..32]).as_str())
        );
        // A browser takes both and gets the `.gz` the binary holds: nothing is made here.
        for asked in ["gzip, deflate, br, zstd", "br;q=1, gzip;q=0.5"] {
            let got = ask(
                &source,
                Method::GET,
                "/app.js",
                &[("accept-encoding", asked)],
            )
            .await;
            assert_eq!(got.status, StatusCode::OK, "{asked}");
            assert_eq!(got.header("content-encoding"), Some("gzip"), "{asked}");
            assert_eq!(got.body, file("app.js.gz"), "{asked}");
            assert_eq!(got.decoded(), app);
            assert_eq!(
                got.header("etag"),
                Some(format!("\"{}-gz\"", &digest[..32]).as_str())
            );
            assert_eq!(got.header("vary"), Some("accept-encoding"));
        }
        let plain = ask(&source, Method::GET, "/app.js", &[]).await;
        assert_eq!(plain.header("content-encoding"), None);
        assert_eq!(plain.body, app);
        assert_eq!(
            plain.header("etag"),
            Some(format!("\"{}\"", &digest[..32]).as_str())
        );
        let both = ask(&WebSource::FixtureCopies, Method::GET, "/app.js", &[]).await;
        assert_eq!(both.header("etag"), plain.header("etag"));
        // A browser that sends the tag of the `.gz` it already has gets 304.
        let again = ask(
            &source,
            Method::GET,
            "/app.js",
            &[
                ("accept-encoding", "gzip, deflate, br, zstd"),
                ("if-none-match", &format!("\"{}-gz\"", &digest[..32])),
            ],
        )
        .await;
        assert_eq!(again.status, StatusCode::NOT_MODIFIED);
    }

    /// `tests/data/web-embedded`: a folder as a release build embeds it (`build.rs`, `web_embed`),
    /// with `index.html` and `app.js` only as their compressed copies.
    #[derive(rust_embed::Embed)]
    #[folder = "tests/data/web-embedded/"]
    pub(super) struct FixtureCopies;

    /// When a release binary holds a file only as `.br` and `.gz`, it has the same tag as the file
    /// (from the unpacked bytes), each coding has its own tag, `304` is given only for the tag of
    /// the chosen variant, and a client without compression gets the file unpacked from the `.gz`.
    #[tokio::test]
    async fn a_file_held_only_as_its_copies_is_served_as_the_file() {
        let source = WebSource::FixtureCopies;
        assert!(source.is_available(), "index.html only as index.html.gz");
        let app = file("app.js");
        let digest = hex::encode(Sha256::digest(&app));
        let tag = format!("\"{}\"", &digest[..32]);
        // The tag is the same as in a binary holding the file itself (and in `--web-dir`).
        let same = ask(&WebSource::Fixture, Method::GET, "/app.js", &[]).await;
        assert_eq!(same.header("etag"), Some(tag.as_str()));
        for accept in [None, Some("identity"), Some("br;q=0, gzip;q=0")] {
            let headers: Vec<(&str, &str)> =
                accept.map(|a| ("accept-encoding", a)).into_iter().collect();
            let plain = ask(&source, Method::GET, "/app.js", &headers).await;
            assert_eq!(plain.status, StatusCode::OK, "{accept:?}");
            assert_eq!(plain.header("content-encoding"), None);
            assert_eq!(plain.body, app, "{accept:?}");
            assert_eq!(plain.header("etag"), Some(tag.as_str()));
            assert_eq!(
                plain.header("content-length"),
                Some(app.len().to_string().as_str())
            );
        }
        let head = ask(&source, Method::HEAD, "/app.js", &[]).await;
        assert!(head.body.is_empty());
        assert_eq!(
            head.header("content-length"),
            Some(app.len().to_string().as_str())
        );
        let mut tags = vec![tag.clone()];
        for (asked, coding, copy) in [("br", "br", "app.js.br"), ("gzip", "gzip", "app.js.gz")] {
            let got = ask(
                &source,
                Method::GET,
                "/app.js",
                &[("accept-encoding", asked)],
            )
            .await;
            assert_eq!(got.header("content-encoding"), Some(coding));
            assert_eq!(got.body, file(copy));
            assert_eq!(got.decoded(), app);
            tags.push(got.header("etag").unwrap().to_string());
        }
        assert_eq!(tags[1], format!("\"{}-br\"", &digest[..32]));
        assert_eq!(tags[2], format!("\"{}-gz\"", &digest[..32]));
        // `If-None-Match` works for each coding, and never gives `304` for another one
        let codings: [&[(&str, &str)]; 3] = [
            &[],
            &[("accept-encoding", "br")],
            &[("accept-encoding", "gzip")],
        ];
        for (i, headers) in codings.iter().enumerate() {
            for (j, tag) in tags.iter().enumerate() {
                let mut h = headers.to_vec();
                h.push(("if-none-match", tag));
                let got = ask(&source, Method::GET, "/app.js", &h).await;
                let expected = if i == j {
                    StatusCode::NOT_MODIFIED
                } else {
                    StatusCode::OK
                };
                assert_eq!(got.status, expected, "variant {i}, tag {tag}");
                if i != j {
                    assert_eq!(got.decoded(), app);
                }
            }
        }
        // `/` is `index.html`, unpacked from its only copy
        let root = ask(&source, Method::GET, "/", &[]).await;
        assert_eq!(root.status, StatusCode::OK);
        assert_eq!(root.body, file("index.html"));
        // Files the binary holds uncompressed are served as before.
        let tiny = ask(
            &source,
            Method::GET,
            "/tiny.js",
            &[("accept-encoding", "gzip")],
        )
        .await;
        assert_eq!(tiny.body, file("tiny.js"));
    }

    #[tokio::test]
    async fn a_client_directory_gives_its_variants_and_tags() {
        let dir = tempfile::tempdir().unwrap();
        for f in [
            "index.html",
            "app.js",
            "app.js.br",
            "app.js.gz",
            "plain.json",
            "tiny.js",
        ] {
            std::fs::write(dir.path().join(f), file(f)).unwrap();
        }
        let source = WebSource::Dir(dir.path().to_path_buf());
        variants_of(&source).await;

        // A copy left over from an older build (an hour older than its file; here, another file's
        // bytes) is not used: the file is compressed here instead.
        let old = SystemTime::now() - std::time::Duration::from_secs(3600);
        for c in ["app.js.br", "app.js.gz"] {
            std::fs::write(dir.path().join(c), b"the copy of another build").unwrap();
            std::fs::File::options()
                .write(true)
                .open(dir.path().join(c))
                .unwrap()
                .set_modified(old)
                .unwrap();
        }
        for asked in ["br", "gzip"] {
            let fly = ask(
                &source,
                Method::GET,
                "/app.js",
                &[("accept-encoding", asked)],
            )
            .await;
            assert_eq!(fly.header("content-encoding"), Some(asked));
            assert_eq!(fly.decoded(), file("app.js"));
        }

        // A new build of the file in place gets a new tag immediately (a tag is not kept past a
        // change).
        let before = ask(&source, Method::GET, "/app.js", &[]).await;
        let rebuilt = format!(
            "{}\n// rebuilt\n",
            String::from_utf8(file("app.js")).unwrap()
        );
        std::fs::write(dir.path().join("app.js"), &rebuilt).unwrap();
        let after = ask(
            &source,
            Method::GET,
            "/app.js",
            &[("if-none-match", before.header("etag").unwrap())],
        )
        .await;
        assert_eq!(after.status, StatusCode::OK);
        assert_eq!(after.body, rebuilt.as_bytes());
        assert_ne!(after.header("etag"), before.header("etag"));
    }

    /// Requests `path` `n` times concurrently on blocking threads (as `static_handler` runs them),
    /// reads no body until all responses have arrived, and returns the bodies.
    async fn at_once(
        source: &WebSource,
        path: &'static str,
        accept: Option<&'static str>,
        n: usize,
    ) -> Vec<Bytes> {
        let mut jobs = Vec::new();
        for _ in 0..n {
            let source = source.clone();
            jobs.push(tokio::task::spawn_blocking(move || {
                let mut h = HeaderMap::new();
                if let Some(a) = accept {
                    h.insert(header::ACCEPT_ENCODING, HeaderValue::from_static(a));
                }
                serve_static(&source, &Method::GET, &h, path)
            }));
        }
        // Every response is held before any body is read, like the slow connections of a probe.
        let mut held = Vec::new();
        for j in jobs {
            held.push(j.await.unwrap());
        }
        let mut bodies = Vec::new();
        for r in held {
            assert_eq!(r.status(), StatusCode::OK);
            bodies.push(r.into_body().collect().await.unwrap().to_bytes());
        }
        bodies
    }

    /// N responses for a file the binary holds only as `.gz`, to clients without compression, share
    /// one buffer unpacked by one maker, not N copies; likewise for a `--web-dir` file read and
    /// compressed once. The memory that connections hold does not grow with their number.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn the_answers_of_a_file_share_one_buffer_made_once() {
        let n = 32;
        let gz = file("app.js.gz");
        let gz_tag = tag_of(&Sha256::digest(&gz));
        let bodies = at_once(&WebSource::FixtureGz, "/app.js", None, n).await;
        assert_eq!(bodies[0], file("app.js"));
        assert!(
            bodies.iter().all(|b| b.as_ptr() == bodies[0].as_ptr()),
            "one buffer"
        );
        assert_eq!(works(&gz_tag, IDENTITY), 1, "one maker");

        // `--web-dir` without copies, with a file whose content is unique: it is read once and
        // brotli is made once.
        let dir = tempfile::tempdir().unwrap();
        let text = format!(
            "{{\"unique\": \"{}\", \"pad\": \"{}\"}}",
            uuid::Uuid::now_v7(),
            "x".repeat(4000)
        );
        std::fs::write(dir.path().join("index.html"), "<p>ok</p>").unwrap();
        std::fs::write(dir.path().join("own.json"), &text).unwrap();
        let tag = tag_of(&Sha256::digest(text.as_bytes()));
        let source = WebSource::Dir(dir.path().to_path_buf());
        let plain = at_once(&source, "/own.json", None, n).await;
        assert!(plain.iter().all(|b| b.as_ptr() == plain[0].as_ptr()));
        assert_eq!(plain[0], text.as_bytes());
        assert_eq!(works(&tag, FILE), 1);
        let br = at_once(&source, "/own.json", Some("br"), n).await;
        assert!(br.iter().all(|b| b.as_ptr() == br[0].as_ptr()));
        assert_eq!(works(&tag, Coding::Br.token()), 1);
    }

    /// Without a free turn of the big compressions a file is sent as it is, not waited for; once a
    /// turn is free it is compressed.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn without_a_free_turn_the_file_goes_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let text = format!(
            "{{\"unique\": \"{}\", \"pad\": \"{}\"}}",
            uuid::Uuid::now_v7(),
            "y".repeat(4000)
        );
        std::fs::write(dir.path().join("index.html"), "<p>ok</p>").unwrap();
        std::fs::write(dir.path().join("busy.json"), &text).unwrap();
        let source = WebSource::Dir(dir.path().to_path_buf());
        let held = compress::turns()
            .clone()
            .acquire_many_owned(u32::try_from(compress::compress_jobs()).unwrap())
            .await
            .unwrap();
        let started = std::time::Instant::now();
        let got = ask(
            &source,
            Method::GET,
            "/busy.json",
            &[("accept-encoding", "br")],
        )
        .await;
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
        assert_eq!(got.header("content-encoding"), None);
        assert_eq!(got.body, text.as_bytes());
        drop(held);
        let got = ask(
            &source,
            Method::GET,
            "/busy.json",
            &[("accept-encoding", "br")],
        )
        .await;
        assert_eq!(got.header("content-encoding"), Some("br"));
    }

    /// A compressed copy is not a client file: its own address returns 404, for `.gz` and `.br`
    /// alike, in the binary and in `--web-dir`.
    #[tokio::test]
    async fn a_copy_is_not_served_at_its_own_address() {
        let dir = tempfile::tempdir().unwrap();
        for f in ["index.html", "app.js", "app.js.br", "app.js.gz"] {
            std::fs::write(dir.path().join(f), file(f)).unwrap();
        }
        for source in [
            WebSource::Fixture,
            WebSource::FixtureCopies,
            WebSource::Dir(dir.path().to_path_buf()),
        ] {
            for path in ["/app.js.gz", "/app.js.br"] {
                let got = ask(&source, Method::GET, path, &[]).await;
                assert_eq!(got.status, StatusCode::NOT_FOUND, "{source:?} {path}");
            }
            let got = ask(&source, Method::GET, "/app.js", &[]).await;
            assert_eq!(got.status, StatusCode::OK);
        }
    }

    /// The page keeps its window apart from other sites (`Cross-Origin-Opener-Policy`) and may hold
    /// the frame of the support desk, a page of another origin that `require-corp` would refuse. The
    /// `304` says so too: it replaces the `require-corp` a browser stored from an earlier version.
    #[tokio::test]
    async fn the_page_may_hold_a_frame_of_another_origin() {
        let source = WebSource::Dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/web"));
        for path in ["/", "/index.html", "/app.js"] {
            let first = ask(&source, Method::GET, path, &[]).await;
            assert_eq!(first.status, StatusCode::OK, "{path}");
            let etag = first.header("etag").unwrap();
            let again = ask(&source, Method::GET, path, &[("if-none-match", etag)]).await;
            assert_eq!(again.status, StatusCode::NOT_MODIFIED, "{path}");
            for got in [&first, &again] {
                assert_eq!(
                    got.header("cross-origin-opener-policy"),
                    Some("same-origin"),
                    "{path}: {}",
                    got.status
                );
                assert_eq!(
                    got.header("cross-origin-embedder-policy"),
                    Some("unsafe-none"),
                    "{path}: {}",
                    got.status
                );
            }
        }
    }

    /// A symbolic link of `--web-dir` that leads out of the folder is not followed (404); one
    /// that stays inside is.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_link_out_of_the_folder_is_not_followed() {
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret.txt"), "not of the client").unwrap();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("index.html"), "<p>ok</p>").unwrap();
        std::fs::write(dir.path().join("real.js"), "export const x = 1;").unwrap();
        std::os::unix::fs::symlink(
            outside.path().join("secret.txt"),
            dir.path().join("leak.txt"),
        )
        .unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("out")).unwrap();
        std::os::unix::fs::symlink(dir.path().join("real.js"), dir.path().join("alias.js"))
            .unwrap();
        let source = WebSource::Dir(dir.path().to_path_buf());
        for path in ["/leak.txt", "/out/secret.txt"] {
            assert_eq!(
                ask(&source, Method::GET, path, &[]).await.status,
                StatusCode::NOT_FOUND,
                "{path}"
            );
        }
        let alias = ask(&source, Method::GET, "/alias.js", &[]).await;
        assert_eq!(alias.status, StatusCode::OK);
        assert_eq!(alias.body, b"export const x = 1;");
    }

    /// A maker that panics wakes the responses waiting for it (they finish with nothing instead of
    /// waiting forever) and leaves no flight, and the next response makes the body.
    #[test]
    fn a_maker_that_panics_leaves_no_answer_waiting() {
        let key: Key = (format!("panic-{}", uuid::Uuid::now_v7()), "test");
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let k = key.clone();
        let maker = std::thread::spawn(move || {
            made(k, Turn::Free, true, || {
                wait.recv().unwrap();
                panic!("a maker that fails (the test of review Д5)")
            })
        });
        let flight = loop {
            if let Some(f) = lock(&FLIGHTS).get(&key).cloned() {
                break f;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        let waiters: Vec<_> = (0..3)
            .map(|_| {
                let k = key.clone();
                std::thread::spawn(move || {
                    made(k, Turn::Free, true, || Some(Bytes::from_static(b"never")))
                })
            })
            .collect();
        // The three are inside `made`, waiting for the maker: the map, the maker, this test and
        // each of them hold the flight.
        while std::sync::Arc::strong_count(&flight) < 6 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        drop(flight);
        go.send(()).unwrap();
        assert!(
            maker.join().is_err(),
            "the panic goes on to the answer of the maker"
        );
        for w in waiters {
            assert_eq!(w.join().unwrap(), None);
        }
        assert!(!lock(&FLIGHTS).contains_key(&key));
        let next = made(key, Turn::Free, true, || Some(Bytes::from_static(b"made")));
        assert_eq!(next.as_deref(), Some(&b"made"[..]));
    }

    /// Past its limit the store evicts the least recently used bodies, not everything, until the
    /// new one fits. Bodies that fit and are requested in turn are never evicted, and a body larger
    /// than the limit is not kept.
    #[test]
    fn the_store_pushes_out_the_least_recently_used_bodies() {
        // (not `-> Key {`: the test of the leaf module of access reads that as a key of access)
        let key = |n: &str| (n.to_string(), "test");
        let body = |n: usize| Bytes::from(vec![0u8; n]);
        let mut s = Packed::new(300);
        for n in ["a", "b", "c"] {
            s.insert(key(n), body(100));
        }
        // Three files requested in turn, over and over: all fit, so nothing is made again.
        for _ in 0..10 {
            for n in ["a", "b", "c"] {
                assert!(s.get(&key(n)).is_some(), "{n}");
            }
        }
        assert_eq!(s.evicted, 0);
        // `a` used last; a body of 150 pushes out the two oldest, `b` and `c`, and keeps `a`
        assert!(s.get(&key("a")).is_some());
        s.insert(key("d"), body(150));
        assert!(s.get(&key("a")).is_some());
        assert!(s.get(&key("b")).is_none() && s.get(&key("c")).is_none());
        assert!(s.get(&key("d")).is_some());
        assert_eq!(s.evicted, 2);
        assert!(s.bytes <= 300);
        s.insert(key("big"), body(301));
        assert!(s.get(&key("big")).is_none());
        assert!(
            s.get(&key("a")).is_some(),
            "a body that is not kept pushes out nothing"
        );
    }

    /// The whole embedded client fits in the store: serving every file in every coding evicts
    /// nothing (≈ 61 MB for the real client against the 128 MB limit).
    #[tokio::test]
    async fn the_embedded_client_pushes_out_nothing() {
        for source in [WebSource::FixtureCopies, WebSource::FixtureGz] {
            for path in ["/app.js", "/plain.json", "/", "/tiny.js"] {
                for accept in [None, Some("gzip"), Some("br"), Some("gzip, br")] {
                    let h: Vec<(&str, &str)> =
                        accept.map(|a| ("accept-encoding", a)).into_iter().collect();
                    ask(&source, Method::GET, path, &h).await;
                }
            }
        }
        assert_eq!(lock(&PACKED).evicted, 0);
    }

    #[test]
    fn a_copy_is_fresh_within_the_slack_of_a_checkout() {
        assert!(fresh(100, 100));
        assert!(fresh(101, 100));
        assert!(fresh(98, 100));
        assert!(!fresh(97, 100));
        assert!(compressible("main.dart.wasm") && compressible("assets/fonts/X.TTF"));
        assert!(!compressible("icons/Icon-192.png") && !compressible("a.woff2"));
        assert!(!compressible("assets/NOTICES"));
    }

    #[test]
    fn wasm_and_text_types() {
        assert_eq!(content_type("canvaskit/canvaskit.wasm"), "application/wasm");
        assert_eq!(
            content_type("main.dart.js"),
            "text/javascript; charset=utf-8"
        );
        assert_eq!(content_type("index.html"), "text/html; charset=utf-8");
        assert_eq!(content_type("assets/fonts/X.TTF"), "font/ttf");
        assert_eq!(
            content_type("assets/AssetManifest.bin"),
            "application/octet-stream"
        );
    }

    #[test]
    fn directory_source_rejects_escapes() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("index.html"), "<p>ok</p>").unwrap();
        let src = WebSource::Dir(dir.path().to_path_buf());
        assert!(src.is_available());
        assert_eq!(src.get("index.html").unwrap().as_ref(), b"<p>ok</p>");
        assert!(src.get("../index.html").is_none());
        assert!(src.get("/etc/passwd").is_none());
        let empty = WebSource::Dir(dir.path().join("missing"));
        assert!(!empty.is_available());
    }
}
