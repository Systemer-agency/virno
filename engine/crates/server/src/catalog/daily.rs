//! Marks of the daily copies: one row per database per day, shared by every process of the data
//! directory. The copy of a day is made once, by the process that claims it first ([`claim`]); the
//! others find it made or being made. A process that died while copying leaves a mark that goes
//! stale after [`RUNNING_STALE_MINUTES`]; a failed copy is tried again after
//! [`FAILED_RETRY_MINUTES`] (so a full disk is not retried on every call). Times are the machine's
//! local time, as in the names of the copies.

use chrono::{NaiveDate, NaiveDateTime};
use engine::Error;
use engine::codes::CodeEnum;
use rusqlite::{OptionalExtension, params};

use super::Catalog;

/// The key of the catalog's own daily copy (`backups/_catalog/`). No database can have it as an id
/// (`crate::slug::is_valid_id`).
pub const CATALOG_COPY: &str = "_catalog";

/// A copy marked `RUNNING` longer than this was left by a process that ended.
pub const RUNNING_STALE_MINUTES: i64 = 30;

/// A failed copy is tried again this long after the failure.
pub const FAILED_RETRY_MINUTES: i64 = 5;

/// Marks older than this are removed (the copies themselves follow the retention rule of the
/// backups).
pub const KEEP_DAYS: i64 = 60;

const TIME: &str = "%Y-%m-%dT%H:%M:%S";

/// The state of a daily copy mark (`sys_server_daily_backups.status`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum BackupStatus {
    /// A process is making the copy now.
    #[value(code = "RUNNING")]
    Running,
    /// The day's copy has been made.
    #[value(code = "DONE")]
    Done,
    /// The last attempt failed.
    #[value(code = "FAILED")]
    Failed,
}

/// What [`claim`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claim {
    /// This process now makes the day's copy.
    Mine,
    /// The day's copy has been made.
    Done,
    /// Another process is making it now, or the last attempt failed a moment ago.
    Busy,
}

/// Claims the daily copy of `base` for `day` at `now`.
pub fn claim(
    catalog: &Catalog,
    base: &str,
    day: NaiveDate,
    now: NaiveDateTime,
) -> Result<Claim, Error> {
    let day_text = day.to_string();
    let now_text = now.format(TIME).to_string();
    catalog.write(|conn| {
        let mark: Option<(String, String)> = conn
            .query_row(
                "SELECT status, at FROM sys_server_daily_backups WHERE base_id = ?1 AND day = ?2",
                params![base, day_text],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        // A mark whose time cannot be read counts as infinitely old: it never blocks a copy.
        let since = |at: &str| match NaiveDateTime::parse_from_str(at, TIME) {
            Ok(at) => (now - at).num_minutes(),
            Err(_) => i64::MAX,
        };
        let busy = match &mark {
            None => false,
            Some((status, _)) if status == BackupStatus::Done.code() => return Ok(Claim::Done),
            Some((status, at)) if status == BackupStatus::Running.code() => {
                since(at) < RUNNING_STALE_MINUTES
            }
            Some((_, at)) => since(at) < FAILED_RETRY_MINUTES,
        };
        if busy {
            return Ok(Claim::Busy);
        }
        conn.execute(
            "INSERT INTO sys_server_daily_backups(base_id, day, status, at) VALUES (?1, ?2, ?4, ?3)
             ON CONFLICT(base_id, day) DO UPDATE SET status = ?4, at = excluded.at,
                                                    file = NULL, error = NULL",
            params![base, day_text, now_text, BackupStatus::Running.sql()],
        )?;
        conn.execute(
            "DELETE FROM sys_server_daily_backups WHERE day < ?1",
            [(day - chrono::Duration::days(KEEP_DAYS)).to_string()],
        )?;
        Ok(Claim::Mine)
    })
}

/// Marks the copy claimed by [`claim`] as made (`Ok(file)`) or failed (`Err(reason)`).
pub fn finish(
    catalog: &Catalog,
    base: &str,
    day: NaiveDate,
    now: NaiveDateTime,
    made: Result<&str, &str>,
) -> Result<(), Error> {
    let (status, file, error) = match made {
        Ok(file) => (BackupStatus::Done.code(), Some(file), None),
        Err(reason) => (BackupStatus::Failed.code(), None, Some(reason)),
    };
    catalog.write(|conn| {
        conn.execute(
            "UPDATE sys_server_daily_backups SET status = ?3, at = ?4, file = ?5, error = ?6
             WHERE base_id = ?1 AND day = ?2",
            params![
                base,
                day.to_string(),
                status,
                now.format(TIME).to_string(),
                file,
                error
            ],
        )?;
        Ok(())
    })
}

/// Gives up the claim: the copy was not made and nobody should wait for it (the database closed
/// meanwhile; the next call, which opens it, copies it).
pub fn release(catalog: &Catalog, base: &str, day: NaiveDate) -> Result<(), Error> {
    catalog.write(|conn| {
        conn.execute(
            "DELETE FROM sys_server_daily_backups WHERE base_id = ?1 AND day = ?2 AND status = ?3",
            params![base, day.to_string(), BackupStatus::Running.sql()],
        )?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(d: u32, h: u32, m: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2030, 1, d)
            .unwrap()
            .and_hms_opt(h, m, 0)
            .unwrap()
    }

    #[test]
    fn one_claim_a_day_and_the_retries() {
        let dir = tempfile::tempdir().unwrap();
        let catalog = Catalog::open_file(&dir.path().join("catalog.db")).unwrap();
        let day = at(2, 9, 0).date();
        assert_eq!(claim(&catalog, "a", day, at(2, 9, 0)).unwrap(), Claim::Mine);
        // Another process while the first copies.
        let other = Catalog::open_file(&dir.path().join("catalog.db")).unwrap();
        assert_eq!(claim(&other, "a", day, at(2, 9, 1)).unwrap(), Claim::Busy);
        // A failed copy: not retried at once, then retried.
        finish(&catalog, "a", day, at(2, 9, 2), Err("диск заповнено")).unwrap();
        assert_eq!(claim(&other, "a", day, at(2, 9, 3)).unwrap(), Claim::Busy);
        assert_eq!(claim(&other, "a", day, at(2, 9, 8)).unwrap(), Claim::Mine);
        finish(&other, "a", day, at(2, 9, 9), Ok("x_daily.db")).unwrap();
        assert_eq!(
            claim(&catalog, "a", day, at(2, 18, 0)).unwrap(),
            Claim::Done
        );
        // The next day is another copy; a process that died leaves a stale mark.
        let next = at(3, 9, 0).date();
        assert_eq!(
            claim(&catalog, "a", next, at(3, 9, 0)).unwrap(),
            Claim::Mine
        );
        assert_eq!(claim(&other, "a", next, at(3, 9, 29)).unwrap(), Claim::Busy);
        assert_eq!(claim(&other, "a", next, at(3, 9, 31)).unwrap(), Claim::Mine);
        // Given up: the next call claims it at once.
        release(&other, "a", next).unwrap();
        assert_eq!(
            claim(&catalog, "a", next, at(3, 9, 32)).unwrap(),
            Claim::Mine
        );
    }
}
