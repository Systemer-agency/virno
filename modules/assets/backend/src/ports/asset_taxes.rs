//! The provider of `engine::ports::AssetTaxes` for the profit tax and the deferred tax of the
//! closing module: the carrying amounts and tax bases of the assets on a date
//! ([`crate::queries::tax_bases`], as `assets.taxBase.list`) and the tax differences for a period,
//! namely those of depreciation ([`crate::queries::tax_differences`], as
//! `assets.taxDifferences.get`), of the write-down, the revaluation and the impairment
//! ([`crate::queries::revaluation_differences`]), and both by tax group
//! ([`crate::queries::tax_groups`], the appendix АМ).

use engine::ports::{
    AssetTaxBase, AssetTaxes, DepreciationDifferences, RevaluationDifferences, TaxGroupFigures,
};
use engine::prelude::*;

use crate::queries::revaluation_differences::revaluation_differences;
use crate::queries::tax_bases::tax_bases;
use crate::queries::tax_differences::tax_differences_checked;
use crate::queries::tax_groups;

/// [`AssetTaxes`] over the cards and the registers of the module.
pub struct TaxesPort;

impl AssetTaxes for TaxesPort {
    fn tax_bases(&self, ctx: &dyn PostingReads, org: &Id, date: Date) -> Result<Vec<AssetTaxBase>> {
        Ok(tax_bases(ctx, org, date)?
            .rows
            .into_iter()
            .map(|r| AssetTaxBase {
                carrying_amount: r.carrying_amount,
                tax_base: r.tax_base,
            })
            .collect())
    }

    fn depreciation_differences(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        from: Date,
        to: Date,
    ) -> Result<DepreciationDifferences> {
        let d = tax_differences_checked(ctx, org, from, to)?;
        Ok(DepreciationDifferences {
            accounting_depreciation: d.accounting_depreciation,
            tax_depreciation: d.tax_depreciation,
            disposed_book_value: d.disposed_book_value,
            disposed_tax_book_value: d.disposed_tax_book_value,
        })
    }

    fn revaluation_differences(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        from: Date,
        to: Date,
    ) -> Result<RevaluationDifferences> {
        revaluation_differences(ctx, org, from, to)
    }

    fn by_tax_group(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        from: Date,
        to: Date,
    ) -> Result<Vec<TaxGroupFigures>> {
        tax_groups::by_tax_group(ctx, org, from, to)
    }
}
