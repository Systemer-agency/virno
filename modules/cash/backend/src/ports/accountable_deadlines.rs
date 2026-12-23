//! `engine::ports::AccountableDeadlines`: the deadlines of accountable persons' advance reports for
//! other modules (the closing module's reserve for doubtful debts on 372). They are the deadlines
//! of the rule `cash.accountable_overdue_is_income` ([`crate::rules::accountable_overdue`]): ПКУ
//! пп. 170.9.3, 170.9.4 (before 01.04.2023, пп. 170.9.2). The action ends at the end of the trip in
//! the report that covers the advance, or on the 2nd working day of an advance for the economic
//! needs (Положення НБУ № 148 розд. II п. 19).

use engine::prelude::*;

/// The provider of the port.
pub struct DeadlinesPort;

impl engine::ports::AccountableDeadlines for DeadlinesPort {
    fn deadlines(
        &self,
        ctx: &ReadCtx<'_>,
        org: &Id,
        to: Date,
    ) -> Result<Vec<engine::ports::AdvanceDeadline>> {
        crate::queries::advance_deadlines::deadlines(ctx, org, to)
    }
}
