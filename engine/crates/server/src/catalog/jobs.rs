//! `sys_server_jobs`: which databases have unfinished long writes. It is **a hint**: the truth is
//! `sys_core_jobs` of the database, written in the transaction of a step. The catalog is another
//! file, so its row is written by a service write of the catalog right after the step commits
//! (`crate::steps`). When the queue starts, it resumes the hinted databases, and the steps of a
//! database reconcile the hint with the database: an extra hint is removed, a missing one is added.
//! A wrong hint only delays the resumption: it never loses a task or runs a step twice (a step
//! takes its cursor from the database).

use engine::Error;
use rusqlite::params;

use super::Catalog;

/// Records that task `job` of database `base` is running (`true`) or has ended.
pub fn note(catalog: &Catalog, base: &str, job: &str, running: bool) -> Result<(), Error> {
    catalog.write(|conn| {
        if running {
            conn.execute(
                "INSERT INTO sys_server_jobs(base_id, job_id, state) VALUES (?1, ?2, 'RUNNING')
                 ON CONFLICT(base_id, job_id) DO NOTHING",
                params![base, job],
            )?;
        } else {
            conn.execute(
                "DELETE FROM sys_server_jobs WHERE base_id = ?1 AND job_id = ?2",
                params![base, job],
            )?;
        }
        Ok(())
    })
}

/// Database `base` has no running task: its hints are removed.
pub fn forget(catalog: &Catalog, base: &str) -> Result<(), Error> {
    catalog.write(|conn| {
        conn.execute("DELETE FROM sys_server_jobs WHERE base_id = ?1", [base])?;
        Ok(())
    })
}

/// The databases with a hint of a running task.
pub fn bases(catalog: &Catalog) -> Result<Vec<String>, Error> {
    catalog.read(|conn| {
        let mut stmt =
            conn.prepare("SELECT DISTINCT base_id FROM sys_server_jobs ORDER BY base_id")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
}
