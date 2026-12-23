//! `engine.batch_nonnegative`: at every moment, the balance of every batch of a valued register is
//! not negative and a batch without quantity has no cost, both for `stock` and for every valued
//! register a module declares.
//!
//! **Basis.** НП(С)БО 9 «Запаси» п. 16 (the cost of an issue by the method of the accounting
//! policy) and п. 20 (FIFO: the issued goods are valued at the cost of the first goods in the order
//! they came to the enterprise): a batch (the receipt document a layer came with) cannot give out
//! more than it brought in. МР № 2 п. 5.3 (the analytical accounting of inventories in money and in
//! natural measures): a batch with zero quantity carries no amount.
//!
//! **What is checked.** For every batch a recorder moves (register, location, item, batch), the
//! balance of the batch after each moment of the recorder: quantity ≥ 0, amount ≥ 0, quantity 0 ⇒
//! amount 0. A movement without a batch is a sum-only movement or the deficit of a shortage issued
//! by the average method or an allowed negative balance; it belongs to no batch. The rows of the
//! recorder are those the check is given (the state before the transaction for the differential
//! commit). The other recorders are the stored balance of the batch up to the moment without this
//! recorder: one aggregate of the database, or, from the second recorder of a batch in one check on
//! (a back-dated receipt that revalues every later issue, the full check), the running balance of
//! the batch read once (`BatchTimeline`). Every moment of a batch belongs to a recorder, so the
//! full check (`integrity.start`) sees the balance of the batch at every moment.
//!
//! **Exceptions.** A «batch» that never had a quantity on the key is not a layer. This is an amount
//! without quantity typed by hand that names no batch when the key has no layer (or by the average
//! method): the provider adds it to the key, and `engine.stock_zero_qty_zero_amount` judges the
//! key. With a layer such an amount goes to the newest batch, and the movement names it (the
//! register side of `stock`, `CostingProvider::newest_batch`). On a key where the policy allows a
//! negative balance on the date of the moment (`allowNegativeStock`, the register's `unless_policy`
//! flag, only where the scope of the register allows it; for `stock`, a retail warehouse;
//! `ReadCtx::negative_allowed_on`), a shortage is written off without layers (no batch). The
//! receipt that covers it later keeps the covered units in its batch of the register, apart from
//! the layers of the costing.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use kernel::{Amount, Moment, MomentBound, Qty};
use serde_json::json;

use super::super::valued::{ValuedRegister, valued_registers};
use crate::accounting::invariants::SINCE;
use crate::error::Result;
use crate::platform::integrity::{
    Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RecorderData,
    RuleMeta,
};
use crate::platform::ledger::registers::{
    DimFilter, Exclude, MovementQuery, RegisterDef, StoredMovement,
};

/// Code of the rule.
pub const BATCH_NONNEGATIVE: &str = "engine.batch_nonnegative";

/// See the module documentation.
pub struct BatchNonnegative;

/// A batch of a valued register: the register, the values of its location dimensions, the
/// item and the batch.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct BatchKey {
    register: String,
    location: Vec<String>,
    item: String,
    batch: String,
}

impl BatchKey {
    fn of(v: &ValuedRegister, m: &StoredMovement) -> Option<BatchKey> {
        let batch = m.row.dim(v.batch).filter(|b| !b.is_empty())?;
        let item = m.row.dim(v.item).filter(|i| !i.is_empty())?;
        let mut location = Vec::with_capacity(v.location.len());
        for d in v.location {
            // saturate: a dimension not set in the row is blank
            location.push(m.row.dim(d).unwrap_or_default().to_string());
        }
        Some(BatchKey {
            register: v.register.to_string(),
            location,
            item: item.to_string(),
            batch: batch.to_string(),
        })
    }

    fn filter(&self, v: &ValuedRegister) -> DimFilter {
        let mut f = DimFilter::new();
        for (d, value) in v.location.iter().zip(&self.location) {
            f = if value.is_empty() {
                f.is_null(d)
            } else {
                f.eq(d, value)
            };
        }
        f.eq(v.item, &self.item).eq(v.batch, &self.batch)
    }
}

/// What is wrong with the balance of a batch after a moment.
struct Breach {
    moment: Moment,
    qty: Qty,
    amount: Amount,
}

impl Breach {
    /// `None` when the balance is valid.
    fn of(moment: Moment, qty: Qty, amount: Amount) -> Option<Breach> {
        let bad = qty.is_negative() || amount.is_negative() || (qty.is_zero() && !amount.is_zero());
        bad.then_some(Breach {
            moment,
            qty,
            amount,
        })
    }

    /// The size of the discrepancy for the differential commit: the negative quantity and the
    /// amount that is negative or has no quantity.
    fn magnitude(&self) -> kernel::Decimal {
        let q = if self.qty.is_negative() {
            self.qty.decimal().abs()
        } else {
            kernel::Decimal::ZERO
        };
        let a = if self.amount.is_negative() || self.qty.is_zero() {
            self.amount.decimal().abs()
        } else {
            kernel::Decimal::ZERO
        };
        q + a
    }
}

/// The batches that one check has asked for (keyed by organization and batch): how often, and from
/// the second request on, the running balance of the stored movements of the batch.
#[derive(Default)]
struct BatchMemo(RefCell<HashMap<(kernel::Id, BatchKey), Seen>>);

#[derive(Clone)]
enum Seen {
    Once,
    Timeline(Rc<BatchTimeline>),
}

/// The stored movements of one batch in the order of their moments, with running sums. The balance
/// of the other recorders at a moment is the running sum through the moment minus the recorder's
/// own stored rows through it, which is what one database aggregate without the recorder gives. A
/// check that judges many recorders of one batch (a back-dated receipt makes the costing revalue
/// every later issue of it; the full check judges every document) reads the batch once instead of
/// running one aggregate per recorder and moment, which grows with the square of the issues.
struct BatchTimeline {
    /// The moment of every stored row, ascending.
    moments: Vec<Moment>,
    /// The balance after each row.
    running: Vec<(Qty, Amount)>,
    /// The signed rows of each recorder: moment, quantity, amount.
    by_recorder: HashMap<kernel::Id, Vec<(Moment, Qty, Amount)>>,
}

impl BatchTimeline {
    fn read(
        ctx: &CheckCtx<'_>,
        v: &ValuedRegister,
        org: &kernel::Id,
        key: &BatchKey,
    ) -> Result<BatchTimeline> {
        // Ordered by moment (date, seq), then id.
        let rows = ctx
            .read
            .movements(&MovementQuery::new(v.register, *org).filter(key.filter(v)))?;
        let mut t = BatchTimeline {
            moments: Vec::with_capacity(rows.len()),
            running: Vec::with_capacity(rows.len()),
            by_recorder: HashMap::new(),
        };
        let (mut qty, mut amount) = (Qty::ZERO, Amount::ZERO);
        for m in rows {
            let (mut q, mut a) = (m.row.qty(v.qty)?, m.row.amount(v.amount)?);
            if m.sign < 0 {
                q = -q;
                a = -a;
            }
            qty += q;
            amount += a;
            t.moments.push(m.moment);
            t.running.push((qty, amount));
            t.by_recorder
                .entry(m.recorder_id)
                .or_default()
                .push((m.moment, q, a));
        }
        Ok(t)
    }

    /// The balance of the batch through `moment` without the stored rows of `recorder`.
    fn others_through(&self, moment: Moment, recorder: &kernel::Id) -> (Qty, Amount) {
        let n = self.moments.partition_point(|m| *m <= moment);
        let (mut qty, mut amount) = match n {
            0 => (Qty::ZERO, Amount::ZERO),
            n => self.running[n - 1],
        };
        for (m, q, a) in self.by_recorder.get(recorder).into_iter().flatten() {
            if *m <= moment {
                qty -= *q;
                amount -= *a;
            }
        }
        (qty, amount)
    }
}

/// The balance of a batch without one recorder, at the moments of that recorder. The first request
/// for a batch in a check queries the database (one aggregate per moment, so a single posting reads
/// no more than it needs); later requests read the running balance of the batch, which is read
/// once.
enum Others<'c, 'a> {
    Aggregate {
        ctx: &'c CheckCtx<'a>,
        register: &'static str,
        org: kernel::Id,
        filter: DimFilter,
        exclude: Exclude,
        qty: &'static str,
        amount: &'static str,
    },
    Timeline {
        timeline: Rc<BatchTimeline>,
        recorder: kernel::Id,
    },
}

impl<'c, 'a> Others<'c, 'a> {
    fn new(
        ctx: &'c CheckCtx<'a>,
        v: &ValuedRegister,
        org: &kernel::Id,
        key: &BatchKey,
        recorder: crate::typed::AnyDocRef,
    ) -> Result<Self> {
        let recorder = recorder.id();
        let memo = ctx.shared_typed(BATCH_NONNEGATIVE, BatchMemo::default);
        let k = (*org, key.clone());
        let seen = memo.0.borrow().get(&k).cloned();
        let timeline = match seen {
            None => {
                memo.0.borrow_mut().insert(k, Seen::Once);
                return Ok(Others::Aggregate {
                    ctx,
                    register: v.register,
                    org: *org,
                    filter: key.filter(v),
                    exclude: Exclude::recorder(recorder),
                    qty: v.qty,
                    amount: v.amount,
                });
            }
            Some(Seen::Once) => {
                let t = Rc::new(BatchTimeline::read(ctx, v, org, key)?);
                memo.0.borrow_mut().insert(k, Seen::Timeline(t.clone()));
                t
            }
            Some(Seen::Timeline(t)) => t,
        };
        Ok(Others::Timeline { timeline, recorder })
    }

    /// The balance of the other recorders through `moment` (inclusive).
    fn through(&self, moment: Moment) -> Result<(Qty, Amount)> {
        match self {
            Others::Aggregate {
                ctx,
                register,
                org,
                filter,
                exclude,
                qty,
                amount,
            } => {
                let row = ctx.read.balance_total_excluding(
                    register,
                    org,
                    MomentBound::Through(moment),
                    filter,
                    exclude,
                )?;
                Ok((row.qty(qty)?, row.amount(amount)?))
            }
            Others::Timeline { timeline, recorder } => {
                Ok(timeline.others_through(moment, recorder))
            }
        }
    }
}

/// The first invalid balance of a batch over its movements in the order of their moments: the
/// arithmetic of the rule (the rule itself takes the balance at the moments of a recorder).
#[cfg(test)]
fn first_breach(moves: &[(Moment, i8, Qty, Amount)]) -> Option<Breach> {
    let mut by_moment: BTreeMap<Moment, (Qty, Amount)> = BTreeMap::new();
    for (moment, sign, qty, amount) in moves {
        let e = by_moment
            .entry(*moment)
            .or_insert((Qty::ZERO, Amount::ZERO));
        if *sign < 0 {
            e.0 -= *qty;
            e.1 -= *amount;
        } else {
            e.0 += *qty;
            e.1 += *amount;
        }
    }
    let (mut qty, mut amount) = (Qty::ZERO, Amount::ZERO);
    for (moment, (q, a)) in by_moment {
        qty += q;
        amount += a;
        if let Some(b) = Breach::of(moment, qty, amount) {
            return Some(b);
        }
    }
    None
}

impl Invariant for BatchNonnegative {
    fn code(&self) -> &str {
        BATCH_NONNEGATIVE
    }

    fn label(&self) -> &str {
        "Залишок кожної партії запасів не від'ємний, партія без кількості не має вартості"
    }

    fn norm(&self) -> &str {
        "НП(С)БО 9 «Запаси» п. 16, 20 (собівартість вибуття за методом облікової політики; ФІФО — у послідовності надходження партій); Методичні рекомендації з бухгалтерського обліку запасів, наказ Мінфіну від 10.01.2007 № 2, п. 5.3"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    /// An L2 rule of every valued register. Modules declare the registers after the core, so the
    /// rule names none of them and examines the movements of every recorder (a recorder without a
    /// batch of a valued register costs nothing).
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("НП(С)БО 9 «Запаси»", "п. 16, 20", 2023, 1, 1))
            .also(Basis::verified(
                "Методичні рекомендації з бухгалтерського обліку запасів, наказ Мінфіну від 10.01.2007 № 2",
                "п. 5.3",
                2022,
                10,
                18,
            ))
            .area("stock")
            .level(Level::L2)
            .gate(Gate::Commit)
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerRecorder)
            .legal_paths(&["opening_balance", "manual_operation"])
            .violation_test(
                "engine/crates/engine/tests/it/integrity_stock_rules.rs::an_issue_of_a_batch_beyond_its_quantity_is_rolled_back",
            )
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let app = ctx.read.app();
        let valued = valued_registers(app);
        let mut keys: BTreeMap<BatchKey, Vec<&StoredMovement>> = BTreeMap::new();
        for m in &doc.movements {
            let Some(v) = valued.iter().find(|v| v.register == m.register) else {
                continue;
            };
            if let Some(k) = BatchKey::of(v, m) {
                keys.entry(k).or_default().push(m);
            }
        }
        if keys.is_empty() {
            return Ok(());
        }
        for (key, own) in keys {
            let Some(v) = valued.iter().find(|v| v.register == key.register) else {
                continue;
            };
            let Ok(def) = app.register_def(v.register) else {
                continue;
            };
            // Takes the balance of the batch after each moment of the recorder as the other
            // recorders up to the moment (`Others`: one aggregate of the database for the first
            // recorder of the batch in this check, the running balance read once for the next ones)
            // plus the recorder's own rows (those the check is given: the state before the
            // transaction for the differential commit). Every moment of a batch belongs to some
            // recorder, so the full check sees every moment; the commit judges the moments the
            // transaction wrote.
            let mut own_by_moment: BTreeMap<Moment, Vec<&StoredMovement>> = BTreeMap::new();
            for m in &own {
                own_by_moment.entry(m.moment).or_default().push(m);
            }
            let others = Others::new(ctx, v, &doc.org, &key, crate::typed::AnyDocRef(doc.id))?;
            let (mut own_qty, mut own_amount) = (Qty::ZERO, Amount::ZERO);
            let mut breach = None;
            for (moment, rows) in own_by_moment {
                for m in rows {
                    let (q, a) = (m.row.qty(v.qty)?, m.row.amount(v.amount)?);
                    if m.sign < 0 {
                        own_qty -= q;
                        own_amount -= a;
                    } else {
                        own_qty += q;
                        own_amount += a;
                    }
                }
                let (others_qty, others_amount) = others.through(moment)?;
                let (qty, amount) = (others_qty + own_qty, others_amount + own_amount);
                if let Some(b) = Breach::of(moment, qty, amount) {
                    breach = Some(b);
                    break;
                }
            }
            let Some(breach) = breach else {
                continue;
            };
            // A batch that never had a quantity is no layer: an amount without quantity the
            // provider puts into the layers of the key (no goods on the key, the average method).
            if breach.qty.is_zero() && !had_quantity(ctx, v, &doc.org, &key)? {
                continue;
            }
            if negative_allowed_on(ctx, v, &doc.org, &key, breach.moment.date)? {
                continue;
            }
            out.push(finding(ctx, v, def, &key, &breach));
        }
        Ok(())
    }
}

/// Whether a batch ever had a movement with a quantity (the rare path of a breach «amount without
/// quantity»).
fn had_quantity(
    ctx: &CheckCtx<'_>,
    v: &ValuedRegister,
    org: &kernel::Id,
    key: &BatchKey,
) -> Result<bool> {
    for m in ctx
        .read
        .movements(&MovementQuery::new(v.register, *org).filter(key.filter(v)))?
    {
        if !m.row.qty(v.qty)?.is_zero() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether the policy of the organization on `date` lets the key of the batch go negative, by the
/// same rule as the control of the books and the costing (`ReadCtx::negative_allowed_on`: for
/// `stock`, only on a retail warehouse).
fn negative_allowed_on(
    ctx: &CheckCtx<'_>,
    v: &ValuedRegister,
    org: &kernel::Id,
    key: &BatchKey,
    date: chrono::NaiveDate,
) -> Result<bool> {
    let mut dims = serde_json::Map::new();
    for (d, value) in v.location.iter().zip(&key.location) {
        dims.insert(d.to_string(), json!(value));
    }
    dims.insert(v.item.to_string(), json!(key.item));
    ctx.read.negative_allowed_on(v.register, org, date, &dims)
}

fn finding(
    ctx: &CheckCtx<'_>,
    v: &ValuedRegister,
    def: &RegisterDef,
    key: &BatchKey,
    b: &Breach,
) -> Finding {
    let label = |d: &str| {
        def.dims
            .iter()
            .find(|x| x.name == d)
            // saturate: a dimension the register does not declare is named by its code
            .map_or(d.to_string(), |x| x.label.clone())
    };
    let mut place: Vec<String> = v
        .location
        .iter()
        .zip(&key.location)
        .filter(|(_, value)| !value.is_empty())
        .map(|(d, value)| {
            let shown = if def
                .dims
                .iter()
                .any(|x| x.name == *d && x.ref_type.is_some())
            {
                ctx.name(value)
            } else {
                value.clone()
            };
            format!("{}: {shown}", label(d))
        })
        .collect();
    place.push(format!("{}: {}", label(v.item), ctx.name(&key.item)));
    let what = if b.qty.is_negative() {
        "від'ємний залишок"
    } else if b.amount.is_negative() {
        "від'ємна вартість"
    } else {
        "вартість без кількості"
    };
    let mut k = serde_json::Map::new();
    for (d, value) in v.location.iter().zip(&key.location) {
        k.insert(d.to_string(), json!(value));
    }
    k.insert(v.item.to_string(), json!(key.item));
    k.insert(v.batch.to_string(), json!(key.batch));
    Finding::new(format!(
        "Партія «{}» регістру «{}» ({}): {what} на {} — кількість {}, сума {}",
        ctx.name(&key.batch),
        def.label,
        place.join("; "),
        kernel::format_date_ua(b.moment.date),
        kernel::format_qty_ua(b.qty),
        kernel::format_amount_ua(b.amount),
    ))
    .key(json!({"register": v.register, "key": k}))
    .magnitude(b.magnitude())
    .details(json!({
        "register": v.register,
        "key": k,
        "qty": b.qty,
        "amount": b.amount,
        "at": b.moment.date,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn m(day: u32, seq: i64, sign: i8, qty: i64, amount: &str) -> (Moment, i8, Qty, Amount) {
        (
            Moment::new(NaiveDate::from_ymd_opt(2026, 3, day).unwrap(), seq),
            sign,
            Qty::from_int(qty),
            amount.parse().unwrap(),
        )
    }

    #[test]
    fn a_batch_issued_within_its_quantity_is_valid() {
        // 10 × 30,00 = 300,00 received; 4 → 120,00 and the rest 6 → 180,00 issued (FIFO)
        let moves = [
            m(1, 1, 1, 10, "300"),
            m(5, 1, -1, 4, "120"),
            m(9, 1, -1, 6, "180"),
        ];
        assert!(first_breach(&moves).is_none());
    }

    #[test]
    fn an_issue_beyond_the_batch_is_a_breach() {
        let moves = [m(1, 1, 1, 2, "60"), m(5, 1, -1, 3, "90")];
        let b = first_breach(&moves).expect("breach");
        assert_eq!(b.qty, Qty::from_int(-1));
        assert_eq!(b.magnitude(), kernel::Decimal::from(31));
    }

    #[test]
    fn a_batch_without_quantity_has_no_cost() {
        // The whole quantity issued with a kopeck left on the batch.
        let moves = [m(1, 1, 1, 3, "100"), m(5, 1, -1, 3, "99.99")];
        let b = first_breach(&moves).expect("breach");
        assert!(b.qty.is_zero());
        assert_eq!(b.amount, "0.01".parse::<Amount>().unwrap());
    }

    #[test]
    fn movements_of_one_moment_are_judged_together() {
        // A receipt and an issue at the same moment (a transfer within one document).
        let moves = [m(1, 1, -1, 2, "20"), m(1, 1, 1, 2, "20")];
        assert!(first_breach(&moves).is_none());
    }
}
