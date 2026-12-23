//! The module's implementation of `engine::stock::RetailPricing`. A shop at sale prices is an
//! element of `retail.store` of the organization on the warehouse with `priceAccounting = SALE`
//! (the default of the field). Its goods are on 282 at sale prices, with the trade markup on 285
//! (Інструкція 291, субрах. 282, 285; П(С)БО 9 п. 22), in `retail.stock`, and its prices are in
//! `retail.prices`. When another module's document receives goods into the shop, the goods already
//! there are revalued and the new price is recorded by the code of «Передача товарів у магазин»
//! ([`StoreReceipt`]).

use engine::kinds::{Item, Warehouse};
use engine::prelude::*;
use engine::stock::{RetailPricing, SaleStore, ShopLine};
use engine::typed::{Kind, Ref};

use crate::documents::retail_transfer_in::StoreReceipt;
use crate::model::catalogs::{PriceAccounting, RetailStore, RetailStoreData};
use crate::queries::prices::set_price;

/// The provider of the port.
pub struct Shops;

/// The card of a stored store (a blank value reads as none; a malformed one gives the error of its
/// field).
fn card(store: &CatalogItem) -> Result<<RetailStoreData as engine::typed::FieldSet>::Draft> {
    store.data_draft::<RetailStoreData>().strict()
}

/// Whether an element of `retail.store` keeps its goods at sale prices (a blank accounting method
/// means «at sale prices», the default of the field).
fn at_sale_prices(store: &CatalogItem) -> Result<bool> {
    Ok(match card(store)?.price_accounting {
        Some(PriceAccounting::Sale) | None => true,
        Some(PriceAccounting::Cost) => false,
    })
}

/// The shops of an organization at sale prices (not groups, not marked for deletion).
fn sale_stores(ctx: &dyn PostingReads, org: &Id) -> Result<Vec<CatalogItem>> {
    let mut out = Vec::new();
    for s in ctx.catalog_items(RetailStore::CODE, Some(org))? {
        if !s.deletion_mark && !s.is_group && at_sale_prices(&s)? {
            out.push(s);
        }
    }
    Ok(out)
}

impl RetailPricing for Shops {
    fn sale_store(
        &self,
        ctx: &dyn engine::BoundedReads,
        org: &Id,
        warehouse: &Ref<Warehouse>,
    ) -> Result<Option<SaleStore>> {
        // The cards on the warehouse by their condition, of the organization, at sale prices.
        let mut found = None;
        for s in crate::model::catalogs::retail_store::stores_on_warehouse(ctx, *warehouse)? {
            if s.org == Some(*org) && at_sale_prices(&s)? {
                found = Some(s);
                break;
            }
        }
        let Some(s) = found else {
            return Ok(None);
        };
        // saturate: a blank flag is АТТ, the default of the card
        let item_accounting = card(&s)?.item_accounting.unwrap_or(true);
        Ok(Some(SaleStore {
            id: s.id,
            name: s.name.clone(),
            warehouse: warehouse.id(),
            item_accounting,
        }))
    }

    fn sale_store_warehouses(&self, ctx: &dyn PostingReads, org: &Id) -> Result<Vec<Id>> {
        let mut out = Vec::new();
        for s in sale_stores(ctx, org)? {
            if let Some(wh) = card(&s)?.warehouse {
                out.push(wh.id());
            }
        }
        Ok(out)
    }

    fn retail_price(
        &self,
        ctx: &dyn engine::BoundedReads,
        org: &Id,
        warehouse: &Ref<Warehouse>,
        item: &Ref<Item>,
        date: Date,
    ) -> Result<Option<Price>> {
        set_price(ctx, org, *warehouse, *item, date)
    }

    fn receipt(
        &self,
        ctx: &PostingCtx<'_>,
        doc: engine::stock::StoreReceiptDoc<'_>,
        store: &SaleStore,
    ) -> Result<Box<dyn engine::stock::StoreReceipt>> {
        Ok(Box::new(StoreReceipt::for_store(
            ctx,
            doc.doc(),
            &store.id,
        )?))
    }
}

impl engine::stock::StoreReceipt for StoreReceipt {
    fn revalue(
        &mut self,
        ctx: &PostingCtx<'_>,
        set: &mut MovementSet,
        doc: &Document,
        item: Id,
        price: Price,
    ) -> Result<()> {
        self.revalue_on_receipt(ctx, set, doc, Ref::new(item), price)
    }

    fn record_price(&self, set: &mut MovementSet, doc: &Document, item: Id, price: Price) {
        StoreReceipt::record_price(self, set, doc, Ref::new(item), price);
    }

    fn receive(
        &self,
        ctx: &PostingCtx<'_>,
        set: &mut MovementSet,
        doc: &Document,
        line: ShopLine,
    ) -> Result<()> {
        StoreReceipt::receive(self, ctx, set, doc, line)
    }
}
