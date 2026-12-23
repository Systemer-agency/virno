//! The depreciation accrued within a range: the accounting entries (credit of 13x except the
//! opening balances, transfers and revaluations) and the tax accruals of `assets.tax_depreciation`.
//! Read by the report `assets.depreciation_sheet` and the tax differences of the profit tax.

use engine::prelude::*;

use engine::acc;

use crate::model::accounts::DEPRECIATION_ROOT;
use crate::registers::{TaxOp, TaxRecord};

/// Accounting depreciation entries in a range: the credit of 13x except opening balances (Dt 00),
/// transfers within 13x and the revaluation of the accumulated depreciation against equity (Dt 41x
/// Ct 13x, П(С)БО 7 п. 16–18). The revaluation is not accrued depreciation and not a tax difference
/// of ПКУ пп. 138.1.
pub fn depreciation_entries(
    ctx: &dyn PostingReads,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<Vec<StoredGlEntry>> {
    Ok(ctx
        .gl_entries(&EntryQuery {
            org: Some(*org),
            from: Some(from),
            to: Some(to),
            cr: Some(DEPRECIATION_ROOT.to_string()),
            ..Default::default()
        })?
        .into_iter()
        .filter(|e| {
            e.entry.dr != acc::OPENING_BALANCES.code()
                && !e.entry.dr.starts_with(DEPRECIATION_ROOT.code())
                && !e.entry.dr.starts_with(acc::REVALUATION_CAPITAL.code())
        })
        .collect())
}

/// Tax depreciation accruals in a range.
pub fn tax_accruals(
    ctx: &dyn PostingReads,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<Vec<StoredMovement>> {
    ctx.movements(
        &MovementQuery::new(TaxRecord::CODE, *org)
            .filter(TaxRecord::filter(None, Some(TaxOp::Accrual)))
            .after(MomentBound::start_of_day(from))
            .through(MomentBound::end_of_day(to)),
    )
}
