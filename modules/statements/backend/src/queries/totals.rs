//! The totals of the line forms under the edition in force by the accounting policy: the balance
//! sheet (form 1-м) at the end of a day and the income statement (form 2-м) of a period. The
//! closing reads them through the ports of the core ([`crate::ports`]) and the year-closing checks
//! ([`crate::closing::statement_checks`]).

use chrono::NaiveDate;
use engine::prelude::*;

use crate::model::forms::bs;
use crate::model::{edition, policy};
use crate::queries::compute::{self, StatementColumn};

fn balance_edition(
    ctx: &dyn PostingReads,
    org: &Id,
    date: NaiveDate,
) -> Result<&'static edition::Edition> {
    let policy = policy::StatementsPolicy::of(&ctx.policy(org, date)?)?;
    edition::select("1-м", date, policy.edition_for("1-м")).map_err(Error::business)
}

/// Balance sheet values (form 1-м) at the end of `date`. Used by the closing steps (the
/// assets equal the equity and liabilities), any organization kind.
pub fn compute_balance_sheet(
    ctx: &dyn PostingReads,
    org: &Id,
    date: NaiveDate,
) -> Result<StatementColumn> {
    let ed = balance_edition(ctx, org, date)?;
    compute::balance(ctx, org, date, ed)
}

/// [`compute_balance_sheet`] with the account balances read by `balance` (the month-end balances of
/// a check, `statements.bs_assets_eq_liabilities`).
pub fn compute_balance_sheet_by(
    ctx: &ReadCtx<'_>,
    org: &Id,
    date: NaiveDate,
    balance: &compute::Balances<'_>,
) -> Result<StatementColumn> {
    let ed = balance_edition(ctx, org, date)?;
    compute::balance_by(ctx, org, date, ed, balance)
}

/// Totals of the balance sheet at the end of `date`: (assets 1300, equity and liabilities 1900).
pub fn balance_sheet_totals(
    ctx: &dyn PostingReads,
    org: &Id,
    date: NaiveDate,
) -> Result<(Amount, Amount)> {
    let col = compute_balance_sheet(ctx, org, date)?;
    Ok((col.line(&bs::ASSETS), col.line(&bs::EQUITY_AND_LIABILITIES)))
}

/// Income statement (form 2-м) values for `from..=to`, without the closing entries against
/// 79: 2280 (income), 2285 (expenses), 2290 (result before tax) for the profit tax step.
pub fn compute_income_statement(
    ctx: &dyn PostingReads,
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<StatementColumn> {
    let policy = policy::StatementsPolicy::of(&ctx.policy(org, to)?)?;
    let ed = edition::select("2-м", to, policy.edition_for("2-м")).map_err(Error::business)?;
    compute::income(ctx, org, from, to, ed, &policy)
}

/// «Чистий дохід від реалізації продукції (товарів, робіт, послуг)» of a period, line 2000 of form
/// 2 (2-м): the turnovers of 70 without VAT and excise, less returns without their VAT (МР № 433
/// п. 3.2; НП(С)БО 15 п. 10), from the movements of the period. It is the single value shared by
/// the forms: № 1-підприємництво reconciles its revenue with it, and only [`net_revenue`] makes a
/// value of this type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct NetRevenue(Amount);

impl NetRevenue {
    pub fn amount(self) -> Amount {
        self.0
    }
}

/// [`NetRevenue`] of `from..=to`.
pub fn net_revenue(
    ctx: &dyn PostingReads,
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<NetRevenue> {
    let col = compute_income_statement(ctx, org, from, to)?;
    Ok(NetRevenue(col.line(&crate::model::forms::is::REVENUE)))
}
