//! `audit.stats.get {}` returns the size of the change log and of the history, and the minimum
//! retention period (the norm [`AUDIT_RETENTION_DAYS`]: records are never deleted, the period is
//! only shown). It is a method of the accounting layer because the period is a norm of the
//! legislation (пп. 44.3 ПКУ **(unverified)** the article), read by its typed key; the platform
//! keeps the change log and knows no norm of the law.

use serde::Serialize;

use crate::accounting::norms::NormSource;
use crate::accounting::norms::keys::AUDIT_RETENTION_DAYS;
use crate::error::Result;
use crate::usecase::{NoInput, Query};

/// The size of the change log and of the version history.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AuditStatsOutput {
    pub ops: i64,
    pub entries: i64,
    pub doc_versions: i64,
    pub catalog_versions: i64,
    /// The UTC time of the oldest operation; `None` if the log is empty.
    pub oldest_at: Option<String>,
    /// The minimum retention period (`audit_retention_days`) in days; `None` if no version of the
    /// norm is in force today.
    pub retention_days: Option<i64>,
    /// The size of the database file in bytes.
    pub db_bytes: i64,
}

pub struct AuditStatsGet;

impl Query for AuditStatsGet {
    const NAME: &'static str = "audit.stats.get";
    /// The statistics of the change log of the whole database (`audit`).
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::AUDIT);
    const DESCRIPTION: &'static str =
        "Обсяг журналу змін та історії версій, мінімальний строк зберігання";
    type Speed = crate::usecase::SlowOnLargeData;
    type Input = NoInput;
    type Output = AuditStatsOutput;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, _input: NoInput, ctx: &crate::ctx::ReadCtx<'_>) -> Result<AuditStatsOutput> {
        let volume = ctx.journal_volume()?;
        let retention = ctx
            .norm_on(AUDIT_RETENTION_DAYS, ctx.today())?
            .in_force_value()
            .map(kernel::Days::get);
        Ok(AuditStatsOutput {
            ops: volume.ops,
            entries: volume.entries,
            doc_versions: volume.doc_versions,
            catalog_versions: volume.catalog_versions,
            oldest_at: volume.oldest_at,
            retention_days: retention,
            db_bytes: volume.db_bytes,
        })
    }
}
