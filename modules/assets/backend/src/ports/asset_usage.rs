//! `engine::ports::AssetUsage` by the registers of the module ([`crate::queries::state::usage`]):
//! an asset is in use between its commissioning (or opening balances) and its disposal or
//! reclassification to held for sale.

use engine::prelude::*;
use engine::typed::Ref;

use crate::queries::state::usage;

/// The provider of the port [`engine::ports::AssetUsage`]: the state of an asset for the
/// objects other modules link to its card (the objects of local taxes).
pub struct UsagePort;

impl engine::ports::AssetUsage for UsagePort {
    fn state(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        asset: Ref<engine::assets::FixedAsset>,
        at: MomentBound,
    ) -> Result<engine::ports::AssetState> {
        let u = usage(ctx, org, asset, at)?;
        Ok(engine::ports::AssetState {
            in_use: u.in_use,
            disposed_on: u.disposed.map(|(date, _)| date),
        })
    }
}
