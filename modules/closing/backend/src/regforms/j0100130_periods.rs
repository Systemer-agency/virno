//! The periods for which the organization files the profit tax return J0100130: the rule of the
//! reporting calendar (`regforms::FormPackage::filed_for`), the same one that `j0100130::fill`
//! applies.

use chrono::Datelike;
use engine::prelude::*;
use regforms::TaxPeriodKind;

use crate::queries::profit_tax_regime::regime;

/// Whether the organization files the return for `period` (the reporting calendar), by the rule of
/// `j0100130::fill`: the year always; a quarter, a half-year or nine months only for a quarterly
/// payer (п. 137.4, 137.5 ПКУ, the policy), for a Дія Сіті resident on the special conditions whose
/// tax period is a quarter, or with the period that ends with the quarter of the loss of the status
/// (пп. 137.10.8 «б»).
pub(super) fn files_period(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: &regforms::ReportPeriod,
) -> Result<bool> {
    if period.kind() == TaxPeriodKind::Year {
        return Ok(true);
    }
    let end = period.last_day();
    let part = crate::queries::capital_tax::regime_period_of(ctx, org, end)?;
    if part.special {
        let yearly = crate::queries::capital_tax::tax_period(ctx, end)?
            == crate::queries::capital_tax::CapitalTaxPeriod::Year;
        let loss_end = part.to == end && !part.to_year_end();
        return Ok(!yearly || loss_end);
    }
    Ok(!regime(ctx, org, end.year())?.yearly())
}
