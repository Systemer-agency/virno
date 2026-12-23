//! `assets.depreciation.preview`: what the closing step `assets.depreciation` would accrue for a
//! month, without writing it (П(С)БО 7 п. 26; ПКУ п. 138.3): the same calculation
//! ([`compute_period`]) with its diagnostics.

use engine::prelude::*;
use schemars::JsonSchema;
use serde::Serialize;

use super::require_org;
use crate::closing::depreciation::period::compute_period;
use crate::domain::method::Method;

/// A month's depreciation as the closing step would accrue it.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "AssetsDepreciationPreview")]
pub struct DepreciationMonth {
    pub period: Period,
    pub rows: Vec<PreviewRow>,
    pub totals: PreviewTotals,
    /// The step's diagnostics: an invalid card, no output for the production method, capital
    /// investments not commissioned, balances entered without the module documents, the month
    /// summary (the shared schema `Diagnostic`).
    pub diagnostics: Vec<Diagnostic>,
}

/// One asset depreciated in the month.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "AssetsDepreciationPreviewRow")]
pub struct PreviewRow {
    pub asset: Id,
    #[serde(rename = "asset$")]
    pub asset_name: String,
    pub inventory_number: String,
    /// Accounting depreciation method of the card (its current estimates).
    #[schemars(extend("enum" = <Method as engine::codes::CodeEnum>::CODES))]
    pub method: &'static str,
    #[serde(rename = "method$")]
    pub method_label: &'static str,
    pub expense_account: String,
    /// Months of depreciation including this one.
    pub months_used: u32,
    /// Initial cost before the month's depreciation.
    pub cost: Amount,
    pub accumulated_before: Amount,
    /// Accounting depreciation of the month (Dt expense account Ct 131/132/133).
    pub accounting: Amount,
    pub tax_cost: Amount,
    pub tax_accumulated_before: Amount,
    /// Tax depreciation of the month (`assets.tax_depreciation`).
    pub tax: Amount,
}

/// Totals of the month.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "AssetsDepreciationPreviewTotals")]
pub struct PreviewTotals {
    pub accounting: Amount,
    pub tax: Amount,
}

/// What the depreciation closing step would accrue for a month (`assets.depreciation.preview`).
pub fn depreciation_preview(
    read: &ReadCtx<'_>,
    org: &Id,
    period: Period,
) -> Result<DepreciationMonth> {
    require_org(read, org)?;
    let calc = compute_period(read, org, period)?;
    let rows = calc
        .rows
        .iter()
        .map(|r| PreviewRow {
            asset: r.card.id.id(),
            asset_name: r.card.name.clone(),
            inventory_number: r.card.inventory_number.clone(),
            method: r.card.method.code(),
            method_label: r.card.method.label(),
            expense_account: r.card.for_period(period).expense.account.code().to_string(),
            months_used: r.months,
            cost: r.before.cost,
            accumulated_before: r.before.accumulated,
            accounting: r.accounting,
            tax_cost: r.before.tax_cost,
            tax_accumulated_before: r.before.tax_accumulated,
            tax: r.tax,
        })
        .collect();
    // The warnings that the step gets from the registry for the month (one check: the rules of the
    // asset accounts and of the capital investments, `crate::rules::ledger_state`).
    let mut diagnostics = calc.diagnostics.clone();
    let at = MomentBound::end_of_day(period.last_day());
    let registry = read.app().rule_registry();
    for (code, f) in crate::rules::ledger_state::findings(read, org, at)? {
        diagnostics.push(Diagnostic::of_registered_finding(
            registry,
            Severity::Warning,
            code,
            &f,
        )?);
    }
    Ok(DepreciationMonth {
        period,
        rows,
        totals: PreviewTotals {
            accounting: calc.total_accounting(),
            tax: calc.total_tax(),
        },
        diagnostics,
    })
}
