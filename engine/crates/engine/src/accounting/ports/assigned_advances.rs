//! The port for assignments of the right to the goods of an advance we paid a supplier: the
//! compensating liabilities of пп. «а» п. 198.5 ПКУ that an assignment owes on a tax credit of that
//! advance arising after it (a tax invoice registered later, п. 198.6 ПКУ). The assignment books
//! them itself when it is reposted after the registration. If the lock date prevents reposting it,
//! the registration (the incoming tax invoice of the VAT module) books them on the first open day,
//! not earlier than the registration, the same way goods bought with VAT and used in untaxed
//! operations are charged ([`crate::accounting::vat::locked_pending`]).
//!
//! The assignments belong to the trade module, which provides the port; the VAT module calls
//! `ctx.port::<dyn AssignedAdvances>()` without depending on that crate. Without a provider there
//! are no assignments.

use kernel::{Amount, Date, Id};

use crate::error::Result;
use crate::posting::PostingReads;

/// The attribute of the `NOT_OBJECT_USE` event that a registration writes for the liabilities it
/// charges on behalf of an assignment. It holds the id of the assignment, so that the assignment,
/// reposted later, skips the credit of that registration, which is already compensated.
pub const ASSIGNMENT_ATTR: &str = "assignment";

/// The liabilities an assignment owes on the credit of one incoming tax invoice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssignedAdvanceCharge {
    /// The assignment document.
    pub assignment: Id,
    pub date: Date,
    /// Whether the lock date keeps the assignment from reposting: the registration books the
    /// liabilities itself.
    pub locked: bool,
    /// The liabilities by rate: `(rate code, base, VAT)`.
    pub parts: Vec<(String, Amount, Amount)>,
}

impl AssignedAdvanceCharge {
    /// The VAT of the liabilities.
    pub fn vat(&self) -> Amount {
        self.parts.iter().map(|p| p.2).sum()
    }
}

/// The tax credit that a registration gives on an advance: the supplier `counterparty` /
/// `contract`, the incoming tax invoice `invoice` drawn up by the supplier on `drawn` and
/// registered on `registered`, and the credit amount `credit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdvanceCredit {
    pub counterparty: Id,
    pub contract: Id,
    pub invoice: Id,
    pub drawn: Date,
    pub registered: Date,
    pub credit: Amount,
}

/// The assignments of the right to the goods of an advance paid to a supplier.
#[engine_macros::scoped]
pub trait AssignedAdvances: Send + Sync {
    /// The liabilities that the posted assignments of the advance to `credit`'s supplier owe on
    /// that credit. It takes the assignments dated from the credit's `drawn` up to the day before
    /// its `registered`, less what they and the other registrations have already charged. The
    /// assignments dated up to and including `lock` are `locked`.
    fn owed(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        credit: &AdvanceCredit,
        lock: Option<Date>,
    ) -> Result<Vec<AssignedAdvanceCharge>>;
}
