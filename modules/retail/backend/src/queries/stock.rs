//! The reads of `retail.stock` shared by the documents, the closing and the reports: the balances
//! of a store warehouse at a moment, and the negative positions (the signal «Від'ємні залишки в
//! магазинах» and the filter of «Залишки в магазинах»).

use std::collections::HashMap;

use engine::kinds::{Item, Warehouse};
use engine::prelude::*;
use engine::typed::{Ref, RegisterRecord};

use crate::domain::balance::Balance;
use crate::registers::RetailStockRecord;

/// The `retail.stock` balances of a store warehouse by item just before `at` (a `None` key is the
/// amount-only balance of a store without item accounting).
pub fn stock_balances(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    warehouse: Ref<Warehouse>,
    at: MomentBound,
) -> Result<HashMap<Option<Ref<Item>>, Balance>> {
    let f = RetailStockRecord::F;
    // The warehouse is the first dimension of `retail.stock`: a bounded read of one key.
    let rows = ctx.key_balance(
        RetailStockRecord::CODE,
        org,
        at,
        &RegKey::of(warehouse.id()),
        &[f.item.name()],
    )?;
    rows.iter()
        .map(|r| {
            let r = RetailStockRecord::from_reg_row(r)?;
            Ok((r.item, Balance::new(r.qty, r.sale)))
        })
        .collect()
}

/// The `retail.stock` balances of the stores for one month at many moments, reading each store once
/// (for the Z-reports of a month in the check «продаж нижче ціни придбання» of `retail.checks`).
/// [`stock_balances`] sums the register of the store from the start of the books at every moment.
/// Here the balances at the start of the month (from the same [`stock_balances`]) and the movements
/// of the month are read once per store, and the balance at a moment inside the month is the
/// balance at its start plus the movements of the month before the moment: the same movements, with
/// their signs. A moment outside the month is read by [`stock_balances`]. The golden test
/// `retail_month_rates::` compares the lines of every Z-report computed both ways.
pub struct MonthStock<'a> {
    ctx: &'a dyn PostingReads,
    org: Id,
    period: Period,
    stores: HashMap<Ref<Warehouse>, StoreMonth>,
}

/// One store of [`MonthStock`]: the balances at the start of the month and the movements of the
/// month (the moment, the item, the signed quantity and sale value).
struct StoreMonth {
    opening: HashMap<Option<Ref<Item>>, Balance>,
    rows: Vec<(Moment, Option<Ref<Item>>, Qty, Amount)>,
}

impl<'a> MonthStock<'a> {
    pub fn new(ctx: &'a dyn PostingReads, org: &Id, period: Period) -> MonthStock<'a> {
        MonthStock {
            ctx,
            org: *org,
            period,
            stores: HashMap::new(),
        }
    }

    /// The same as [`stock_balances`] for `warehouse` just before `at` of `date`.
    pub fn balances_at(
        &mut self,
        warehouse: Ref<Warehouse>,
        date: Date,
        at: MomentBound,
    ) -> Result<HashMap<Option<Ref<Item>>, Balance>> {
        if Period::of(date) != self.period {
            return stock_balances(self.ctx, &self.org, warehouse, at);
        }
        if !self.stores.contains_key(&warehouse) {
            let month = self.read_store(warehouse)?;
            self.stores.insert(warehouse, month);
        }
        let Some(month) = self.stores.get(&warehouse) else {
            return Err(Error::internal("MonthStock: the store just read is gone"));
        };
        let mut out = month.opening.clone();
        for (m, item, qty, sale) in &month.rows {
            if at.includes(*m) {
                let b = out.entry(*item).or_default();
                b.qty += *qty;
                b.sale += *sale;
            }
        }
        // A balance summed to zero is no row of the register's balance.
        out.retain(|_, b| !(b.qty.is_zero() && b.sale.is_zero()));
        Ok(out)
    }

    fn read_store(&self, warehouse: Ref<Warehouse>) -> Result<StoreMonth> {
        let (first, last) = (self.period.first_day(), self.period.last_day());
        let opening = stock_balances(
            self.ctx,
            &self.org,
            warehouse,
            MomentBound::start_of_day(first),
        )?;
        let f = RetailStockRecord::F;
        let movements = self.ctx.movements(
            &MovementQuery::new(RetailStockRecord::CODE, self.org)
                .filter(DimFilter::new().dim(f.warehouse, &warehouse))
                .after(MomentBound::start_of_day(first))
                .through(MomentBound::end_of_day(last)),
        )?;
        let mut rows = Vec::with_capacity(movements.len());
        for m in movements {
            let r = RetailStockRecord::from_reg_row(&m.row)?;
            let (qty, sale) = if m.sign < 0 {
                (-r.qty, -r.sale)
            } else {
                (r.qty, r.sale)
            };
            rows.push((m.moment, r.item, qty, sale));
        }
        Ok(StoreMonth { opening, rows })
    }
}

/// Total balance of a store warehouse (all items).
pub fn stock_total(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    warehouse: Ref<Warehouse>,
    at: MomentBound,
) -> Result<Balance> {
    let r = ctx.key_balance_total(
        RetailStockRecord::CODE,
        org,
        at,
        &RegKey::of(warehouse.id()),
    )?;
    let r = RetailStockRecord::from_reg_row(&r)?;
    Ok(Balance::new(r.qty, r.sale))
}

/// The moment at which a document reads balances: its own moment once it is saved, and the end of
/// its day while it is new (the core's `engine::stock::stock_moment`).
pub use engine::stock::stock_moment as doc_moment;

/// A position of `retail.stock` with a negative balance: a store warehouse and an item (`None`: the
/// amount-only goods of a store without item accounting).
#[derive(Debug, Clone, PartialEq)]
pub struct NegativePosition {
    pub warehouse: Ref<Warehouse>,
    pub item: Option<Ref<Item>>,
    pub balance: Balance,
}

impl NegativePosition {
    /// The key of the position: the store warehouse and the item.
    pub fn key(&self) -> (Ref<Warehouse>, Option<Ref<Item>>) {
        (self.warehouse, self.item)
    }
}

/// The `retail.stock` positions of `org` with a negative balance at the end of `date`. The signal
/// «Від'ємні залишки в магазинах» and the filter «Лише від'ємні залишки» of «Залишки в магазинах»
/// share this rule: a quantity or a sale value below zero. These are the two resources the register
/// controls (`control_negative(warehouse, item; qty, sale)`), and only a policy that allows
/// negative stock lets them go below zero.
pub fn negative_positions(
    ctx: &dyn PostingReads,
    org: &Id,
    date: Date,
) -> Result<Vec<NegativePosition>> {
    let f = RetailStockRecord::F;
    let rows = ctx.balance(
        RetailStockRecord::CODE,
        org,
        MomentBound::end_of_day(date),
        &DimFilter::new(),
        &[f.warehouse.name(), f.item.name()],
    )?;
    let mut out = Vec::new();
    for r in &rows {
        let r = RetailStockRecord::from_reg_row(r)?;
        let Some(warehouse) = r.warehouse else {
            continue;
        };
        if r.qty.is_negative() || r.sale.is_negative() {
            out.push(NegativePosition {
                warehouse,
                item: r.item,
                balance: Balance::new(r.qty, r.sale),
            });
        }
    }
    Ok(out)
}
