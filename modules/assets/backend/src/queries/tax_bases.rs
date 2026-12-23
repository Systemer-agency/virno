//! `assets.taxBase.list`: the carrying amount and the tax base of every asset on the balance sheet
//! at the end of a day. They give the temporary differences of НП(С)БО 17 п. 3 for the deferred tax
//! (the closing step `closing.deferred_tax` reads them through the method).

use engine::prelude::*;
use schemars::JsonSchema;
use serde::Serialize;

use super::{load_card, require_org, state};

/// Carrying amount and tax base of one asset on a date (НП(С)БО 17 п. 3: temporary difference).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "AssetsTaxBaseRow")]
pub struct TaxBaseRow {
    pub asset: Id,
    #[serde(rename = "asset$")]
    pub name: String,
    pub account: String,
    /// Carrying amount in accounting: cost − accumulated depreciation (+ held for sale, 286).
    pub carrying_amount: Amount,
    /// Tax base: tax cost − accumulated tax depreciation. For groups 10 and 11 (not fixed assets of
    /// ПКУ пп. 14.1.138) it is the carrying amount. For an asset held for sale it is the carrying
    /// amount − the book residual value on the day of the reclassification + the tax residual
    /// value.
    pub tax_base: Amount,
    /// `carrying_amount − tax_base`: a positive value is a taxable difference, a negative one a
    /// deductible difference.
    pub difference: Amount,
}

/// Carrying amounts and tax bases of all assets on the balance sheet at the end of `date`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "AssetsTaxBases")]
pub struct TaxBases {
    pub date: Option<Date>,
    pub carrying_amount: Amount,
    pub tax_base: Amount,
    /// Sum of the positive differences (deferred tax liability base).
    pub taxable: Amount,
    /// Sum of the negative differences, as a positive amount (deferred tax asset base).
    pub deductible: Amount,
    pub rows: Vec<TaxBaseRow>,
}

/// [`TaxBases`] of an organization (`assets.taxBase.list`, read by the closing step `closing.deferred_tax`).
pub fn tax_bases(ctx: &dyn PostingReads, org: &Id, date: Date) -> Result<TaxBases> {
    require_org(ctx, org)?;
    let at = MomentBound::end_of_day(date);
    let mut ids = state::assets_in_use(ctx, org, at)?;
    let held = state::assets_held_for_sale(ctx, org, at)?;
    for a in held.iter().copied() {
        if !ids.contains(&a) {
            ids.push(a);
        }
    }
    let mut out = TaxBases {
        date: Some(date),
        ..Default::default()
    };
    for id in ids {
        let card = load_card(ctx, &id.id())?;
        let b = state::balances(ctx, org, &card, at)?;
        let carrying = b.carrying_amount();
        // Groups 10 and 11 are not fixed assets of ПКУ пп. 14.1.138: their expense is the
        // accounting one, so the tax base is the carrying amount (НП(С)БО 17 п. 3).
        let tax = if card.tax_group.outside_tax_differences() {
            carrying
        } else if held.contains(&id) {
            // At the disposal from 286, the carrying amount goes to the result and the two sums
            // adjust it (rows 1.1.2, 1.2.2), so the base is not the tax residual value alone
            // ([`crate::domain::accrual::HeldSums::tax_base`]).
            b.held_sums().tax_base(carrying)
        } else {
            b.tax_book_value()
        };
        let diff = carrying - tax;
        out.carrying_amount += carrying;
        out.tax_base += tax;
        if diff.is_positive() {
            out.taxable += diff;
        } else {
            out.deductible -= diff;
        }
        out.rows.push(TaxBaseRow {
            asset: card.id.id(),
            name: card.name.clone(),
            account: card.account.code().to_string(),
            carrying_amount: carrying,
            tax_base: tax,
            difference: diff,
        });
    }
    out.rows.sort_by_cached_key(|r| {
        (
            r.account.clone(),
            engine::catalog::uk_sort_key(&r.name),
            r.asset,
        )
    });
    Ok(out)
}
