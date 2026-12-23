//! Wage indexation around a suspension by a law on the State Budget
//! (`payroll.indexation_suspended`: 2023 — п. 3 Прикінцевих положень Закону № 2710-IX), and the sum
//! formed before it that the policy may continue (`indexationAfterSuspension`).

use engine::prelude::*;
use kernel::trace::{Calc, Reason};

use super::cpi_count;
use crate::model::policy::{IndexationAfterSuspension, PayrollPolicy};
use crate::payroll::domain::rules;
use crate::payroll::domain::rules::indexation::index_reasons as r;
use crate::payroll::model::norms as payroll_norms;

/// The CPI increments formed before a suspension of indexation that the policy of month `m`
/// continues after it (the accounting policy option `indexationAfterSuspension = CONTINUE`). This
/// applies when the base month `reset` of the law in force is itself a suspended month (2023-12 for
/// 2024, ст. 39 Закону № 3460-IX after п. 3 Прикінцевих положень Закону № 2710-IX). The result is
/// then the increments in force in the last month before the suspension, counted from the own base
/// month `base` (Порядок № 1078, п. 5: the sum is kept until a raise). Empty by default and when
/// the law resets after a year that was not suspended (2025, 2026: the laws say the sum formed is
/// not accrued).
pub(super) fn carried_steps(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    base: Period,
    reset: Period,
    m: Period,
) -> Result<Vec<rules::IndexationStep>> {
    let none = Vec::new();
    if !suspended(ctx, reset)? {
        return Ok(none);
    }
    if PayrollPolicy::for_org(ctx, org, m.last_day())?.indexation_after_suspension
        != IndexationAfterSuspension::Continue
    {
        return Ok(none);
    }
    let mut last = reset.add_months(-1);
    while last > base && suspended(ctx, last)? {
        last = last.add_months(-1);
    }
    if last <= base {
        return Ok(none);
    }
    let (count, _) = cpi_count(ctx, base, last)?;
    Ok(count.in_force(last).into_iter().cloned().collect())
}

/// Whether a law on the State Budget suspends the wage indexation of month `m`
/// (`payroll.indexation_suspended`: 2023 — п. 3 Прикінцевих положень Закону № 2710-IX): nothing is
/// accrued for the month, and the base months and fixed amounts are kept.
pub fn suspended(ctx: &dyn engine::BoundedReads, m: Period) -> Result<bool> {
    payroll_norms::INDEXATION_SUSPENDED.in_force(ctx, m.first_day())
}

/// Adds a note to the trace when the policy continues the increments `carried` formed before a
/// suspension; adds nothing without them. The increments themselves are operands of the growth
/// (`super::growth_t`).
pub(super) fn note_carried(c: &mut Calc, carried: &[rules::IndexationStep]) {
    if carried.is_empty() {
        return;
    }
    c.note(|| Reason::new(r::INDEX_CONTINUED_AFTER_SUSPENSION));
}
