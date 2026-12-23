//! Implements `engine::stock::CostingProvider` with the module's costing engine
//! ([`crate::calculators::costing`], [`crate::queries::costing_state`]). The operative cost
//! estimate replays the key's events by the accounting policy's method (FIFO or the weighted
//! average, НП(С)БО 9 п. 16), the same one the calculator `inventory.costing` applies when the
//! document is posted.

use engine::prelude::*;
use engine::stock::{CostingProvider, OpenShortage, StockKey};
use engine::typed::AnyDocRef;

/// The provider of the costing port.
pub struct InventoryCosting;

impl CostingProvider for InventoryCosting {
    fn preview_issues(
        &self,
        ctx: &dyn engine::BoundedReads,
        org: &Id,
        at: Moment,
        lines: &[(StockKey, Qty)],
        exclude: Option<&AnyDocRef>,
    ) -> Result<Vec<Amount>> {
        crate::queries::costing_state::preview_issues(ctx, org, at, lines, exclude)
    }

    /// The batch of the last layer of the replayed state (FIFO keeps the layers in the order of
    /// their arrival; the average method keeps one layer without a batch).
    fn newest_batch(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        key: &StockKey,
        at: Moment,
        exclude: Option<&AnyDocRef>,
    ) -> Result<Option<String>> {
        let state = crate::queries::costing_state::state_before(ctx, org, key, at, exclude)?;
        Ok(state.layers.back().and_then(|l| l.batch.clone()))
    }

    /// The open shortages of the replayed state
    /// ([`crate::queries::costing_state::open_shortages`]).
    fn open_shortages(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        key: &StockKey,
        at: Moment,
        exclude: Option<&AnyDocRef>,
    ) -> Result<Vec<OpenShortage>> {
        crate::queries::costing_state::open_shortages(ctx, org, key, at, exclude)
    }
}
