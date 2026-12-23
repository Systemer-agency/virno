//! General-ledger helpers of the closing steps (Наказ 291 accounts of the result, closing
//! entries, balances by subconto), shared with the steps and the statements of mod-closing.

use std::collections::BTreeMap;

use crate::posting::PostingReads;
use crate::prelude::*;

/// Accounts used by the closing steps (Наказ 291): the chart of accounts constants ([`crate::acc`])
/// under the names the steps use.
pub mod acc {
    /// Overhead (загальновиробничі витрати).
    pub const OVERHEAD: &str = crate::acc::OVERHEADS.code();
    /// Production (direct costs).
    pub const PRODUCTION: &str = crate::acc::PRODUCTION.code();
    /// Cost of sales that receives unallocated overhead (П(С)БО 16, п. 16).
    pub const UNALLOCATED_OVERHEAD: &str = crate::acc::COST_OF_FINISHED_GOODS_SOLD.code();
    /// Sales deductions (returns, discounts after the sale): written off to 791 (Інструкція № 291,
    /// субрахунок 704).
    pub const SALES_DEDUCTIONS: &str = crate::acc::REVENUE_DEDUCTIONS.code();
    /// Operating result.
    pub const RESULT_OPERATING: &str = crate::acc::OPERATING_RESULT.code();
    /// Result of financial operations.
    pub const RESULT_FINANCIAL: &str = crate::acc::FINANCIAL_OPERATIONS_RESULT.code();
    /// Result of other activities.
    pub const RESULT_OTHER: &str = crate::acc::OTHER_ACTIVITIES_RESULT.code();
    /// Financial result (synthetic).
    pub const RESULT: &str = crate::acc::FINANCIAL_RESULTS.code();
    /// Profit tax expense (synthetic and leaf).
    pub const PROFIT_TAX_EXPENSE: &str = crate::acc::INCOME_TAX.code();
    pub const PROFIT_TAX_EXPENSE_LEAF: &str = crate::acc::INCOME_TAX_ORDINARY.code();
    /// Tax settlements.
    pub const TAXES: &str = crate::acc::TAXES.code();
    /// Deferred tax assets (П(С)БО 17).
    pub const DEFERRED_TAX_ASSET: &str = crate::acc::DEFERRED_TAX_ASSETS.code();
    /// Deferred tax liabilities (П(С)БО 17).
    pub const DEFERRED_TAX_LIABILITY: &str = crate::acc::DEFERRED_TAX_LIABILITIES.code();
    /// Retained earnings (synthetic), profit, loss.
    pub const RETAINED: &str = crate::acc::RETAINED_EARNINGS.code();
    pub const RETAINED_PROFIT: &str = crate::acc::RETAINED_PROFIT.code();
    pub const RETAINED_LOSS: &str = crate::acc::UNCOVERED_LOSSES.code();
    /// Auxiliary account of opening balances.
    pub const OPENING: &str = crate::acc::OPENING_BALANCES.code();
}

/// Synthetic accounts of income closed to class 79 (class 7).
pub const INCOME_ACCOUNTS: [&str; 6] = [
    crate::acc::SALES_REVENUE.code(),
    crate::acc::OTHER_OPERATING_INCOME.code(),
    crate::acc::EQUITY_PARTICIPATION_INCOME.code(),
    crate::acc::OTHER_FINANCIAL_INCOME.code(),
    crate::acc::OTHER_INCOME.code(),
    crate::acc::INSURANCE_PAYMENTS.code(),
];
/// Synthetic accounts of expenses closed to class 79 (class 9 without 91 and 98).
pub const EXPENSE_ACCOUNTS: [&str; 7] = [
    crate::acc::COST_OF_SALES.code(),
    crate::acc::ADMINISTRATIVE_EXPENSES.code(),
    crate::acc::SELLING_EXPENSES.code(),
    crate::acc::OTHER_OPERATING_EXPENSES.code(),
    crate::acc::FINANCIAL_EXPENSES.code(),
    crate::acc::EQUITY_PARTICIPATION_LOSSES.code(),
    crate::acc::OTHER_EXPENSES.code(),
];

/// The key of a balance: the leaf account and the side as read (the three slots, the cost object,
/// the set). A closing entry closes each row on its own, a debit balance by a credit and a credit
/// balance by a debit, so every analytical row of the account closes to 0,00, not only its total
/// (Закон № 996-XIV ст. 9 ч. 3).
pub type BalanceKey = (String, crate::gl::CarriedSide);

/// Balance at the end of a period (after every document and closing movement of its last day).
pub fn end_of(period: Period) -> MomentBound {
    MomentBound::end_of_day(period.last_day())
}

/// Sub-account of class 79 that receives the result of an account (Інструкція до Наказу 291):
/// operating activity → 791, financial operations → 792, other activity → 793.
pub fn result_account(chart: &Chart, account: &str) -> &'static str {
    let of = crate::platform::typed::Account::stored(account);
    let target = if crate::acc::FINANCIAL_OPERATIONS.covers(&of) {
        acc::RESULT_FINANCIAL
    } else if crate::acc::OTHER_ACTIVITIES.covers(&of) {
        acc::RESULT_OTHER
    } else {
        acc::RESULT_OPERATING
    };
    if chart.get(target).is_some() {
        target
    } else {
        acc::RESULT_OPERATING
    }
}

/// Subconto values as strings for [`GlEntry::dr_subs`] / [`GlEntry::cr_subs`].
pub fn subs(sub: &[Option<String>; 3]) -> impl Iterator<Item = String> + '_ {
    // saturate: a blank subconto is an empty value in the entry
    sub.iter().map(|s| s.clone().unwrap_or_default())
}

/// The entry that zeroes the balance `net` (debit − credit) of `account` on side `side` (as read:
/// slots, cost object, set) against `target`. The `target` side carries nothing (79, 44x: the
/// «None» ceiling of the analytics R). Returns `None` for a zero balance.
pub fn closing_entry(
    account: &str,
    side: &crate::gl::CarriedSide,
    net: Amount,
    target: &str,
    content: impl Into<String>,
) -> Option<GlEntry> {
    if net.is_zero() {
        return None;
    }
    let entry = if net.is_negative() {
        GlEntry::between(
            crate::typed::Account::stored(account),
            crate::typed::Account::stored(target),
            -net,
        )
        .dr_carried(side)
    } else {
        GlEntry::between(
            crate::typed::Account::stored(target),
            crate::typed::Account::stored(account),
            net,
        )
        .cr_carried(side)
    };
    Some(entry.content(content))
}

/// Net balances (debit − credit) of an account subtree by leaf account and side, where the side is
/// the slots, the cost object and the set ([`crate::ReadCtx::account_balance_by_side`]).
pub fn net_by_side(
    ctx: &dyn PostingReads,
    org: &Id,
    account: &str,
    at: MomentBound,
) -> Result<BTreeMap<BalanceKey, Amount>> {
    let mut out: BTreeMap<BalanceKey, Amount> = BTreeMap::new();
    for row in ctx.account_balance_by_side(org, &AccountQuery::new(account), at)? {
        *out.entry((row.account, row.side)).or_default() += row.net;
    }
    out.retain(|_, v| !v.is_zero());
    Ok(out)
}

/// Net balance (debit − credit) of an account subtree; zero when the account is not in the chart.
pub fn net_or_zero(
    ctx: &dyn PostingReads,
    org: &Id,
    account: &str,
    at: MomentBound,
) -> Result<Amount> {
    if ctx.account(account)?.is_none() {
        return Ok(Amount::ZERO);
    }
    ctx.account_net(org, &AccountQuery::new(account), at)
}

/// Turnovers of an account subtree for `from..=to` against corresponding accounts, as net
/// credit − debit, ignoring entries whose corresponding account starts with one of `skip`.
pub fn net_credit_turnover_excluding(
    ctx: &dyn PostingReads,
    org: &Id,
    account: &str,
    from: Date,
    to: Date,
    skip: &[&str],
) -> Result<Amount> {
    if ctx.account(account)?.is_none() {
        return Ok(Amount::ZERO);
    }
    Ok(ctx
        .corr_turnovers(org, account, from, to)?
        .iter()
        .filter(|r| !skip.iter().any(|s| r.corr.starts_with(s)))
        .map(|r| r.cr - r.dr)
        .sum())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::amount;

    #[test]
    fn result_account_by_activity() {
        let chart = Chart::from_accounts(crate::accounts::chart_291());
        assert_eq!(result_account(&chart, "702"), "791");
        assert_eq!(result_account(&chart, "714"), "791");
        assert_eq!(result_account(&chart, "902"), "791");
        assert_eq!(result_account(&chart, "945"), "791");
        assert_eq!(result_account(&chart, "732"), "792");
        assert_eq!(result_account(&chart, "951"), "792");
        assert_eq!(result_account(&chart, "961"), "792");
        assert_eq!(result_account(&chart, "746"), "793");
        assert_eq!(result_account(&chart, "976"), "793");
        assert_eq!(result_account(&chart, "981"), "791");
        // A chart without 792/793 falls back to 791.
        let reduced: Vec<Account> = crate::accounts::chart_291()
            .into_iter()
            .filter(|a| a.code != "792" && a.code != "793")
            .collect();
        let reduced = Chart::from_accounts(reduced);
        assert_eq!(result_account(&reduced, "732"), "791");
        assert_eq!(result_account(&reduced, "976"), "791");
    }

    #[test]
    fn closing_entry_sides() {
        let sub = crate::gl::CarriedSide::plain([Some("item".to_string()), None, None]);
        // Credit balance 1 200.00 on 702 → Dt 702 Кт 791.
        let e = closing_entry("702", &sub, amount("-1200"), "791", "x").unwrap();
        assert_eq!((e.dr.as_str(), e.cr.as_str()), ("702", "791"));
        assert_eq!(e.amount, amount("1200"));
        assert_eq!(e.dr_sub[0].as_deref(), Some("item"));
        assert_eq!(e.cr_sub[0], None);
        // Debit balance 300.00 on 92 → Dt 791 Кт 92.
        let e = closing_entry("92", &sub, amount("300"), "791", "x").unwrap();
        assert_eq!((e.dr.as_str(), e.cr.as_str()), ("791", "92"));
        assert_eq!(e.amount, amount("300"));
        assert_eq!(e.cr_sub[0].as_deref(), Some("item"));
        assert!(closing_entry("92", &sub, Amount::ZERO, "791", "x").is_none());
    }
}
