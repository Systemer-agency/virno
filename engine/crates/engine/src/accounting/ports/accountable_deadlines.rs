//! The port for the deadlines of the advance reports of accountable persons (the reserve for
//! doubtful debts on 372 counts the days overdue from the day the term of the advance report has
//! passed). The term is set by ПКУ пп. 170.9.3, 170.9.4 (from 01.04.2023: to the end of the month
//! after the month in which the trip or the action ends; before that, пп. 170.9.2, banking days).
//! An action that is not a trip ends on the last day of the term for cash issued for economic needs
//! (2 working days, Положення НБУ № 148 розд. II п. 19). The advances, the advance reports and the
//! rule of the term belong to the money module, which provides the port; the closing module calls
//! `ctx.port::<dyn AccountableDeadlines>()`. Without a provider there are no deadlines, and the
//! consumer counts by its own fallback.

use kernel::{Date, Id};

use crate::ReadCtx;
use crate::error::Result;

/// The report deadline of one advance to an accountable person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdvanceDeadline {
    /// The employee (the subconto of 372).
    pub employee: Id,
    /// The day the advance was issued (the debit of 372).
    pub issued: Date,
    /// The last day to submit the advance report and return the excess.
    pub deadline: Date,
}

/// The deadlines of an organization's advance reports.
#[engine_macros::scoped]
pub trait AccountableDeadlines: Send + Sync {
    /// The deadline of every advance of `org` issued up to `to` (except the opening balances, whose
    /// day of issue is unknown), by the movements and the posted advance reports through `to`. The
    /// term of the report is counted from the end of the trip of the report that first covers an
    /// advance, otherwise from the end of the term of the cash for the economic needs.
    fn deadlines(&self, ctx: &ReadCtx<'_>, org: &Id, to: Date) -> Result<Vec<AdvanceDeadline>>;
}
