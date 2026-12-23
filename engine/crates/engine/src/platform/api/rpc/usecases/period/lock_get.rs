//! `period.lock.get {org}` — the lock date of an organization.

use super::{LockOutput, lock_output};
use crate::error::Result;
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct PeriodGetLockInput {
        org: ["required", "uuid"],
    }
}

pub struct PeriodLockGet;

impl Query for PeriodLockGet {
    const NAME: &'static str = "period.lock.get";
    /// Everyone can read the period lock date.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Дата заборони змін";
    type Speed = crate::usecase::Fast;
    type Input = PeriodGetLockInput;
    type Output = LockOutput;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: PeriodGetLockInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<LockOutput> {
        lock_output(ctx, &input.org)
    }
}
