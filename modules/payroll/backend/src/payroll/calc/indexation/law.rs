//! The indexation base month set by a law on the State Budget (`payroll.indexation_reset_month`;
//! ст. 39 Закону № 3460-IX, ст. 34 Закону № 4059-IX, ст. 41 Закону № 4695-IX) and the indexation
//! lag (`payroll.indexation_lag_months`).

use chrono::NaiveDate;
use engine::prelude::*;

use crate::payroll::model::norms as payroll_norms;

/// The base month set by the budget law on a date (`payroll.indexation_reset_month`); `None` if no
/// law on the State Budget had set one by that date.
///
/// A law on the State Budget sets the base month for its year only (ст. 41 Закону № 4695-IX: «діє
/// по» 31.12.2026). After that year, until a new law sets another month, the CPI is still counted
/// from that month: п. 1-1 Порядку № 1078 continues the count from the base month and does not go
/// back to the employee's base month from before the law. So a date after the end of the last
/// version reads the last version that started before it.
pub(crate) fn reset_month(ctx: &dyn engine::BoundedReads, on: NaiveDate) -> Result<Option<Period>> {
    let norm = payroll_norms::INDEXATION_RESET_MONTH;
    if let Some(month) = norm.on(ctx, on)? {
        return Ok(Some(month));
    }
    let last = norm
        .versions(ctx)?
        .into_iter()
        .filter(|v| !v.withdrawn && v.status.applies() && v.valid_from <= on)
        .map(|v| v.valid_from)
        .max();
    match last {
        Some(from) => norm.on(ctx, from),
        None => Ok(None),
    }
}

/// The indexation lag on a date (`payroll.indexation_lag_months`), as a shift in months.
pub(super) fn lag_months(ctx: &dyn engine::BoundedReads, on: NaiveDate) -> Result<i32> {
    let n = payroll_norms::INDEXATION_LAG_MONTHS.on(ctx, on)?;
    i32::try_from(n).map_err(|_| {
        Error::business(format!(
            "Норма «{}»: забагато місяців ({n})",
            payroll_norms::INDEXATION_LAG_MONTHS.code()
        ))
    })
}
