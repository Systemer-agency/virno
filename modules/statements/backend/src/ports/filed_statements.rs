//! The provider of [`FiledStatements`]: the years whose annual financial statements are approved
//! and marked as filed («Подано», `statements.approval.setStatus`). The stored status stays filed
//! when the data of the year change later (the snapshot is shown as «застаріло»): the statements
//! were filed all the same, so the year stays conditionally closed.

use std::collections::BTreeSet;

use engine::closing::FiledStatements;
use engine::prelude::*;

use crate::queries::store;

/// The filed annual statements of the store.
struct Filed;

impl FiledStatements for Filed {
    fn filed_years(&self, ctx: &dyn PostingReads, org: &Id) -> Result<BTreeSet<i32>> {
        Ok(store::runs(ctx, org, None)?
            .into_iter()
            // The annual statements: the period ends in December.
            .filter(|r| r.status == crate::queries::store::RunStatus::Filed && r.period_month == 12)
            .map(|r| r.period_year)
            .collect())
    }
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<dyn FiledStatements>(Filed);
}
