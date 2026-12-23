//! Reports of the module, with drill-down to the account cards and the documents: one report
//! per file; a report with a print form is a folder with `print/` (the card of an asset and its
//! inventory card ОЗ-6 / НА-2).
//!
//! * [`assets.list`] — «Відомість необоротних активів» on a date;
//! * [`assets.depreciation_sheet`] — «Відомість нарахування амортизації» for a period;
//! * [`assets.card`] — «Картка необоротного активу» (the history of one asset);
//! * [`assets.movement`] — «Рух необоротних активів», sections I–II of form № 5.

pub mod asset_card;
pub mod asset_list;
pub mod asset_movement;
pub mod depreciation_sheet;

use std::collections::BTreeMap;

use engine::prelude::*;
use engine::typed::ReportParams;

/// The organization and period of a report of the module: the core's structure for the parameters
/// of `engine::report::period_params` (used with `#[field(flatten)]` in the parameters of a
/// report).
pub use engine::report::PeriodParams;

/// The parameters of a call of a report: an object (or none), read as the structure `P`.
pub(crate) fn read_params<P: ReportParams>(params: &Value) -> Result<P> {
    P::read(&engine::report::params_object(params)?)
}

/// Registers the reports in the order of `meta.reports`, then the print form of the card.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.report(asset_list::AssetList);
    m.report(depreciation_sheet::DepreciationSheet);
    m.report(asset_card::AssetCardReport);
    m.report(asset_movement::AssetMovementReport)
        .place(crate::model::SECTION, 40);
    asset_card::register_print_forms(m);
}

pub(crate) fn year_start(d: Date) -> Date {
    kernel::dates::first_day_of_year(d)
}

pub(crate) fn account_label(ctx: &ReadCtx<'_>, code: &str) -> Result<String> {
    Ok(match ctx.account(code)? {
        Some(a) => format!("{} {}", a.code, a.name),
        None => code.to_string(),
    })
}

pub(crate) fn add(totals: &mut BTreeMap<&'static str, Amount>, key: &'static str, v: Amount) {
    *totals.entry(key).or_default() += v;
}

pub(crate) fn put_amounts(
    mut row: ReportRow,
    values: &BTreeMap<&'static str, Amount>,
) -> ReportRow {
    for (k, v) in values {
        row = row.amount(k, *v);
    }
    row
}
