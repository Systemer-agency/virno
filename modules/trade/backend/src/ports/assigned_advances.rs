//! The provider of the port `engine::ports::AssignedAdvances`: the assignments of the right to the
//! goods of an advance we paid a supplier («Відступлення права вимоги», `ADVANCE_ASSIGNOR`) and the
//! п. 198.5 ПКУ liabilities they owe on a later credit of that advance. The VAT module's incoming
//! tax invoice books those of an assignment in the locked period.

use engine::ports::{AdvanceCredit, AssignedAdvanceCharge, AssignedAdvances};
use engine::prelude::*;

/// [`AssignedAdvances`] over the documents «Відступлення права вимоги».
pub struct ClaimAssignments;

impl AssignedAdvances for ClaimAssignments {
    fn owed(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        credit: &AdvanceCredit,
        lock: Option<Date>,
    ) -> Result<Vec<AssignedAdvanceCharge>> {
        crate::documents::claim_assignment::advance_owed(ctx, org, credit, lock)
    }
}

/// Provides the port.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<dyn AssignedAdvances>(ClaimAssignments);
}
