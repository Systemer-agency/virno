//! Account balances and turnovers for the trial balance (ОСВ) from the monthly totals («ОСВ за
//! O(рахунків)»): the opening balance at the start of a period, the turnovers of the period and the
//! closing balance at its end, for each account of the entries, without the subconto.
//!
//! [`ReadCtx::account_saldo`] adds up `drv_core_gl_totals` for every whole month: the months before
//! the period give the opening balance, the months inside it the turnovers. Entries are read only
//! for a month that the period cuts (its first and last month). An active-passive account whose
//! balance is expanded by subconto or currency (`split_balance` per debtor and creditor, наказ
//! Мінфіну № 356 п. 13: сальдо розгорнуте) cannot be expanded from the totals of the account: its
//! entries are summed by the full detail in one pass. The totals include every row the connection
//! sees, in a write transaction too ([`ReadCtx::folds`], `ledger::folds`). The property test of
//! this module checks that they equal the sum of the entries (`account_saldo_scan`, tests only).

use std::collections::BTreeMap;

use chrono::NaiveDate;
use kernel::{Amount, Id, Period};

use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::platform::ledger::accounts::{AccountKind, Chart};
use crate::platform::ledger::gl::split_scaled;
use crate::platform::ledger::registers::SqlParams;

/// The opening balance, the turnovers and the closing balance of an account.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AccountSaldo {
    pub open_dr: Amount,
    pub open_cr: Amount,
    pub turn_dr: Amount,
    pub turn_cr: Amount,
    pub close_dr: Amount,
    pub close_cr: Amount,
}

impl AccountSaldo {
    pub fn is_zero(&self) -> bool {
        *self == AccountSaldo::default()
    }
}

/// Scaled figures of an account (kopecks): balances as debit − credit, turnovers by side.
#[derive(Debug, Clone, Copy, Default)]
struct Net {
    open: i64,
    turn_dr: i64,
    turn_cr: i64,
}

impl Net {
    fn close(&self) -> i64 {
        self.open + self.turn_dr - self.turn_cr
    }
}

/// Whether the balance of an account is the split of its net balance (an active or passive account;
/// an active-passive account without subconto and currency has one detail key). The write API keeps
/// the entries of an account within its subconto and currency (`check_entry`), and the chart
/// freezes the kind and currency of an account with entries and only appends subconto kinds
/// (`engine.chart_attributes_frozen`), so an account without them now never had an entry with them.
fn collapsed(chart: &Chart, account: &str) -> bool {
    chart.get(account).is_some_and(|a| {
        a.kind != AccountKind::ActivePassive || (a.subconto.is_empty() && !a.currency)
    })
}

fn kind_of(chart: &Chart, account: &str) -> AccountKind {
    chart
        .get(account)
        .map(|a| a.kind)
        .unwrap_or(AccountKind::ActivePassive)
}

/// The codes in the subtree of `account` (every account if it is empty).
fn codes(chart: &Chart, account: &str) -> Result<Option<Vec<String>>> {
    if account.is_empty() {
        return Ok(None);
    }
    chart.require(account)?;
    Ok(Some(
        chart
            .subtree(account)
            .into_iter()
            .map(|a| a.code.clone())
            .collect(),
    ))
}

fn amount(v: i64) -> Amount {
    Amount::from_scaled(v)
}

/// One read of the database in one snapshot: a deferred transaction on a connection in autocommit,
/// rolled back when dropped. Every statement inside sees the same state of the books (WAL), so a
/// balance read from the folds by several statements as «now − the turnovers after» never mixes in
/// a posting committed between them. A read method of the server already is one: a `ReadUseCase`
/// runs in the savepoint of its call (`WriteCtx::probe`, by the construction of its `RpcMethod`).
/// It is not a pool transaction around the message, which would hold the token check in a
/// transaction and so keep the token out of the live-token memory. A reader outside a call (a test,
/// a command) opens the snapshot itself. On a connection already in a transaction it changes
/// nothing.
pub struct ReadSnapshot<'c> {
    conn: &'c rusqlite::Connection,
    began: bool,
}

impl<'c> ReadSnapshot<'c> {
    /// Begins the snapshot on `conn` (does nothing if a transaction is already open).
    pub fn begin(conn: &'c rusqlite::Connection) -> Result<Self> {
        let began = conn.is_autocommit();
        if began {
            // A transaction begins: whatever the buffer of the folds holds belongs to a transaction
            // that ended without a seal (rolled back), and a reader of the snapshot must not flush
            // it.
            crate::platform::ledger::folds::forget(conn);
            conn.execute_batch("BEGIN DEFERRED")?;
        }
        Ok(ReadSnapshot { conn, began })
    }
}

impl Drop for ReadSnapshot<'_> {
    fn drop(&mut self) {
        if self.began && !self.conn.is_autocommit() {
            // A read transaction with nothing to keep; if the rollback fails, the pool's check of
            // the connection state handles it.
            if let Err(e) = self.conn.execute_batch("ROLLBACK") {
                tracing::warn!("знімок читання не закрито: {e}");
            }
        }
    }
}

impl ReadCtx<'_> {
    /// [`ReadCtx::account_saldo`] computed from the entries: the balance at the start of `from`,
    /// the turnovers and the balance at the end of `to` (the queries of the account balance and
    /// turnovers). The property tests compare the folds with it.
    #[cfg(test)]
    pub fn account_saldo_scan(
        &self,
        org: &Id,
        account: &str,
        from: NaiveDate,
        to: NaiveDate,
        chart: &Chart,
    ) -> Result<BTreeMap<String, AccountSaldo>> {
        use crate::platform::ledger::gl::AccountQuery;
        use kernel::MomentBound;
        // A source none of the rows has: the folds do not serve the query, the entries are read.
        let q = AccountQuery::new(account).exclude_source("-");
        let mut out: BTreeMap<String, AccountSaldo> = BTreeMap::new();
        for r in self.account_balance_with(org, &q, MomentBound::start_of_day(from), None, chart)? {
            let s = out.entry(r.account).or_default();
            s.open_dr += r.dr;
            s.open_cr += r.cr;
        }
        for r in self.account_turnovers_with(org, &q, from, to, chart)? {
            let s = out.entry(r.account).or_default();
            s.turn_dr += r.dr;
            s.turn_cr += r.cr;
        }
        for r in self.account_balance_with(org, &q, MomentBound::end_of_day(to), None, chart)? {
            let s = out.entry(r.account).or_default();
            s.close_dr += r.dr;
            s.close_cr += r.cr;
        }
        out.retain(|_, s| !s.is_zero());
        Ok(out)
    }

    /// The trial balance figures for each account of the entries in the subtree of `account` (every
    /// account if empty) for the dates `from..=to`, from the monthly totals including every row the
    /// connection sees ([`ReadCtx::folds`], see the module documentation). Accounts without any
    /// figures are left out.
    pub fn account_saldo(
        &self,
        org: &Id,
        account: &str,
        from: NaiveDate,
        to: NaiveDate,
        chart: &Chart,
    ) -> Result<BTreeMap<String, AccountSaldo>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "account_saldo");
        let folds = self.folds()?;
        let codes = codes(chart, account)?;
        let (first, last) = (Period::of(from), Period::of(to));
        let whole = |p: Period| p.first_day() >= from && p.last_day() <= to;
        let mut nets: BTreeMap<String, Net> = BTreeMap::new();
        // Whole months: those before the period give the opening balance, those inside it the
        // turnovers.
        {
            let mut p = SqlParams::new();
            let o = p.push(*org);
            let up_to = p.push(last.to_string());
            let mut sql = format!(
                "SELECT period, account, dr_amount, cr_amount FROM drv_core_gl_totals
                  WHERE org_id = {o} AND period <= {up_to}"
            );
            if let Some(codes) = &codes {
                sql.push_str(&format!(
                    " AND account IN {}",
                    p.push_list(codes.iter().cloned())
                ));
            }
            let mut stmt = folds.conn().prepare_cached(&sql)?;
            let refs = p.refs();
            let mut rows = stmt.query(refs.as_slice())?;
            let (first_s, last_s) = (first.to_string(), last.to_string());
            while let Some(r) = rows.next()? {
                let period: String = r.get(0)?;
                let account: String = r.get(1)?;
                if !collapsed(chart, &account) {
                    continue;
                }
                let (dr, cr): (i64, i64) = (r.get(2)?, r.get(3)?);
                let cut =
                    (period == first_s && !whole(first)) || (period == last_s && !whole(last));
                if cut {
                    continue;
                }
                let n = nets.entry(account).or_default();
                if period < first_s {
                    n.open += dr - cr;
                } else {
                    n.turn_dr += dr;
                    n.turn_cr += cr;
                }
            }
        }
        // The months the period cuts: their entries.
        let mut cut: Vec<Period> = Vec::new();
        for p in [first, last] {
            if !whole(p) && !cut.contains(&p) {
                cut.push(p);
            }
        }
        for p in cut {
            for side in ["dr", "cr"] {
                let mut q = SqlParams::new();
                let o = q.push(*org);
                let start = q.push(p.first_day());
                let end = q.push(p.last_day());
                let f = q.push(from);
                let t = q.push(to);
                let mut sql = format!(
                    "SELECT {side}_account,
                            SUM(CASE WHEN date < {f} THEN amount ELSE 0 END),
                            SUM(CASE WHEN date >= {f} AND date <= {t} THEN amount ELSE 0 END)
                       FROM led_core_gl_entries
                      WHERE org_id = {o} AND date >= {start} AND date <= {end}"
                );
                match &codes {
                    Some(codes) => sql.push_str(&format!(
                        " AND {side}_account IN {}",
                        q.push_list(codes.iter().cloned())
                    )),
                    None => sql.push_str(&format!(" AND {side}_account IS NOT NULL")),
                }
                sql.push_str(&format!(" GROUP BY {side}_account"));
                let mut stmt = self.conn().prepare_cached(&sql)?;
                let refs = q.refs();
                let mut rows = stmt.query(refs.as_slice())?;
                while let Some(r) = rows.next()? {
                    let account: String = r.get(0)?;
                    if !collapsed(chart, &account) {
                        continue;
                    }
                    let (before, inside): (i64, i64) = (r.get(1)?, r.get(2)?);
                    let n = nets.entry(account).or_default();
                    if side == "dr" {
                        n.open += before;
                        n.turn_dr += inside;
                    } else {
                        n.open -= before;
                        n.turn_cr += inside;
                    }
                }
            }
        }
        let mut out: BTreeMap<String, AccountSaldo> = BTreeMap::new();
        for (account, n) in nets {
            let kind = kind_of(chart, &account);
            let (open_dr, open_cr) = split_scaled(kind, n.open);
            let (close_dr, close_cr) = split_scaled(kind, n.close());
            out.insert(
                account,
                AccountSaldo {
                    open_dr: amount(open_dr),
                    open_cr: amount(open_cr),
                    turn_dr: amount(n.turn_dr),
                    turn_cr: amount(n.turn_cr),
                    close_dr: amount(close_dr),
                    close_cr: amount(close_cr),
                },
            );
        }
        // The active-passive accounts expanded by subconto or currency: their entries by the full
        // detail, in one pass.
        let expanded: Vec<String> = match &codes {
            Some(codes) => codes.clone(),
            None => chart_codes(chart),
        }
        .into_iter()
        .filter(|c| chart.get(c).is_some() && !collapsed(chart, c))
        .collect();
        if !expanded.is_empty() {
            self.expanded_saldo(org, &expanded, from, to, &mut out)?;
        }
        out.retain(|_, s| !s.is_zero());
        Ok(out)
    }

    /// The figures of the active-passive `accounts` expanded by the full detail (account, subconto,
    /// currency): the balance of every detail key is split by its sign.
    fn expanded_saldo(
        &self,
        org: &Id,
        accounts: &[String],
        from: NaiveDate,
        to: NaiveDate,
        out: &mut BTreeMap<String, AccountSaldo>,
    ) -> Result<()> {
        type Detail = (String, [Option<String>; 3], Option<String>);
        let mut detail: BTreeMap<Detail, Net> = BTreeMap::new();
        for side in ["dr", "cr"] {
            let mut p = SqlParams::new();
            let o = p.push(*org);
            let f = p.push(from);
            let t = p.push(to);
            let list = p.push_list(accounts.iter().cloned());
            let sql = format!(
                "SELECT {side}_account, {side}_sub1, {side}_sub2, {side}_sub3, {side}_currency,
                        SUM(CASE WHEN date < {f} THEN amount ELSE 0 END),
                        SUM(CASE WHEN date >= {f} THEN amount ELSE 0 END)
                   FROM led_core_gl_entries
                  WHERE org_id = {o} AND {side}_account IN {list} AND date <= {t}
                  GROUP BY {side}_account, {side}_sub1, {side}_sub2, {side}_sub3, {side}_currency"
            );
            let mut stmt = self.conn().prepare_cached(&sql)?;
            let refs = p.refs();
            let mut rows = stmt.query(refs.as_slice())?;
            while let Some(r) = rows.next()? {
                let key: Detail = (r.get(0)?, [r.get(1)?, r.get(2)?, r.get(3)?], r.get(4)?);
                let (before, inside): (i64, i64) = (r.get(5)?, r.get(6)?);
                let n = detail.entry(key).or_default();
                if side == "dr" {
                    n.open += before;
                    n.turn_dr += inside;
                } else {
                    n.open -= before;
                    n.turn_cr += inside;
                }
            }
        }
        let mut sums: BTreeMap<String, [i64; 6]> = BTreeMap::new();
        for ((account, _, _), n) in detail {
            let (od, oc) = split_scaled(AccountKind::ActivePassive, n.open);
            let (cd, cc) = split_scaled(AccountKind::ActivePassive, n.close());
            let s = sums.entry(account).or_default();
            for (slot, v) in s.iter_mut().zip([od, oc, n.turn_dr, n.turn_cr, cd, cc]) {
                *slot += v;
            }
        }
        for (account, [od, oc, td, tc, cd, cc]) in sums {
            out.insert(
                account,
                AccountSaldo {
                    open_dr: amount(od),
                    open_cr: amount(oc),
                    turn_dr: amount(td),
                    turn_cr: amount(tc),
                    close_dr: amount(cd),
                    close_cr: amount(cc),
                },
            );
        }
        Ok(())
    }
}

/// An account's figures for the snapshot of a closed month: the month's turnovers and the net
/// balance (debit − credit) at its end.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MonthFigures {
    pub turn_dr: Amount,
    pub turn_cr: Amount,
    pub balance: Amount,
}

impl ReadCtx<'_> {
    /// [`MonthFigures`] of every account with entries of `org` up to the end of `period`, summed
    /// from the entries (`account_turnovers` of the month, `account_balance` at its end). An
    /// account whose figures are all zero is left out. The property tests compare the folds with
    /// this.
    #[cfg(test)]
    pub fn month_figures_scan(
        &self,
        org: &Id,
        period: Period,
    ) -> Result<BTreeMap<String, MonthFigures>> {
        use crate::platform::ledger::gl::AccountQuery;
        use kernel::MomentBound;
        let mut out: BTreeMap<String, MonthFigures> = BTreeMap::new();
        let q = AccountQuery::new("").exclude_source("-");
        for r in self.account_turnovers(org, &q, period.first_day(), period.last_day())? {
            let f = out.entry(r.account).or_default();
            f.turn_dr += r.dr;
            f.turn_cr += r.cr;
        }
        for r in self.account_balance(org, &q, MomentBound::end_of_day(period.last_day()))? {
            out.entry(r.account.clone()).or_default().balance += r.net();
        }
        out.retain(|_, f| *f != MonthFigures::default());
        Ok(out)
    }
}

impl ReadCtx<'_> {
    /// [`ReadCtx::month_figures_scan`] computed from the monthly totals (`drv_core_gl_totals` of
    /// the months up to `period`) including every row the connection sees ([`ReadCtx::folds`]: a
    /// write transaction and its dry run too), without reading the entries: the snapshot of a
    /// closing and of its dry run (`closing.impact.start`) reads the account totals by month
    /// instead of the whole ledger. The property test of this module checks that it equals the
    /// scan.
    pub fn month_figures(
        &self,
        org: &Id,
        period: Period,
    ) -> Result<BTreeMap<String, MonthFigures>> {
        let month = period.to_string();
        // Account → [turnover dr, turnover cr, net balance].
        let mut sums: BTreeMap<String, [i64; 3]> = BTreeMap::new();
        let mut add = |account: String, p: &str, dr: i64, cr: i64| {
            if *p > *month.as_str() {
                return;
            }
            let s = sums.entry(account).or_default();
            if p == month {
                s[0] += dr;
                s[1] += cr;
            }
            s[2] += dr - cr;
        };
        {
            let folds = self.folds()?;
            let mut stmt = folds.conn().prepare_cached(
                "SELECT period, account, dr_amount, cr_amount FROM drv_core_gl_totals
                  WHERE org_id = ?1 AND period <= ?2",
            )?;
            let mut rows = stmt.query(rusqlite::params![org, month])?;
            while let Some(r) = rows.next()? {
                let p: String = r.get(0)?;
                add(r.get(1)?, &p, r.get(2)?, r.get(3)?);
            }
        }
        Ok(sums
            .into_iter()
            .map(|(account, [dr, cr, net])| {
                (
                    account,
                    MonthFigures {
                        turn_dr: amount(dr),
                        turn_cr: amount(cr),
                        balance: amount(net),
                    },
                )
            })
            .filter(|(_, f)| *f != MonthFigures::default())
            .collect())
    }
}

/// Every code of the chart.
fn chart_codes(chart: &Chart) -> Vec<String> {
    chart
        .roots()
        .iter()
        .flat_map(|r| chart.subtree(&r.code))
        .map(|a| a.code.clone())
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use chrono::NaiveDate;
    use kernel::{Amount, Currency, Id, Moment, Period};
    use proptest::prelude::*;

    use serde_json::json;

    use crate::gl::GlEntry;
    use crate::platform::ledger::registers::Recorder;
    use crate::testing::{FnDocument, TestApp};
    use crate::{DocumentTypeMeta, MovementSet};

    /// The accounts in the property test: active (301; 312 in currency; 92 by expense item),
    /// passive (441, 701 by item), active-passive collapsed (00), expanded by subconto (361, 685)
    /// and by subconto and currency (372).
    const ACCOUNTS: &[&str] = &["00", "301", "312", "361", "372", "441", "685", "701", "92"];
    const SUBS: &[&str] = &["a", "b", "c"];
    const CURRENCIES: &[&str] = &["USD", "EUR"];

    /// One entry: debit, credit, the day from 2026-01-01, the amount in kopecks, the subconto
    /// and currency picks.
    pub(crate) type Pick = (usize, usize, u32, i64, usize, usize, usize);

    /// A random [`Pick`].
    pub(crate) fn pick() -> impl Strategy<Value = Pick> {
        (
            0..ACCOUNTS.len(),
            0..ACCOUNTS.len(),
            0u32..120,
            1i64..10_000_000,
            0usize..3,
            0usize..3,
            0usize..2,
        )
    }

    fn day(n: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 1, 1).unwrap() + chrono::Days::new(u64::from(n))
    }

    fn entry(t: &TestApp, (d, c, _, amount, s1, s2, cur): Pick) -> Option<GlEntry> {
        let (dr, cr) = (ACCOUNTS[d], ACCOUNTS[c]);
        // The revenue against 44 is a correction of the prior years, refused without its kind
        // (`engine.prior_year_correction_kind`): not an entry of the property.
        if dr == cr || matches!((dr, cr), ("441", "701") | ("701", "441")) {
            return None;
        }
        let chart = t.read(|ctx| ctx.chart());
        let mut e = GlEntry::new(dr, cr, Amount::from_scaled(amount));
        for (side, code, pick) in [("dr", dr, s1), ("cr", cr, s2)] {
            let acc = chart.get(code).expect("account");
            // The first subconto follows the pick, and the others differ from it or are absent (the
            // second subconto of 361 and 685, the contract, is optional): this covers the full
            // detail of the folds.
            let subs: Vec<&str> = (0..acc.subconto.len())
                .map(|i| match (i, pick % SUBS.len()) {
                    (0, p) => SUBS[p],
                    (_, 2) => "",
                    (i, p) => SUBS[(p + i) % SUBS.len()],
                })
                .collect();
            let currency = CURRENCIES[cur % CURRENCIES.len()];
            let cur_amount = Amount::from_scaled(amount / 40);
            e = match side {
                "dr" => {
                    let e = e.dr_subs(subs);
                    if acc.currency {
                        e.dr_cur_read(Currency::parse(currency), cur_amount)
                    } else {
                        e
                    }
                }
                _ => {
                    let e = e.cr_subs(subs);
                    if acc.currency {
                        e.cr_cur_read(Currency::parse(currency), cur_amount)
                    } else {
                        e
                    }
                }
            };
        }
        Some(e)
    }

    /// An organization and recorders of a test document type that posts nothing and is not checked
    /// by the document rules (`FnDocument`): the rows a test writes on them through the write API
    /// are the whole books.
    pub(crate) fn stub_base(recorders: usize) -> (TestApp, Id, Vec<Id>) {
        let mut t = TestApp::builder()
            .configure(|m| {
                let mut app = m.app().core();
                app.document(FnDocument::new(
                    DocumentTypeMeta::new("test_rows", "Тест", "Тести", "test"),
                    |_ctx, _doc| Ok(MovementSet::new()),
                ));
            })
            .build();
        let org = t.org("ТОВ «Підсумки»");
        let ids = (0..recorders)
            .map(|_| t.post_doc("test_rows", org, "2026-01-01", json!({}), json!({})))
            .collect();
        (t, org, ids)
    }

    /// [`base`] without the recorders (used by the month-end mirrors,
    /// `accounting::invariants::mirrors`).
    pub(crate) fn base_of(picks: &[Pick]) -> (TestApp, Id) {
        let (t, org, _) = base(picks);
        (t, org)
    }

    /// Writes the entries through the write API (the totals are kept and sealed at commit) and
    /// returns the recorders of the stub too. The first entry belongs to the first recorder, and a
    /// database where every pick has one account on both sides has no entries at all.
    fn base(picks: &[Pick]) -> (TestApp, Id, Vec<Id>) {
        let (mut t, org, recorders) = stub_base(4);
        let entries: Vec<(u32, GlEntry)> = picks
            .iter()
            .filter_map(|p| entry(&t, *p).map(|e| (p.2, e)))
            .collect();
        t.write(|tx| {
            let chart = tx.chart()?;
            for (i, (d, e)) in entries.iter().enumerate() {
                let moment = Moment::new(day(*d), i as i64 + 1);
                let rec = Recorder {
                    id: recorders[i % recorders.len()],
                    org,
                    moment,
                };
                tx.test_insert_gl_entry(
                    &rec,
                    &crate::MovementSource::PRIMARY,
                    &e.clone().at(moment),
                    &chart,
                )?;
            }
            Ok(())
        });
        (t, org, recorders)
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

        /// The trial balance from the monthly totals equals the one from the entries for any period
        /// (whole months, months cut at either end, one day) and for every account or one subtree.
        #[test]
        fn the_totals_path_equals_the_scan_path(
            picks in prop::collection::vec(
                (0..ACCOUNTS.len(), 0..ACCOUNTS.len(), 0u32..120, 1i64..10_000_000, 0usize..3, 0usize..3, 0usize..2),
                1..40,
            ),
            from in 0u32..120,
            len in 0u32..100,
        ) {
            let (t, org, _) = base(&picks);
            let (from, to) = (day(from), day(from + len));
            for account in ["", "36", "372", "92", "00"] {
                let (totals, scan) = t.read(|ctx| {
                    let chart = ctx.chart()?;
                    Ok((
                        ctx.account_saldo(&org, account, from, to, &chart)?,
                        ctx.account_saldo_scan(&org, account, from, to, &chart)?,
                    ))
                });
                prop_assert_eq!(totals, scan, "{} {} — {}", account, from, to);
            }
            // whole months
            let (first, last) = (day(0), NaiveDate::from_ymd_opt(2026, 3, 31).unwrap());
            let (totals, scan) = t.read(|ctx| {
                let chart = ctx.chart()?;
                Ok((
                    ctx.account_saldo(&org, "", first, last, &chart)?,
                    ctx.account_saldo_scan(&org, "", first, last, &chart)?,
                ))
            });
            prop_assert_eq!(totals, scan);
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

        /// The figures of a month from the totals and the deltas of the transaction
        /// (`WriteCtx::month_figures`, the snapshot of a closing) equal the sums of the entries the
        /// transaction sees: after commit, inside a transaction that wrote and deleted rows not
        /// sealed yet, and inside a dry run of it (rolled back afterwards).
        #[test]
        fn the_month_figures_from_the_totals_equal_the_scan(
            picks in prop::collection::vec(
                (0..ACCOUNTS.len(), 0..ACCOUNTS.len(), 0u32..120, 1i64..10_000_000, 0usize..3, 0usize..3, 0usize..2),
                1..30,
            ),
            more in prop::collection::vec(
                (0..ACCOUNTS.len(), 0..ACCOUNTS.len(), 0u32..120, 1i64..10_000_000, 0usize..3, 0usize..3, 0usize..2),
                0..15,
            ),
            month in 0u32..4,
            delete in any::<bool>(),
        ) {
            let (mut t, org, recorders) = base(&picks);
            let period = Period::new(2026, month + 1).unwrap();
            let committed = t.write(|tx| {
                Ok((tx.month_figures(&org, period)?, tx.read().month_figures_scan(&org, period)?))
            });
            prop_assert_eq!(committed.0, committed.1);
            let entries: Vec<(u32, GlEntry)> = more
                .iter()
                .filter_map(|p| entry(&t, *p).map(|e| (p.2, e)))
                .collect();
            // The recorder of the first entry; with no entries in the database (every pick has one
            // account on both sides) there was no row to read it from.
            let recorder = recorders[0];
            let (written, dry, after_dry) = t.write(|tx| {
                let chart = tx.chart()?;
                if delete {
                    tx.delete_gl_entries(&recorder, None, None)?;
                }
                let write = |tx: &mut crate::WriteCtx<'_>, from: i64| -> crate::Result<()> {
                    for (i, (d, e)) in entries.iter().enumerate() {
                        let moment = Moment::new(day(*d), from + i as i64);
                        let rec = Recorder { id: recorder, org, moment };
                        tx.test_insert_gl_entry(&rec, &crate::MovementSource::PRIMARY, &e.clone().at(moment), &chart)?;
                    }
                    Ok(())
                };
                write(tx, 1_000)?;
                let written = (tx.month_figures(&org, period)?, tx.read().month_figures_scan(&org, period)?);
                let dry = tx.probe(|c| {
                    c.delete_gl_entries(&recorder, None, None)?;
                    write(c, 2_000)?;
                    write(c, 3_000)?;
                    // A step of the closing that fails: its savepoint is rolled back with its
                    // deltas.
                    let failed = c.savepoint(|c| -> crate::Result<()> {
                        write(c, 4_000)?;
                        Err(crate::Error::internal("the step failed"))
                    });
                    assert!(failed.is_err());
                    Ok((c.month_figures(&org, period)?, c.read().month_figures_scan(&org, period)?))
                })?;
                let after_dry = (tx.month_figures(&org, period)?, tx.read().month_figures_scan(&org, period)?);
                Ok((written, dry, after_dry))
            });
            prop_assert_eq!(written.0, written.1);
            prop_assert_eq!(dry.0, dry.1);
            prop_assert_eq!(after_dry.0, after_dry.1);
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

        /// «Before = after» for the entries of an account of an organization (`led_core_gl_entries`
        /// with `org` and `account`). Reading them by the indexes of the sides
        /// (`id IN (debit UNION ALL credit)`) gives the same rows in the same order as the
        /// condition `(debit OR credit)`, which the query uses without an organization, filtered to
        /// the organization. The data includes dates, a subconto filter, an account on both sides
        /// of an entry and entries of another organization.
        #[test]
        fn the_entries_of_an_account_by_the_sides_equal_the_entries_by_either_side(
            picks in prop::collection::vec(
                (0..ACCOUNTS.len(), 0..ACCOUNTS.len(), 0u32..120, 1i64..10_000_000, 0usize..3, 0usize..3, 0usize..2),
                1..40,
            ),
            others in prop::collection::vec(0usize..2, 40),
            from in prop::option::of(0u32..120),
            len in prop::option::of(0u32..100),
            sub in prop::option::of(0usize..3),
        ) {
            let (mut t, org, recorders) = stub_base(2);
            let other = t.org("ТОВ «Інша»");
            let foreign = t.post_doc("test_rows", other, "2026-01-01", json!({}), json!({}));
            let entries: Vec<(u32, GlEntry, bool)> = picks
                .iter()
                .zip(&others)
                .filter_map(|(p, o)| entry(&t, *p).map(|e| (p.2, e, *o == 1)))
                .collect();
            t.write(|tx| {
                let chart = tx.chart()?;
                for (i, (d, e, theirs)) in entries.iter().enumerate() {
                    let moment = Moment::new(day(*d), i as i64 + 1);
                    let rec = if *theirs {
                        Recorder { id: foreign, org: other, moment }
                    } else {
                        Recorder { id: recorders[i % recorders.len()], org, moment }
                    };
                    tx.test_insert_gl_entry(&rec, &crate::MovementSource::PRIMARY, &e.clone().at(moment), &chart)?;
                }
                Ok(())
            });
            let from = from.map(day);
            let to = match (from, len) {
                (Some(f), Some(l)) => Some(f + chrono::Days::new(u64::from(l))),
                (None, Some(l)) => Some(day(l)),
                (_, None) => None,
            };
            for account in ["00", "301", "312", "36", "361", "372", "441", "685", "70", "92"] {
                let q = crate::EntryQuery {
                    account: Some(account.to_string()),
                    from,
                    to,
                    sub_filter: [sub.map(|s| SUBS[s].to_string()), None, None],
                    ..Default::default()
                };
                let (by_sides, by_either) = t.read(|ctx| {
                    let by_sides = ctx.gl_entries(&crate::EntryQuery { org: Some(org), ..q.clone() })?;
                    let by_either: Vec<_> = ctx
                        .gl_entries(&q)?
                        .into_iter()
                        .filter(|e| e.org == org)
                        .collect();
                    Ok((by_sides, by_either))
                });
                prop_assert_eq!(by_sides, by_either, "{} {:?} — {:?}", account, from, to);
            }
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

        /// The turnovers of an account by its corresponding accounts, read from the folds for the
        /// whole months and from the entries for the rest of the period
        /// (`drv_core_gl_corr_totals`), equal those read from every entry, after commit and inside
        /// a transaction with rows not sealed yet (`ledger::folds`). This holds for any period
        /// (whole months, cut at either end, one day), with or without a corresponding account, and
        /// for the income of 70 without the closing against 79, as the statement takes it.
        #[test]
        fn the_turnovers_by_the_corresponding_account_from_the_folds_equal_the_scan(
            picks in prop::collection::vec(pick(), 1..40),
            from in 0u32..120,
            len in 0u32..120,
        ) {
            use crate::platform::ledger::gl::CorrQuery;
            let (mut t, org, recorders) = base(&picks);
            let (from, to) = (day(from), day(from + len));
            // Inside a transaction that deleted and wrote rows not sealed yet.
            let unsealed = t.write(|tx| {
                let chart = tx.chart()?;
                tx.delete_gl_entries(&recorders[0], None, None)?;
                let rec = Recorder { id: recorders[1], org, moment: Moment::new(day(40), 9_000) };
                tx.test_insert_gl_entry(&rec, &crate::MovementSource::PRIMARY, &GlEntry::new("361", "701", Amount::from_int(5)), &chart)?;
                let mut out = Vec::new();
                for account in ["361", "701"] {
                    let q = CorrQuery::new(account, from, to);
                    let read = tx.read();
                    out.push((read.corr_turnovers_by_subconto(&org, &q)?, read.corr_turnovers_of_entries(&org, &q, &chart)?));
                }
                Ok(out)
            });
            for (folds, scan) in unsealed {
                prop_assert_eq!(folds, scan);
            }
            for account in ["301", "312", "361", "441", "701", "92"] {
                for corr in [None, Some("36"), Some("79")] {
                    let mut q = CorrQuery::new(account, from, to);
                    q.corr = corr.map(str::to_string);
                    let (folds, scan) = t.read(|ctx| {
                        let chart = ctx.chart()?;
                        Ok((
                            ctx.corr_turnovers_by_subconto(&org, &q)?,
                            ctx.corr_turnovers_of_entries(&org, &q, &chart)?,
                        ))
                    });
                    prop_assert_eq!(folds, scan, "{} {:?} {}..{}", account, corr, from, to);
                }
            }
        }
    }

    /// A transaction that wrote rows reads them from the folds: the read first writes the buffer of
    /// the connection into the tables (`ledger::folds`), so a reading context made from the
    /// connection (a copy, not the writer) sees them too.
    #[test]
    fn a_transaction_that_wrote_reads_its_rows_from_the_folds() {
        let (mut t, org, _) = base(&[(1, 4, 3, 10_000, 0, 0, 0)]);
        let recorder: Id = t.read(|ctx| {
            Ok(ctx
                .conn()
                .prepare_cached("SELECT recorder_id FROM led_core_gl_entries LIMIT 1")?
                .query_row([], |r| r.get(0))?)
        });
        let (pending, seen, flushed) = t.write(|tx| {
            let chart = tx.chart()?;
            let rec = Recorder {
                id: recorder,
                org,
                moment: Moment::new(day(5), 99),
            };
            tx.test_insert_gl_entry(
                &rec,
                &crate::MovementSource::PRIMARY,
                &GlEntry::new("301", "441", Amount::from_int(7)),
                &chart,
            )?;
            let pending = crate::platform::ledger::folds::pending(tx.conn());
            let copy = crate::ctx::ReadCtx::new(tx.app(), tx.conn());
            let seen = copy.account_saldo(&org, "301", day(0), day(30), &chart)?;
            Ok((
                pending,
                seen,
                !crate::platform::ledger::folds::pending(tx.conn()),
            ))
        });
        assert!(pending, "the row waits in the buffer of the connection");
        // 100,00 of the first entry and the 7,00 not sealed yet
        assert_eq!(seen["301"].turn_dr, Amount::from_int(107));
        assert!(flushed, "the read wrote the buffer into the tables");
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

        /// Incremental = full for every fold in the GL totals family (`GlTotalsBy`: by account, by
        /// the first subconto and by the full detail, with sides that do or do not have a subconto,
        /// a second subconto or a currency) after the writes, a deletion of a recorder, a dry run
        /// and a failed savepoint. Also, the balance of an account and of one of its objects (also
        /// narrowed by its second subconto) read from the folds equals the one read from every
        /// entry, after commit and inside the transaction before its seal (`ledger::folds`): both
        /// the net and the balance by 0–3 subconto, with and without the currency, with
        /// active-passive and currency accounts expanded as from the entries.
        /// `account_balance_by_folds` (the interactive read) equals it too.
        #[test]
        fn the_balances_from_the_folds_equal_the_scan(
            picks in prop::collection::vec(
                (0..ACCOUNTS.len(), 0..ACCOUNTS.len(), 0u32..120, 1i64..10_000_000, 0usize..3, 0usize..3, 0usize..2),
                1..40,
            ),
            more in prop::collection::vec(
                (0..ACCOUNTS.len(), 0..ACCOUNTS.len(), 0u32..120, 1i64..10_000_000, 0usize..3, 0usize..3, 0usize..2),
                0..15,
            ),
            at in 0u32..130,
            seq in 0i64..3_000,
        ) {
            use crate::ctx::ReadCtx;
            use crate::platform::ledger::gl::AccountQuery;
            use kernel::MomentBound;
            let (mut t, org, recorders) = base(&picks);
            let entries: Vec<(u32, GlEntry)> = more
                .iter()
                .filter_map(|p| entry(&t, *p).map(|e| (p.2, e)))
                .collect();
            let bound = MomentBound::Through(Moment::new(day(at), seq));
            let key = |q: AccountQuery, sub: Option<&str>| match sub {
                Some(s) => q.sub(0, s),
                None => q,
            };
            // The balance by 0–3 subconto, with and without the currency.
            let queries = |account: &str, sub: Option<&str>| -> Vec<AccountQuery> {
                (0..=3)
                    .flat_map(|levels| {
                        let q = key(AccountQuery::new(account).by_subconto(levels), sub);
                        [q.clone(), q.by_currency()]
                    })
                    .collect()
            };
            // The net, the net of one object narrowed by its second subconto (the full detail, not
            // the months of the object) and the balances, as the readers read them.
            let read = |ctx: &ReadCtx<'_>, account: &str, sub: Option<&str>| -> crate::Result<_> {
                let net = ctx.account_net(&org, &key(AccountQuery::new(account), sub), bound)?;
                let narrowed =
                    ctx.account_net(&org, &key(AccountQuery::new(account), sub).sub(1, "b"), bound)?;
                let mut by_level = Vec::new();
                for q in queries(account, sub) {
                    by_level.push(ctx.account_balance(&org, &q, bound)?);
                }
                Ok((net, narrowed, by_level))
            };
            // The same from every entry.
            let scan = |ctx: &ReadCtx<'_>, account: &str, sub: Option<&str>| -> crate::Result<_> {
                let chart = ctx.chart()?;
                let balance =
                    |q: &AccountQuery| ctx.account_balance_scan(&org, q, bound, None, &chart);
                let net_of = |q: &AccountQuery| -> crate::Result<Amount> {
                    Ok(balance(q)?
                        .iter()
                        .fold(Amount::from_int(0), |sum, r| sum + r.net()))
                };
                let net = net_of(&key(AccountQuery::new(account), sub))?;
                let narrowed = net_of(&key(AccountQuery::new(account), sub).sub(1, "b"))?;
                let mut by_level = Vec::new();
                for q in queries(account, sub) {
                    by_level.push(balance(&q)?);
                }
                Ok((net, narrowed, by_level))
            };
            // Without one recorder (a document being posted reads its balances without itself):
            // when the computation takes the folds (`later_is_shorter`), the folds less the entries
            // of the recorder equal the scan without it.
            let without = |ctx: &ReadCtx<'_>, account: &str, sub: Option<&str>| -> crate::Result<_> {
                let chart = ctx.chart()?;
                let mut out = Vec::new();
                for r in &recorders {
                    for q in queries(account, sub) {
                        out.push((
                            ctx.account_balance_with(&org, &q, bound, Some(r), &chart)?,
                            ctx.account_balance_scan(&org, &q, bound, Some(r), &chart)?,
                        ));
                    }
                }
                Ok(out)
            };
            let inside = t.write(|tx| {
                let chart = tx.chart()?;
                tx.delete_gl_entries(&recorders[0], None, None)?;
                let write = |tx: &mut crate::WriteCtx<'_>, from: i64| -> crate::Result<()> {
                    for (i, (d, e)) in entries.iter().enumerate() {
                        let moment = Moment::new(day(*d), from + i as i64);
                        let rec = Recorder { id: recorders[1], org, moment };
                        tx.test_insert_gl_entry(&rec, &crate::MovementSource::PRIMARY, &e.clone().at(moment), &chart)?;
                    }
                    Ok(())
                };
                write(tx, 1_000)?;
                tx.probe(|c| {
                    c.delete_gl_entries(&recorders[1], None, None)?;
                    write(c, 2_000)
                })?;
                let failed = tx.savepoint(|c| -> crate::Result<()> {
                    write(c, 4_000)?;
                    Err(crate::Error::internal("the step failed"))
                });
                assert!(failed.is_err());
                // Before the seal: the rows of the transaction are read from the folds.
                let mut out = Vec::new();
                let mut excluded = Vec::new();
                for account in ["301", "361", "92"] {
                    out.push((read(&tx.read(), account, None)?, scan(&tx.read(), account, None)?));
                    excluded.extend(without(&tx.read(), account, Some("a"))?);
                }
                Ok((out, excluded))
            });
            let (inside, excluded) = inside;
            for (folds, entries) in excluded {
                prop_assert_eq!(folds, entries, "without a recorder before the seal at {:?}", bound);
            }
            for (folds, entries) in inside {
                prop_assert_eq!(folds, entries, "before the seal at {:?}", bound);
            }
            let mismatches = t.read(|ctx| {
                let mut out = Vec::new();
                for d in ctx.app().derived() {
                    out.extend(crate::platform::storage::tiers::fold_mismatches(
                        &ctx.folds()?, d.derived, None, (None, None), 10,
                    )?);
                }
                Ok(out)
            });
            prop_assert!(mismatches.is_empty(), "{mismatches:?}");
            for account in ["301", "312", "361", "372", "685", "92"] {
                for sub in [None, Some("a"), Some("b")] {
                    let (folds, only_folds, entries) = t.read(|ctx| {
                        // The folds only, whichever side of the moment a computation would take.
                        let only = queries(account, sub)
                            .iter()
                            .map(|q| ctx.account_balance_by_folds(&org, q, bound))
                            .collect::<crate::Result<Vec<_>>>()?;
                        Ok((read(ctx, account, sub)?, only, scan(ctx, account, sub)?))
                    });
                    prop_assert_eq!(&only_folds, &entries.2, "{} {:?} at {:?}", account, sub, bound);
                    prop_assert_eq!(folds, entries, "{} {:?} at {:?}", account, sub, bound);
                    for (folds, entries) in t.read(|ctx| without(ctx, account, sub)) {
                        prop_assert_eq!(folds, entries, "without a recorder: {} {:?} at {:?}", account, sub, bound);
                    }
                }
            }
        }
    }
}
