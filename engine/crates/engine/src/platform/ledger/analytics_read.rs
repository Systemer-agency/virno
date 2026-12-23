//! Reads the member `BY_ANALYTICS` of the GL totals family (`drv_core_gl_analytics_totals`): the
//! balance and the turnovers of the accounts by cost object for a period. Whole months come from
//! the fold (its rows are the combinations of a month, not the entries, so a database twice as big
//! with the same combinations reads the same rows), and the months that the period cuts come from
//! their entries.
//!
//! The rows are the sides of the member: a side with a cost object, a side of a set of dimensions
//! or an internal turnover of an allocation. A side without a cost object is under `None` only when
//! it belongs to a set or to an allocation, so the part of an account without a cost object is its
//! total ([`ReadCtx::account_saldo`]) less the rows with one. Every row keeps the internal
//! turnovers apart (`alloc_dr`, `alloc_cr`), so a report can leave them out of the turnovers.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use kernel::{Id, Period};

use super::gl::at;
use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::platform::ledger::registers::SqlParams;
use crate::platform::sql;

/// The figures of an account and a cost object over a period, as scaled integers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CarrierFigures {
    /// The net balance before the period (debit positive).
    pub open: i64,
    /// The turnovers of the period, including the internal ones.
    pub turn_dr: i64,
    pub turn_cr: i64,
    /// The internal turnovers of an allocation of the period (part of `turn_*`).
    pub alloc_dr: i64,
    pub alloc_cr: i64,
}

impl CarrierFigures {
    /// The net balance at the end of the period.
    pub fn close(&self) -> i64 {
        self.open + self.turn_dr - self.turn_cr
    }

    /// Whether every figure is zero.
    pub fn is_zero(&self) -> bool {
        *self == CarrierFigures::default()
    }

    fn add(&mut self, o: &CarrierFigures) {
        self.open += o.open;
        self.turn_dr += o.turn_dr;
        self.turn_cr += o.turn_cr;
        self.alloc_dr += o.alloc_dr;
        self.alloc_cr += o.alloc_cr;
    }
}

/// The key of a row: the account and the cost object (`None` for a side of a set or of an
/// allocation that has none).
pub type CarrierKey = (String, Option<Id>);

impl ReadCtx<'_> {
    /// The figures of `accounts` (codes as they appear in the entries) by cost object for the dates
    /// `from..=to` (see the module documentation).
    pub fn cost_object_figures(
        &self,
        org: &Id,
        accounts: &[String],
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<BTreeMap<CarrierKey, CarrierFigures>> {
        let mut out: BTreeMap<CarrierKey, CarrierFigures> = BTreeMap::new();
        if accounts.is_empty() {
            return Ok(out);
        }
        let (first, last) = (Period::of(from), Period::of(to));
        let whole = |p: Period| p.first_day() >= from && p.last_day() <= to;
        {
            let folds = self.folds()?;
            let mut p = SqlParams::new();
            let o = p.push(*org);
            let up_to = p.push(last.to_string());
            let list = p.push_list(accounts.iter().cloned());
            let sql = format!(
                "SELECT period, account, carrier, SUM(dr_amount), SUM(cr_amount), SUM(alloc_dr),
                        SUM(alloc_cr)
                   FROM drv_core_gl_analytics_totals
                  WHERE org_id = {o} AND period <= {up_to} AND account IN {list}
                  GROUP BY period, account, carrier"
            );
            let mut stmt = folds.conn().prepare_cached(&sql)?;
            let refs = p.refs();
            let mut rows = stmt.query(refs.as_slice())?;
            let (first_s, last_s) = (first.to_string(), last.to_string());
            while let Some(r) = rows.next()? {
                let period: String = r.get(0)?;
                if (period == first_s && !whole(first)) || (period == last_s && !whole(last)) {
                    continue;
                }
                let account: String = r.get(1)?;
                let carrier: String = r.get(2)?;
                let (dr, cr, adr, acr): (i64, i64, i64, i64) =
                    (r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?);
                let f = if period < first_s {
                    CarrierFigures {
                        open: dr - cr,
                        ..CarrierFigures::default()
                    }
                } else {
                    CarrierFigures {
                        open: 0,
                        turn_dr: dr,
                        turn_cr: cr,
                        alloc_dr: adr,
                        alloc_cr: acr,
                    }
                };
                out.entry((account, carrier_of(&carrier)?))
                    .or_default()
                    .add(&f);
            }
        }
        let mut cut: Vec<Period> = Vec::new();
        for p in [first, last] {
            if !whole(p) && !cut.contains(&p) {
                cut.push(p);
            }
        }
        let alloc = crate::platform::ledger::gl::EntryKind::Allocation.code();
        for p in cut {
            for side in ["dr", "cr"] {
                let mut q = SqlParams::new();
                let o = q.push(*org);
                let start = q.push(p.first_day());
                let end = q.push(p.last_day());
                let lo = q.push(from);
                let t = q.push(to);
                let a = q.push(alloc);
                let list = q.push_list(accounts.iter().cloned());
                let sql = format!(
                    "SELECT {side}_account, {side}_carrier,
                            SUM(CASE WHEN date < {lo} THEN amount ELSE 0 END),
                            SUM(CASE WHEN date >= {lo} AND date <= {t} THEN amount ELSE 0 END),
                            SUM(CASE WHEN date >= {lo} AND date <= {t} AND entry_kind = {a}
                                     THEN amount ELSE 0 END)
                       FROM led_core_gl_entries
                      WHERE org_id = {o} AND date >= {start} AND date <= {end}
                        AND {side}_account IN {list}
                        AND ({side}_carrier IS NOT NULL OR {side}_dims IS NOT NULL
                             OR entry_kind = {a})
                      GROUP BY {side}_account, {side}_carrier"
                );
                let mut stmt = self.conn().prepare_cached(&sql)?;
                let refs = q.refs();
                let mut rows = stmt.query(refs.as_slice())?;
                while let Some(r) = rows.next()? {
                    let account: String = r.get(0)?;
                    let carrier: Option<Id> = r.get(1)?;
                    let (before, inside, internal): (i64, i64, i64) =
                        (r.get(2)?, r.get(3)?, r.get(4)?);
                    let f = if side == "dr" {
                        CarrierFigures {
                            open: before,
                            turn_dr: inside,
                            alloc_dr: internal,
                            ..CarrierFigures::default()
                        }
                    } else {
                        CarrierFigures {
                            open: -before,
                            turn_cr: inside,
                            alloc_cr: internal,
                            ..CarrierFigures::default()
                        }
                    };
                    out.entry((account, carrier)).or_default().add(&f);
                }
            }
        }
        out.retain(|_, f| !f.is_zero());
        Ok(out)
    }
}

/// The internal turnovers of an allocation of an account between two subconto keys
/// ([`ReadCtx::allocation_pairs`]): `(account, debit subconto, credit subconto)` → the amount,
/// scaled.
pub type AllocationPairs = BTreeMap<(String, [Option<String>; 3], [Option<String>; 3]), i64>;

impl ReadCtx<'_> {
    /// The internal turnovers of an allocation (`EntryKind::Allocation`: Дт 23 Кт 23, the same
    /// account on both sides) of `accounts` dated `from..=to`, by the subconto of the two sides. A
    /// report of the turnovers by a detail leaves out of a row only the pairs whose two sides both
    /// fall into that row: a pair between two rows moves the balance from one to the other, and its
    /// turnovers keep «opening + turnovers = closing» for both.
    pub fn allocation_pairs(
        &self,
        org: &Id,
        accounts: &[String],
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<AllocationPairs> {
        let mut out = AllocationPairs::new();
        if accounts.is_empty() {
            return Ok(out);
        }
        let mut p = SqlParams::new();
        let o = p.push(*org);
        let f = p.push(from);
        let t = p.push(to);
        let a = p.push(crate::platform::ledger::gl::EntryKind::Allocation.code());
        let list = p.push_list(accounts.iter().cloned());
        // The key: the account and the subconto of both sides, as the columns of the declaration.
        let keys: Vec<&str> = std::iter::once(at::DR)
            .chain(at::DR_SUB)
            .chain(at::CR_SUB)
            .map(|c| sql::col(at::name(c)))
            .collect();
        let keys = keys.join(", ");
        let sql = format!(
            "SELECT {keys}, SUM({amount})
               FROM led_core_gl_entries
              WHERE {org} = {o} AND {date} >= {f} AND {date} <= {t} AND {kind} = {a}
                AND {dr} IN {list} AND {cr} = {dr}
              GROUP BY {keys}",
            amount = sql::col(at::name(at::AMOUNT)),
            org = sql::col(at::name(at::ORG)),
            date = sql::col(at::name(at::DATE)),
            kind = sql::col(at::name(at::KIND)),
            dr = sql::col(at::name(at::DR)),
            cr = sql::col(at::name(at::CR)),
        );
        let mut stmt = self.conn().prepare_cached(&sql)?;
        let refs = p.refs();
        let mut rows = stmt.query(refs.as_slice())?;
        while let Some(r) = rows.next()? {
            let account: String = r.get(0)?;
            let dr = [r.get(1)?, r.get(2)?, r.get(3)?];
            let cr = [r.get(4)?, r.get(5)?, r.get(6)?];
            let amount: i64 = r.get(7)?;
            *out.entry((account, dr, cr)).or_default() += amount;
        }
        Ok(out)
    }
}

/// The sides on accounts of the corrections of errors of past years
/// ([`ReadCtx::prior_year_corrections`]): `(cost object, the replaced account of the past year)` →
/// (debit, credit), scaled.
pub type PriorYearCorrections = BTreeMap<(Option<Id>, String), (i64, i64)>;

impl ReadCtx<'_> {
    /// The sides on `accounts`, dated `from..=to`, of the entries that correct an error of a past
    /// year (`EntryKind::PriorYearCorrection`: Дт 23 [object] Кт 441 instead of the storno of Дт
    /// 903; the side of 44 names the replaced account), by the cost object of the side and the
    /// replaced account. Reports by cost object show them apart from the costs of the period. The
    /// corrections are rare, so they are read from the entries.
    pub fn prior_year_corrections(
        &self,
        org: &Id,
        accounts: &[String],
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<PriorYearCorrections> {
        let mut out = PriorYearCorrections::new();
        if accounts.is_empty() {
            return Ok(out);
        }
        let kind = crate::platform::ledger::gl::EntryKind::PriorYearCorrection.code();
        for side in ["dr", "cr"] {
            let mut p = SqlParams::new();
            let o = p.push(*org);
            let f = p.push(from);
            let t = p.push(to);
            let k = p.push(kind);
            let list = p.push_list(accounts.iter().cloned());
            let sql = format!(
                "SELECT {side}_carrier, COALESCE(origin_account, ''), SUM(amount)
                   FROM led_core_gl_entries
                  WHERE org_id = {o} AND date >= {f} AND date <= {t} AND entry_kind = {k}
                    AND {side}_account IN {list}
                  GROUP BY {side}_carrier, origin_account"
            );
            let mut stmt = self.conn().prepare_cached(&sql)?;
            let refs = p.refs();
            let mut rows = stmt.query(refs.as_slice())?;
            while let Some(r) = rows.next()? {
                let carrier: Option<Id> = r.get(0)?;
                let origin: String = r.get(1)?;
                let amount: i64 = r.get(2)?;
                let e = out.entry((carrier, origin)).or_default();
                if side == "dr" {
                    e.0 += amount;
                } else {
                    e.1 += amount;
                }
            }
        }
        Ok(out)
    }
}

impl ReadCtx<'_> {
    /// The corrections of errors of past years (`EntryKind::PriorYearCorrection`) dated `from..=to`
    /// whose replaced account (`origin_account` of the side of 44) is one of `replaced`, by the
    /// cost object of the replaced account (`origin_carrier`) and that account. Returns
    /// `(debit, credit)` of the side of 44, which takes the place of the replaced account on the
    /// same side: Дт 361 Кт 441 instead of Кт 703 is a credit of 703 («Д += кредит 44 − дебет 44 …
    /// із заміщеним 70x»). `equity` holds the codes of 44 with its sub-accounts (the platform does
    /// not name the accounts of the accounting).
    pub fn prior_year_replaced(
        &self,
        org: &Id,
        replaced: &[String],
        equity: &[String],
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<PriorYearCorrections> {
        let mut out = PriorYearCorrections::new();
        if replaced.is_empty() || equity.is_empty() {
            return Ok(out);
        }
        let kind = crate::platform::ledger::gl::EntryKind::PriorYearCorrection.code();
        let mut p = SqlParams::new();
        let o = p.push(*org);
        let f = p.push(from);
        let t = p.push(to);
        let k = p.push(kind);
        let on_debit = p.push_list(equity.iter().cloned());
        let list = p.push_list(replaced.iter().cloned());
        let sql = format!(
            "SELECT origin_carrier, origin_account,
                    SUM(CASE WHEN dr_account IN {on_debit} THEN amount ELSE 0 END),
                    SUM(CASE WHEN dr_account IN {on_debit} THEN 0 ELSE amount END)
               FROM led_core_gl_entries
              WHERE org_id = {o} AND date >= {f} AND date <= {t} AND entry_kind = {k}
                AND origin_account IN {list}
              GROUP BY origin_carrier, origin_account"
        );
        let mut stmt = self.conn().prepare_cached(&sql)?;
        let refs = p.refs();
        let mut rows = stmt.query(refs.as_slice())?;
        while let Some(r) = rows.next()? {
            let carrier: Option<Id> = r.get(0)?;
            let origin: String = r.get(1)?;
            let e = out.entry((carrier, origin)).or_default();
            e.0 += r.get::<_, i64>(2)?;
            e.1 += r.get::<_, i64>(3)?;
        }
        Ok(out)
    }
}

/// The cost object of a key of the fold; empty text means none.
fn carrier_of(text: &str) -> Result<Option<Id>> {
    if text.is_empty() {
        return Ok(None);
    }
    Id::parse(text).map(Some).map_err(|_| {
        crate::error::Error::internal(format!("об'єкт витрат «{text}» у згортці — не id"))
    })
}

/// What a side must carry ([`ReadCtx::analytic_sides`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SideHas {
    /// The value of an analytic type (`Expr::Analytic`: a slot, a cost object of the type, a set,
    /// a derived value at the end of the period).
    Analytic(crate::platform::analytics::AnalyticTypeCode, String),
    /// The cost object of the side, of any type.
    CostObject(Id),
    /// The subconto at a (0-based) position of the side's account.
    Slot(usize, String),
}

/// The sides that carry the values ([`ReadCtx::analytic_sides`]): `(entry id, debit side)` within
/// the period. For their balance before it, use [`ReadCtx::analytic_figures`] (read from the fold).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AnalyticSides {
    pub sides: std::collections::HashSet<(i64, bool)>,
}

impl ReadCtx<'_> {
    /// The sides of `org`, dated `from..=to`, whose account is one of `accounts` (`None`: every
    /// account) and that carry every one of `has`, read by the single expression of the analytics
    /// ([`crate::platform::ledger::query::Expr::Analytic`]). These are the entries of a card of an
    /// account or of an analytic value narrowed by a type.
    pub fn analytic_sides(
        &self,
        org: &Id,
        accounts: Option<&[String]>,
        has: &[SideHas],
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<AnalyticSides> {
        use crate::platform::ledger::query::{Cond, Expr, KeyVal, Op, Param, QueryPlan, Relation};
        let mut within = side_conds(org, accounts, has);
        within.push(Cond::Cmp {
            expr: Expr::Col("date"),
            op: Op::Ge,
            value: Param::Date(from),
        });
        within.push(Cond::Cmp {
            expr: Expr::Col("date"),
            op: Op::Le,
            value: Param::Date(to),
        });
        let rows = self.run_reading(QueryPlan {
            keys: vec![Expr::Col("id"), Expr::Col("side")],
            at: Some(to),
            ..QueryPlan::new(Relation::Sides { branch: within })
        })?;
        let mut out = AnalyticSides::default();
        for r in rows {
            if let (KeyVal::Int(id), Some(side)) = (&r.keys[0], r.keys[1].as_str()) {
                out.sides.insert((*id, side == "dr"));
            }
        }
        Ok(out)
    }
}

/// The conditions that select the sides of `org` on `accounts` (`None`: every account) that carry
/// every one of `has`. They apply to [`crate::platform::ledger::query::Relation::Sides`] and,
/// without a slot, to [`crate::platform::ledger::query::Relation::AnalyticTotals`].
fn side_conds(
    org: &Id,
    accounts: Option<&[String]>,
    has: &[SideHas],
) -> Vec<crate::platform::ledger::query::Cond> {
    use crate::platform::ledger::query::{Cond, Expr, Op, Param, SideSel};
    let mut out = vec![Cond::Cmp {
        expr: Expr::Col("org_id"),
        op: Op::Eq,
        value: Param::Text(org.to_string()),
    }];
    if let Some(list) = accounts {
        out.push(Cond::In {
            expr: Expr::Col("acc"),
            values: list.iter().map(|a| Param::Text(a.clone())).collect(),
            negate: false,
        });
    }
    for h in has {
        out.push(match h {
            SideHas::Analytic(code, value) => Cond::Cmp {
                expr: Expr::Analytic {
                    side: SideSel::Own,
                    code: code.clone(),
                },
                op: Op::Eq,
                value: Param::Text(value.clone()),
            },
            SideHas::CostObject(id) => Cond::Cmp {
                expr: Expr::Col("co"),
                op: Op::Eq,
                value: Param::Text(id.to_string()),
            },
            SideHas::Slot(i, value) => Cond::Cmp {
                expr: Expr::Col(match i {
                    0 => "s1",
                    1 => "s2",
                    _ => "s3",
                }),
                op: Op::Eq,
                value: Param::Text(value.clone()),
            },
        });
    }
    out
}

/// What [`ReadCtx::analytic_figures`] reads: the sides of the leaf accounts `accounts` (codes as
/// they appear in the entries) that carry every one of `has`, by the values of the types `codes`.
#[derive(Debug, Clone, Copy)]
pub struct ValueRead<'a> {
    pub accounts: &'a [String],
    pub codes: &'a [crate::platform::analytics::AnalyticTypeCode],
    pub has: &'a [SideHas],
}

/// A group key of [`ReadCtx::analytic_figures`]: the leaf account, the subconto and the currency of
/// the sides (`[None; 3]` and `None` for an account read from the fold, whose balance is the split
/// of its net one with nothing to expand it) and the values of the types of [`ValueRead::codes`],
/// in their order.
pub type ValueKey = (
    String,
    [Option<String>; 3],
    Option<String>,
    Vec<Option<String>>,
);

impl ReadCtx<'_> {
    /// Runs a read of the core by a query plan with the limits of a report (60 s; the rows of a
    /// grouping).
    fn run_reading(
        &self,
        plan: crate::platform::ledger::query::QueryPlan,
    ) -> Result<Vec<crate::platform::ledger::query::Row>> {
        use crate::platform::ledger::query::{Limits, QueryError};
        self.query(
            &plan,
            Limits {
                deadline: std::time::Instant::now() + std::time::Duration::from_secs(60),
                max_rows: 5_000_000,
            },
        )
        .map_err(|e| match e {
            QueryError::Failed(e) => e,
            QueryError::Deadline | QueryError::TooManyRows => crate::error::Error::business(
                "Відбір за аналітикою не встиг виконатися: звузьте період чи рахунок",
            ),
        })
    }

    /// The balance before `from` and the turnovers of `from..=to` (the internal ones of an
    /// allocation apart) of the sides of [`ValueRead`], grouped by [`ValueKey`]. Every value is
    /// read by the single expression of the analytics,
    /// [`crate::platform::ledger::query::Expr::Analytic`] (a slot, a cost object of the type, a
    /// set, a derived value at `to`). Used by «Картка аналітики», «Аналіз аналітики», the detail of
    /// the trial balance by a type, and the balance of a card and of «Аналіз рахунку» narrowed by a
    /// type.
    ///
    /// **Where from** («агрегат ⋈ led_core_dim_set_items за ключем»). An account is read from the
    /// fold `BY_ANALYTICS` by whole months
    /// ([`crate::platform::ledger::query::Relation::AnalyticTotals`]), plus the entries of the
    /// months the period cuts, if it has none of the types in a subconto slot, its analytics is not
    /// derived and its balance is the split of its net one (it is not active-passive with
    /// subconto). A database with twice the entries of the same combinations reads the same rows of
    /// the fold. The fold keeps only the sides with a cost object, a set or an internal turnover,
    /// so without `has` the group of such an account without any value is its total
    /// ([`ReadCtx::account_saldo`]) less the groups with one. Every other account is read from its
    /// entries: the slot is a subconto, and an active-passive account is expanded by it.
    pub fn analytic_figures(
        &self,
        org: &Id,
        read: ValueRead<'_>,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<BTreeMap<ValueKey, CarrierFigures>> {
        use crate::platform::ledger::accounts::AccountKind;
        use crate::platform::ledger::query::{Agg, Cond, Expr, KeyVal, Op, Param, QueryPlan};
        use crate::platform::ledger::query::{Relation, SideSel};
        let mut out: BTreeMap<ValueKey, CarrierFigures> = BTreeMap::new();
        if read.accounts.is_empty() {
            return Ok(out);
        }
        let chart = self.chart()?;
        let mut types: Vec<&crate::platform::analytics::AnalyticTypeCode> =
            read.codes.iter().collect();
        for h in read.has {
            if let SideHas::Analytic(code, _) = h {
                types.push(code);
            }
        }
        let by_slot = read.has.iter().any(|h| matches!(h, SideHas::Slot(..)));
        let (folded, entered): (Vec<String>, Vec<String>) =
            read.accounts.iter().cloned().partition(|a| {
                chart.get(a).is_some_and(|acc| {
                    !by_slot
                        && types
                            .iter()
                            .all(|t| acc.subconto_index(t.as_str()).is_none())
                        && (acc.subconto.is_empty() || !self.app().derived_analytics(&chart, a))
                        && !(acc.kind == AccountKind::ActivePassive && !acc.subconto.is_empty())
                })
            });
        let n = read.codes.len();
        let values = |r: &crate::platform::ledger::query::Row, at: usize| -> Vec<Option<String>> {
            r.keys[at..at + n].iter().map(KeyVal::text).collect()
        };
        let analytic_keys = || {
            read.codes.iter().map(|c| Expr::Analytic {
                side: SideSel::Own,
                code: c.clone(),
            })
        };
        let dated = |list: &[String], lo: Option<NaiveDate>, hi: NaiveDate, strict: bool| {
            let mut c = side_conds(org, Some(list), read.has);
            if let Some(lo) = lo {
                c.push(Cond::Cmp {
                    expr: Expr::Col("date"),
                    op: Op::Ge,
                    value: Param::Date(lo),
                });
            }
            c.push(Cond::Cmp {
                expr: Expr::Col("date"),
                op: if strict { Op::Lt } else { Op::Le },
                value: Param::Date(hi),
            });
            c
        };
        let alloc = crate::platform::ledger::gl::EntryKind::Allocation.code();
        // The sides of `branch` grouped by the account, the subconto (`subs`), the values and the
        // kind of the entry: (key, debit, credit, an internal turnover).
        let sides = |branch: Vec<Cond>, subs: bool| -> Result<Vec<(ValueKey, i64, i64, bool)>> {
            let mut keys = vec![Expr::Col("acc")];
            if subs {
                keys.extend([
                    Expr::Col("s1"),
                    Expr::Col("s2"),
                    Expr::Col("s3"),
                    Expr::Col("cur"),
                ]);
            }
            keys.extend(analytic_keys());
            keys.push(Expr::Col("kind"));
            let at = if subs { 5 } else { 1 };
            let mut rows = Vec::new();
            for r in self.run_reading(QueryPlan {
                keys,
                aggs: vec![Agg::Sum("dr"), Agg::Sum("cr")],
                at: Some(to),
                ..QueryPlan::new(Relation::Sides { branch })
            })? {
                let Some(account) = r.keys[0].text() else {
                    continue;
                };
                let (sub, currency) = if subs {
                    (
                        [r.keys[1].text(), r.keys[2].text(), r.keys[3].text()],
                        r.keys[4].text(),
                    )
                } else {
                    Default::default()
                };
                let internal = r.keys[at + n].as_str() == Some(alloc);
                rows.push((
                    (account, sub, currency, values(&r, at)),
                    r.vals[0],
                    r.vals[1],
                    internal,
                ));
            }
            Ok(rows)
        };
        // Into the balance (`opening`) or into the turnovers.
        let add = |out: &mut BTreeMap<ValueKey, CarrierFigures>,
                   rows: Vec<(ValueKey, i64, i64, bool)>,
                   opening: bool| {
            for (key, dr, cr, internal) in rows {
                let f = out.entry(key).or_default();
                if opening {
                    f.open += dr - cr;
                } else {
                    f.turn_dr += dr;
                    f.turn_cr += cr;
                    if internal {
                        f.alloc_dr += dr;
                        f.alloc_cr += cr;
                    }
                }
            }
        };
        if !entered.is_empty() {
            add(
                &mut out,
                sides(dated(&entered, None, from, true), true)?,
                true,
            );
            add(
                &mut out,
                sides(dated(&entered, Some(from), to, false), true)?,
                false,
            );
        }
        if !folded.is_empty() {
            let (first, last) = (Period::of(from), Period::of(to));
            let whole = |p: Period| p.first_day() >= from && p.last_day() <= to;
            let mut conds = side_conds(org, Some(&folded), read.has);
            conds.push(Cond::Cmp {
                expr: Expr::Col("period"),
                op: Op::Le,
                value: Param::Text(last.to_string()),
            });
            let mut keys = vec![Expr::Col("acc"), Expr::Col("period")];
            keys.extend(analytic_keys());
            let (first_s, last_s) = (first.to_string(), last.to_string());
            for r in self.run_reading(QueryPlan {
                keys,
                aggs: vec![
                    Agg::Sum("dr"),
                    Agg::Sum("cr"),
                    Agg::Sum("adr"),
                    Agg::Sum("acr"),
                ],
                conds,
                at: Some(to),
                ..QueryPlan::new(Relation::AnalyticTotals)
            })? {
                let (Some(account), Some(period)) = (r.keys[0].text(), r.keys[1].text()) else {
                    continue;
                };
                // A month the period cuts is read from its entries.
                if (period == first_s && !whole(first)) || (period == last_s && !whole(last)) {
                    continue;
                }
                let f = out
                    .entry((account, Default::default(), None, values(&r, 2)))
                    .or_default();
                if period < first_s {
                    f.open += r.vals[0] - r.vals[1];
                } else {
                    f.turn_dr += r.vals[0];
                    f.turn_cr += r.vals[1];
                    f.alloc_dr += r.vals[2];
                    f.alloc_cr += r.vals[3];
                }
            }
            // The months the period cuts: the part before the period goes into the balance, the
            // part inside it into the turnovers.
            if !whole(first) && first.first_day() < from {
                let before = sides(dated(&folded, Some(first.first_day()), from, true), false)?;
                add(&mut out, before, true);
            }
            let mut cut: Vec<Period> = Vec::new();
            for p in [first, last] {
                if !whole(p) && !cut.contains(&p) {
                    cut.push(p);
                }
            }
            for p in cut {
                let lo = p.first_day().max(from);
                let hi = p.last_day().min(to);
                let inside = sides(dated(&folded, Some(lo), hi, false), false)?;
                add(&mut out, inside, false);
            }
            // Without a filter: the group without a value of a folded account is the rest of it.
            if read.has.is_empty() {
                let totals = self.account_saldo(org, "", from, to, &chart)?;
                for account in &folded {
                    let Some(t) = totals.get(account) else {
                        continue;
                    };
                    let mut rest = CarrierFigures {
                        open: (t.open_dr - t.open_cr).to_scaled(),
                        turn_dr: t.turn_dr.to_scaled(),
                        turn_cr: t.turn_cr.to_scaled(),
                        ..CarrierFigures::default()
                    };
                    let none: ValueKey = (account.clone(), Default::default(), None, vec![None; n]);
                    for (k, f) in
                        out.range((account.clone(), Default::default(), None, Vec::new())..)
                    {
                        if k.0 != *account {
                            break;
                        }
                        if *k != none {
                            rest.open -= f.open;
                            rest.turn_dr -= f.turn_dr;
                            rest.turn_cr -= f.turn_cr;
                        }
                    }
                    let f = out.entry(none).or_default();
                    f.open = rest.open;
                    f.turn_dr = rest.turn_dr;
                    f.turn_cr = rest.turn_cr;
                }
            }
        }
        out.retain(|_, f| !f.is_zero());
        Ok(out)
    }
}

/// The internal turnovers of an allocation of an account between two keys of values
/// ([`ReadCtx::allocation_value_pairs`]): `(account, the values of the debit side, of the credit
/// side)` → the amount, scaled.
pub type ValuePairs = BTreeMap<(String, Vec<Option<String>>, Vec<Option<String>>), i64>;

impl ReadCtx<'_> {
    /// The internal turnovers of an allocation (`EntryKind::Allocation`: Дт 23 Кт 23, the same
    /// account on both sides) of `accounts` dated `from..=to`, by the values of the types `codes`
    /// on the two sides: the single expression of the analytics applied to the own and to the
    /// corresponding side ([`crate::platform::ledger::query::Expr::Analytic`]). A report by a
    /// detail leaves out of a row only the pairs whose two sides both fall into it: a pair between
    /// two rows moves the balance from one to the other, and its turnovers keep «opening +
    /// turnovers = closing» for both. Only the accounts with an internal turnover in the fold are
    /// worth asking about ([`ReadCtx::cost_object_figures`]).
    pub fn allocation_value_pairs(
        &self,
        org: &Id,
        accounts: &[String],
        codes: &[crate::platform::analytics::AnalyticTypeCode],
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<ValuePairs> {
        use crate::platform::ledger::query::{
            Agg, Cond, Expr, KeyVal, Op, Param, QueryPlan, Relation, SideSel,
        };
        let mut out = ValuePairs::new();
        if accounts.is_empty() {
            return Ok(out);
        }
        let mut branch = side_conds(org, Some(accounts), &[]);
        branch.extend([
            Cond::Cmp {
                expr: Expr::Col("date"),
                op: Op::Ge,
                value: Param::Date(from),
            },
            Cond::Cmp {
                expr: Expr::Col("date"),
                op: Op::Le,
                value: Param::Date(to),
            },
            Cond::Cmp {
                expr: Expr::Col("kind"),
                op: Op::Eq,
                value: Param::Text(
                    crate::platform::ledger::gl::EntryKind::Allocation
                        .code()
                        .to_string(),
                ),
            },
        ]);
        // Each entry once: by its debit side, the credit one is the corresponding side.
        let conds = vec![Cond::Cmp {
            expr: Expr::Col("side"),
            op: Op::Eq,
            value: Param::Text("dr".to_string()),
        }];
        let n = codes.len();
        let mut keys = vec![Expr::Col("acc"), Expr::Col("corr")];
        for side in [SideSel::Own, SideSel::Corr] {
            keys.extend(codes.iter().map(|c| Expr::Analytic {
                side,
                code: c.clone(),
            }));
        }
        for r in self.run_reading(QueryPlan {
            keys,
            aggs: vec![Agg::Sum("dr")],
            conds,
            at: Some(to),
            ..QueryPlan::new(Relation::Sides { branch })
        })? {
            let (Some(account), Some(corr)) = (r.keys[0].text(), r.keys[1].text()) else {
                continue;
            };
            if account != corr {
                continue;
            }
            let dr: Vec<Option<String>> = r.keys[2..2 + n].iter().map(KeyVal::text).collect();
            let cr: Vec<Option<String>> =
                r.keys[2 + n..2 + 2 * n].iter().map(KeyVal::text).collect();
            *out.entry((account, dr, cr)).or_default() += r.vals[0];
        }
        Ok(out)
    }
}
