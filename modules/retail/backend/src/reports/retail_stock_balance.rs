//! «Залишки в магазинах» `retail.stock_balance`: the goods of the stores on a
//! date at sale prices with the markup of the goods on hand and their cost.

use engine::acc;
use engine::kinds::Item;
use engine::prelude::*;
use engine::report::ColumnKey;
use engine::typed::{DocFields, FieldSet, Ref, ReportParams};

use super::{GOODS_REPORT, StoreDateParams, account_card, store_params, stores_of, sub};
use crate::documents::common::scope_of;
use crate::model::policy::RetailPolicy;
use crate::model::scope::Scope;
use crate::queries::markup::markup_on_hand;
use crate::queries::stock::{negative_positions, stock_balances};

/// Code of «Залишки в магазинах».
pub const STOCK_BALANCE: &str = "retail.stock_balance";

/// «Залишки в магазинах».
pub struct StockBalance;

const NAME: ColumnKey<String> = ColumnKey::flow("name");
const QTY: ColumnKey<Qty> = ColumnKey::flow("qty");
const PRICE: ColumnKey<Price> = ColumnKey::flow("price");
const SALE: ColumnKey<Amount> = ColumnKey::flow("sale");
const MARKUP: ColumnKey<Amount> = ColumnKey::flow("markup");
const COST: ColumnKey<Amount> = ColumnKey::flow("cost");

/// The report totals.
#[derive(DocFields, Debug, Clone, PartialEq)]
struct BalanceTotals {
    #[field(no_meta)]
    sale: Option<Amount>,
    #[field(no_meta)]
    markup: Option<Amount>,
    #[field(no_meta)]
    cost: Option<Amount>,
}

impl Report for StockBalance {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(STOCK_BALANCE, "Залишки в магазинах").params(StoreDateParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = StoreDateParams::from_params(params)?;
        let org = p.org.id();
        let date = p.date;
        let at = MomentBound::end_of_day(date);
        let mut r = ReportResult::new(
            "Залишки в магазинах",
            format!("на {}", kernel::format_date_ua(date)),
            vec![
                NAME.column("Магазин / товар"),
                QTY.column("Кількість"),
                PRICE.column("Роздрібна ціна"),
                SALE.column("Продажна вартість"),
                MARKUP.column("Торгова націнка"),
                COST.column("Собівартість"),
            ],
        );
        let names = ctx.names();
        let year_start = kernel::dates::first_day_of_year(date);
        let (mut sale_total, mut markup_total) = (Amount::ZERO, Amount::ZERO);
        // «Лише від'ємні залишки» takes the positions of the signal «Від'ємні залишки в магазинах»
        // on the date, by the same rule.
        let negative = if p.negative_only {
            Some(negative_positions(ctx, &org, date)?)
        } else {
            None
        };
        for store in stores_of(ctx, &org, p.store)?
            .into_iter()
            .filter(|s| s.at_sale_prices)
        {
            let policy = RetailPolicy::for_org(ctx, &org, date)?;
            let balances = stock_balances(ctx, &org, store.warehouse, at)?;
            let per_item = policy.per_item(store.item_accounting);
            let mut items: Vec<(String, Option<Ref<Item>>, Qty, Amount)> = balances
                .into_iter()
                .filter(|(_, b)| !b.qty.is_zero() || !b.sale.is_zero())
                .filter(|(i, _)| {
                    negative
                        .as_ref()
                        .is_none_or(|only| only.iter().any(|n| n.key() == (store.warehouse, *i)))
                })
                .map(|(i, b)| {
                    (
                        i.map(|x| names.get(&x.to_string()))
                            .unwrap_or_else(|| "Товари (сумовий облік)".into()),
                        i,
                        b.qty,
                        b.sale,
                    )
                })
                .collect();
            items.sort_by_cached_key(|a| engine::catalog::uk_sort_key(&a.0));
            // The markup of the goods on hand, not the 285 balance, which inside an unclosed month
            // still holds the markup of the goods sold. It is per item when 285 is kept per item;
            // otherwise the store's markup is allocated to the rows by sale value, so that they add
            // up.
            let markups: Vec<Amount> = if per_item {
                let mut v = Vec::with_capacity(items.len());
                for (_, item, _, _) in &items {
                    v.push(match item {
                        Some(_) => markup_on_hand(
                            ctx,
                            &org,
                            &scope_of(&store, &policy, *item),
                            date,
                            at,
                            policy.avg_percent_rounding,
                        )?,
                        None => Amount::ZERO,
                    });
                }
                v
            } else {
                let store_markup = markup_on_hand(
                    ctx,
                    &org,
                    &Scope::store(store.warehouse),
                    date,
                    at,
                    policy.avg_percent_rounding,
                )?;
                // The weights of the allocation are the sale values of the rows.
                let weights: Vec<_> = items
                    .iter()
                    .map(|i| i.3.max_of(Amount::ZERO).decimal())
                    .collect();
                if weights.iter().all(|w| w.is_zero()) {
                    vec![Amount::ZERO; items.len()]
                } else {
                    Amount::allocate(store_markup, &weights)?
                }
            };
            let mut s_sale = Amount::ZERO;
            let mut s_markup = Amount::ZERO;
            let mut children = Vec::new();
            for ((name, item, qty, sale), markup) in items.into_iter().zip(markups) {
                s_sale += sale;
                s_markup += markup;
                let mut row = ReportRow::new(1)
                    .put(&NAME, &name)
                    .put(&QTY, &qty)
                    .put(&SALE, &sale)
                    .put(&MARKUP, &markup)
                    .put(&COST, &(sale - markup));
                if let Some(price) = sale.unit_price(qty).filter(|_| qty.is_positive()) {
                    row = row.put(&PRICE, &price);
                }
                // The subconto of 282 are the item and the warehouse of the store.
                let mut extra = serde_json::Map::new();
                extra.insert("sub2".into(), Value::String(store.warehouse.to_string()));
                if let Some(i) = item {
                    extra.insert("sub1".into(), Value::String(i.to_string()));
                }
                row = row.drill(
                    SALE.key(),
                    account_card(
                        &org,
                        year_start,
                        date,
                        acc::GOODS_IN_RETAIL.code(),
                        Value::Object(extra),
                    ),
                );
                children.push(row);
            }
            if children.is_empty() {
                continue;
            }
            let store_markup = s_markup;
            let mut group = ReportRow::new(0)
                .style(RowStyle::Group)
                .put(&NAME, &store.name)
                .put(&SALE, &s_sale)
                .put(&MARKUP, &store_markup)
                .put(&COST, &(s_sale - store_markup))
                .drill(
                    NAME.key(),
                    Drill::report(GOODS_REPORT, store_params(&org, year_start, date, &store)),
                )
                .drill(
                    MARKUP.key(),
                    account_card(
                        &org,
                        year_start,
                        date,
                        acc::TRADE_MARKUP.code(),
                        sub(1, &store.warehouse),
                    ),
                );
            for c in children {
                group = group.child(c);
            }
            r.rows.push(group);
            sale_total += s_sale;
            markup_total += store_markup;
        }
        BalanceTotals {
            sale: Some(sale_total),
            markup: Some(markup_total),
            cost: Some(sale_total - markup_total),
        }
        .write(&mut r.totals);
        Ok(r)
    }
}
