//! The reporting rules (level L4): the controls of the financial statements as rules of the
//! registry, template Т9 `FormLine` over the computed forms. The approval of the statements
//! (`statements.approve`, gate [`Gate::Approve`]) asks the registry for the rules of the area
//! [`REPORTING`] and refuses while any of them reports an error; the closing (`final_checks`) asks
//! for those of the gate of the closing (the balance sheet balances); `integrity.start` judges the
//! statements of every closed year.
//!
//! * [`balance`] — `statements.bs_assets_eq_liabilities` (B1: 1300 = 1900, by the totals the
//!   closing reads, `Cl·Bus` and the approval);
//! * [`package_rules`] — the controls of the set of an enterprise (`queries::package`: X1–X12) and
//!   the errors of the forms (the control relations of the editions, the negative assets, the
//!   comparatives to split), one rule per control family.
//!
//! **Which dates.** For a check of exactly one month (the approval of the statements for the period
//! ending `to` calls `check_rules` for the month of `to`, and so does the closing step), the date
//! is the end of that month. For any other area (`integrity.start`): for the rules of the approval,
//! the end of every period whose approved statements are current (not changed since and not
//! superseded: the approval judged them, and the rule keeps them valid; statements not yet approved
//! are judged when they are approved); for the balance sheet, the end of every closed month.

pub mod balance;
pub mod package_rules;

use chrono::NaiveDate;
use engine::prelude::*;
use engine::{Area, CheckCtx};

/// The area of the reporting rules (`RuleMeta::area`).
pub const REPORTING: &str = "reporting";

/// The edition of НП(С)БО 1 that the references were checked against.
pub(crate) const RNP1: kernel::trace::Redaction = (2025, 12, 23);
/// The program version that introduced the rules.
pub(crate) const SINCE: &str = "0.5.0";

/// Which dates a rule of the reporting judges outside a one-month check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dates {
    /// The ends of the closed months (the balance sheet, the rule of the closing).
    Closed,
    /// The ends of the periods with current approved statements (the rules of the approval).
    Approved,
}

/// The reporting dates of a check (see the module documentation); none for an organization
/// that does not report by НП(С)БО (a sole proprietor).
pub(crate) fn reporting_dates(
    ctx: &CheckCtx<'_>,
    org: &Id,
    area: &Area,
    dates: Dates,
) -> Result<Vec<NaiveDate>> {
    let legal = crate::queries::run::ensure_legal_entity(&ctx.read, org);
    if engine::unless_refused(legal)?.is_none() {
        return Ok(Vec::new());
    }
    if let (Some(from), Some(to)) = (area.from, area.to) {
        let month = Period::of(to);
        if from == month.first_day() && to == month.last_day() {
            return Ok(vec![to]);
        }
    }
    let in_area = |d: NaiveDate| area.from.is_none_or(|f| d >= f) && area.to.is_none_or(|t| d <= t);
    Ok(match dates {
        Dates::Closed => engine::closing::closing_months_in(ctx, org, area)?
            .into_iter()
            .map(|(p, _)| p.last_day())
            .collect(),
        Dates::Approved => {
            let mut out = Vec::new();
            for run in crate::queries::store::runs(&ctx.read, org, None)? {
                let period = Period::new(run.period_year, run.period_month)
                    .map_err(|e| Error::internal(e.to_string()))?;
                let status = crate::queries::package::effective_status(&ctx.read, org, &run)?;
                let date = period.last_day();
                if status.in_force() && in_area(date) && !out.contains(&date) {
                    out.push(date);
                }
            }
            out.sort();
            out
        }
    })
}

/// Whether the check is one month (the approval, the closing): an error of the computation is
/// the error of that call, not a finding.
pub(crate) fn strict(area: &Area) -> bool {
    matches!((area.from, area.to), (Some(f), Some(t)) if Period::of(f) == Period::of(t))
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    balance::register(m);
    package_rules::register(m);
}
