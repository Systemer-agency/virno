//! [`StoreReceipt`]: goods received into a store at sale prices by one document, either «Передача товарів у магазин» or a supplier's receipt straight into the store through the port `engine::stock::RetailPricing`.

use std::collections::HashMap;

use engine::acc;
use engine::kinds::{ExpenseItem, Item};
use engine::prelude::*;
use engine::stock::ShopLine;
use engine::typed::{Kind, Ref};

use crate::documents::common::{rate_before, s282, s285, scope_of};
use crate::domain::balance::Balance;
use crate::domain::markup::{MarkupRate, split_markdown};
use crate::model::catalogs::Store;
use crate::model::items::WRITEDOWN_ITEM;
use crate::model::policy::RetailPolicy;
use crate::queries::markup::markup_balance;
use crate::queries::stock::stock_balances;
use crate::registers::{price_write, stock_movement};

/// Goods received into a store at sale prices by one document, either «Передача в магазин» or a
/// supplier's receipt straight into the store (`trade.purchase_receipt`, the mod-trade hook). A new
/// retail price revalues the goods of the item already in the store (`autoRevalueOnReceipt`, by the
/// price setting rules: a markup increase Дт 282 Кт 285; a markdown within the markup on hand Дт
/// 285 Кт 282, below the cost Дт 946 Кт 282, П(С)БО 9 п. 22, 25) and becomes the store's price
/// (`retail.prices`). Both documents use this one implementation.
pub struct StoreReceipt {
    pub store: Store,
    policy: RetailPolicy,
    /// The moment the balances are taken at: just before the document.
    at: MomentBound,
    balances: HashMap<Option<Ref<Item>>, Balance>,
    /// The average percentage of the store just before the document, read on the first
    /// revaluation that needs it.
    store_rate: Option<Option<MarkupRate>>,
    revalued: Vec<Ref<Item>>,
}

impl StoreReceipt {
    /// The receipt of a posted document into `store`.
    pub fn new(
        ctx: &PostingCtx<'_>,
        doc: &Document,
        store: Store,
        policy: RetailPolicy,
    ) -> Result<Self> {
        let at = MomentBound::Before(ctx.moment());
        let balances = stock_balances(ctx, &doc.org, store.warehouse, at)?;
        Ok(StoreReceipt {
            store,
            policy,
            at,
            balances,
            store_rate: None,
            revalued: Vec::new(),
        })
    }

    /// The receipt into store element `store` of `doc`'s organization, with the retail policy in
    /// force on the document date.
    pub fn for_store(ctx: &PostingCtx<'_>, doc: &Document, store: &Id) -> Result<Self> {
        // The error goes to the receipt's warehouse (a field of the trade document).
        let store = Store::load(ctx, &doc.org, &Ref::new(*store), "warehouse")?;
        let policy = RetailPolicy::for_org(ctx, &doc.org, doc.date)?;
        Self::new(ctx, doc, store, policy)
    }

    /// Revalues the store's balance of `item` at the new `price`, once per item of the document:
    /// writes the price setting entries and the `retail.stock` movement for the difference
    /// (quantity 0). Does nothing for a store without item accounting (НТТ: the price setting is an
    /// amount), without `autoRevalueOnReceipt` or without a balance.
    pub fn revalue_on_receipt(
        &mut self,
        ctx: &PostingCtx<'_>,
        set: &mut MovementSet,
        doc: &Document,
        item: Ref<Item>,
        price: Price,
    ) -> Result<()> {
        // saturate: an item with no stock in the store: zero balance
        let balance = self.balances.get(&Some(item)).copied().unwrap_or_default();
        if !self.store.item_accounting
            || !self.policy.auto_revalue_on_receipt
            || !balance.qty.is_positive()
            || self.revalued.contains(&item)
        {
            return Ok(());
        }
        self.revalued.push(item);
        let new_sale = price * balance.qty;
        let diff = new_sale - balance.sale;
        let markup_on_hand = if self.policy.per_item(true) {
            let scope = scope_of(&self.store, &self.policy, Some(item));
            markup_balance(ctx, &doc.org, &scope, self.at)?
        } else {
            let rate = match self.store_rate {
                Some(rate) => rate,
                None => {
                    let scope = scope_of(&self.store, &self.policy, None);
                    let rate = rate_before(ctx, doc, &self.policy, &scope)?.rate;
                    self.store_rate = Some(rate);
                    rate
                }
            };
            // With no average percentage, the store has no sale value at 282, so the item has none
            // either (its positive balance is a part of the store's): there is no markup on hand.
            // saturate: with no markup rate before the date (no goods at sale prices yet), there is
            // no markup on hand (see the comment above)
            rate.map(|k| k.markup_of(balance.sale)).unwrap_or_default()
        };
        let (store, policy) = (&self.store, &self.policy);
        revalue(
            ctx,
            set,
            doc,
            (store, policy),
            Revaluation {
                item,
                old_sale: balance.sale,
                new_sale,
                markup_on_hand,
            },
        )?;
        if !diff.is_zero() {
            set.movement(stock_movement(
                store.warehouse,
                Some(item),
                1,
                Qty::ZERO,
                diff,
            ));
        }
        Ok(())
    }

    /// Records `price` as the store's retail price of `item` (`retail.prices`, by item only: a
    /// store without item accounting has no item prices).
    pub fn record_price(
        &self,
        set: &mut MovementSet,
        doc: &Document,
        item: Ref<Item>,
        price: Price,
    ) {
        if self.store.item_accounting {
            set.info(price_write(doc, self.store.warehouse, item, price, doc.seq));
        }
    }

    /// Receives a line that a supplier's receipt brings straight into the store (the document
    /// itself posts Дт 282 Кт 631 at the purchase price without VAT): writes the trade markup up to
    /// the sale value Дт 282 Кт 285 (285 by item when the policy keeps it so) and `retail.stock` +
    /// (qty, sale). A store without item accounting (НТТ) keeps neither the item nor the quantity
    /// (Інструкція 291, субрах. 282, 285; П(С)БО 9 п. 22).
    pub fn receive(
        &self,
        ctx: &PostingCtx<'_>,
        set: &mut MovementSet,
        doc: &Document,
        line: ShopLine,
    ) -> Result<()> {
        let _ = ctx;
        let store = &self.store;
        let item = store.item_accounting.then_some(Ref::<Item>::new(line.item));
        set.entry(
            acc::entry(
                s282(store, item),
                s285(store, &self.policy, item),
                line.sale - line.cost,
            )
            .content(format!("Торгова націнка, {}", doc.number)),
        );
        let qty = if store.item_accounting {
            line.qty
        } else {
            Qty::ZERO
        };
        set.movement(stock_movement(store.warehouse, item, 1, qty, line.sale).line(line.line_no));
        Ok(())
    }
}

/// A revaluation of an item's balance at a new price: its sale value before and after, and the
/// markup on hand of that balance.
struct Revaluation {
    item: Ref<Item>,
    old_sale: Amount,
    new_sale: Amount,
    markup_on_hand: Amount,
}

/// Entries for revaluing an item's balance in a store under its policy.
fn revalue(
    ctx: &dyn PostingReads,
    set: &mut MovementSet,
    doc: &Document,
    (store, policy): (&Store, &RetailPolicy),
    r: Revaluation,
) -> Result<()> {
    let Revaluation {
        item,
        old_sale,
        new_sale,
        markup_on_hand,
    } = r;
    let diff = new_sale - old_sale;
    let content = format!("Переоцінка залишку при надходженні, {}", doc.number);
    if diff.is_positive() {
        set.entry(
            acc::entry(
                s282(store, Some(item)),
                s285(store, policy, Some(item)),
                diff,
            )
            .content(content),
        );
    } else if diff.is_negative() {
        let (markdown, writedown) = split_markdown(old_sale, new_sale, markup_on_hand);
        set.entry(
            acc::entry(
                s285(store, policy, Some(item)),
                s282(store, Some(item)),
                markdown,
            )
            .content(content.clone()),
        );
        if writedown.is_positive() {
            let expense = ctx.require_catalog_by_code(ExpenseItem::CODE, WRITEDOWN_ITEM)?;
            set.entry(
                acc::entry(
                    acc::INVENTORY_IMPAIRMENT.with(Some(Ref::new(expense.id))),
                    s282(store, Some(item)),
                    writedown,
                )
                .content(format!("{content} (нижче собівартості, НП(С)БО 9 п. 25)")),
            );
        }
    }
    Ok(())
}
