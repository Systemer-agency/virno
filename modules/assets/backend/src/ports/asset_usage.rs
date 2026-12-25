//! `engine::ports::AssetUsage` by the registers of the module ([`crate::queries::state::usage`]):
//! an asset is in use between its commissioning (or opening balances) and its disposal or
//! reclassification to held for sale.

use engine::ports::{EntrepreneurAsset, EntrepreneurGroup};
use engine::prelude::*;
use engine::typed::Ref;

use crate::model::AssetCard;
use crate::model::groups::{GroupKind, TAX_THRESHOLD, TaxGroup};
use crate::queries::state::{balances, usage};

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

    fn entrepreneur_asset(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        asset: Ref<engine::assets::FixedAsset>,
        at: MomentBound,
    ) -> Result<Option<EntrepreneurAsset>> {
        let u = usage(ctx, org, asset, at)?;
        let (true, Some(commissioned_on)) = (u.in_use, u.commissioned_on) else {
            return Ok(None);
        };
        let card = AssetCard::load(ctx, org, asset)?;
        let Some(group) = entrepreneur_group(card.tax_group) else {
            return Ok(None);
        };
        // The account of the document that put the asset into use may be later than the date of the
        // use itself (opening balances): the cost is there at the end of the day of its movement.
        let from = match u.commissioned_by {
            Some(doc) => ctx
                .document_opt(&doc)?
                // saturate: a recorder that is no document has no date of its own
                .map_or(commissioned_on, |d| d.date.max(commissioned_on)),
            None => commissioned_on,
        };
        let cost = balances(ctx, org, &card, MomentBound::end_of_day(from))?.cost;
        // пп. 14.1.138 ПКУ: a cheaper object is no fixed asset
        if group != EntrepreneurGroup::Intangible
            && let Some(limit) = TAX_THRESHOLD.on(ctx, commissioned_on)?
            && cost <= limit
        {
            return Ok(None);
        }
        Ok(Some(EntrepreneurAsset {
            commissioned_on,
            cost,
            life: card.life,
            group,
        }))
    }
}

/// The group of пп. 177.4.9 ПКУ for a tax group of the card (пп. 138.3.3, п. 138.3.4); `None`: the
/// asset is not depreciated by an entrepreneur (land; low-value assets and library funds are no
/// fixed assets, пп. 14.1.138).
fn entrepreneur_group(group: &TaxGroup) -> Option<EntrepreneurGroup> {
    match group.kind {
        GroupKind::Land | GroupKind::OneOff => None,
        GroupKind::Intangible => Some(EntrepreneurGroup::Intangible),
        GroupKind::Tangible => Some(match group.code {
            "2" => EntrepreneurGroup::LandImprovement,
            "3.1" | "3.2" | "3.3" => EntrepreneurGroup::Building,
            _ => EntrepreneurGroup::Equipment,
        }),
    }
}
