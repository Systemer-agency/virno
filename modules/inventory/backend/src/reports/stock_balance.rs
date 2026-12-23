//! «Залишки товарів» (`inventory.stock_balance`): quantity and cost by warehouse and item, optionally by
//! batch (the FIFO layers of the costing state), with drill-down to `inventory.stock_card`.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::core_catalogs::{Item, ItemData, Warehouse};
use engine::kinds::Organization;
use engine::prelude::*;
use engine::stock::register::StockRecord;
use engine::typed::{
    FieldSet, Ref, ReportParams, ReportRow as TypedReportRow, ReportRowValues, TypedRow,
};

use super::stock_card::{STOCK_CARD, card_params};
use super::{flow, stock_filter, stock_item_param};
use crate::domain::costing::StockKey;
use crate::queries::costing_state::state_before;
use crate::queries::negative_stock::negative_positions;

/// Code of the report.
pub const STOCK_BALANCE: &str = "inventory.stock_balance";

/// The parameters of «Залишки товарів».
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct StockBalanceParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(label = "На дату")]
    pub date: NaiveDate,
    #[field(label = "Склад")]
    pub warehouse: Option<Ref<Warehouse>>,
    #[field(label = "Номенклатура", meta = stock_item_param)]
    pub item: Option<Ref<Item>>,
    #[field(label = "За партіями (ФІФО)")]
    pub by_batch: bool,
    #[field(
        label = "Лише від'ємні залишки",
        hint = "Номенклатура на складах із залишком менше нуля — ті самі позиції, що показник «Від'ємні залишки»"
    )]
    pub negative_only: bool,
}

/// A row of «Залишки товарів»: a warehouse, an item of it or a batch of the item.
#[derive(TypedReportRow, Default)]
struct BalanceLine {
    #[column(label = "Склад / номенклатура")]
    name: String,
    #[column(label = "Од.")]
    unit: Option<String>,
    #[column(label = "Кількість")]
    qty: Option<Qty>,
    #[column(label = "Сума")]
    amount: Option<Amount>,
    /// The unit cost of a positive balance.
    #[column(label = "Собівартість од.")]
    price: Option<Price>,
}

impl BalanceLine {
    /// The row at the level `level` with its cells.
    fn row(&self, level: u32) -> ReportRow {
        ReportRow {
            cells: self.cells(),
            ..ReportRow::new(level)
        }
    }
}

/// The unit cost of a balance, shown only for a positive quantity.
fn price_of(amount: Amount, qty: Qty) -> Option<Price> {
    amount.unit_price(qty).filter(|_| qty.is_positive())
}

fn unit_name(ctx: &ReadCtx<'_>, item: &str) -> Result<String> {
    let Ok(id) = Id::parse(item) else {
        return Ok(String::new());
    };
    Ok(match ctx.catalog_item_opt(&id)? {
        Some(it) => match it.data.read(ItemData::F.unit)? {
            Some(u) => ctx.repr(&u.id().to_string())?,
            None => String::new(),
        },
        None => String::new(),
    })
}

/// Display name of a batch of the `stock` register: the title of its document; «Без партії» for
/// an empty one.
fn batch_label(ctx: &ReadCtx<'_>, names: &engine::Names<'_>, batch: &str) -> Result<String> {
    if batch.is_empty() {
        return Ok(NO_BATCH.to_string());
    }
    Ok(match Id::parse(batch) {
        Ok(id) => ctx.document_title(&id)?.unwrap_or_else(|| names.get(batch)),
        Err(_) => batch.to_string(),
    })
}

/// Name of the stock without a batch.
const NO_BATCH: &str = "Без партії";

/// Balance of an item by batch: `(display name, batch id)` → `(qty, amount)`.
type Batches = BTreeMap<(String, String), (Qty, Amount)>;

/// Splits the balance of one item into batches by the costing state at the end of `date`: FIFO
/// layers (the batch of a layer, or «Без партії» for a layer formed after a switch from the average
/// method and for an uncovered shortage), or one row without a batch under the average method. The
/// register's `batch` dimension cannot show this: after a receipt with a batch (an opening balance,
/// a FIFO month) the average method issues without one, so the register keeps the receipt's batch
/// positive and a negative remainder without a batch. Returns `None` (keep the register rows) if
/// the state does not add up to the register balance.
fn batches_of_state(
    ctx: &ReadCtx<'_>,
    org: &Id,
    warehouse: Ref<Warehouse>,
    item: Ref<Item>,
    date: NaiveDate,
    method: InventoryMethod,
    register: &Batches,
) -> Result<Option<Batches>> {
    let state = state_before(
        ctx,
        org,
        &StockKey::new(warehouse, item),
        Moment::end_of(date),
        None,
    )?;
    let qty: Qty = register.values().map(|v| v.0).sum();
    let amount: Amount = register.values().map(|v| v.1).sum();
    if state.qty() != qty || state.amount() != amount {
        return Ok(None);
    }
    let names = ctx.names();
    let mut out = Batches::new();
    let mut add = |batch: String, q: Qty, a: Amount| -> Result<()> {
        if q.is_zero() && a.is_zero() {
            return Ok(());
        }
        let e = out
            .entry((batch_label(ctx, &names, &batch)?, batch))
            .or_default();
        e.0 += q;
        e.1 += a;
        Ok(())
    };
    if method == InventoryMethod::Average {
        add(String::new(), qty, amount)?;
    } else {
        for l in &state.layers {
            // saturate: a layer without a batch groups under the blank batch
            add(l.batch.clone().unwrap_or_default(), l.qty, l.amount)?;
        }
        // The open shortages and an amount without units belong to no batch.
        let short_qty: Qty = state.short.iter().map(|s| s.qty).sum();
        let short_amount: Amount = state.short.iter().map(|s| s.amount).sum();
        add(String::new(), -short_qty, state.residue - short_amount)?;
    }
    Ok(Some(out))
}

/// «Залишки товарів».
pub struct StockBalance;

impl Report for StockBalance {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(STOCK_BALANCE, "Залишки товарів").params(StockBalanceParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = StockBalanceParams::from_params(params)?;
        let org = p.org.id();
        let date = p.date;
        let (warehouse, item) = (p.warehouse, p.item);
        let by_batch = p.by_batch;
        let year_start = kernel::dates::first_day_of_year(date);
        let s = StockRecord::F;
        let group: &[&str] = if by_batch {
            &[s.warehouse.name(), s.item.name(), s.batch.name()]
        } else {
            &[s.warehouse.name(), s.item.name()]
        };
        let rows = ctx.balance(
            StockRecord::CODE,
            &org,
            MomentBound::end_of_day(date),
            &stock_filter(warehouse, item),
            group,
        )?;
        let names = ctx.names();
        // Warehouse → item → batch → (qty, amount), ordered by display names.
        let mut tree: BTreeMap<(String, String), BTreeMap<(String, String), Batches>> =
            BTreeMap::new();
        // «Лише від'ємні залишки» keeps the positions of the signal «Від'ємні залишки» on the date,
        // by the same rule.
        let negative = if p.negative_only {
            Some(negative_positions(ctx, &org, date)?)
        } else {
            None
        };
        for r in &rows {
            if let Some(only) = &negative {
                let key = (
                    r.ref_id(s.warehouse)?.map(Ref::new),
                    r.ref_id(s.item)?.map(Ref::new),
                );
                if !only.iter().any(|n| n.key() == key) {
                    continue;
                }
            }
            // saturate: the stock register always writes the warehouse and the item; a movement without a batch groups under the blank batch
            let wh = r.dim(s.warehouse.name()).unwrap_or_default().to_string();
            // saturate: the stock register always writes the item
            let it = r.dim(s.item.name()).unwrap_or_default().to_string();
            // saturate: a movement without a batch groups under the blank batch
            let batch = r.dim(s.batch.name()).unwrap_or_default().to_string();
            let batch_name = batch_label(ctx, &names, &batch)?;
            let entry = tree
                .entry((names.sort_key(&wh), wh))
                .or_default()
                .entry((names.sort_key(&it), it))
                .or_default()
                .entry((batch_name, batch))
                .or_default();
            entry.0 += r.qty(s.qty.name())?;
            entry.1 += r.amount(s.amount.name())?;
        }
        if by_batch {
            let method = ctx.policy(&org, date)?.inventory_method;
            for ((_, wh), items) in tree.iter_mut() {
                for ((_, it), batches) in items.iter_mut() {
                    if let (Some(w), Some(i)) = (
                        engine::stored_id(Some(wh), "вимір «Склад» регістра")?,
                        engine::stored_id(Some(it), "вимір «Номенклатура» регістра")?,
                    ) && let Some(b) = batches_of_state(
                        ctx,
                        &org,
                        Ref::new(w),
                        Ref::new(i),
                        date,
                        method,
                        batches,
                    )? {
                        *batches = b;
                    }
                }
                // An item with nothing left in all its batches together is not shown, the same as
                // without batches.
                items.retain(|_, b| b.values().any(|(q, a)| !q.is_zero() || !a.is_zero()));
            }
            tree.retain(|_, items| !items.is_empty());
        }
        let mut result = ReportResult::new(
            "Залишки товарів",
            format!("на {}", kernel::format_date_ua(date)),
            BalanceLine::columns(),
        );
        let c = BalanceLine::F;
        let mut total = Amount::ZERO;
        for ((_, wh), items) in tree {
            let wh_id = engine::stored_id(Some(&wh), "вимір «Склад» регістра")?.map(Ref::new);
            let mut wh_amount = Amount::ZERO;
            let mut children = Vec::new();
            for ((_, it), batches) in items {
                let it_id =
                    engine::stored_id(Some(&it), "вимір «Номенклатура» регістра")?.map(Ref::new);
                let qty: Qty = batches.values().map(|v| v.0).sum();
                let amount: Amount = batches.values().map(|v| v.1).sum();
                wh_amount += amount;
                let card = Drill::report(
                    STOCK_CARD,
                    card_params(&org, year_start, date, wh_id, it_id),
                );
                let unit = unit_name(ctx, &it)?;
                let mut item_row = BalanceLine {
                    name: names.get(&it),
                    unit: Some(unit.clone()),
                    qty: flow(qty),
                    amount: flow(amount),
                    price: price_of(amount, qty),
                }
                .row(1)
                .drill_cells(&[c.name.name(), c.qty.name(), c.amount.name()], &card);
                if by_batch {
                    for ((batch_name, batch), (bq, ba)) in batches {
                        let mut b = BalanceLine {
                            name: batch_name,
                            unit: Some(unit.clone()),
                            qty: flow(bq),
                            amount: flow(ba),
                            price: price_of(ba, bq),
                        }
                        .row(2);
                        if let Ok(id) = Id::parse(&batch)
                            && ctx.document_opt(&id)?.is_some()
                        {
                            b = b.drill(c.name.name(), Drill::document(id));
                        }
                        item_row = item_row.child(b);
                    }
                }
                children.push(item_row);
            }
            total += wh_amount;
            let card = Drill::report(STOCK_CARD, card_params(&org, year_start, date, wh_id, None));
            let mut wh_row = BalanceLine {
                name: names.get(&wh),
                amount: flow(wh_amount),
                ..BalanceLine::default()
            }
            .row(0)
            .style(RowStyle::Group)
            .drill_cells(&[c.name.name(), c.amount.name()], &card);
            wh_row.children = children;
            result.rows.push(wh_row);
        }
        result.totals.write(c.amount, total);
        Ok(result)
    }
}
