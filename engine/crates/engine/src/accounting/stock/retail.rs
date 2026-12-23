//! Shops kept at sale prices: goods on 282 «Товари в торгівлі» at their sale value and the trade
//! markup on 285 «Торгова націнка» (Інструкція № 291, субрах. 282, 285; П(С)БО 9 п. 22). Such a
//! warehouse is not kept in `stock` at cost: the retail module keeps it in a separate register and
//! provides the [`RetailPricing`] port. Through it, other modules recognise the shop, read its
//! retail price and receive goods into it (a supplier's receipt straight into the shop) without
//! depending on that module.

use kernel::{Amount, Date, Id, Price, Qty};

use crate::document::{Document, MovementSet};
use crate::error::Result;
use crate::kinds::{Item, Warehouse};
use crate::posting::PostingCtx;
use crate::posting::PostingReads;
use crate::typed::Ref;

/// 282 «Товари в торгівлі»: goods of a shop at sale prices.
pub const RETAIL_GOODS: &str = "282";
/// 285 «Торгова націнка».
pub const MARKUP: &str = "285";

/// A shop kept at sale prices on a warehouse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaleStore {
    /// The item of the catalog of shops.
    pub id: Id,
    pub name: String,
    pub warehouse: Id,
    /// АТТ (goods by item with quantities); `false` means НТТ (by amount only).
    pub item_accounting: bool,
}

/// One goods line received into a shop at sale prices by a document of another module.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShopLine {
    pub item: Id,
    pub qty: Qty,
    /// The purchase cost without VAT (the debit of 282 the document posts itself).
    pub cost: Amount,
    /// The sale value: quantity × retail price.
    pub sale: Amount,
    /// The line of the document (also the line of the register movement).
    pub line_no: i64,
}

/// The port of shops at sale prices (provided by the retail module).
#[engine_macros::scoped]
pub trait RetailPricing: Send + Sync {
    /// The shop at sale prices on `warehouse` of `org` (an element that is not marked for
    /// deletion), if any.
    fn sale_store(
        &self,
        ctx: &dyn crate::posting::BoundedReads,
        org: &Id,
        warehouse: &Ref<Warehouse>,
    ) -> Result<Option<SaleStore>>;

    /// The warehouses of `org` that are shops at sale prices.
    fn sale_store_warehouses(&self, ctx: &dyn PostingReads, org: &Id) -> Result<Vec<Id>>;

    /// The retail price of `item` set in the shop on `warehouse` on or before `date`.
    fn retail_price(
        &self,
        ctx: &dyn crate::posting::BoundedReads,
        org: &Id,
        warehouse: &Ref<Warehouse>,
        item: &Ref<Item>,
        date: Date,
    ) -> Result<Option<Price>>;

    /// Receives goods into `store` by a posted document of another module; only a document whose
    /// type may receive goods into a shop ([`StoreReceiptDoc`]) can do so.
    fn receipt(
        &self,
        ctx: &PostingCtx<'_>,
        doc: StoreReceiptDoc<'_>,
        store: &SaleStore,
    ) -> Result<Box<dyn StoreReceipt>>;
}

pub use witness::{StoreReceiptDoc, store_receipt_doc};

/// A separate module for [`StoreReceiptDoc`]: only [`store_receipt_doc`] creates it.
mod witness {
    use crate::App;
    use crate::Cap;
    use crate::document::Document;

    /// A document of another module that may receive goods into a shop at sale prices, because its
    /// type declares [`Cap::StoreReceipt`] (a value-witness). The
    /// [`RetailPricing`](super::RetailPricing) provider moves the stock of the shop and records its
    /// retail prices only for such a document, so «Надходження ОЗ», also a purchase from a supplier
    /// but never into a shop (`Cap::Supply(Supplier)` without `STORE_RECEIPT`), cannot reach the
    /// port. Only [`store_receipt_doc`] creates it. It is a permission, so it is neither `Clone`
    /// nor `Copy`: the receipt it opens consumes it.
    #[derive(Debug)]
    #[repr(transparent)]
    pub struct StoreReceiptDoc<'a>(&'a Document);

    impl<'a> StoreReceiptDoc<'a> {
        /// The document.
        #[must_use]
        pub fn doc(&self) -> &'a Document {
            self.0
        }
    }

    /// The witness that `doc` may receive goods into a shop: `None` when its type does not
    /// declare [`Cap::StoreReceipt`].
    #[must_use]
    pub fn store_receipt_doc<'a>(app: &App, doc: &'a Document) -> Option<StoreReceiptDoc<'a>> {
        app.document_has(&doc.doc_type, Cap::StoreReceipt)
            .then_some(StoreReceiptDoc(doc))
    }
}

/// Goods received into a shop at sale prices by one document ([`RetailPricing::receipt`]).
pub trait StoreReceipt {
    /// Revalues the goods of `item` already in the shop at the new retail `price` (once per item
    /// of the document; П(С)БО 9 п. 22, 25).
    fn revalue(
        &mut self,
        ctx: &PostingCtx<'_>,
        set: &mut MovementSet,
        doc: &Document,
        item: Id,
        price: Price,
    ) -> Result<()>;

    /// Records `price` as the retail price of `item` in the shop.
    fn record_price(&self, set: &mut MovementSet, doc: &Document, item: Id, price: Price);

    /// The trade markup of a received line up to its sale value (Дт 282 Кт 285) and the
    /// movement of the shop's register; the document posts Дт 282 at the cost itself.
    fn receive(
        &self,
        ctx: &PostingCtx<'_>,
        set: &mut MovementSet,
        doc: &Document,
        line: ShopLine,
    ) -> Result<()>;
}

/// The shop at sale prices on a warehouse, through the port (`None` if it is not a shop or no
/// module of the application keeps shops at sale prices).
pub fn sale_store(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    warehouse: &Ref<Warehouse>,
) -> Result<Option<SaleStore>> {
    match ctx.port::<dyn RetailPricing>() {
        Some(p) => p.sale_store(ctx, org, warehouse),
        None => Ok(None),
    }
}
