//! `audit.stats.get` is the only method of the change log that reads a norm of the law (the
//! retention period); the other `audit.*` methods belong to the platform
//! ([`crate::platform::api::rpc::usecases::audit`]).

mod stats_get;

pub use stats_get::{AuditStatsGet, AuditStatsOutput};

use crate::app::CoreBuilder;

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(AuditStatsGet);
}
