//! The part of the cost of goods written off that bore no input VAT: transport and procurement
//! costs bought without VAT and added to the cost of a batch bought with VAT («Додаткові витрати на
//! придбання» of a supplier that is not a VAT payer, or of a supply without VAT).
//!
//! **Basis.** п. 198.5 ПКУ, абз. 1: the compensating liabilities are charged «за товарами/послугами
//! … придбаними … з податком на додану вартість»; п. 189.1 ПКУ: the base is «виходячи з вартості їх
//! придбання». So a delivery included in the cost of the goods, when it was bought with VAT and its
//! tax credit was formed, joins the base of the liabilities of пп. «г» п. 198.5 on a shortage
//! (1 100,00 and 220,00). A delivery from a seller who is not a VAT payer does not (1 000,00 and
//! 200,00), because there is no credit to compensate.
//!
//! **How.** НП(С)БО 9 п. 9 puts the transport costs into the cost of the stock, so the cost that
//! the costing writes off for a shortage already includes them. The walk below follows, per pool of
//! the stock (the batch in a warehouse under FIFO, the item in a warehouse under the average,
//! НП(С)БО 9 п. 16), the part of its cost that came from such costs. A cost added without units to
//! a batch of goods bought with VAT, by a document that recorded no input VAT
//! ([`super::goods_vat`]), raises that part. Every issue takes its share by units (q / Q: the units
//! of a batch are alike, and under the average it takes the share q / Q of every part of the pool).
//! A transfer carries the share it took to the receiving warehouse (НП(С)БО 9 п. 20: the batch
//! keeps its receipt): under FIFO each batch carries its own share, not the share of the whole
//! transfer spread over its batches by units. The use then charges the liabilities on the cost
//! written off less its share ([`NonCredit::share`]).
//!
//! A delivery added to a batch bought without VAT is not counted: the goods of such a batch are
//! already excluded from the base by their units ([`super::conditional::Covered::without_vat`]).
//! The share of a delivery entered after the use is not in the cost that the use wrote off: the
//! split of the change ([`crate::accounting::stock::batch_split`]) books it, with the liabilities
//! only if the delivery bore the credit (`mod-trade`, «Частка ТЗВ вибулих запасів»).

use std::collections::BTreeMap;

use kernel::{Exact, Id, MomentBound, Qty};

use super::compensated::is_fifo;
use super::goods_vat::{goods_vat, purchase_without_vat};
use crate::accounting::stock::register::StockRecord;
use crate::error::Result;
use crate::platform::document::Document;
use crate::platform::ledger::registers::{DimFilter, MovementQuery, StoredMovement};
use crate::posting::PostingReads;

/// What a costing issue of the use took: the place, the batch and the units.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taken {
    pub warehouse: Option<String>,
    pub item: String,
    pub batch: Option<String>,
    pub qty: Qty,
}

/// A pool of the stock just before the use: its units and the part of its cost without input VAT.
#[derive(Debug, Clone, Copy, Default)]
struct Pool {
    qty: Qty,
    non_credit: Exact,
}

/// The key of a pool: the warehouse and, under FIFO, the batch.
type PoolKey = (Option<String>, Option<String>);

/// The pools of the items of one use; each item's pools are walked once.
pub struct NonCredit<'a> {
    ctx: &'a dyn PostingReads,
    doc: &'a Document,
    fifo: bool,
    pools: BTreeMap<String, BTreeMap<PoolKey, Pool>>,
    /// Whether a document recorded no input VAT ([`purchase_without_vat`]), per document.
    without_vat: BTreeMap<Id, bool>,
}

impl<'a> NonCredit<'a> {
    /// The walk for the use `doc` (its moment, its organization and its method of the stock).
    pub fn of(ctx: &'a dyn PostingReads, doc: &'a Document) -> Result<Self> {
        Ok(NonCredit {
            ctx,
            doc,
            fifo: is_fifo(ctx, &doc.org, doc.date)?,
            pools: BTreeMap::new(),
            without_vat: BTreeMap::new(),
        })
    }

    /// Returns the part of the cost of `taken` that bore no input VAT, unrounded: that part of its
    /// pool just before the use × the units taken / the units of the pool. Two issues of one use
    /// from one pool each take their share of the pool as it was before the use.
    pub fn share(&mut self, taken: &Taken) -> Result<Exact> {
        if !self.pools.contains_key(&taken.item) {
            let pools = self.walk(&taken.item)?;
            self.pools.insert(taken.item.clone(), pools);
        }
        let key = (
            taken.warehouse.clone(),
            if self.fifo { taken.batch.clone() } else { None },
        );
        let Some(pool) = self.pools.get(&taken.item).and_then(|p| p.get(&key)) else {
            return Ok(Exact::ZERO);
        };
        part(pool.non_credit, taken.qty, pool.qty)
    }

    fn without_vat(&mut self, id: Id) -> Result<bool> {
        if let Some(v) = self.without_vat.get(&id) {
            return Ok(*v);
        }
        let v = purchase_without_vat(self.ctx, &id)?;
        self.without_vat.insert(id, v);
        Ok(v)
    }

    /// Returns whether a cost added without units by `recorder` to `batch` bore no input VAT: the
    /// recorder is not the receipt of the batch, recorded no input VAT, and the goods of `item` in
    /// the batch were bought with VAT, wholly or in part.
    fn non_credit_cost(
        &mut self,
        item: &str,
        recorder: Id,
        batch: Option<crate::typed::AnyDocRef>,
    ) -> Result<bool> {
        let batch = batch.map(|r| r.id());
        let Some(batch) = batch else {
            return Ok(false);
        };
        if batch == recorder {
            return Ok(false);
        }
        Ok(self.without_vat(recorder)?
            && !goods_vat(self.ctx, &batch, crate::typed::Ref::new(Id::parse(item)?))?
                .is_without_vat())
    }

    /// Returns the pools of `item` just before the use, built from every earlier movement of
    /// `stock`.
    fn walk(&mut self, item: &str) -> Result<BTreeMap<PoolKey, Pool>> {
        let f = StockRecord::F;
        let q = MovementQuery::new(StockRecord::CODE, self.doc.org)
            .filter(DimFilter::new().eq(f.item.name(), item))
            .through(MomentBound::Before(self.doc.moment()))
            .exclude_recorder(self.doc.id);
        let mut moves = self.ctx.movements(&q)?;
        moves.sort_by_key(|m| (m.moment, m.id));
        let mut pools: BTreeMap<PoolKey, Pool> = BTreeMap::new();
        let mut i = 0;
        while i < moves.len() {
            let start = i;
            while i < moves.len()
                && moves[i].moment == moves[start].moment
                && moves[i].recorder_id == moves[start].recorder_id
            {
                i += 1;
            }
            self.step(item, &moves[start..i], &mut pools)?;
        }
        Ok(pools)
    }

    /// Applies the movements of one recorder at one moment, netted per pool: first the issues (the
    /// share they take is carried to the receipts of the same recorder, a transfer), then the costs
    /// added without units, then the receipts.
    fn step(
        &mut self,
        item: &str,
        group: &[StoredMovement],
        pools: &mut BTreeMap<PoolKey, Pool>,
    ) -> Result<()> {
        let f = StockRecord::F;
        let recorder = group[0].recorder_id;
        // Pool → (units, cost, batch).
        let mut net: BTreeMap<PoolKey, (Qty, Exact, Option<Id>)> = BTreeMap::new();
        for m in group {
            let key = (
                m.row.dim(f.warehouse.name()).map(str::to_string),
                if self.fifo {
                    m.row.dim(f.batch.name()).map(str::to_string)
                } else {
                    None
                },
            );
            let qty = m.row.qty(f.qty.name())?;
            let amount = Exact::from(m.row.amount(f.amount.name())?);
            let e = net
                .entry(key)
                .or_insert((Qty::ZERO, Exact::ZERO, m.row.ref_id(f.batch)?));
            if m.sign < 0 {
                e.0 -= qty;
                e.1 -= amount;
            } else {
                e.0 += qty;
                e.1 += amount;
            }
        }
        // Tracks the share that the issues took, per batch. Under FIFO a transfer carries the
        // batches with their cost, so the share stays on its batch; under the average there is one
        // share for the item, keyed `None`.
        let mut carried: BTreeMap<Option<String>, (Exact, Qty)> = BTreeMap::new();
        for (key, (qty, _, _)) in &net {
            if !qty.is_negative() {
                continue;
            }
            let pool = pools.entry(key.clone()).or_default();
            let out = qty.abs();
            let share = part(pool.non_credit, out, pool.qty)?;
            pool.non_credit -= share;
            pool.qty -= out;
            let c = carried.entry(key.1.clone()).or_default();
            c.0 += share;
            c.1 += out;
        }
        for (key, (qty, amount, batch)) in &net {
            if !qty.is_zero() || amount.is_zero() {
                continue;
            }
            if self.non_credit_cost(item, recorder, (*batch).map(crate::typed::AnyDocRef))? {
                pools.entry(key.clone()).or_default().non_credit += *amount;
            }
        }
        for (key, (qty, _, _)) in &net {
            if !qty.is_positive() {
                continue;
            }
            let pool = pools.entry(key.clone()).or_default();
            pool.qty += *qty;
            if let Some((share, issued)) = carried.get(&key.1) {
                pool.non_credit += part(*share, *qty, *issued)?;
            }
        }
        Ok(())
    }
}

/// `whole × part / of`, at most `whole` (an issue beyond the units of the pool takes it all), and
/// zero for an empty pool. An overflow of the decimal is an error, not a guess.
fn part(whole: Exact, part: Qty, of: Qty) -> Result<Exact> {
    if whole.is_zero() || !of.is_positive() || !part.is_positive() {
        return Ok(Exact::ZERO);
    }
    if part >= of {
        return Ok(whole);
    }
    (whole * Exact::from(part))
        .checked_div(Exact::from(of))
        .ok_or_else(|| {
            crate::error::Error::internal(format!(
                "частка собівартості без вхідного ПДВ: {whole} × {part} / {of} — переповнення"
            ))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::Amount;

    fn q(n: i64) -> Qty {
        Qty::from_int(n)
    }

    fn e(n: i64) -> Exact {
        Exact::from(Amount::from_int(n))
    }

    #[test]
    fn the_part_is_by_the_units() {
        // 100,00 of a delivery without VAT on 10 kg; 4 kg written off take 40,00
        assert_eq!(part(e(100), q(4), q(10)).unwrap(), e(40));
        // All the units or more take the whole part.
        assert_eq!(part(e(100), q(10), q(10)).unwrap(), e(100));
        assert_eq!(part(e(100), q(12), q(10)).unwrap(), e(100));
        // An empty pool, or nothing taken, gives zero.
        assert_eq!(part(e(100), q(1), Qty::ZERO).unwrap(), Exact::ZERO);
        assert_eq!(part(e(100), Qty::ZERO, q(10)).unwrap(), Exact::ZERO);
    }
}
