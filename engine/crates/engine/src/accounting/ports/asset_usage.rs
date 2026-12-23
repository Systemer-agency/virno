//! The port for the usage of a fixed asset: whether the asset on a card is in use and when it left
//! the books, for a module whose objects are linked to a fixed asset card.
//!
//! A local tax object (a land plot, a building, a car) may name the fixed asset it is kept as. The
//! previous owner pays until the beginning of the month in which the right ended (пп. 266.8.1,
//! 267.6.5, п. 286.5 ПКУ), so the closing step of `mod-localtax` warns when the asset has been
//! disposed of while the object's card has no end of the right. The usage registers
//! (`assets.in_use`, `assets.held_for_sale`) belong to `mod-assets`, which provides the port
//! (`app.provide::<dyn AssetUsage>(…)`); the consumer calls `ctx.port::<dyn AssetUsage>()` without
//! depending on that crate. Without a provider (an application without fixed assets) the lookup
//! returns `None` and nothing is checked.

use kernel::{Date, Id, MomentBound};

use crate::error::Result;
use crate::posting::PostingReads;

/// The state of a fixed asset as of a moment bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AssetState {
    /// Put into use and neither disposed nor reclassified as held for sale.
    pub in_use: bool,
    /// The date the asset left the books (a disposal, or the sale of an asset held for sale),
    /// when it was not put into use again after it.
    pub disposed_on: Option<Date>,
}

/// The usage of an organization's fixed assets.
#[engine_macros::scoped]
pub trait AssetUsage: Send + Sync {
    /// The state of `asset` of `org` after the movements through `at`.
    fn state(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        asset: crate::typed::Ref<crate::accounting::assets::FixedAsset>,
        at: MomentBound,
    ) -> Result<AssetState>;
}
