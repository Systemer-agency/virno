//! «Роздрібні продажі за товарами» `retail.sales_analysis`: the revenue, sale value and cost of the
//! goods sold by store and item. Before the month is closed, the cost is an estimate at the current
//! average percentage.

use std::collections::BTreeMap;

use engine::acc;
use engine::core_catalogs::ItemKind;
use engine::kinds::Item;
use engine::prelude::*;
use engine::report::{ColumnKey, period_subtitle};
use engine::typed::{DocFields, FieldSet, Ref, RegisterRecord, ReportParams};
use kernel::{Exact, Rounding};

use super::{StorePeriodParams, Z_JOURNAL, account_card, store_params, stores_of, sub};
use crate::documents::common::{cost_of_sales_of, item_info, scope_of};
use crate::model::policy::RetailPolicy;
use crate::queries::markup::own_entries;
use crate::queries::month_markup::{markup_row, month_calc};
use crate::registers::RetailSalesRecord;

/// Code of «Роздрібні продажі за товарами».
pub const SALES_ANALYSIS: &str = "retail.sales_analysis";

/// «Роздрібні продажі за товарами»: before the month is closed the cost is an
/// estimate at the current average percentage.
pub struct SalesAnalysis;

const NAME: ColumnKey<String> = ColumnKey::flow("name");
const QTY: ColumnKey<Qty> = ColumnKey::flow("qty");
const GROSS: ColumnKey<Amount> = ColumnKey::flow("gross");
const VAT: ColumnKey<Amount> = ColumnKey::flow("vat");
const NET: ColumnKey<Amount> = ColumnKey::flow("net");
const SALE: ColumnKey<Amount> = ColumnKey::flow("sale");
const COST: ColumnKey<Amount> = ColumnKey::flow("cost");
const PROFIT: ColumnKey<Amount> = ColumnKey::flow("profit");
const STATUS: ColumnKey<String> = ColumnKey::flow("status");

/// The report totals.
#[derive(DocFields, Debug, Clone, PartialEq)]
struct SalesTotals {
    #[field(no_meta)]
    gross: Option<Amount>,
    #[field(no_meta)]
    vat: Option<Amount>,
    #[field(no_meta)]
    net: Option<Amount>,
    #[field(no_meta)]
    sale: Option<Amount>,
    #[field(no_meta)]
    cost: Option<Amount>,
    #[field(no_meta)]
    profit: Option<Amount>,
    /// The cost of a month not closed yet is an estimate.
    #[field(no_meta)]
    estimate: Option<bool>,
}

#[derive(Debug, Default, Clone, Copy)]
struct SalesRow {
    qty: Qty,
    gross: Amount,
    vat: Amount,
    sale: Amount,
    cost: Amount,
}

impl Report for SalesAnalysis {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(SALES_ANALYSIS, "Роздрібні продажі за товарами")
            .params(StorePeriodParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = StorePeriodParams::from_params(params)?;
        let org = p.period.org();
        let (from, to) = p.period.range()?;
        let mut r = ReportResult::new(
            "Роздрібні продажі за товарами",
            period_subtitle(from, to),
            vec![
                NAME.column("Магазин / товар"),
                QTY.column("Кількість"),
                GROSS.column("Виручка з ПДВ"),
                VAT.column("ПДВ"),
                NET.column("Виручка без ПДВ"),
                SALE.column("Облікова вартість"),
                COST.column("Собівартість"),
                PROFIT.column("Валовий прибуток"),
                STATUS.column("Стан собівартості"),
            ],
        );
        let names = ctx.names();
        let mut total = SalesRow::default();
        let mut estimate_any = false;
        for store in stores_of(ctx, &org, p.store)? {
            // Realized sale value and the markup percentage by month (actual for a closed month).
            let movements = ctx.movements(
                &MovementQuery::new(RetailSalesRecord::CODE, org)
                    .filter(DimFilter::new().dim(RetailSalesRecord::F.warehouse, &store.warehouse))
                    .after(MomentBound::start_of_day(from))
                    .through(MomentBound::end_of_day(to)),
            )?;
            let mut by_item: BTreeMap<Option<Ref<Item>>, SalesRow> = BTreeMap::new();
            let mut sale_by_month: BTreeMap<(Period, Option<Ref<Item>>), Amount> = BTreeMap::new();
            for m in &movements {
                let rec = RetailSalesRecord::from_reg_row(&m.row)?;
                let s: i64 = if m.sign < 0 { -1 } else { 1 };
                let e = by_item.entry(rec.item).or_default();
                let sign = |a: Amount| if s < 0 { -a } else { a };
                e.qty += if s < 0 { -rec.qty } else { rec.qty };
                e.gross += sign(rec.gross);
                e.vat += sign(rec.vat);
                e.sale += sign(rec.sale);
                *sale_by_month
                    .entry((Period::of(m.moment.date), rec.item))
                    .or_default() += sign(rec.sale);
            }
            let mut estimate = false;
            if store.at_sale_prices {
                // The markup of a scope for the month is allocated between its items by their
                // realized sale value over the whole month, exactly as the closing step writes it
                // off (`closing::write_off`), so for a closed month the cost of an item and of the
                // store equals 902 to the kopeck. A report period that covers only part of the
                // month takes the item's share pro rata to its sales in the period.
                type Shares = BTreeMap<Option<Ref<Item>>, (Amount, Amount)>;
                let mut shares: BTreeMap<(Period, Option<Ref<Item>>), Shares> = BTreeMap::new();
                for ((month, item), sale) in &sale_by_month {
                    let policy = RetailPolicy::for_org(ctx, &org, month.last_day())?;
                    let scope = scope_of(&store, &policy, *item);
                    let key = (*month, scope.item);
                    if let std::collections::btree_map::Entry::Vacant(slot) = shares.entry(key) {
                        let own = own_entries(ctx, &org, *month)?;
                        let row = markup_row(ctx, &org, &scope, &policy, *month, &own)?;
                        if !row.closed {
                            estimate = true;
                        }
                        let calc = month_calc(ctx, &org, &scope, &policy, *month, &own)?;
                        let items: Vec<(Option<Ref<Item>>, Amount)> = calc
                            .realized
                            .iter()
                            .filter(|(_, v)| !v.is_zero())
                            .map(|(k, v)| (*k, *v))
                            .collect();
                        let mut map = Shares::new();
                        if !items.is_empty() && !row.written_off.is_zero() {
                            // The weights: the realized sale values of the items.
                            let weights: Vec<_> = items.iter().map(|(_, v)| v.decimal()).collect();
                            let parts = Amount::allocate(row.written_off, &weights)
                                .map_err(|e| Error::internal(e.to_string()))?;
                            for ((i, month_sale), part) in items.into_iter().zip(parts) {
                                map.insert(i, (part, month_sale));
                            }
                        }
                        slot.insert(map);
                    }
                    // saturate: an item not sold in the month has no share
                    let (part, month_sale) = shares[&key].get(item).copied().unwrap_or_default();
                    let markup = if *sale == month_sale {
                        part
                    } else if month_sale.is_zero() {
                        Amount::ZERO
                    } else {
                        // Computes the pro rata share with the product first, because the order
                        // decides the last kopeck.
                        (part.exact() * sale.exact())
                            .checked_div(month_sale.exact())
                            // saturate: a month with no sales: no share
                            .unwrap_or(Exact::ZERO)
                            .round(Rounding::Kopeck)
                    };
                    if let Some(e) = by_item.get_mut(item) {
                        e.cost += *sale - markup;
                    }
                }
            } else {
                // A store at cost: the cost of the goods sold is that of the costing calculator.
                for (item, e) in by_item.iter_mut() {
                    if let Some(i) = item {
                        let q =
                            AccountQuery::new(cost_of_sales_of(ctx, Some(*i))?.account().code())
                                .sub(0, i);
                        for t in ctx.account_turnovers(&org, &q, from, to)? {
                            e.cost += t.dr;
                        }
                    }
                }
            }
            estimate_any |= estimate;
            let mut store_total = SalesRow::default();
            let mut children = Vec::new();
            let mut items: Vec<(String, Option<Ref<Item>>, SalesRow)> = by_item
                .into_iter()
                .map(|(i, v)| {
                    (
                        i.map(|x| names.get(&x.to_string()))
                            .unwrap_or_else(|| "Без номенклатури".into()),
                        i,
                        v,
                    )
                })
                .collect();
            let policy = RetailPolicy::for_org(ctx, &org, to)?;
            items.sort_by_cached_key(|a| engine::catalog::uk_sort_key(&a.0));
            for (name, item, v) in items {
                store_total.qty += v.qty;
                store_total.gross += v.gross;
                store_total.vat += v.vat;
                store_total.sale += v.sale;
                store_total.cost += v.cost;
                let status = if estimate { "оцінка" } else { "" };
                let mut row = ReportRow::new(1)
                    .put(&NAME, &name)
                    .put(&QTY, &v.qty)
                    .put(&GROSS, &v.gross)
                    .put(&VAT, &v.vat)
                    .put(&NET, &(v.gross - v.vat))
                    .put(&SALE, &v.sale)
                    .put(&COST, &v.cost)
                    .put(&PROFIT, &(v.gross - v.vat - v.cost))
                    .put(&STATUS, &status.to_string());
                if let Some(i) = item {
                    // The account the Z-report posts the revenue of the item to.
                    let info = item_info(ctx, i)?;
                    let revenue = if info.own_product() {
                        acc::REVENUE_FINISHED_GOODS.code()
                    } else if info.kind == ItemKind::Service {
                        policy.services_revenue_account()
                    } else {
                        policy.revenue_account()
                    };
                    row = row.drill(
                        GROSS.key(),
                        account_card(&org, from, to, revenue, sub(1, &i)),
                    );
                }
                children.push(row);
            }
            if children.is_empty() {
                continue;
            }
            let mut group = ReportRow::new(0)
                .style(RowStyle::Group)
                .put(&NAME, &store.name)
                .put(&QTY, &store_total.qty)
                .put(&GROSS, &store_total.gross)
                .put(&VAT, &store_total.vat)
                .put(&NET, &(store_total.gross - store_total.vat))
                .put(&SALE, &store_total.sale)
                .put(&COST, &store_total.cost)
                .put(
                    &PROFIT,
                    &(store_total.gross - store_total.vat - store_total.cost),
                )
                .drill(
                    GROSS.key(),
                    Drill::report(Z_JOURNAL, store_params(&org, from, to, &store)),
                );
            for c in children {
                group = group.child(c);
            }
            r.rows.push(group);
            total.gross += store_total.gross;
            total.vat += store_total.vat;
            total.sale += store_total.sale;
            total.cost += store_total.cost;
        }
        SalesTotals {
            gross: Some(total.gross),
            vat: Some(total.vat),
            net: Some(total.gross - total.vat),
            sale: Some(total.sale),
            cost: Some(total.cost),
            profit: Some(total.gross - total.vat - total.cost),
            estimate: None,
        }
        .write(&mut r.totals);
        // Written even when `false`: the typed write of a boolean leaves a blank key blank.
        r.totals.insert(
            SalesTotals::F.estimate.name().to_string(),
            Value::Bool(estimate_any),
        );
        Ok(r)
    }
}
