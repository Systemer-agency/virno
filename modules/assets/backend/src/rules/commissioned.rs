//! The assets that a recorder puts into use, as the tax rules of commissioning read them
//! (`assets.tax_min_useful_life`, `assets.tax_cost_threshold`): the receipt of `assets.in_use` with
//! its commissioning date (`commissionedOn`: the date of «Введення в експлуатацію», or the column
//! of «Введення залишків необоротних активів») and the tax cost of the movement «Введення в
//! експлуатацію» or «Введення залишків» of `assets.tax_depreciation`.

use engine::RecorderData;
use engine::prelude::*;
use engine::typed::RegisterRecord;

use crate::model::AssetCard;
use crate::registers::{InUseAttrs, InUseRecord, TaxOp, TaxRecord};

/// An asset put into use by a recorder.
pub struct Commissioned {
    pub card: AssetCard,
    /// The date of commissioning: the minimum term and the threshold in force on it apply.
    pub on: Date,
    /// The tax cost at commissioning.
    pub tax_cost: Amount,
}

/// The assets the recorder puts into use (a card that cannot be read is skipped: its own
/// validation reports it).
pub fn commissioned(ctx: &ReadCtx<'_>, doc: &RecorderData) -> Result<Vec<Commissioned>> {
    let mut out = Vec::new();
    for m in doc
        .movements
        .iter()
        .filter(|m| m.register == InUseRecord::CODE && m.sign > 0)
    {
        let InUseRecord { asset, .. } = InUseRecord::from_reg_row(&m.row)?;
        // saturate: the attributes of a movement of an older format carry no date: the date of the movement
        let on = InUseAttrs::date_of(m.attrs.as_ref()).unwrap_or(doc.date);
        let tax_cost = doc
            .movements
            .iter()
            .filter(|t| t.register == TaxRecord::CODE)
            .map(|t| TaxRecord::from_reg_row(&t.row))
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .filter(|t| t.asset == asset)
            .filter(|t| match t.operation {
                TaxOp::Commissioning | TaxOp::Opening => true,
                TaxOp::Accrual
                | TaxOp::Disposal
                | TaxOp::HeldForSale
                | TaxOp::Improvement
                | TaxOp::AcquisitionTax => false,
            })
            .map(|t| t.cost)
            .sum();
        let Some(item) = ctx.catalog_item_opt(&asset.id())? else {
            continue;
        };
        let Ok(card) = AssetCard::parse(&item) else {
            continue;
        };
        out.push(Commissioned { card, on, tax_cost });
    }
    Ok(out)
}
