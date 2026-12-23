//! Reads shared by several parts of the module and the read models of its use cases:
//!
//! * [`state`]: the usage of an asset (registers `assets.in_use`, `assets.held_for_sale`), its
//!   balances in the ledger and in `assets.tax_depreciation`, its output;
//! * [`history`]: the movements of one asset (report `assets.card`, inventory card ОЗ-6);
//! * [`plan_bases`]: the last accrual and the base points of the depreciation plans (changes of the
//!   estimates, improvements, revaluations) read from the ledger;
//! * [`accruals`]: the accounting and tax depreciation accrued within a range;
//! * the read models of the methods `assets.*`: [`card_state`], [`schedule`],
//!   [`depreciation_preview`], [`tax_differences`], [`tax_bases`], which are typed `Serialize`
//!   outputs with `schemars::JsonSchema`;
//! * [`tax_groups`]: the tax figures by tax group (the appendix АМ, through the port);
//! * [`revaluation_differences`]: the differences of the write-down, the revaluation and the
//!   impairment of the assets of ст. 138 (through the port);
//! * [`capital_waiting`]: the capital investments waiting for the commissioning longer than the
//!   setting (the signal «Не введено в експлуатацію» and the filter of `assets.list`).

pub mod accruals;
pub mod capital_waiting;
pub mod card_state;
pub mod depreciation_preview;
pub mod history;
pub mod plan_bases;
pub mod revaluation_differences;
pub mod schedule;
pub mod special_conditions;
pub mod state;
pub mod tax_bases;
pub mod tax_differences;
pub mod tax_groups;

use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::Kind;

use crate::model::{AssetCard, CATALOG};

/// Checks that the organization of a method exists (1004 otherwise).
pub(crate) fn require_org(ctx: &dyn PostingReads, org: &Id) -> Result<()> {
    match ctx.catalog_item_opt(org)? {
        Some(i) if i.catalog_type == Organization::CODE => Ok(()),
        _ => Err(Error::not_found(
            "organization",
            org,
            "Організацію не знайдено",
        )),
    }
}

/// The card of an asset of a method, parsed (1004 when there is no such asset).
pub(crate) fn load_card(ctx: &dyn engine::BoundedReads, id: &Id) -> Result<AssetCard> {
    let item = ctx
        .catalog_item_opt(id)?
        .filter(|i| i.catalog_type == CATALOG)
        .ok_or_else(|| Error::not_found(CATALOG, id, "Необоротний актив не знайдено"))?;
    AssetCard::parse(&item)
}

/// A card's organization (1006 when the card has none).
pub(crate) fn card_org(card: &AssetCard) -> Result<Id> {
    card.org.ok_or_else(|| {
        Error::business(format!(
            "Для необоротного активу «{}» не вказано організацію",
            card.name
        ))
    })
}
