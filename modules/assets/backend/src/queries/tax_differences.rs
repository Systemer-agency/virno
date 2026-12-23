//! Tax differences on depreciation for the profit tax (ПКУ пп. 138.1, 138.2): the accounting
//! depreciation and the accounting residual value of the assets disposed of increase the financial
//! result; the tax depreciation and the tax residual value decrease it. An asset held for sale
//! gives its residual values in the month of its disposal from 286, and its book residual value is
//! the one on the day of the reclassification. The differences come per asset and in total
//! (`assets.taxDifferences.get`, the step «Податок на прибуток»). Library funds and low-value
//! assets (tax groups 10, 11) are left out: ПКУ пп. 14.1.138 does not count them as fixed assets.

use std::collections::BTreeMap;

use engine::prelude::*;
use schemars::JsonSchema;
use serde::Serialize;

use super::accruals::{depreciation_entries, tax_accruals};
use super::{load_card, require_org};
use crate::model::accounts::DEPRECIATION_ROOT;
use crate::model::accounts::HELD_ACCOUNT;
use crate::model::groups::asset_class;
use crate::registers::{TaxOp, TaxRecord};
use kernel::{BookCost, TaxCost};

/// Tax differences on depreciation for profit tax (ПКУ пп. 138.1, 138.2), per asset and total.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "AssetsTaxDifferenceRow")]
pub struct TaxDifferenceRow {
    pub asset: Id,
    pub accounting_depreciation: Amount,
    pub tax_depreciation: Amount,
    /// Accounting residual value of assets sold or liquidated.
    pub disposed_book_value: Amount,
    /// Tax residual value of assets sold or liquidated.
    pub disposed_tax_book_value: Amount,
    /// Name of the asset.
    #[serde(rename = "asset$")]
    pub name: String,
}

/// Totals of tax differences: the financial result increases by `increase` and decreases by
/// `decrease`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "AssetsTaxDifferences")]
pub struct TaxDifferences {
    pub accounting_depreciation: Amount,
    pub tax_depreciation: Amount,
    pub disposed_book_value: Amount,
    pub disposed_tax_book_value: Amount,
    /// + accounting depreciation + accounting residual value of disposed assets (п. 138.1).
    pub increase: Amount,
    /// − tax depreciation − tax residual value of disposed assets (п. 138.2).
    pub decrease: Amount,
    /// `increase − decrease`.
    pub net: Amount,
    pub rows: Vec<TaxDifferenceRow>,
}

/// Tax differences of an organization for dates `from..=to`, with the names of the assets.
pub fn tax_differences(
    ctx: &dyn PostingReads,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<TaxDifferences> {
    fn row(rows: &mut BTreeMap<Id, TaxDifferenceRow>, asset: Id) -> &mut TaxDifferenceRow {
        rows.entry(asset).or_insert_with(|| TaxDifferenceRow {
            asset,
            accounting_depreciation: Amount::ZERO,
            tax_depreciation: Amount::ZERO,
            disposed_book_value: Amount::ZERO,
            disposed_tax_book_value: Amount::ZERO,
            name: String::new(),
        })
    }
    let mut rows: BTreeMap<Id, TaxDifferenceRow> = BTreeMap::new();
    for e in depreciation_entries(ctx, org, from, to)? {
        let what = "аналітика «Основний засіб» проводки";
        if let Some(asset) = engine::stored_id(e.entry.cr_sub[0].as_deref(), what)? {
            row(&mut rows, asset).accounting_depreciation += e.entry.amount;
        }
    }
    for m in tax_accruals(ctx, org, from, to)? {
        let r = TaxRecord::of(&m)?;
        let v = r.amount;
        row(&mut rows, r.asset.id()).tax_depreciation += if m.sign < 0 { -v } else { v };
    }
    // The tax residual value leaves the register at a disposal (row 1.2.2), for an asset in use and
    // for one held for sale alike: the reclassification to 286 does not move it (п. 138.2 абз. 3
    // ПКУ).
    let mut disposal_docs: Vec<Id> = Vec::new();
    let in_range = |op: TaxOp| {
        MovementQuery::new(TaxRecord::CODE, *org)
            .filter(TaxRecord::filter(None, Some(op)))
            .after(MomentBound::start_of_day(from))
            .through(MomentBound::end_of_day(to))
    };
    let mut tax_out: BTreeMap<Id, TaxCost> = BTreeMap::new();
    for m in ctx.movements(&in_range(TaxOp::Disposal))? {
        let r = TaxRecord::of(&m)?;
        let residual = TaxCost::new(r.cost - r.amount);
        *tax_out.entry(r.asset.id()).or_default() += if m.sign < 0 { residual } else { -residual };
        if !disposal_docs.contains(&m.recorder_id) {
            disposal_docs.push(m.recorder_id);
        }
    }
    // For an asset disposed of from 286, the book residual value (row 1.1.2) is the amount that the
    // register took at the reclassification and gives back at the disposal (the operation
    // `HELD_FOR_SALE` of the disposal document). It is the residual value of the fixed asset on the
    // day it moved to 286, not the balance of 286 after the valuation (Dt 946 / Ct 719 give no
    // differences). The reclassification itself (a receipt of the amount) gives none.
    let mut book_out: BTreeMap<Id, BookCost> = BTreeMap::new();
    let mut from_286: Vec<(Id, Id)> = Vec::new();
    for m in ctx.movements(&in_range(TaxOp::HeldForSale))? {
        if !disposal_docs.contains(&m.recorder_id) {
            continue;
        }
        let r = TaxRecord::of(&m)?;
        *book_out.entry(r.asset.id()).or_default() += if m.sign < 0 { r.book } else { -r.book };
        from_286.push((m.recorder_id, r.asset.id()));
    }
    // For an asset disposed of from use, the residual value is what the disposal document writes
    // off to expenses: the credit of the asset account, or of 286 if the document moves the asset
    // there itself (a sale), without the accumulated depreciation and the transfer to 286.
    for doc in disposal_docs {
        for e in ctx.recorder_entries(&doc)? {
            let what = "аналітика «Основний засіб» проводки";
            let Some(asset) = engine::stored_id(e.entry.cr_sub[0].as_deref(), what)? else {
                continue;
            };
            if from_286.contains(&(doc, asset)) {
                continue;
            }
            if is_residual_write_off(&e.entry.dr, &e.entry.cr) {
                *book_out.entry(asset).or_default() += BookCost::new(e.entry.amount);
            }
        }
    }
    for (asset, book) in book_out {
        row(&mut rows, asset).disposed_book_value += book.amount();
    }
    for (asset, tax) in tax_out {
        row(&mut rows, asset).disposed_tax_book_value += tax.amount();
    }
    // Library funds and low-value assets (groups 10, 11) are not fixed assets of ПКУ пп. 14.1.138:
    // there are no differences of п. 138.1, 138.2 for them, and the expense stays as in accounting.
    let mut kept: BTreeMap<Id, TaxDifferenceRow> = BTreeMap::new();
    for (id, r) in rows {
        if !load_card(ctx, &id)?.tax_group.outside_tax_differences() {
            kept.insert(id, r);
        }
    }
    let names = ctx.names();
    let mut rows: Vec<TaxDifferenceRow> = kept.into_values().collect();
    for r in &mut rows {
        r.name = names.get(&r.asset.to_string());
    }
    let sum = |f: fn(&TaxDifferenceRow) -> Amount| rows.iter().map(f).sum::<Amount>();
    let accounting_depreciation = sum(|r| r.accounting_depreciation);
    let tax_depreciation = sum(|r| r.tax_depreciation);
    let disposed_book_value = sum(|r| r.disposed_book_value);
    let disposed_tax_book_value = sum(|r| r.disposed_tax_book_value);
    let increase = accounting_depreciation + disposed_book_value;
    let decrease = tax_depreciation + disposed_tax_book_value;
    Ok(TaxDifferences {
        accounting_depreciation,
        tax_depreciation,
        disposed_book_value,
        disposed_tax_book_value,
        increase,
        decrease,
        net: increase - decrease,
        rows,
    })
}

/// [`tax_differences`] of the method `assets.taxDifferences.get`: the organization must exist and
/// the range must not be reversed.
pub fn tax_differences_checked(
    read: &dyn PostingReads,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<TaxDifferences> {
    require_org(read, org)?;
    if from > to {
        return Err(Error::field("from", "Початок періоду пізніший за кінець"));
    }
    tax_differences(read, org, from, to)
}

/// Whether an entry of a disposal document writes off the residual value of an asset.
fn is_residual_write_off(dr: &str, cr: &str) -> bool {
    let from_asset = asset_class(cr).is_some() || HELD_ACCOUNT.is(cr);
    from_asset && !dr.starts_with(DEPRECIATION_ROOT.code()) && !HELD_ACCOUNT.is(dr)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn residual_write_offs_of_disposal_documents() {
        // Sale of an asset in use through 286: only Dt 943 Ct 286 is the residual value.
        assert!(!is_residual_write_off("131", "104"));
        assert!(!is_residual_write_off("286", "104"));
        assert!(is_residual_write_off("943", "286"));
        // liquidation
        assert!(is_residual_write_off("976", "104"));
        assert!(is_residual_write_off("976", "286"));
        assert!(!is_residual_write_off("133", "122"));
        // The rest of a low-value asset and the sale proceeds are not residual-value write-offs.
        assert!(!is_residual_write_off("92", "132"));
        assert!(!is_residual_write_off("377", "712"));
    }
}
