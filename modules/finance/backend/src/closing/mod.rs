//! The module's closing steps, one per file:
//! * 12 [`finance.overdue`]: the principal due and not repaid becomes overdue (605/606);
//! * 13 [`finance.interest`]: the interest up to the end of the month (951/952 — 684, 373/732);
//! * 14 [`finance.lease_straight_line`]: operating leases recognized evenly by months.

pub mod finance_interest;
pub mod finance_overdue;
pub mod lease_straight_line;

pub use finance_interest::{INTEREST_STEP, InterestStep};
pub use finance_overdue::{OVERDUE_STEP, OverdueStep};
pub use lease_straight_line::{LEASE_STEP, LeaseStep};

use engine::ModuleBuilder;

/// Registers the steps.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.closing_step(OverdueStep)
        .closing_step(InterestStep)
        .closing_step(LeaseStep);
}
