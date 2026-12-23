//! The delivery state of the bug report outbox in the catalog (`crate::bug_report`): what is
//! uploaded already, the number of attempts, the last error and the delivered reports (instead of
//! `progress.json` of each report and `sent.log`). The report itself (`context.json` and the
//! screenshot) waits in `bug-reports/<id>/` until it is delivered.

use engine::Error;
use engine::codes::CodeEnum;
use rusqlite::{OptionalExtension, params};

use super::Catalog;
use crate::bug_report::Progress;

/// The delivery status of a report (`pri_server_bug_reports.status`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum BugReportStatus {
    /// Waits in the outbox.
    #[value(code = "QUEUED")]
    Queued,
    /// Delivered as an issue.
    #[value(code = "SENT")]
    Sent,
}

/// The delivery state of a queued report, or `None` if none is recorded yet.
pub(crate) fn progress(catalog: &Catalog, id: &str) -> Result<Option<Progress>, Error> {
    catalog.read(|conn| {
        Ok(conn
            .query_row(
                "SELECT screenshot_url, context_url, attempts, last_error, last_attempt
                 FROM pri_server_bug_reports WHERE id = ?1",
                [id],
                |r| {
                    Ok(Progress {
                        screenshot_url: r.get(0)?,
                        context_url: r.get(1)?,
                        attempts: r.get(2)?,
                        last_error: r.get(3)?,
                        last_attempt: r.get(4)?,
                    })
                },
            )
            .optional()?)
    })
}

/// Records the delivery state of a queued report.
pub(crate) fn save_progress(catalog: &Catalog, id: &str, p: &Progress) -> Result<(), Error> {
    catalog.write(|conn| {
        conn.execute(
            "INSERT INTO pri_server_bug_reports(id, status, attempts, last_attempt, last_error,
                                     screenshot_url, context_url)
             VALUES (?1, ?7, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET attempts = excluded.attempts,
                 last_attempt = excluded.last_attempt, last_error = excluded.last_error,
                 screenshot_url = excluded.screenshot_url, context_url = excluded.context_url",
            params![
                id,
                p.attempts,
                p.last_attempt,
                p.last_error,
                p.screenshot_url,
                p.context_url,
                BugReportStatus::Queued.sql()
            ],
        )?;
        Ok(())
    })
}

/// A delivered report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    pub id: String,
    pub number: u64,
    pub url: String,
    pub sent_at: String,
}

/// Marks report `id` delivered as issue `number` (`url`) at `at`.
pub fn mark_sent(catalog: &Catalog, sent: &Sent) -> Result<(), Error> {
    let number = i64::try_from(sent.number)
        .map_err(|_| Error::internal(format!("номер повідомлення {} завеликий", sent.number)))?;
    catalog.write(|conn| {
        conn.execute(
            "INSERT INTO pri_server_bug_reports(id, status, issue_number, issue_url, sent_at)
             VALUES (?1, ?5, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET status = ?5, issue_number = excluded.issue_number,
                 issue_url = excluded.issue_url, sent_at = excluded.sent_at",
            params![
                sent.id,
                number,
                sent.url,
                sent.sent_at,
                BugReportStatus::Sent.sql()
            ],
        )?;
        Ok(())
    })
}

/// The delivered reports, oldest first.
pub fn sent(catalog: &Catalog) -> Result<Vec<Sent>, Error> {
    catalog.read(|conn| {
        let mut stmt = conn.prepare_cached(
            "SELECT id, issue_number, issue_url, sent_at FROM pri_server_bug_reports
             WHERE status = ?1 ORDER BY sent_at, id",
        )?;
        let rows = stmt.query_map([BugReportStatus::Sent.sql()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, number, url, sent_at) = row?;
            let number = u64::try_from(number).map_err(|_| {
                Error::internal(format!("каталог: номер повідомлення {number} від'ємний"))
            })?;
            out.push(Sent {
                id,
                number,
                url,
                sent_at,
            });
        }
        Ok(out)
    })
}
