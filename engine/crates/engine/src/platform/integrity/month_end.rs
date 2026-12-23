//! Month-end account balances, read once per check ([`CheckCtx::account_balance`]). The state rules
//! of the closing and of the settlements judge the balance of the same accounts at the end of every
//! month of the books (the revaluation of the currency accounts, the signs of the advance accounts,
//! the split of a debt and an advance). [`ReadCtx::account_balance`] scans the entries of an
//! account from its first day for each of those dates. Here they are summed once by month and full
//! detail key (account, subconto, currency), and the balance at the end of a month is the running
//! sum. It is grouped exactly as [`ReadCtx::account_balance`] groups it ([`balance_rows`]), so a
//! rule finds the same balances. The rules of a check only read the database, so the sums stay
//! valid for the whole check.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use chrono::{Datelike, NaiveDate};
use kernel::{Id, MomentBound};

use super::CheckCtx;
use crate::error::Result;
use crate::gl::{AccBalanceRow, AccountQuery};
use crate::platform::ledger::gl::{GroupKey, balance_rows, codes_under};

/// The running sums of one detail key: (`YYYY-MM`, net amount, net quantity, net currency amount)
/// after each month that has an entry, in month order.
type Running = Vec<(String, i64, i64, i64)>;

/// The entries of one account subtree of an organization, summed by month.
struct AccountMonths {
    keys: Vec<(GroupKey, Running)>,
}

/// The sums cached by a check, keyed by (organization, account of the query).
type Memo = RefCell<HashMap<(Id, String), Rc<AccountMonths>>>;

/// The last day of the month of `date`.
fn last_day(date: NaiveDate) -> NaiveDate {
    kernel::dates::last_day_of_month(date)
}

impl CheckCtx<'_> {
    /// [`ReadCtx::account_balance`] for a rule of the check. At the end of the last day of a month
    /// the result comes from the sums of the account, read once per check (an empty account means
    /// every account, as there). For any other bound, or a query filtered by the sources of the
    /// entries, it runs the query itself.
    pub fn account_balance(
        &self,
        org: &Id,
        q: &AccountQuery,
        at: MomentBound,
    ) -> Result<Vec<AccBalanceRow>> {
        let date = at.moment().date;
        let month_end = at == MomentBound::end_of_day(date) && date == last_day(date);
        if !month_end || !q.sources.is_empty() || !q.exclude_sources.is_empty() {
            return self
                .read
                .account_balance_with(org, q, at, None, &self.chart);
        }
        let months = self.account_months(org, &q.account)?;
        let month = format!("{:04}-{:02}", date.year(), date.month());
        let mut detail: BTreeMap<GroupKey, (i64, i64, i64)> = BTreeMap::new();
        for (key, running) in &months.keys {
            if q.sub_filter
                .iter()
                .zip(&key.1)
                .any(|(f, v)| f.as_ref().is_some_and(|f| v.as_ref() != Some(f)))
            {
                continue;
            }
            // The running sums after the last month with an entry up to `month`.
            let n = running.partition_point(|(m, ..)| *m <= month);
            let Some((_, net, qty, cur)) = n.checked_sub(1).map(|i| &running[i]) else {
                continue;
            };
            detail.insert(key.clone(), (*net, *qty, *cur));
        }
        Ok(balance_rows(detail, q, &self.chart))
    }

    /// The monthly sums of the entries of `org` on `account` and its sub-accounts (empty: every
    /// account), read once per check.
    fn account_months(&self, org: &Id, account: &str) -> Result<Rc<AccountMonths>> {
        let memo = self.shared_typed::<Memo>("engine.month_end_balances", Memo::default);
        let key = (*org, account.to_string());
        if let Some(m) = memo.borrow().get(&key) {
            return Ok(Rc::clone(m));
        }
        // An empty account means every account (as `account_balance` reads it).
        let codes = if account.is_empty() {
            Vec::new()
        } else {
            codes_under(&self.chart, account)?
        };
        // Net movement by (detail key, month).
        let mut by_month: BTreeMap<(GroupKey, String), (i64, i64, i64)> = BTreeMap::new();
        for (side, sign) in [("dr", 1i64), ("cr", -1i64)] {
            let accounts = if account.is_empty() {
                format!("{side}_account IS NOT NULL")
            } else {
                format!("{side}_account IN ({})", vec!["?"; codes.len()].join(","))
            };
            let sql = format!(
                "SELECT {side}_account, {side}_sub1, {side}_sub2, {side}_sub3, {side}_currency,
                        substr(date, 1, 7), SUM(amount), SUM(COALESCE({side}_qty, 0)),
                        SUM(COALESCE({side}_cur_amount, 0))
                 FROM led_core_gl_entries WHERE org_id = ? AND {accounts}
                 GROUP BY {side}_account, {side}_sub1, {side}_sub2, {side}_sub3, {side}_currency,
                          substr(date, 1, 7)"
            );
            let mut stmt = self.read.conn().prepare_cached(&sql)?;
            let mut params: Vec<&dyn rusqlite::ToSql> = vec![org];
            params.extend(codes.iter().map(|c| -> &dyn rusqlite::ToSql { c }));
            let rows = stmt.query_map(params.as_slice(), |r| {
                Ok((
                    (
                        r.get::<_, String>(0)?,
                        [r.get(1)?, r.get(2)?, r.get(3)?],
                        r.get::<_, Option<String>>(4)?,
                    ),
                    r.get::<_, String>(5)?,
                    r.get::<_, i64>(6)?,
                    r.get::<_, i64>(7)?,
                    r.get::<_, i64>(8)?,
                ))
            })?;
            for row in rows {
                let (key, month, amount, qty, cur) = row?;
                let e = by_month.entry((key, month)).or_default();
                e.0 += sign * amount;
                e.1 += sign * qty;
                e.2 += sign * cur;
            }
        }
        // Running sums per key (the map is ordered by key, then by month).
        let mut keys: Vec<(GroupKey, Running)> = Vec::new();
        for ((key, month), (net, qty, cur)) in by_month {
            match keys.last_mut() {
                Some((k, running)) if *k == key => {
                    // saturate: the running list of a key is created with its first month (the arm below), so it always has a last element
                    let (_, n, q, c) = running.last().cloned().unwrap_or_default();
                    running.push((month, n + net, q + qty, c + cur));
                }
                _ => keys.push((key, vec![(month, net, qty, cur)])),
            }
        }
        let months = Rc::new(AccountMonths { keys });
        memo.borrow_mut().insert(key, Rc::clone(&months));
        Ok(months)
    }
}
