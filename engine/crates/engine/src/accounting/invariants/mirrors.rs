//! `engine.register_matches_ledger_month_end`: the balance of every register with a declared ledger
//! mirror equals the balances of its accounts, by key, at the end of every month. This is the
//! literal norm of Закон № 996-XIV ст. 9 ч. 3 абз. 2 («дані аналітичних рахунків повинні бути
//! тотожні відповідним рахункам синтетичного обліку на кінець останнього дня кожного місяця»),
//! наказ № 356 п. 7. The rule is derived from the application's declarations
//! ([`crate::App::mirrors`]: settlements, money, stock, accountable persons, local taxes, loans).
//! The document rules compare every recorder before its commit; this one sees what they cannot: a
//! violation tolerated by the differential commit, a movement dated differently from its entry, or
//! a mirror whose document rule only warns. It runs in `integrity.start` (every month end of the
//! area) and in the closing step `final_checks` (the end of the closed month,
//! `WriteCtx::check_rules`).

use chrono::NaiveDate;
use kernel::Id;

use super::{LEDGER_REDACTION, SINCE};
use crate::error::Result;
use crate::gl::EntryQuery;
use crate::platform::integrity::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};

/// Code of the rule.
pub const REGISTER_MATCHES_LEDGER_MONTH_END: &str = "engine.register_matches_ledger_month_end";

pub struct RegisterMatchesLedgerMonthEnd;

/// The last day of the month of `date`.
fn month_end(date: NaiveDate) -> NaiveDate {
    kernel::dates::last_day_of_month(date)
}

/// The ends of the months from the month of `first` to the month of `last` that fall into the
/// area (from its start to its end, inclusive).
fn month_ends(first: NaiveDate, last: NaiveDate, area: &Area) -> Vec<NaiveDate> {
    let mut out = Vec::new();
    let mut end = month_end(first);
    let stop = month_end(last);
    while end <= stop {
        let in_area = area.from.is_none_or(|f| end >= f) && area.to.is_none_or(|t| end <= t);
        if in_area {
            out.push(end);
        }
        end = month_end(end + chrono::Duration::days(1));
    }
    out
}

/// The entries of `org` up to `to` (all of them without it), summed by month, source and side: one
/// single-sided entry per (month, source, account, subconto, currency) of each side, with the sum
/// of the amounts, the quantities and the currency amounts, at the end of the last day of the
/// month, in month order. The month-end comparison of a mirror (`Mirror::month_end_findings`,
/// `tally`) classifies an entry by the accounts of its month, its source and, per side, the
/// account, the subconto and the currency, and adds up its amount, quantity or currency amount by
/// key. It gets the same sums from these rows as from the entries themselves, but reads tens of
/// thousands of grouped rows instead of reading every entry and tallying it for every rule of every
/// mirror (190 thousand entries of a full database, which would cost seconds of the `final_checks`
/// step). The test `the_month_end_sides_give_the_findings_of_the_entries` compares the two.
fn monthly_entry_sides(
    ctx: &CheckCtx<'_>,
    org: &Id,
    to: Option<NaiveDate>,
) -> Result<Vec<crate::gl::StoredGlEntry>> {
    let mut out: Vec<crate::gl::StoredGlEntry> = Vec::new();
    for side in ["dr", "cr"] {
        let to_cond = if to.is_some() { "AND date <= ?2" } else { "" };
        let sql = format!(
            "SELECT substr(date, 1, 7), source, {side}_account, {side}_sub1, {side}_sub2,
                    {side}_sub3, {side}_currency, SUM(amount), SUM(COALESCE({side}_qty, 0)),
                    SUM(COALESCE({side}_cur_amount, 0))
               FROM led_core_gl_entries
              WHERE org_id = ?1 AND {side}_account IS NOT NULL {to_cond}
              GROUP BY 1, 2, 3, 4, 5, 6, 7"
        );
        let mut stmt = ctx.read.conn().prepare_cached(&sql)?;
        let mut params: Vec<&dyn rusqlite::ToSql> = vec![org];
        if let Some(t) = &to {
            params.push(t);
        }
        let mut rows = stmt.query(params.as_slice())?;
        while let Some(r) = rows.next()? {
            let month: String = r.get(0)?;
            // The month of a stored date: a malformed one is an error, not a skipped row.
            let end = month
                .parse::<kernel::Period>()
                .map_err(|e| crate::Error::internal(format!("проводка з датою «{month}»: {e}")))?
                .last_day();
            let account: String = r.get(2)?;
            let sub: [Option<String>; 3] = [r.get(3)?, r.get(4)?, r.get(5)?];
            let currency: Option<kernel::Currency> = r.get(6)?;
            let amount = kernel::Amount::from_scaled(r.get(7)?);
            let qty = Some(kernel::Qty::from_scaled(r.get(8)?));
            let cur_amount = kernel::Amount::from_scaled(r.get(9)?);
            let cur = currency.map(|c| kernel::CurAmount::new(cur_amount, c));
            // A single-sided entry: the other side has no account.
            let (dr, cr) = if side == "dr" {
                (account.as_str(), "")
            } else {
                ("", account.as_str())
            };
            let mut entry = crate::gl::GlEntry::between(
                crate::typed::Account::stored(dr),
                crate::typed::Account::stored(cr),
                amount,
            );
            if side == "dr" {
                entry.dr_sub = sub;
                entry.dr_qty = qty;
                entry.dr_cur = cur;
            } else {
                entry.cr_sub = sub;
                entry.cr_qty = qty;
                entry.cr_cur = cur;
            }
            out.push(crate::gl::StoredGlEntry {
                id: 0,
                recorder_id: Id::from_u128(0),
                org: *org,
                line_no: 0,
                source: r.get(1)?,
                moment: kernel::Moment::new(end, i64::MAX),
                entry,
            });
        }
    }
    out.sort_by_key(|e| e.moment);
    Ok(out)
}

impl Invariant for RegisterMatchesLedgerMonthEnd {
    fn code(&self) -> &str {
        REGISTER_MATCHES_LEDGER_MONTH_END
    }

    fn label(&self) -> &str {
        "Залишки регістрів-дзеркал дорівнюють сальдо рахунків на кінець кожного місяця"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 3 абз. 2 (дані аналітичних рахунків тотожні синтетичним на кінець останнього дня кожного місяця); наказ № 356 п. 7"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        let (y, mo, d) = LEDGER_REDACTION;
        RuleMeta::of(self)
            .norm(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 3 абз. 2", y, mo, d))
            .also(Basis::verified("Наказ Мінфіну № 356", "п. 7", 2023, 11, 6))
            .area("mirror")
            .level(Level::L3)
            // A closing gate: the month's `final_checks` runs it (`check_rules`), and
            // `integrity.start` reports it for every month end.
            .gate(Gate::Close)
            // A register that differs from its accounts is a defect of the program, not of the data
            // (every accounting scenario and the 5 demo templates gave 0 findings).
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            // The documents of the core; the documents of the modules are named by the document
            // rules of their mirrors.
            .legal_paths(&["opening_balance", "manual_operation", "month_closing"])
            .violation_test(
                "engine/crates/engine/tests/it/integrity_mirrors.rs::a_register_that_differs_from_its_accounts_at_the_month_end_is_found",
            )
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let mirrors = ctx.read.app().mirrors();
        if mirrors.is_empty() {
            return Ok(());
        }
        let skipped = crate::platform::integrity::mirror::skipped_recorders(&ctx.read, org)?;
        let entries = if skipped.is_empty() {
            monthly_entry_sides(ctx, org, area.to)?
        } else {
            let mut entries = ctx.read.gl_entries(&EntryQuery {
                org: Some(*org),
                to: area.to,
                ..Default::default()
            })?;
            entries.retain(|e| !skipped.contains(&e.recorder_id));
            entries.sort_by_key(|e| e.moment);
            entries
        };
        month_end_check(ctx, org, area, &entries, &skipped, out)
    }
}

/// The findings of the rule from `entries` (the entries of `org` up to the end of the area, or
/// [`monthly_entry_sides`] of them, sorted by moment) and the movements of the mirrors.
fn month_end_check(
    ctx: &CheckCtx<'_>,
    org: &Id,
    area: &Area,
    entries: &[crate::gl::StoredGlEntry],
    skipped: &std::collections::HashSet<Id>,
    out: &mut Vec<Finding>,
) -> Result<()> {
    let mirrors = ctx.read.app().mirrors();
    {
        let first_movement: Option<NaiveDate> = ctx
            .read
            .conn()
            .prepare_cached("SELECT MIN(date) FROM led_core_reg_movements WHERE org_id = ?1")?
            // `None`: the organization has no movements
            .query_row([org], |r| r.get(0))?;
        let last_movement: Option<NaiveDate> = ctx
            .read
            .conn()
            .prepare_cached("SELECT MAX(date) FROM led_core_reg_movements WHERE org_id = ?1")?
            // `None`: the organization has no movements
            .query_row([org], |r| r.get(0))?;
        let first = [entries.first().map(|e| e.moment.date), first_movement]
            .into_iter()
            .flatten()
            .min();
        let last = [entries.last().map(|e| e.moment.date), last_movement]
            .into_iter()
            .flatten()
            .max();
        let (Some(first), Some(last)) = (first, last) else {
            return Ok(());
        };
        // Every month end from the first row to the end of the area or of the last row's month,
        // whichever is later: balances are cumulative, so earlier rows count.
        // saturate: an area without an end ends where the books end
        let ends = month_ends(first, area.to.map_or(last, |t| t.max(last)), area);
        for m in mirrors {
            m.month_end_findings(ctx, org, &ends, entries, skipped, out)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::ledger::saldo::tests::{Pick, base_of, pick};
    use proptest::prelude::*;

    /// The findings of the rule from the entries themselves and from [`monthly_entry_sides`].
    fn findings_both_ways(picks: &[Pick], to: Option<u32>) -> (Vec<Finding>, Vec<Finding>) {
        let (t, org) = base_of(picks);
        let area = Area {
            org: Some(org),
            from: None,
            to: to.map(|d| d0() + chrono::Days::new(u64::from(d))),
        };
        t.read(|read| {
            let ctx = CheckCtx::new(*read)?;
            let skipped = std::collections::HashSet::new();
            let mut entries = ctx.read.gl_entries(&EntryQuery {
                org: Some(org),
                to: area.to,
                ..Default::default()
            })?;
            entries.sort_by_key(|e| e.moment);
            let mut full = Vec::new();
            month_end_check(&ctx, &org, &area, &entries, &skipped, &mut full)?;
            let mut sides = Vec::new();
            let summed = monthly_entry_sides(&ctx, &org, area.to)?;
            month_end_check(&ctx, &org, &area, &summed, &skipped, &mut sides)?;
            Ok((full, sides))
        })
    }

    fn d0() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 1, 1).unwrap()
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    /// Cash and currency on the accounts of the mirrors, without movements of their registers: the
    /// rule finds the differences, and finds the same ones from the summed sides.
    #[test]
    fn the_month_end_sides_find_what_the_entries_find() {
        // Дт 301 Кт 00, Дт 312 (USD) Кт 361 «a» and Дт 372 «b» Кт 301, in two months.
        let picks: Vec<Pick> = vec![
            (1, 0, 3, 100_000, 0, 0, 0),
            (2, 3, 10, 250_000, 0, 1, 0),
            (4, 1, 40, 30_000, 1, 0, 1),
            (1, 0, 45, 70_000, 2, 2, 1),
        ];
        let (full, sides) = findings_both_ways(&picks, None);
        assert!(!full.is_empty(), "the rule finds the differences");
        assert_eq!(full, sides);
        let (full, sides) = findings_both_ways(&picks, Some(20));
        assert_eq!(full, sides);
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

        /// The entries summed by month, source and side ([`monthly_entry_sides`]) give the same
        /// findings as the entries themselves, for the whole books and for an area ending on any
        /// day. Tested with random entries on the accounts of the mirrors (cash, currency,
        /// settlements, accountable persons) by subconto and currency, and no movements, so that
        /// the ledger side differs from the registers.
        #[test]
        fn the_month_end_sides_give_the_findings_of_the_entries(
            picks in prop::collection::vec(pick(), 1..40),
            to in prop::option::of(0u32..120),
        ) {
            let (full, sides) = findings_both_ways(&picks, to);
            prop_assert_eq!(&full, &sides);
        }

        /// Everything a mirror comparison reads from an entry, per month, source and side (the
        /// account, the three subconto, the currency, the amount, the quantity and the currency
        /// amount), sums to the same from [`monthly_entry_sides`] as from the entries themselves.
        /// The entries here have two sources, quantities and a third subconto, which the findings
        /// above do not vary: dropping the source, the quantities or `sub3` from the grouping would
        /// still pass them.
        #[test]
        fn the_month_end_sides_keep_every_key_of_the_entries(
            rows in prop::collection::vec(
                (0usize..64, 0usize..64, 0u32..120, 1i64..10_000_000, 0usize..3, 0usize..2, 0i64..50),
                1..40,
            ),
            to in prop::option::of(0u32..120),
        ) {
            prop_assert!(keys_both_ways(&rows, to.map(|d| d0() + chrono::Days::new(u64::from(d)))));
        }
    }

    /// One row of [`keys_both_ways`]: debit and credit (indexes into the usable accounts), the
    /// day from 2026-01-01, the amount, the subconto pick, the source pick, the quantity.
    type Row = (usize, usize, u32, i64, usize, usize, i64);

    /// Whether the entries of a database through `to`, summed by (month, source, side, account,
    /// subconto, currency), give the same sums as [`monthly_entry_sides`] of that database.
    fn keys_both_ways(rows: &[Row], to: Option<NaiveDate>) -> bool {
        type Key = (
            String,
            crate::MovementSource,
            bool,
            String,
            [Option<String>; 3],
            Option<String>,
        );
        fn add(sums: &mut std::collections::BTreeMap<Key, [i64; 3]>, e: &crate::gl::StoredGlEntry) {
            let month = e.moment.date.format("%Y-%m").to_string();
            let sides = [
                (
                    true,
                    &e.entry.dr,
                    &e.entry.dr_sub,
                    e.entry.dr_qty,
                    e.entry.dr_cur,
                ),
                (
                    false,
                    &e.entry.cr,
                    &e.entry.cr_sub,
                    e.entry.cr_qty,
                    e.entry.cr_cur,
                ),
            ];
            for (dr, account, sub, qty, cur) in sides {
                if account.is_empty() {
                    continue;
                }
                let key = (
                    month.clone(),
                    e.source.clone(),
                    dr,
                    account.to_string(),
                    sub.clone(),
                    cur.map(|c| c.currency().to_string()),
                );
                let slot = sums.entry(key).or_default();
                slot[0] += e.entry.amount.to_scaled();
                slot[1] += qty.map_or(0, |q| q.to_scaled());
                slot[2] += cur.map_or(0, |c| c.amount().to_scaled());
            }
        }
        let (mut t, org, recorders) = crate::platform::ledger::saldo::tests::stub_base(4);
        let chart = t.read(|ctx| ctx.chart());
        // The accounts of the mirrors and, from the chart, the first posting accounts with three
        // subconto, with a quantity and in a currency.
        let leaf = |a: &&crate::Account| !a.off_balance && chart.is_leaf(&a.code);
        let mut usable: Vec<crate::Account> = ["301", "312", "361", "372", "631", "641", "685"]
            .iter()
            .filter_map(|c| chart.get(c).cloned())
            .collect();
        for rich in [
            chart.all().filter(leaf).find(|a| a.subconto.len() == 3),
            chart.all().filter(leaf).find(|a| a.quantitative),
            chart
                .all()
                .filter(leaf)
                .find(|a| a.currency && !a.subconto.is_empty()),
        ] {
            usable.push(rich.expect("the chart has such an account").clone());
        }
        t.write(|tx| {
            for (i, &(d, c, day, amount, s, src, qty)) in rows.iter().enumerate() {
                let (dr, cr) = (&usable[d % usable.len()], &usable[c % usable.len()]);
                if dr.code == cr.code {
                    continue;
                }
                let subs = |a: &crate::Account| -> Vec<String> {
                    a.subconto
                        .iter()
                        .enumerate()
                        .map(|(k, _)| format!("s{}", (s + k) % 3))
                        .collect()
                };
                let mut e =
                    crate::GlEntry::new(&dr.code, &cr.code, kernel::Amount::from_scaled(amount))
                        .dr_subs(subs(dr))
                        .cr_subs(subs(cr));
                if dr.quantitative {
                    e = e.dr_qty(kernel::Qty::from_scaled(qty * 1000));
                }
                if cr.quantitative {
                    e = e.cr_qty(kernel::Qty::from_scaled(qty * 500));
                }
                if dr.currency {
                    e = e.dr_cur_read(
                        kernel::Currency::parse("USD"),
                        kernel::Amount::from_scaled(amount / 40),
                    );
                }
                if cr.currency {
                    e = e.cr_cur_read(
                        kernel::Currency::parse("EUR"),
                        kernel::Amount::from_scaled(amount / 45),
                    );
                }
                let moment =
                    kernel::Moment::new(d0() + chrono::Days::new(u64::from(day)), i as i64 + 1);
                let rec = crate::Recorder {
                    id: recorders[i % recorders.len()],
                    org,
                    moment,
                };
                let source = ["primary", "closing_test"][src];
                let source: crate::MovementSource = source.into();
                let mut books = tx.ledger(&crate::platform::ledger::writer::TestCap::new());
                let author = books.author(&rec.id, &source)?;
                books.insert_gl_entry(&rec, &source, &e.at(moment), &chart, author)?;
            }
            Ok(())
        });
        t.read(|read| {
            let ctx = CheckCtx::new(*read)?;
            let mut full = std::collections::BTreeMap::new();
            for e in ctx.read.gl_entries(&EntryQuery {
                org: Some(org),
                to,
                ..Default::default()
            })? {
                add(&mut full, &e);
            }
            let mut sides = std::collections::BTreeMap::new();
            for e in monthly_entry_sides(&ctx, &org, to)? {
                add(&mut sides, &e);
            }
            // A key whose sums are all zero counts as no key.
            full.retain(|_, v| *v != [0; 3]);
            sides.retain(|_, v| *v != [0; 3]);
            Ok(full == sides)
        })
    }

    #[test]
    fn the_month_ends_of_an_area() {
        let all = Area::default();
        assert_eq!(
            month_ends(d(2025, 12, 31), d(2026, 2, 3), &all),
            vec![d(2025, 12, 31), d(2026, 1, 31), d(2026, 2, 28)]
        );
        let march = Area {
            org: None,
            from: Some(d(2026, 3, 1)),
            to: Some(d(2026, 3, 31)),
        };
        assert_eq!(
            month_ends(d(2026, 1, 5), d(2026, 3, 31), &march),
            vec![d(2026, 3, 31)]
        );
        // Part of a month does not count as a month end.
        let mid = Area {
            org: None,
            from: None,
            to: Some(d(2026, 2, 10)),
        };
        assert_eq!(
            month_ends(d(2026, 1, 5), d(2026, 2, 10), &mid),
            vec![d(2026, 1, 31)]
        );
    }
}
