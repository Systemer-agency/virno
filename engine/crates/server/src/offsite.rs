//! The copies of the databases outside this server, as the program shows them.
//!
//! The program makes copies on its own disk (`crate::backups`); sending them elsewhere is the work
//! of the installation (`deploy/backup/virno-backup.sh`: Cloudflare R2). That script leaves its
//! state in a JSON file, and `OBLIK_OFFSITE_STATUS` names the file. Without the variable the
//! program knows nothing of such copies and says nothing about them. The file never holds a key or
//! an address of the storage.
//!
//! The program administrator sees everything (`infobase.listAll`); the administrator of a database
//! sees the state and the newest copy of that database (`infobase.backup.list`).

use std::collections::BTreeMap;
use std::path::Path;

use chrono::{DateTime, Duration, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The state counts as late after this many missed runs.
const MISSED_RUNS: i32 = 6;
/// A run that has not finished within this time was cut off.
const LONGEST_RUN: Duration = Duration::hours(6);
/// The file is a few lines; a larger one is not the state of the copies.
const LARGEST_FILE: u64 = 1024 * 1024;

/// How the copies outside this server are doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OffsiteState {
    /// Not set up: the copies stay on this server only.
    Off,
    /// The last run sent the copies.
    Ok,
    /// A run is going on.
    Running,
    /// No run has succeeded for a long time.
    Late,
    /// The last run failed (`error`).
    Failed,
    /// Set up, but nothing has reported yet, or its report cannot be read.
    Unknown,
}

/// What the script writes.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    state: OffsiteState,
    attempt_at: DateTime<Utc>,
    success_at: Option<DateTime<Utc>>,
    error: Option<String>,
    every_minutes: i32,
    snapshots: Option<u64>,
    bytes: Option<u64>,
    /// The newest copy sent, by the id of the database.
    copies: BTreeMap<String, String>,
}

/// The copies outside this server, for the program administrator.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OffsiteCopies {
    pub state: OffsiteState,
    /// When the copies were last sent (UTC).
    pub success_at: Option<DateTime<Utc>>,
    /// When the last run reported (UTC).
    pub attempt_at: Option<DateTime<Utc>>,
    /// Why the last run failed.
    pub error: Option<String>,
    /// How often the copies are sent, minutes.
    pub every_minutes: Option<i32>,
    /// How many states of the copies the storage keeps.
    pub snapshots: Option<u64>,
    /// What they take in the storage, bytes.
    pub bytes: Option<u64>,
}

/// The copies of one database outside this server, for its administrator.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BaseOffsite {
    pub state: OffsiteState,
    /// When the copies were last sent (UTC).
    pub success_at: Option<DateTime<Utc>>,
    /// The newest copy of the database that is outside this server; `null` if there is none.
    pub file: Option<String>,
}

impl Report {
    /// `None` when there is no report or it cannot be read ([`OffsiteState::Unknown`]).
    fn read(path: &Path) -> Option<Report> {
        let read = || -> std::io::Result<Report> {
            if std::fs::metadata(path)?.len() > LARGEST_FILE {
                return Err(std::io::Error::other("too large"));
            }
            serde_json::from_slice(&std::fs::read(path)?).map_err(std::io::Error::other)
        };
        match read() {
            Ok(report) => Some(report),
            Err(e) => {
                tracing::warn!("the state of the copies outside the server: {e}");
                None
            }
        }
    }

    /// The state at `now`: a report that stopped being renewed is not «OK» for ever.
    fn state_at(&self, now: DateTime<Utc>) -> OffsiteState {
        let silent = Duration::minutes(i64::from(self.every_minutes.max(1) * MISSED_RUNS));
        match self.state {
            OffsiteState::Ok if self.success_at.is_none_or(|at| now - at > silent) => {
                OffsiteState::Late
            }
            OffsiteState::Running if now - self.attempt_at > LONGEST_RUN => OffsiteState::Late,
            state @ (OffsiteState::Off
            | OffsiteState::Ok
            | OffsiteState::Running
            | OffsiteState::Late
            | OffsiteState::Failed
            | OffsiteState::Unknown) => state,
        }
    }
}

/// The state of the copies in the file `path` at `now`.
pub fn copies(path: &Path, now: DateTime<Utc>) -> OffsiteCopies {
    match Report::read(path) {
        Some(r) => OffsiteCopies {
            state: r.state_at(now),
            success_at: r.success_at,
            attempt_at: Some(r.attempt_at),
            error: r.error,
            every_minutes: Some(r.every_minutes),
            snapshots: r.snapshots,
            bytes: r.bytes,
        },
        None => OffsiteCopies {
            state: OffsiteState::Unknown,
            success_at: None,
            attempt_at: None,
            error: None,
            every_minutes: None,
            snapshots: None,
            bytes: None,
        },
    }
}

/// The state of the copies of database `id` in the file `path` at `now`.
pub fn copies_of(path: &Path, id: &str, now: DateTime<Utc>) -> BaseOffsite {
    match Report::read(path) {
        Some(mut r) => BaseOffsite {
            state: r.state_at(now),
            success_at: r.success_at,
            file: r.copies.remove(id),
        },
        None => BaseOffsite {
            state: OffsiteState::Unknown,
            success_at: None,
            file: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> DateTime<Utc> {
        text.parse().unwrap()
    }

    fn report(state: &str, success: &str) -> tempfile::NamedTempFile {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(
            file.path(),
            format!(
                r#"{{"state":"{state}","attemptAt":"2026-11-02T10:00:00Z","successAt":{success},"error":null,"everyMinutes":60,"snapshots":3,"bytes":2048,"copies":{{"tov":"2026-11-02_09-00-00_daily.db"}}}}"#
            ),
        )
        .unwrap();
        file
    }

    #[test]
    fn a_report_that_is_no_longer_renewed_is_late() {
        let f = report("OK", r#""2026-11-02T10:00:00Z""#);
        assert_eq!(
            copies(f.path(), at("2026-11-02T11:30:00Z")).state,
            OffsiteState::Ok
        );
        assert_eq!(
            copies(f.path(), at("2026-11-02T16:30:00Z")).state,
            OffsiteState::Late
        );
        let f = report("RUNNING", "null");
        assert_eq!(
            copies(f.path(), at("2026-11-02T11:00:00Z")).state,
            OffsiteState::Running
        );
        assert_eq!(
            copies(f.path(), at("2026-11-02T17:00:00Z")).state,
            OffsiteState::Late
        );
        // A failure stays a failure.
        let f = report("FAILED", "null");
        assert_eq!(
            copies(f.path(), at("2026-11-05T10:00:00Z")).state,
            OffsiteState::Failed
        );
    }

    #[test]
    fn a_database_sees_its_own_copy_only() {
        let f = report("OK", r#""2026-11-02T10:00:00Z""#);
        let now = at("2026-11-02T10:10:00Z");
        assert_eq!(
            copies_of(f.path(), "tov", now).file.as_deref(),
            Some("2026-11-02_09-00-00_daily.db")
        );
        assert_eq!(copies_of(f.path(), "fop", now).file, None);
    }

    #[test]
    fn no_report_and_a_damaged_one_are_unknown() {
        let now = at("2026-11-02T10:10:00Z");
        let f = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(f.path(), "{\"state\":").unwrap();
        assert_eq!(copies(f.path(), now).state, OffsiteState::Unknown);
        assert_eq!(
            copies(Path::new("/nowhere/status.json"), now).state,
            OffsiteState::Unknown
        );
    }
}
