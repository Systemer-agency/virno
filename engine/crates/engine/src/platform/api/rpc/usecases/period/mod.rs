//! `period.*` — the date of the period lock (дата заборони змін).

mod lock_get;
mod lock_set;

pub use lock_get::{PeriodGetLockInput, PeriodLockGet};
pub use lock_set::{PeriodLockSet, PeriodSetLockInput};

use crate::app::CoreBuilder;
use crate::error::Result;
use chrono::NaiveDate;
use kernel::Id;

crate::receipt! {
    /// `{org, lockDate}`: an organization's period lock date; also the receipt of
    /// `period.lock.set`.
    #[derive(PartialEq, Eq, schemars::JsonSchema)]
    #[schemars(rename = "PeriodLock")]
    pub struct LockOutput {
        pub org: Id,
        pub lock_date: Option<NaiveDate>,
    }
}

pub(crate) fn lock_output(ctx: &dyn crate::InteractiveReads, org: &Id) -> Result<LockOutput> {
    ctx.catalog_item_of("organization", org)?;
    Ok(LockOutput {
        org: *org,
        lock_date: ctx.lock_date(org)?,
    })
}

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(PeriodLockGet).usecase(PeriodLockSet);
}
