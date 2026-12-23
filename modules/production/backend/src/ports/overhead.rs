//! The provider of `engine::ports::OverheadDistributor`: the module's level steps (34–38)
//! distribute 91 by divisions with the normal capacity (П(С)БО 16 п. 16), so the closing's fallback
//! allocation (step 40) does nothing.

use engine::ports::OverheadDistributor;
use engine::prelude::*;

/// [`OverheadDistributor`] of the production module.
pub struct ProductionOverhead;

impl OverheadDistributor for ProductionOverhead {
    /// The module distributes the overhead of a month when it runs for the organization in that
    /// month, by the same single rule of the core that runs its closing steps
    /// (`engine::closing::applicability::module_runs`, the module-level form of `decide`): the
    /// module applies by the dated profile, or it has data of the area.
    fn distributes_overhead(&self, ctx: &dyn PostingReads, org: &Id, at: Date) -> Result<bool> {
        engine::closing::applicability::module_runs(ctx, crate::model::MODULE, org, Period::of(at))
    }
}
