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
    dr: Side,
    from: Ref<engine::kinds::Warehouse>,
    item: Ref<Item>,
    qty: Qty,
) -> CostingRequest {
    let mut r = CostingRequest::of_stock(from, item, qty, dr.account().clone());
    r.dr_sub = dr.subs().clone();
    r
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

/// Checks that a row's item can be kept in a store: it must be goods, not a group. Own products are
/// not accepted yet; services are not kept in stock.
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
        ItemKind::Goods => {}
        ItemKind::Service => errors.push(FieldError::new(
            path,
            msg(&format!(
                "«{}» — послуга, її не обліковують у магазині",
                it.name
            )),
        )),
        ItemKind::Product | ItemKind::Semi => errors.push(FieldError::new(
            path,
            msg(&format!(
                "«{}» — власна продукція. Облік власної продукції в магазині — у наступній версії",
                it.name
            )),
        )),
        ItemKind::Material | ItemKind::LowValue => errors.push(FieldError::new(
            path,
            msg(&format!(
                "«{}» — не товар (вид «{}»): у магазині обліковують лише товари",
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
