//! Database backups and the trash.
//!
//! A backup is a consistent copy made with `VACUUM INTO` while the database stays open:
//! `backups/<id>/YYYY-MM-DD_HH-MM-SS_<reason>.db` (local time). Copies are made before a reset, a
//! restore, a deletion and a schema upgrade, by the user (`manual`), and once a day
//! (`crate::jobs::maintenance`: a job in the queue of the process, spread over the day).
//!
//! * **Its own connection** ([`CopyConn`], the profile `Copy`): read-only, on the database file,
//!   never a read connection of the pool and never the write queue. The pool gives the copy its
//!   turn (`BasePool::with_copy_turn`), so closing the database waits for it.
//! * **On disk before it counts as a copy**: the file is written under a temporary name, `fsync`ed,
//!   then published under its final name without replacing anything, and the directory is `fsync`ed
//!   too.
//! * **Space first** ([`crate::jobs::check_space`]): free space ≥ the size of the database × 1,2
//!   plus a reserve, or else the copy is not started and the reason is reported (`/health` →
//!   `backups`).
//! * **Retention rule** ([`POLICY`]): `daily`: the last 7; `before-upgrade`: those of the last 2
//!   releases; `before-reset`, `before-restore`, `before-delete`: 30 days; `manual`: until the user
//!   deletes it. A `before-upgrade` copy of a release up to [`UPGRADE_COPIES_MANAGED_AFTER`] (made
//!   before the rule) is kept like a `manual` one, and so is a `before-reset`, `before-restore` or
//!   `before-delete` copy made before the rule came to the data directory ([`rule_since`], the file
//!   `backups/.rule-since`): only the user removes such copies.
//!
//! Deleted databases go to `trash/` and are removed only after [`TRASH_DAYS`] days. The Tax Code
//! (ст. 44) requires keeping primary documents for 1095 days, so accounting data is never destroyed
//! silently: the database itself is never pruned, only its copies, by the rule.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::{NaiveDate, NaiveDateTime};
use rusqlite::Connection;
use serde::Serialize;

use crate::paths::Layout;

/// How many days a deleted database stays in the trash.
pub const TRASH_DAYS: i64 = 30;

const STAMP: &str = "%Y-%m-%d_%H-%M-%S";
const STAMP_LEN: usize = 19;

/// Why a backup was made (the suffix of its file name).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    BeforeReset,
    BeforeRestore,
    BeforeDelete,
    /// Before the first new migration of a newer program version.
    BeforeUpgrade(String),
    Daily,
    Manual,
}

impl Reason {
    pub fn suffix(&self) -> String {
        match self {
            Reason::BeforeReset => "before-reset".into(),
            Reason::BeforeRestore => "before-restore".into(),
            Reason::BeforeDelete => "before-delete".into(),
            Reason::BeforeUpgrade(v) => format!(
                "before-upgrade-{}",
                v.chars()
                    .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
                    .collect::<String>()
            ),
            Reason::Daily => "daily".into(),
            Reason::Manual => "manual".into(),
        }
    }

    fn kind(&self) -> BackupKind {
        match self {
            Reason::BeforeReset => BackupKind::BeforeReset,
            Reason::BeforeRestore => BackupKind::BeforeRestore,
            Reason::BeforeDelete => BackupKind::BeforeDelete,
            Reason::BeforeUpgrade(_) => BackupKind::BeforeUpgrade,
            Reason::Daily => BackupKind::Daily,
            Reason::Manual => BackupKind::Manual,
        }
    }
}

/// The kind of a copy, taken from the reason in its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum BackupKind {
    Daily,
    BeforeUpgrade,
    BeforeReset,
    BeforeRestore,
    BeforeDelete,
    Manual,
}

impl BackupKind {
    /// The kind for the reason in a name (`before-upgrade-0.2.0` means before an upgrade); `None`
    /// for a reason this version does not know (such a copy is kept).
    pub fn of(reason: &str) -> Option<BackupKind> {
        Some(match reason {
            "daily" => BackupKind::Daily,
            "before-reset" => BackupKind::BeforeReset,
            "before-restore" => BackupKind::BeforeRestore,
            "before-delete" => BackupKind::BeforeDelete,
            "manual" => BackupKind::Manual,
            r if r.starts_with("before-upgrade-") => BackupKind::BeforeUpgrade,
            _ => return None,
        })
    }
}

/// How long the copies of a kind are kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    /// The newest `n`.
    Last(usize),
    /// Those of the newest `n` releases (`before-upgrade-<version>`).
    Releases(usize),
    /// Those made within the last `d` days.
    Days(i64),
    /// Until the user deletes it.
    UntilDeleted,
}

/// The retention rule for one kind of copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackupPolicy {
    pub kind: BackupKind,
    pub keep: Keep,
}

/// The retention rule of every kind (`before-delete` is kept as long as the trash that holds its
/// database).
pub const POLICY: [BackupPolicy; 6] = [
    BackupPolicy {
        kind: BackupKind::Daily,
        keep: Keep::Last(7),
    },
    BackupPolicy {
        kind: BackupKind::BeforeUpgrade,
        keep: Keep::Releases(2),
    },
    BackupPolicy {
        kind: BackupKind::BeforeReset,
        keep: Keep::Days(30),
    },
    BackupPolicy {
        kind: BackupKind::BeforeRestore,
        keep: Keep::Days(30),
    },
    BackupPolicy {
        kind: BackupKind::BeforeDelete,
        keep: Keep::Days(TRASH_DAYS),
    },
    BackupPolicy {
        kind: BackupKind::Manual,
        keep: Keep::UntilDeleted,
    },
];

/// The retention rule of a kind.
pub fn policy_of(kind: BackupKind) -> Keep {
    match POLICY.iter().find(|p| p.kind == kind) {
        Some(p) => p.keep,
        // Every kind has its row (the test `every_kind_has_a_rule`).
        None => Keep::UntilDeleted,
    }
}

/// `before-upgrade` copies of releases up to this one were made before the rule: they are kept
/// until the user deletes them.
pub const UPGRADE_COPIES_MANAGED_AFTER: (u64, u64, u64) = (0, 21, 0);

/// The file that records when the retention rule came to a data directory (`backups/.rule-since`):
/// copies of the kinds kept for a number of days that were made before then are kept until the user
/// deletes them.
const RULE_SINCE_FILE: &str = ".rule-since";
const RULE_SINCE_FORMAT: &str = "%Y-%m-%dT%H:%M:%S";

/// When the retention rule came to the data directory of `layout`: read from its file, which is
/// written with `now` the first time.
pub fn rule_since(layout: &Layout, now: NaiveDateTime) -> std::io::Result<NaiveDateTime> {
    let file = layout.backups_root().join(RULE_SINCE_FILE);
    match std::fs::read_to_string(&file) {
        Ok(text) => NaiveDateTime::parse_from_str(text.trim(), RULE_SINCE_FORMAT)
            .map_err(|e| std::io::Error::other(format!("{RULE_SINCE_FILE}: {e}"))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir_all(layout.backups_root())?;
            std::fs::write(&file, now.format(RULE_SINCE_FORMAT).to_string())?;
            Ok(now)
        }
        Err(e) => Err(e),
    }
}

/// The release of a reason `before-upgrade-<version>`: its leading `major.minor.patch`.
fn release_of(reason: &str) -> Option<(u64, u64, u64)> {
    let v = reason.strip_prefix("before-upgrade-")?;
    let mut parts = v.split(['.', '-']);
    // saturate: a reason without a release is not a managed copy: kept
    let mut num = || parts.next().and_then(|p| p.parse::<u64>().ok());
    Some((num()?, num()?, num()?))
}

/// A backup file of a database.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    /// File name inside `backups/<id>/` (what `infobase.restore` takes).
    pub file: String,
    /// Local time of the copy, `YYYY-MM-DDTHH:MM:SS`.
    pub created_at: String,
    /// `before-reset`, `daily`, `manual`, …
    pub reason: String,
    pub size_bytes: u64,
}

/// Parses `YYYY-MM-DD_HH-MM-SS_<reason>[-N].db`; `None` for any other name. Rejects path
/// separators and `..`, so a name from a client can be joined to the backups directory.
pub fn parse_name(file: &str) -> Option<(NaiveDateTime, String)> {
    if file.contains(['/', '\\']) || file.contains("..") {
        return None;
    }
    let stem = file.strip_suffix(".db")?;
    if stem.len() < STAMP_LEN + 2 || !stem.is_char_boundary(STAMP_LEN) {
        return None;
    }
    let (stamp, rest) = stem.split_at(STAMP_LEN);
    let time = NaiveDateTime::parse_from_str(stamp, STAMP).ok()?;
    let reason = rest.strip_prefix('_')?;
    let valid = !reason.is_empty()
        && reason
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'.'));
    valid.then(|| (time, reason.to_string()))
}

/// The connection of a copy (the profile `Copy`): its own read-only connection to the database
/// file, never a connection of the pool. `VACUUM INTO` reads one snapshot of the WAL, so it neither
/// waits for writers nor blocks them.
pub struct CopyConn(Connection);

impl CopyConn {
    /// Opens a database file for copying.
    pub fn open(path: &Path) -> std::io::Result<CopyConn> {
        if !path.is_file() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!(
                    "файл бази {} не знайдено",
                    // saturate: a path without a file name is named empty in the message
                    path.file_name().unwrap_or_default().to_string_lossy()
                ),
            ));
        }
        let conn = store::profile::open(path, store::profile::Profile::Copy)
            .map_err(std::io::Error::other)?;
        Ok(CopyConn(conn))
    }

    /// The database file.
    fn path(&self) -> Option<PathBuf> {
        self.0.path().filter(|p| !p.is_empty()).map(PathBuf::from)
    }
}

/// The size of a database file and its WAL, in bytes.
pub fn base_size(path: &Path) -> u64 {
    let mut wal = path.as_os_str().to_owned();
    wal.push("-wal");
    [path.to_path_buf(), PathBuf::from(wal)]
        .iter()
        // saturate: a missing WAL (or file) counts as zero
        .filter_map(|p| std::fs::metadata(p).ok())
        .map(|m| m.len())
        .sum()
}

/// The refusals and the failures of copies of this process (`/health` → `backups`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyFailure {
    pub base: String,
    pub reason: String,
    pub at: String,
}

/// What this process knows about the copies of each data directory (keyed by its `backups/`): the
/// last rejected or failed copy, and why the rule for the kinds kept by days is not applied.
#[derive(Default)]
struct Told {
    failure: Option<CopyFailure>,
    rule_problem: Option<String>,
}

fn told<T>(layout: &Layout, f: impl FnOnce(&mut Told) -> T) -> T {
    static TOLD: Mutex<std::collections::BTreeMap<PathBuf, Told>> =
        Mutex::new(std::collections::BTreeMap::new());
    // Whole statements under the lock: a poisoned map is whole.
    let mut map = TOLD.lock().unwrap_or_else(|p| p.into_inner());
    f(map.entry(layout.backups_root()).or_default())
}

fn note_failure(layout: &Layout, id: &str, reason: &str) {
    let failure = CopyFailure {
        base: id.to_string(),
        reason: reason.to_string(),
        at: crate::clock::local_now()
            .naive_local()
            .format("%Y-%m-%dT%H:%M:%S")
            .to_string(),
    };
    told(layout, |t| t.failure = Some(failure));
}

fn set_rule_problem(layout: &Layout, problem: Option<String>) {
    told(layout, |t| t.rule_problem = problem);
}

/// Why the retention rule for the kinds kept by days is not applied at present in the data
/// directory of `layout` (a `backups/.rule-since` file that cannot be read); `None` if it is
/// applied (`/health` → `service.backups.ruleProblem`).
pub fn rule_problem(layout: &Layout) -> Option<String> {
    told(layout, |t| t.rule_problem.clone())
}

/// The last copy of the data directory of `layout` this process refused (no room) or failed.
pub fn last_copy_failure(layout: &Layout) -> Option<CopyFailure> {
    told(layout, |t| t.failure.clone())
}

/// Backs up database `id` from its file `path` (on its own [`CopyConn`]) and returns the file name.
/// Copies of the same kind that the rule no longer keeps are removed afterwards.
pub fn create(path: &Path, layout: &Layout, id: &str, reason: &Reason) -> std::io::Result<String> {
    create_at(
        path,
        layout,
        id,
        reason,
        crate::clock::local_now().naive_local(),
    )
}

/// [`create`] with the time of the copy given (the clock of the daily copies).
pub fn create_at(
    path: &Path,
    layout: &Layout,
    id: &str,
    reason: &Reason,
    now: NaiveDateTime,
) -> std::io::Result<String> {
    let conn = CopyConn::open(path)?;
    copy_on(&conn, layout, id, reason, now)
}

/// [`create_at`] on a copy connection the caller opened.
pub fn copy_on(
    conn: &CopyConn,
    layout: &Layout,
    id: &str,
    reason: &Reason,
    now: NaiveDateTime,
) -> std::io::Result<String> {
    let made = copy_checked(conn, layout, id, reason, now);
    match &made {
        Ok(name) => {
            tracing::info!(base = id, file = %name, "резервну копію створено");
            if let Err(e) = prune(layout, id, now, Some(reason.kind())) {
                tracing::warn!(base = id, "старі резервні копії не прибрано: {e}");
            }
        }
        Err(e) => {
            tracing::warn!(base = id, "резервну копію не створено: {e}");
            note_failure(layout, id, &e.to_string());
        }
    }
    made
}

fn copy_checked(
    conn: &CopyConn,
    layout: &Layout,
    id: &str,
    reason: &Reason,
    now: NaiveDateTime,
) -> std::io::Result<String> {
    let dir = layout.backups_dir(id);
    // saturate: a copy connection in memory has no file: no room to check
    let size = conn.path().map_or(0, |p| base_size(&p));
    // Remove the leftovers of interrupted copies (the process stopped mid-copy), so that they hold
    // no space.
    remove_stale_partials(&dir);
    crate::jobs::check_space(&dir, size).map_err(std::io::Error::other)?;
    std::fs::create_dir_all(&dir)?;
    let base = format!("{}_{}", now.format(STAMP), reason.suffix());
    // The copy is written under a name that belongs to this writer alone and then published under
    // the first free name without replacing anything. So two writers in the same second (a reset
    // alongside the daily copy) never write into one file, and neither replaces the other's copy. A
    // temporary name is not a backup name ([`parse_name`]), so it is never listed.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = dir.join(format!(".{base}.{}-{n}.partial", std::process::id()));
    crate::paths::discard_file(&tmp);
    let written = store::copy_into(&conn.0, &tmp)
        .map_err(std::io::Error::other)
        .and_then(|()| sync_file(&tmp));
    if let Err(e) = written {
        crate::paths::discard_file(&tmp);
        return Err(e);
    }
    let published = publish(&tmp, &dir, &base);
    crate::paths::discard_file(&tmp);
    let name = published?;
    sync_dir(&dir)?;
    Ok(name)
}

/// A temporary copy file this old is left over from an interrupted copy (the process stopped while
/// writing it): no copy takes an hour.
pub const PARTIAL_STALE: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// Removes the temporary files of copies (`.<name>.<pid>-<n>.partial`) older than
/// [`PARTIAL_STALE`] in `dir`; returns how many.
pub fn remove_stale_partials(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0;
    for e in entries.filter_map(Result::ok) {
        let name = e.file_name();
        let name = name.to_string_lossy();
        if !(name.starts_with('.') && name.ends_with(".partial")) {
            continue;
        }
        let stale = e
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|age| age >= PARTIAL_STALE));
        if stale {
            crate::paths::discard_file(&e.path());
            removed += 1;
        }
    }
    if removed > 0 {
        tracing::info!(removed, "прибрано незавершені резервні копії");
    }
    removed
}

/// `fsync` of a file written.
fn sync_file(path: &Path) -> std::io::Result<()> {
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)?
        .sync_all()
}

/// `fsync`s a directory, so that the name of a new file in it reaches the disk. Where a directory
/// cannot be opened as a file (Windows), the system keeps its entries with the file.
fn sync_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        std::fs::File::open(dir)?.sync_all()
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        Ok(())
    }
}

/// Gives the finished copy `tmp` the first free name in `dir` (`<base>.db`, `<base>-2.db`, …)
/// without replacing a file: a hard link fails if the name exists (on Unix and Windows alike). On a
/// file system without hard links, renames it to a name found free.
fn publish(tmp: &Path, dir: &Path, base: &str) -> std::io::Result<String> {
    let mut name = format!("{base}.db");
    let mut n = 2;
    loop {
        let target = dir.join(&name);
        match std::fs::hard_link(tmp, &target) {
            Ok(()) => return Ok(name),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) if !target.exists() => {
                std::fs::rename(tmp, &target)?;
                return Ok(name);
            }
            // saturate: a name taken by another writer meanwhile: the next name is tried
            Err(_) => {}
        }
        if n > 10_000 {
            return Err(std::io::Error::other(format!(
                "немає вільного імені для резервної копії {base}"
            )));
        }
        name = format!("{base}-{n}.db");
        n += 1;
    }
}

/// The backups of a database, newest first.
pub fn list(layout: &Layout, id: &str) -> std::io::Result<Vec<BackupInfo>> {
    let dir = layout.backups_dir(id);
    let entries = match std::fs::read_dir(&dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut out: Vec<(NaiveDateTime, BackupInfo)> = Vec::new();
    // saturate: an entry the system cannot read is left out of the list
    for e in entries.filter_map(|e| e.ok()) {
        let Some(file) = e.file_name().to_str().map(str::to_string) else {
            continue;
        };
        let Some((time, reason)) = parse_name(&file) else {
            continue;
        };
        // saturate: a file whose size cannot be read is listed with 0 bytes
        let size = e.metadata().map(|m| m.len()).unwrap_or(0);
        out.push((
            time,
            BackupInfo {
                created_at: time.format("%Y-%m-%dT%H:%M:%S").to_string(),
                reason: strip_counter(&reason),
                file,
                size_bytes: size,
            },
        ));
    }
    out.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.file.cmp(&a.1.file)));
    Ok(out.into_iter().map(|(_, b)| b).collect())
}

/// `before-reset-2` → `before-reset` (the counter of copies made within one second).
fn strip_counter(reason: &str) -> String {
    const FIXED: [&str; 5] = [
        "before-reset",
        "before-restore",
        "before-delete",
        "daily",
        "manual",
    ];
    match reason.rsplit_once('-') {
        Some((head, n))
            if !n.is_empty()
                && n.bytes().all(|b| b.is_ascii_digit())
                && (FIXED.contains(&head) || head.starts_with("before-upgrade-")) =>
        {
            head.to_string()
        }
        _ => reason.to_string(),
    }
}

/// The path of the backup of database `id` that a client names; `None` if it is not a backup name
/// or the file does not exist.
pub fn path_of(layout: &Layout, id: &str, file: &str) -> Option<PathBuf> {
    parse_name(file)?;
    let path = layout.backups_dir(id).join(file);
    path.is_file().then_some(path)
}

/// The time of the newest daily copy of database `id` (`None` if there is none).
pub fn newest_daily(layout: &Layout, id: &str) -> Option<NaiveDateTime> {
    list(layout, id)
        .ok()?
        .into_iter()
        .filter(|b| b.reason == "daily")
        // saturate: a copy whose time cannot be read is not the newest
        .filter_map(|b| NaiveDateTime::parse_from_str(&b.created_at, "%Y-%m-%dT%H:%M:%S").ok())
        .max()
}

/// The newest daily copy of database `id`: its time and its file.
pub fn newest_daily_copy(layout: &Layout, id: &str) -> Option<(NaiveDateTime, String)> {
    list(layout, id)
        .ok()?
        .into_iter()
        .filter(|b| b.reason == "daily")
        .filter_map(|b| {
            NaiveDateTime::parse_from_str(&b.created_at, "%Y-%m-%dT%H:%M:%S")
                // saturate: a copy whose time cannot be read is not the newest
                .ok()
                .map(|t| (t, b.file))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
}

/// Whether database `id` already has a daily copy made on `day`.
pub fn has_daily(layout: &Layout, id: &str, day: NaiveDate) -> bool {
    newest_daily(layout, id).is_some_and(|t| t.date() >= day)
}

/// The copies of database `id` that the rule no longer keeps at `now` (only of kind `only`, if
/// given), newest first.
pub fn past_the_rule(
    layout: &Layout,
    id: &str,
    now: NaiveDateTime,
    only: Option<BackupKind>,
) -> std::io::Result<Vec<BackupInfo>> {
    let all = list(layout, id)?;
    // If the file cannot be read, every copy of the kinds kept by days stays (none is removed until
    // the file is fixed) and the other rules still apply; the problem is reported (log, `/health`).
    let since = match rule_since(layout, now) {
        Ok(since) => {
            set_rule_problem(layout, None);
            Some(since)
        }
        Err(e) => {
            let problem = format!(
                "Файл {} не прочитано ({e}): копії before-reset, before-restore і before-delete не прибираються, доки його не виправлено (вміст — час «РРРР-ММ-ДДTГГ:ХХ:СС») або не видалено",
                layout.backups_root().join(RULE_SINCE_FILE).display()
            );
            tracing::error!("{problem}");
            set_rule_problem(layout, Some(problem));
            None
        }
    };
    let mut out = Vec::new();
    for policy in POLICY {
        if only.is_some_and(|k| k != policy.kind) {
            continue;
        }
        let of_kind: Vec<&BackupInfo> = all
            .iter()
            .filter(|b| BackupKind::of(&b.reason) == Some(policy.kind))
            .collect();
        match policy.keep {
            Keep::UntilDeleted => {}
            Keep::Last(n) => out.extend(of_kind.into_iter().skip(n).cloned()),
            // Only copies made since the rule took effect: older ones are left for the user to
            // delete.
            Keep::Days(d) => out.extend(
                of_kind
                    .into_iter()
                    .filter(|b| {
                        NaiveDateTime::parse_from_str(&b.created_at, "%Y-%m-%dT%H:%M:%S").is_ok_and(
                            |t| since.is_some_and(|s| t >= s) && (now - t).num_days() >= d,
                        )
                    })
                    .cloned(),
            ),
            Keep::Releases(n) => {
                // Only the release copies that the rule manages; those of the newest `n` releases
                // stay.
                let managed: Vec<(&BackupInfo, (u64, u64, u64))> = of_kind
                    .into_iter()
                    .filter_map(|b| release_of(&b.reason).map(|r| (b, r)))
                    .filter(|(_, r)| *r > UPGRADE_COPIES_MANAGED_AFTER)
                    .collect();
                let mut releases: Vec<(u64, u64, u64)> = managed.iter().map(|(_, r)| *r).collect();
                releases.sort_unstable();
                releases.dedup();
                let kept: Vec<(u64, u64, u64)> = releases.into_iter().rev().take(n).collect();
                out.extend(
                    managed
                        .into_iter()
                        .filter(|(_, r)| !kept.contains(r))
                        .map(|(b, _)| b.clone()),
                );
            }
        }
    }
    Ok(out)
}

/// Removes the copies of database `id` past the rule at `now` (only of kind `only`, if given);
/// returns their names.
pub fn prune(
    layout: &Layout,
    id: &str,
    now: NaiveDateTime,
    only: Option<BackupKind>,
) -> std::io::Result<Vec<String>> {
    remove_stale_partials(&layout.backups_dir(id));
    let mut removed = Vec::new();
    for old in past_the_rule(layout, id, now, only)? {
        std::fs::remove_file(layout.backups_dir(id).join(&old.file))?;
        removed.push(old.file);
    }
    if !removed.is_empty() {
        tracing::info!(
            base = id,
            removed = removed.len(),
            "старі резервні копії прибрано за правилом зберігання"
        );
    }
    Ok(removed)
}

/// What `/health` tells of the copies of a data directory: how many of each kind and their
/// size, bytes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopiesHeld {
    pub files: usize,
    pub bytes: u64,
    /// The part of `bytes` kept until a user deletes it (`manual`, and `before-upgrade` of releases
    /// older than the rule).
    pub until_deleted_bytes: u64,
}

/// The [`CopiesHeld`] totals over all directories of `backups/`.
pub fn held(layout: &Layout) -> CopiesHeld {
    let mut out = CopiesHeld::default();
    let since = std::fs::read_to_string(layout.backups_root().join(RULE_SINCE_FILE))
        // saturate: no file yet (nothing pruned): every copy is left to the user until the rule
        // takes effect
        .ok()
        // saturate: a time that cannot be read counts as none: every such copy is left to the user
        .and_then(|t| NaiveDateTime::parse_from_str(t.trim(), RULE_SINCE_FORMAT).ok());
    for id in backup_dirs(layout) {
        // saturate: a directory that cannot be read holds nothing countable for /health
        for b in list(layout, &id).unwrap_or_default() {
            out.files += 1;
            out.bytes += b.size_bytes;
            let until_deleted = match BackupKind::of(&b.reason) {
                Some(BackupKind::Manual) | None => true,
                Some(BackupKind::BeforeUpgrade) => {
                    release_of(&b.reason).is_none_or(|r| r <= UPGRADE_COPIES_MANAGED_AFTER)
                }
                Some(
                    BackupKind::BeforeReset | BackupKind::BeforeRestore | BackupKind::BeforeDelete,
                ) => {
                    let made = NaiveDateTime::parse_from_str(&b.created_at, "%Y-%m-%dT%H:%M:%S");
                    since.is_none_or(|s| made.is_ok_and(|t| t < s))
                }
                Some(BackupKind::Daily) => false,
            };
            if until_deleted {
                out.until_deleted_bytes += b.size_bytes;
            }
        }
    }
    out
}

/// The directories of `backups/` (one per database, plus `_catalog`; a deleted database keeps its
/// copies).
pub fn backup_dirs(layout: &Layout) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(layout.backups_root()) else {
        return Vec::new();
    };
    let mut out: Vec<String> = entries
        // saturate: an entry the system cannot read is not a directory of copies
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .collect();
    out.sort();
    out
}

/// Moves the directory of database `id` into the trash; returns the trash path relative to the data
/// directory (`trash/<id>-<time>`).
pub fn move_to_trash(layout: &Layout, id: &str) -> std::io::Result<String> {
    std::fs::create_dir_all(layout.trash_dir())?;
    let stamp = crate::clock::local_now()
        .naive_local()
        .format(STAMP)
        .to_string();
    let mut name = format!("{id}-{stamp}");
    let mut n = 2;
    while layout.trash_dir().join(&name).exists() {
        name = format!("{id}-{stamp}-{n}");
        n += 1;
    }
    std::fs::rename(layout.base_dir(id), layout.trash_dir().join(&name))?;
    Ok(format!("trash/{name}"))
}

/// Removes the trash entries older than [`TRASH_DAYS`] days (by the time in their names).
/// Returns the names removed.
pub fn purge_trash(layout: &Layout, now: NaiveDateTime) -> std::io::Result<Vec<String>> {
    let mut removed = Vec::new();
    let Ok(entries) = std::fs::read_dir(layout.trash_dir()) else {
        return Ok(removed);
    };
    // saturate: an entry the system cannot read is not counted as part of the trash
    for e in entries.filter_map(|e| e.ok()) {
        let Some(name) = e.file_name().to_str().map(str::to_string) else {
            continue;
        };
        let Some(time) = trash_time(&name) else {
            continue;
        };
        if (now - time).num_days() >= TRASH_DAYS {
            remove_path(&e.path())?;
            removed.push(name);
        }
    }
    Ok(removed)
}

/// The time in a trash entry name `<id>-YYYY-MM-DD_HH-MM-SS[-N]`.
fn trash_time(name: &str) -> Option<NaiveDateTime> {
    // saturate: a name without a counter is the name itself
    let candidates = [name, name.rsplit_once('-').map_or("", |(h, _)| h)];
    candidates.iter().find_map(|n| {
        let start = n.len().checked_sub(STAMP_LEN)?;
        // saturate: a name without a time is not an entry of the trash
        NaiveDateTime::parse_from_str(n.get(start..)?, STAMP).ok()
    })
}

fn remove_path(path: &Path) -> std::io::Result<()> {
    if path.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> (tempfile::TempDir, Layout) {
        let dir = tempfile::tempdir().unwrap();
        let l = Layout::new(dir.path());
        l.create().unwrap();
        (dir, l)
    }

    fn t(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").unwrap()
    }

    #[test]
    fn names_parse_and_reject_paths() {
        let (time, reason) = parse_name("2026-10-30_14-05-12_before-reset.db").unwrap();
        assert_eq!(time, t("2026-10-30 14:05:12"));
        assert_eq!(reason, "before-reset");
        assert_eq!(
            parse_name("2026-10-30_09-00-00_before-upgrade-0.2.0.db")
                .unwrap()
                .1,
            "before-upgrade-0.2.0"
        );
        for bad in [
            "../2026-10-30_14-05-12_x.db",
            "a/2026-10-30_14-05-12_x.db",
            "2026-10-30_14-05-12_.db",
            "2026-10-30_14-05-12_X.db",
            "2026-13-30_14-05-12_x.db",
            "2026-10-30_14-05-12_x.sqlite",
            "oblik.db",
        ] {
            assert!(parse_name(bad).is_none(), "{bad}");
        }
    }

    fn live(l: &Layout) -> PathBuf {
        let path = l.root().join("live.db");
        let conn = store::open(&path).unwrap();
        conn.execute_batch("CREATE TABLE IF NOT EXISTS a(x); INSERT INTO a VALUES (1);")
            .unwrap();
        path
    }

    fn reasons(l: &Layout) -> Vec<String> {
        list(l, "b-0001")
            .unwrap()
            .into_iter()
            .map(|b| format!("{} {}", b.created_at, b.reason))
            .collect()
    }

    #[test]
    fn backups_are_listed_newest_first_and_daily_ones_kept_seven() {
        let (_d, l) = layout();
        let base = live(&l);
        let first = create_at(
            &base,
            &l,
            "b-0001",
            &Reason::BeforeReset,
            t("2026-10-30 14:05:12"),
        )
        .unwrap();
        assert_eq!(first, "2026-10-30_14-05-12_before-reset.db");
        // Two copies in the same second get a counter.
        let second = create_at(
            &base,
            &l,
            "b-0001",
            &Reason::BeforeReset,
            t("2026-10-30 14:05:12"),
        )
        .unwrap();
        assert_eq!(second, "2026-10-30_14-05-12_before-reset-2.db");
        for day in 1..=9 {
            create_at(
                &base,
                &l,
                "b-0001",
                &Reason::Daily,
                t(&format!("2026-10-{day:02} 09:00:00")),
            )
            .unwrap();
        }
        let all = list(&l, "b-0001").unwrap();
        assert_eq!(
            all.len(),
            2 + 7,
            "a daily copy past the seventh goes with the next"
        );
        assert_eq!(all[0].reason, "before-reset");
        assert_eq!(all[0].created_at, "2026-10-30T14:05:12");
        assert!(all[0].size_bytes > 0);
        assert_eq!(all.last().unwrap().created_at, "2026-10-03T09:00:00");
        assert!(has_daily(
            &l,
            "b-0001",
            NaiveDate::from_ymd_opt(2026, 10, 9).unwrap()
        ));
        assert!(!has_daily(
            &l,
            "b-0001",
            NaiveDate::from_ymd_opt(2026, 10, 10).unwrap()
        ));
        assert!(path_of(&l, "b-0001", &first).is_some());
        assert!(path_of(&l, "b-0001", "2026-01-01_00-00-00_manual.db").is_none());
        assert!(path_of(&l, "b-0001", "../../bases.json").is_none());
        assert_eq!(list(&l, "missing").unwrap(), Vec::new());
        // The copy is a complete database, with no separate WAL.
        let copy = l.backups_dir("b-0001").join(&first);
        let c = rusqlite::Connection::open(&copy).unwrap();
        let ok: String = c
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ok, "ok");
    }

    /// The retention rule: after five releases, two `before-upgrade` copies stay; copies of
    /// releases older than the rule stay until a user deletes them; `before-reset` /
    /// `before-restore` copies stay 30 days; `manual` ones stay always.
    #[test]
    fn the_rule_keeps_two_releases_thirty_days_and_every_manual_copy() {
        let (_d, l) = layout();
        let base = live(&l);
        let at = |s: &str| t(s);
        create_at(
            &base,
            &l,
            "b-0001",
            &Reason::Manual,
            at("2025-01-01 10:00:00"),
        )
        .unwrap();
        // A copy of a release older than the rule (only a user removes it).
        create_at(
            &base,
            &l,
            "b-0001",
            &Reason::BeforeUpgrade("0.21.0".into()),
            at("2026-11-01 10:00:00"),
        )
        .unwrap();
        for (n, v) in ["0.22.0", "0.23.0", "0.24.0", "0.25.0", "0.26.0"]
            .iter()
            .enumerate()
        {
            create_at(
                &base,
                &l,
                "b-0001",
                &Reason::BeforeUpgrade((*v).into()),
                at(&format!("2026-12-{:02} 10:00:00", n + 1)),
            )
            .unwrap();
        }
        create_at(
            &base,
            &l,
            "b-0001",
            &Reason::BeforeReset,
            at("2026-11-01 10:00:00"),
        )
        .unwrap();
        create_at(
            &base,
            &l,
            "b-0001",
            &Reason::BeforeRestore,
            at("2026-12-04 10:00:00"),
        )
        .unwrap();
        prune(&l, "b-0001", at("2026-12-05 10:00:00"), None).unwrap();
        assert_eq!(
            reasons(&l),
            [
                "2026-12-05T10:00:00 before-upgrade-0.26.0",
                "2026-12-04T10:00:00 before-upgrade-0.25.0",
                "2026-12-04T10:00:00 before-restore",
                "2026-11-01T10:00:00 before-upgrade-0.21.0",
                "2025-01-01T10:00:00 manual",
            ]
        );
        // Nothing past the rule is left: a second pass removes nothing.
        assert!(
            prune(&l, "b-0001", at("2026-12-05 10:00:00"), None)
                .unwrap()
                .is_empty()
        );
        assert_eq!(policy_of(BackupKind::Manual), Keep::UntilDeleted);
    }

    /// `before-reset`, `before-restore` and `before-delete` copies made before the rule reached the
    /// data directory are kept until a user deletes them (the copies of the stand); those made
    /// later are kept 30 days.
    #[test]
    fn copies_made_before_the_rule_are_kept_like_manual_ones() {
        let (_d, l) = layout();
        let base = live(&l);
        std::fs::create_dir_all(l.backups_root()).unwrap();
        std::fs::write(
            l.backups_root().join(RULE_SINCE_FILE),
            "2026-11-01T00:00:00",
        )
        .unwrap();
        for (reason, at) in [
            (Reason::BeforeReset, "2026-09-01 10:00:00"),
            (Reason::BeforeRestore, "2026-09-02 10:00:00"),
            (Reason::BeforeDelete, "2026-09-03 10:00:00"),
            (Reason::BeforeReset, "2026-11-02 10:00:00"),
        ] {
            create_at(&base, &l, "b-0001", &reason, t(at)).unwrap();
        }
        prune(&l, "b-0001", t("2027-01-15 10:00:00"), None).unwrap();
        assert_eq!(
            reasons(&l),
            [
                "2026-09-03T10:00:00 before-delete",
                "2026-09-02T10:00:00 before-restore",
                "2026-09-01T10:00:00 before-reset",
            ],
            "the copy made after the rule went after its 30 days"
        );
        let held = held(&l);
        assert_eq!(held.files, 3);
        assert_eq!(held.until_deleted_bytes, held.bytes);
        // A data directory without the file: the first look writes it.
        let (_d2, fresh) = layout();
        let now = t("2026-12-10 09:00:00");
        assert_eq!(rule_since(&fresh, now).unwrap(), now);
        assert_eq!(rule_since(&fresh, t("2027-01-01 00:00:00")).unwrap(), now);
    }

    /// A file `backups/.rule-since` damaged by hand: no copy of the kinds kept by days is removed
    /// until the file is fixed, the other rules still apply, and the problem is reported.
    #[test]
    fn a_spoilt_rule_file_keeps_the_copies_and_says_so() {
        let (_d, l) = layout();
        let base = live(&l);
        std::fs::create_dir_all(l.backups_root()).unwrap();
        std::fs::write(l.backups_root().join(RULE_SINCE_FILE), "вчора").unwrap();
        create_at(
            &base,
            &l,
            "b-0003",
            &Reason::BeforeReset,
            t("2026-09-01 10:00:00"),
        )
        .unwrap();
        for day in 1..=9 {
            create_at(
                &base,
                &l,
                "b-0003",
                &Reason::Daily,
                t(&format!("2026-10-{day:02} 09:00:00")),
            )
            .unwrap();
        }
        prune(&l, "b-0003", t("2027-01-15 10:00:00"), None).unwrap();
        let kept = list(&l, "b-0003").unwrap();
        assert_eq!(
            kept.iter().filter(|b| b.reason == "before-reset").count(),
            1
        );
        assert_eq!(
            kept.iter().filter(|b| b.reason == "daily").count(),
            7,
            "the other rules act"
        );
        let told = rule_problem(&l).expect("told");
        assert!(told.contains(".rule-since"), "{told}");
        // Put right: the rule acts again.
        std::fs::write(
            l.backups_root().join(RULE_SINCE_FILE),
            "2026-08-01T00:00:00",
        )
        .unwrap();
        prune(&l, "b-0003", t("2027-01-15 10:00:00"), None).unwrap();
        assert!(
            list(&l, "b-0003")
                .unwrap()
                .iter()
                .all(|b| b.reason == "daily")
        );
        assert_eq!(rule_problem(&l), None);
    }

    #[test]
    fn every_kind_has_a_rule() {
        for kind in [
            BackupKind::Daily,
            BackupKind::BeforeUpgrade,
            BackupKind::BeforeReset,
            BackupKind::BeforeRestore,
            BackupKind::BeforeDelete,
            BackupKind::Manual,
        ] {
            assert_eq!(
                POLICY.iter().filter(|p| p.kind == kind).count(),
                1,
                "{kind:?}"
            );
        }
        assert_eq!(release_of("before-upgrade-0.22.1"), Some((0, 22, 1)));
        assert_eq!(release_of("before-upgrade-0.22.1-rc1"), Some((0, 22, 1)));
        assert_eq!(BackupKind::of("future-kind"), None);
    }

    /// A failed copy (the source is not a database): nothing is published, the older copies stay,
    /// no temporary file is left and the failure is reported; an old `.partial` of an interrupted
    /// copy is removed before the next copy.
    #[test]
    fn a_failed_copy_publishes_nothing_and_keeps_the_older_ones() {
        let (_d, l) = layout();
        let base = live(&l);
        create_at(
            &base,
            &l,
            "b-0002",
            &Reason::Daily,
            t("2026-12-09 09:00:00"),
        )
        .unwrap();
        let broken = l.root().join("broken.db");
        std::fs::write(&broken, b"not a database at all, just bytes of a file").unwrap();
        let failed = create_at(
            &broken,
            &l,
            "b-0002",
            &Reason::Daily,
            t("2026-12-10 09:00:00"),
        );
        assert!(failed.is_err());
        let listed: Vec<String> = list(&l, "b-0002")
            .unwrap()
            .into_iter()
            .map(|b| b.created_at)
            .collect();
        assert_eq!(listed, ["2026-12-09T09:00:00"], "the older copy stays");
        let dir = l.backups_dir("b-0002");
        let partials = || {
            std::fs::read_dir(&dir)
                .unwrap()
                .filter(|e| {
                    e.as_ref()
                        .unwrap()
                        .file_name()
                        .to_string_lossy()
                        .ends_with(".partial")
                })
                .count()
        };
        assert_eq!(partials(), 0, "no temporary file left");
        assert_eq!(
            last_copy_failure(&l).map(|f| f.base).as_deref(),
            Some("b-0002")
        );
        // The temporary file of a copy interrupted an hour ago is removed by the next copy.
        let old = dir.join(".2026-12-09_09-00-00_daily.4242-0.partial");
        std::fs::write(&old, b"half").unwrap();
        let hour_ago =
            std::time::SystemTime::now() - PARTIAL_STALE - std::time::Duration::from_secs(1);
        std::fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(hour_ago)
            .unwrap();
        let fresh = dir.join(".2026-12-10_09-00-00_daily.4243-0.partial");
        std::fs::write(&fresh, b"under way").unwrap();
        create_at(
            &base,
            &l,
            "b-0002",
            &Reason::Manual,
            t("2026-12-10 10:00:00"),
        )
        .unwrap();
        assert!(!old.exists(), "the stale one is gone");
        assert!(fresh.exists(), "a copy under way is not touched");
    }

    /// Not enough disk space: the copy is not started, the reason says so (and `/health` reports
    /// it), and nothing is left behind.
    #[test]
    fn a_copy_without_room_is_refused_with_the_reason() {
        let (_d, l) = layout();
        let base = live(&l);
        crate::jobs::FREE_IN_TESTS.with(|f| f.set(Some(10 * 1024 * 1024)));
        let refused = create_at(
            &base,
            &l,
            "b-0001",
            &Reason::Manual,
            t("2026-12-10 09:00:00"),
        );
        crate::jobs::FREE_IN_TESTS.with(|f| f.set(None));
        let refused = refused.unwrap_err().to_string();
        assert!(refused.starts_with("Бракує місця на диску"), "{refused}");
        assert_eq!(list(&l, "b-0001").unwrap(), Vec::new());
        let dir = l.backups_dir("b-0001");
        let left = std::fs::read_dir(&dir).map_or(0, |d| d.count());
        assert_eq!(left, 0, "no partial file");
        let told = last_copy_failure(&l).unwrap();
        assert_eq!(told.base, "b-0001");
        assert!(told.reason.starts_with("Бракує місця"), "{told:?}");
        // With room it is made.
        create_at(
            &base,
            &l,
            "b-0001",
            &Reason::Manual,
            t("2026-12-10 09:00:01"),
        )
        .unwrap();
    }

    #[test]
    fn upgrade_reason_keeps_its_version() {
        assert_eq!(
            Reason::BeforeUpgrade("0.2.0".into()).suffix(),
            "before-upgrade-0.2.0"
        );
        assert_eq!(
            strip_counter("before-upgrade-0.2.0"),
            "before-upgrade-0.2.0"
        );
        assert_eq!(strip_counter("daily-3"), "daily");
        assert_eq!(strip_counter("manual"), "manual");
    }

    #[test]
    fn trash_keeps_bases_for_thirty_days() {
        let (_d, l) = layout();
        std::fs::create_dir_all(l.base_dir("b-0001")).unwrap();
        std::fs::write(l.base_file("b-0001"), b"x").unwrap();
        let rel = move_to_trash(&l, "b-0001").unwrap();
        assert!(rel.starts_with("trash/b-0001-"));
        assert!(!l.base_dir("b-0001").exists());
        assert!(l.resolve(&rel).join("oblik.db").is_file());
        std::fs::create_dir_all(l.trash_dir().join("old-0002-2026-09-01_10-00-00")).unwrap();
        std::fs::create_dir_all(l.trash_dir().join("new-0003-2026-10-15_10-00-00-2")).unwrap();
        let removed = purge_trash(&l, t("2026-10-30 12:00:00")).unwrap();
        assert_eq!(removed, vec!["old-0002-2026-09-01_10-00-00".to_string()]);
        assert!(
            l.trash_dir()
                .join("new-0003-2026-10-15_10-00-00-2")
                .exists()
        );
        assert!(l.resolve(&rel).exists());
    }
}
