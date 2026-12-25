//! Shared by several documents of the module: the paths and messages of the rows, the sides of
//! 282/285, the scope and the average percentage at the document's moment, a row's item and its
//! checks, the store of a document.

use engine::acc::{self, Side};
use engine::core_catalogs::{ItemData, ItemKind};
use engine::kinds::Item;
use engine::prelude::*;
use engine::typed::{Kind, Ref};

use crate::model::catalogs::{RetailStore, Store};
use crate::model::policy::RetailPolicy;
use crate::model::scope::Scope;
use crate::queries::markup::{RateAt, rate_at};
use crate::queries::stock::doc_moment;

/// The business error that the row calculation gives (the text the posting rejects the document
/// with), for the document's staleness mark (`engine::DocumentType::judge`): the form reads the
/// document's stored verdict instead of the store balances, and warns with it before «Провести».
/// Any other failure is not marked: posting reports it.
pub fn calc_refusal<T>(res: Result<T>) -> Option<String> {
    match res {
        Err(Error::Business(message)) => Some(message),
        _ => None,
    }
}

/// Whether the row calculation of a draft failed because of the accountant's data (the verdict of
/// the document warns with it, [`calc_refusal`]); `fill` then leaves the rows and the totals
/// unchanged.
pub fn is_data_error(e: &Error) -> bool {
    matches!(e, Error::Business(_) | Error::Validation { .. })
}

/// Label of the goods table.
pub const GOODS_LABEL: &str = "Товари";

/// Field path of a table row: `goods[2].qty`.
pub fn path(table: impl AsRef<str>, i: usize, field: impl AsRef<str>) -> String {
    format!("{}[{i}].{}", table.as_ref(), field.as_ref())
}

/// Message prefix of a table row: «Товари, рядок 3: …».
pub fn row_msg(label: &str, i: usize, msg: &str) -> String {
    format!("{label}, рядок {}: {msg}", i + 1)
}

/// The side of 282 «Товари в торгівлі» of a store (subconto `item, warehouse`): the item only for
/// a store with item accounting.
pub fn s282(store: &Store, item: Option<Ref<Item>>) -> Side {
    acc::GOODS_IN_RETAIL.with((
        item.filter(|_| store.item_accounting),
        Some(store.warehouse),
    ))
}

/// The side of 285 «Торгова націнка» of a store (subconto `warehouse, item`): the item only when
/// 285 is kept per item.
pub fn s285(store: &Store, policy: &RetailPolicy, item: Option<Ref<Item>>) -> Side {
    acc::TRADE_MARKUP.with((
        Some(store.warehouse),
        item.filter(|_| policy.per_item(store.item_accounting)),
    ))
}

/// A costing request of `qty` of `item` issued from the warehouse `from` to the side `dr` (its
/// account and subconto).
pub fn cost_into(
    stock: &engine::typed::Account,
    dr: Side,
    from: Ref<engine::kinds::Warehouse>,
    item: Ref<Item>,
    qty: Qty,
) -> CostingRequest {
    let mut r = CostingRequest::of_stock(from, item, qty, dr.account().clone());
    r.dr_sub = dr.subs().clone();
    r.cr_account(stock.code())
}

/// The scope over which an item's average percentage is computed in a store.
pub fn scope_of(store: &Store, policy: &RetailPolicy, item: Option<Ref<Item>>) -> Scope {
    match item {
        Some(i) if policy.per_item(store.item_accounting) => Scope::item(store.warehouse, i),
        _ => Scope::store(store.warehouse),
    }
}

/// A 282 entry with the quantity of an itemised store.
pub fn with_qty_282(e: GlEntry, store: &Store, qty: Qty, debit: bool) -> GlEntry {
    if !store.item_accounting || qty.is_zero() {
        return e;
    }
    if debit { e.dr_qty(qty) } else { e.cr_qty(qty) }
}

/// The average percentage of a scope just before a document.
pub fn rate_before(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    policy: &RetailPolicy,
    scope: &Scope,
) -> Result<RateAt> {
    rate_at(
        ctx,
        &doc.org,
        scope,
        doc.date,
        MomentBound::Before(doc_moment(doc)),
        policy.avg_percent_rounding,
    )
}

/// What a document needs to know about an item.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemInfo {
    pub id: Ref<Item>,
    pub name: String,
    pub kind: ItemKind,
    pub uktzed: String,
    /// Piece or packaged goods are not subject to natural loss (п. 7 Інструкції до наказу № 88).
    pub packaged: bool,
}

/// Goods whose sale to a consumer bears the retail excise (ПКУ пп. 213.1.9): beer and alcoholic
/// drinks, the headings 2203–2208 of УКТ ЗЕД (пп. 215.3.1, 215.3.10). Tobacco is not among them: its
/// producer or importer pays the excise (пп. 212.1.17, 213.1.14).
pub fn bears_retail_excise(uktzed: &str) -> bool {
    ["2203", "2204", "2205", "2206", "2207", "2208"]
        .iter()
        .any(|heading| uktzed.trim_start().starts_with(heading))
}

pub fn item_info(ctx: &dyn engine::BoundedReads, item: Ref<Item>) -> Result<ItemInfo> {
    let it = ctx.catalog_item_of(Item::CODE, &item.id())?;
    let d = it.data_draft::<ItemData>().strict()?;
    Ok(ItemInfo {
        id: item,
        kind: ItemKind::of(&it)?,
        // saturate: a card without УКТ ЗЕД has none
        uktzed: d.uktzed.unwrap_or_default(),
        // saturate: a card without the flag is not packaged, so natural loss applies (п. 7
        // Інструкції до наказу № 88)
        packaged: d.packaged.unwrap_or(false),
        name: it.name,
    })
}

impl ItemInfo {
    /// Whether the item is an own product ([`is_own_product`]).
    pub fn own_product(&self) -> bool {
        is_own_product(self.kind)
    }
}

/// Whether items of the kind are own products: in a store at sale prices they are kept on 282/285
/// with the goods, their sale is that of finished products — 701 / 901, not 702 / 902 (Інструкція
/// № 291, субрах. 282, 701, 901).
pub fn is_own_product(kind: ItemKind) -> bool {
    match kind {
        ItemKind::Product | ItemKind::Semi => true,
        ItemKind::Goods | ItemKind::Material | ItemKind::LowValue | ItemKind::Service => false,
    }
}

/// The side of the cost of sales of an item of a store: 901 of an own product, 902 of goods (and
/// of a sale without an item — a store by the sum).
pub fn cost_of_sales(own_product: bool, item: Option<Ref<Item>>) -> Side {
    if own_product {
        acc::COST_OF_FINISHED_GOODS_SOLD.with(item)
    } else {
        acc::COST_OF_GOODS_SOLD.with(item)
    }
}

/// [`cost_of_sales`] of an item by its card.
pub fn cost_of_sales_of(ctx: &dyn engine::BoundedReads, item: Option<Ref<Item>>) -> Result<Side> {
    let own = match item {
        Some(i) => item_info(ctx, i)?.own_product(),
        None => false,
    };
    Ok(cost_of_sales(own, item))
}

/// Checks that a row's item can be kept in a store: it must be goods or an own product, not a
/// group. Services are not kept in stock.
pub fn check_store_item(
    ctx: &dyn engine::BoundedReads,
    item: Ref<Item>,
    path: String,
    msg: impl Fn(&str) -> String,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let Some(it) = ctx.catalog_item_opt(&item.id())? else {
        return Ok(());
    };
    if it.catalog_type != Item::CODE {
        return Ok(());
    }
    if it.is_group {
        errors.push(FieldError::new(
            path,
            msg(&format!(
                "«{}» — група номенклатури, оберіть товар",
                it.name
            )),
        ));
        return Ok(());
    }
    match ItemKind::of(&it)? {
        ItemKind::Goods | ItemKind::Product | ItemKind::Semi => {}
        ItemKind::Service => errors.push(FieldError::new(
            path,
            msg(&format!(
                "«{}» — послуга, її не обліковують у магазині",
                it.name
            )),
        )),
        ItemKind::Material | ItemKind::LowValue => errors.push(FieldError::new(
            path,
            msg(&format!(
                "«{}» — не товар і не власна продукція (вид «{}»): у магазині обліковують лише їх",
                it.name,
                ItemKind::of(&it)?.code()
            )),
        )),
    }
    Ok(())
}

/// The name of the store header field of every document ([`super::fields::StoreField`]).
pub fn store_field_name() -> &'static str {
    <super::fields::StoreField as engine::typed::FieldSet>::F
        .store
        .name()
}

/// A document's store for `validate`; the error goes to the field `store`.
pub fn store_for_validation(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    store: Option<Ref<RetailStore>>,
    errors: &mut Vec<FieldError>,
) -> Result<Option<Store>> {
    let Some(r) = store else {
        return Ok(None);
    };
    match Store::load(ctx, &doc.org, &r, store_field_name()) {
        Ok(s) => Ok(Some(s)),
        Err(Error::Validation { messages }) => {
            errors.extend(messages);
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

/// The store of a document for `fill`: `None` while it is not chosen or invalid.
pub fn store_for_recalc(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    store: Option<Ref<RetailStore>>,
) -> Result<Option<Store>> {
    match store {
        Some(store) => {
            engine::unless_refused(Store::load(ctx, &doc.org, &store, store_field_name()))
        }
        None => Ok(None),
    }
}

/// The store of a posted document (its header field `store`).
pub fn store_of(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    store: Ref<RetailStore>,
) -> Result<Store> {
    Store::load(ctx, &doc.org, &store, store_field_name())
}

/// A document's reference to a store as text.
pub fn store_content(store: &Store, doc: &Document, what: &str) -> String {
    format!("{what} {}, {}", doc.number, store.name)
}
