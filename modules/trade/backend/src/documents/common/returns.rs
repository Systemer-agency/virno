//! Documents made from other documents: copying rows and header fields, the default warehouse, the
//! quantities of a base document that can still be returned, filling the rows of a return from its
//! base, and checking the return against it (`trade.customer_return`, `trade.supplier_return`).

use engine::meta::derived;
use std::collections::BTreeMap;

use engine::format;
use engine::prelude::*;

use engine::kinds::{Contract, Counterparty, Warehouse};
use engine::typed::{FieldName, Kind, Ref, Remainder, Taken, TypedRow};

use super::rows::LineDraft;
use super::{GOODS, VatMode};
use crate::documents::codes::{CUSTOMER_RETURN, SALES_INVOICE, SUPPLIER_RETURN};
use crate::documents::customer_return::model::CustomerReturnHeader;
use crate::documents::model::{GoodsRow, LineFields, PricesFields};
use crate::documents::sales_adjustment::lines::{
    Cutoff, adjusted_goods_prices, item_at, price_at, qty_at,
};
use crate::documents::supplier_return::model::SupplierReturnHeader;
use crate::rules::TradeNotice;
use engine::notice::Notice;

/// Copies the values of the listed fields from `src` to `dst` as they are stored (fields present in
/// both documents: the base document and the one entered on it have the same field).
fn copy_values(src: &Row, dst: &mut Row, fields: &[FieldName], skip_null: bool) {
    for f in fields {
        if let Some(v) = src.get(f.as_ref())
            && !(skip_null && v.is_null())
        {
            dst.insert(f.as_ref().to_string(), v.clone());
        }
    }
}

/// Copies header fields of `src` into `doc` when present (the same field in both).
pub fn copy_header(src: &Document, doc: &mut Document, fields: &[FieldName]) {
    copy_values(&src.header, &mut doc.header, fields, true);
}

/// First non-deleted warehouse in the order of the list (default of new documents): a page of
/// one row of the catalog (a new draft reads by a key, not the whole catalog).
pub fn default_warehouse(ctx: &dyn BoundedReads) -> Result<Option<Id>> {
    let filter = engine::catalog::CatalogFilter {
        catalog_type: Warehouse::CODE.to_string(),
        is_group: Some(false),
        limit: Some(1),
        ..Default::default()
    };
    Ok(ctx
        .catalog_page(&filter)?
        .0
        .into_iter()
        .next()
        .map(|w| w.id))
}

/// The rule that derives «Склад» of a purchase, an invoice to the customer and a return: a return
/// takes the warehouse of its base (the sale, the receipt), otherwise the default one
/// ([`default_warehouse`]) applies, until the accountant chooses another.
pub const WAREHOUSE_RULE: &str = "trade.warehouse";

/// The fields of a return that name its base document; the return takes its warehouse from that
/// document.
const RETURN_BASES: [&str; 2] = ["sale", "receipt"];

/// [`WAREHOUSE_RULE`] for the form of `scope`.
pub fn derive_warehouse(
    ctx: &engine::ReadCtx<'_>,
    scope: &derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    if let Some(base) = RETURN_BASES.iter().find_map(|f| scope.id(f)) {
        let warehouse = ctx
            .document_opt(&base)?
            .and_then(|b| b.header.get("warehouse").cloned())
            .filter(|v| !derived::blank(v));
        if warehouse.is_some() {
            return Ok(warehouse);
        }
    }
    // The warehouse on the form stays: a different first one in the list is no reason to change it.
    if let Some(own) = scope.get(scope.field) {
        return Ok(Some(own.clone()));
    }
    Ok(default_warehouse(ctx)?.map(|w| Value::String(w.to_string())))
}

/// The rows of a table entered from the rows of its base document (a sale from an invoice to the
/// customer): the item and what the user enters of [`LineFields`] (the quantity, price and rate),
/// as that document has them. The amounts are recalculated.
pub fn lines_from<R: LineDraft>(rows: &[R]) -> Vec<Row> {
    let l = LineFields::F;
    rows.iter()
        .map(|r| {
            let (line, mut row) = (r.line(), Row::new());
            if let Some(v) = r.item() {
                row.write(GoodsRow::F.item, v);
            }
            if let Some(v) = line.qty {
                row.write(l.qty, v);
            }
            // The price and rate of the base document are copied on purpose: from now on they are
            // the row's own (the derived fields of the row keep them, `derived::set_manual_value`).
            if let Some(v) = line.price {
                row.write(l.price, v);
                derived::set_manual(&mut row, l.price.name(), true);
            }
            if let Some(v) = line.vat_rate {
                row.write(l.vat_rate, v);
                derived::set_manual(&mut row, l.vat_rate.name(), true);
            }
            row
        })
        .collect()
}

/// Quantities per item in a table.
pub fn qty_by_item(doc: &Document, table: &str) -> Result<BTreeMap<Id, Qty>> {
    let mut out: BTreeMap<Id, Qty> = BTreeMap::new();
    for row in doc.rows(table) {
        if let Some(item) = item_at(row)? {
            *out.entry(item).or_insert(Qty::ZERO) += qty_at(row, LineFields::F.qty)?;
        }
    }
    Ok(out)
}

/// Header field of a return that references its base document.
pub fn base_field(return_type: &str) -> &'static str {
    if return_type == SUPPLIER_RETURN {
        SupplierReturnHeader::F.receipt.name()
    } else {
        CustomerReturnHeader::F.sale.name()
    }
}

/// Per-item quantities `(base, returned)` of a base document (sale / receipt) and of the posted
/// returns of `return_type` that took from it. `returns` are the documents of [`Taken`]: every
/// posted document that refers to the base, of any date, except the return being filled or checked.
/// This is the single count used by «на підставі», «Заповнити за …», the check of a return and the
/// query of what is left to return.
pub fn returnable_qty(
    base: &Document,
    return_type: &str,
    returns: &[Document],
) -> Result<BTreeMap<Id, (Qty, Qty)>> {
    let mut out: BTreeMap<Id, (Qty, Qty)> = qty_by_item(base, GOODS)?
        .into_iter()
        .map(|(k, q)| (k, (q, Qty::ZERO)))
        .collect();
    for ret in returns.iter().filter(|d| d.doc_type == return_type) {
        for (item, q) in qty_by_item(ret, GOODS)? {
            out.entry(item).or_insert((Qty::ZERO, Qty::ZERO)).1 += q;
        }
    }
    Ok(out)
}

/// A return's base document, read through its structure (the «на підставі» factory, `FromBasis`):
/// the sale for a return from a buyer, the receipt for a return to a supplier. It holds the header
/// fields that the return takes and the goods rows.
pub struct ReturnBase<'a, R: LineDraft> {
    pub doc: &'a Document,
    pub counterparty: Option<Ref<Counterparty>>,
    pub contract: Option<Ref<Contract>>,
    pub vat_mode: Option<VatMode>,
    pub goods: &'a [R],
}

/// Fills a return from its base document (`sale` of a return from a buyer, `receipt` of a return to
/// a supplier): the counterparty, contract and VAT mode of that document (its prices are in that
/// mode; its warehouse is derived, [`WAREHOUSE_RULE`]) and the goods rows left to return
/// ([`fill_returnable`]). This is the return's «на підставі» factory, which «Ввести на підставі»,
/// choosing the base document in the field of an empty return and the command «Заповнити за …» call
/// (`basis_field` of the type's handle).
pub fn fill_return_from_base<R: LineDraft>(
    ctx: &dyn engine::BoundedReads,
    base: &ReturnBase<'_, R>,
    taken: &Taken,
    doc: &mut Document,
    return_type: &str,
) -> Result<Remainder<()>> {
    let h = CustomerReturnHeader::F;
    if let Some(v) = base.counterparty {
        doc.header.write(h.counterparty, v);
    }
    if let Some(v) = base.contract {
        doc.header.write(h.contract, v);
    }
    // Copies «Ціни» of the base document on purpose; from now on it is a manual value.
    if let Some(v) = base.vat_mode {
        doc.header.write(PricesFields::F.vat_mode, v);
        derived::set_manual(&mut doc.header, PricesFields::F.vat_mode.name(), true);
    }
    doc.header.put(base_field(return_type), base.doc.id);
    fill_returnable(ctx, base, taken, doc, return_type)
}

/// Fills the goods rows of a return from its base document with the quantities left to return,
/// at the prices of the base.
fn fill_returnable<R: LineDraft>(
    ctx: &dyn engine::BoundedReads,
    base: &ReturnBase<'_, R>,
    taken: &Taken,
    doc: &mut Document,
    return_type: &str,
) -> Result<Remainder<()>> {
    // The base document's items and quantities are read strictly here. What the posted returns took
    // of it excludes the return being filled; otherwise a saved return filled again by «Заповнити
    // за …» would count itself as returned and offer nothing.
    let left = taken.rest(|returns| {
        Ok(returnable_qty(base.doc, return_type, returns)?
            .into_iter()
            .map(|(item, (sold, returned))| (item, sold - returned))
            .collect::<BTreeMap<Id, Qty>>())
    })?;
    let mut left_now = left.get().clone();
    // A buyer returns goods at the price it owes: the price of the sale row after the posted
    // «Коригування реалізації» (п. 192.1 ПКУ).
    let prices = if return_type == CUSTOMER_RETURN && base.doc.doc_type == SALES_INVOICE {
        adjusted_goods_prices(ctx, base.doc, Cutoff::before(doc))?
    } else {
        BTreeMap::new()
    };
    let l = LineFields::F;
    let mut rows = Vec::new();
    for (index, r) in base.goods.iter().enumerate() {
        let Some(item) = r.item() else {
            continue;
        };
        // saturate: an item of the base document with nothing left to return has zero available
        let available = left_now.get(&item.id()).copied().unwrap_or(Qty::ZERO);
        // A blank quantity means nothing to return.
        let Some(qty) = r
            .line()
            .qty
            .map(|q| q.min_of(available))
            .filter(|q| q.is_positive())
        else {
            continue;
        };
        left_now.insert(item.id(), available - qty);
        // Takes the item, quantity, price (after the posted adjustments of a sale) and rate from
        // the row of the base document.
        let mut row = Row::new();
        row.write(GoodsRow::F.item, item);
        row.write(l.qty, qty);
        // Copied on purpose: the row's derived price and rate keep those of the base document.
        if let Some(price) = prices.get(&index).copied().or(r.line().price) {
            row.write(l.price, price);
            derived::set_manual(&mut row, l.price.name(), true);
        }
        if let Some(rate) = r.line().vat_rate {
            row.write(l.vat_rate, rate);
            derived::set_manual(&mut row, l.vat_rate.name(), true);
        }
        rows.push(row);
    }
    doc.tables.insert(GOODS.to_string(), rows);
    Ok(left.map(|_| ()))
}

/// The goods prices of a base document by item, with the rate of each row ([`base_prices`]).
type BasePrices = BTreeMap<Id, Vec<(Price, Option<String>)>>;

/// The goods prices of a base document by item, in row order, with the rate of each row: the price
/// at which a return of the item is made. A buyer returns goods at the price it owes, which is the
/// price of the sale row after the posted «Коригування реалізації» (п. 192.1 ПКУ).
fn base_prices(
    ctx: &dyn engine::BoundedReads,
    base: &Document,
    doc: &Document,
    return_type: &str,
) -> Result<BasePrices> {
    let adjusted = if reads_adjustments(base, return_type) {
        adjusted_goods_prices(ctx, base, Cutoff::before(doc))?
    } else {
        BTreeMap::new()
    };
    prices_of(base, &adjusted)
}

/// Whether the prices of a return's base are those after the posted «Коригування реалізації» (a
/// buyer returns the goods of a sale): getting them reads other documents.
fn reads_adjustments(base: &Document, return_type: &str) -> bool {
    return_type == CUSTOMER_RETURN && base.doc_type == SALES_INVOICE
}

/// Like [`base_prices`], with the `adjusted` prices of the base document's rows.
fn prices_of(base: &Document, adjusted: &BTreeMap<usize, Price>) -> Result<BasePrices> {
    let mut out = BasePrices::new();
    for (index, r) in base.rows(GOODS).iter().enumerate() {
        let Some(item) = item_at(r)? else {
            continue;
        };
        let price = match adjusted.get(&index) {
            Some(p) => *p,
            None => price_at(r, LineFields::F.price)?,
        };
        out.entry(item)
            .or_default()
            .push((price, r.opt_text_at(LineFields::F.vat_rate)?));
    }
    Ok(out)
}

/// The base document of a return (`sale` / `receipt`), when it is a posted document.
fn posted_base(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    return_type: &str,
) -> Result<Option<Document>> {
    Ok(match doc.header.get_id(base_field(return_type)) {
        Ok(Some(id)) => ctx.document_opt(&id)?.filter(Document::is_posted),
        _ => None,
    })
}

/// A row of a return whose item the user chose without a price takes the price of that item in the
/// base document, and its rate unless the rate was entered by hand: the return reverses the supply
/// at its price, so the calculation of adjustment matches the tax invoice (п. 192.1 ПКУ). Called by
/// `fill`.
pub fn fill_prices_from_base(
    ctx: &dyn engine::BoundedReads,
    doc: &mut Document,
    return_type: &str,
) -> Result<()> {
    let l = LineFields::F;
    if doc
        .rows(GOODS)
        .iter()
        .all(|r| r.blank_at(GoodsRow::F.item) || !r.blank_at(l.price))
    {
        return Ok(());
    }
    let Some(base) = posted_base(ctx, doc, return_type)? else {
        return Ok(());
    };
    let prices = base_prices(ctx, &base, doc, return_type)?;
    for row in doc.rows_mut(GOODS) {
        if !row.blank_at(l.price) {
            continue;
        }
        // saturate: a malformed item of a draft is refused by the check on save; the fill skips its row
        let Some(item) = item_at(row).ok().flatten() else {
            continue;
        };
        let Some((price, rate)) = prices.get(&item).and_then(|p| p.first()) else {
            continue;
        };
        // A copy of the base on purpose: the price and the rate of the supply the return reverses
        // are the row's own from now on (`derived::set_manual_value`), not the derived rate of the
        // item; a rate the accountant set by hand stays.
        derived::set_manual_value(row, l.price.name(), serde_json::to_value(price)?);
        if let Some(rate) = rate
            && !derived::is_manual(row, l.vat_rate.name())
        {
            derived::set_manual_value(
                row,
                l.vat_rate.name(),
                serde_json::Value::String(rate.clone()),
            );
        }
    }
    Ok(())
}

/// Warns about a return whose price differs from every price of the item in its base document: a
/// return reverses the supply at the price of the supply (п. 192.1 ПКУ), and a change of the price
/// is a separate adjustment of the price. These are the warnings of the form, for a base document
/// whose prices are its own; a return of a sale, whose prices follow the adjustments of the sale,
/// is warned on posting ([`return_price_posting_warnings`]).
pub fn return_price_warnings(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    return_type: &str,
) -> Result<Vec<Notice>> {
    let Some(base) = posted_base(ctx, doc, return_type)? else {
        return Ok(Vec::new());
    };
    if reads_adjustments(&base, return_type) {
        return Ok(Vec::new());
    }
    let prices = prices_of(&base, &BTreeMap::new())?;
    price_warnings(ctx, doc, &base, &prices, return_type)
}

/// [`return_price_warnings`] of a return of a sale, at the prices after its posted «Коригування
/// реалізації»: the warnings of the posting (they read other documents).
pub fn return_price_posting_warnings(
    ctx: &dyn PostingReads,
    doc: &Document,
    return_type: &str,
) -> Result<Vec<Notice>> {
    let Some(base) = posted_base(ctx, doc, return_type)? else {
        return Ok(Vec::new());
    };
    if !reads_adjustments(&base, return_type) {
        return Ok(Vec::new());
    }
    let prices = base_prices(ctx, &base, doc, return_type)?;
    price_warnings(ctx, doc, &base, &prices, return_type)
}

/// Warnings for the rows of the return `doc` whose price is none of the `prices` of the item in
/// `base`.
fn price_warnings(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    base: &Document,
    prices: &BasePrices,
    return_type: &str,
) -> Result<Vec<Notice>> {
    let title = ctx
        .document_title(&base.id)?
        .unwrap_or_else(|| base.number.clone());
    let mut out = Vec::new();
    for (i, row) in doc.rows(GOODS).iter().enumerate() {
        let (Some(item), Some(price)) =
            // saturate: a malformed item of a draft is refused by the check on save; no price warning for its row
            (item_at(row).ok().flatten(), row.read(LineFields::F.price)?)
        else {
            continue;
        };
        let Some(known) = prices.get(&item) else {
            continue;
        };
        if known.iter().any(|(p, _)| *p == price) {
            continue;
        }
        // saturate: `known` holds at least one price (every entry of the map has one); otherwise
        // the price itself
        let base_price = known.first().map(|(p, _)| *p).unwrap_or(price);
        let adjust = if return_type == CUSTOMER_RETURN {
            " Якщо ціну змінено за домовленістю сторін, оформіть «Коригування реалізації», а повернення — за ціною реалізації."
        } else {
            ""
        };
        let code = if return_type == CUSTOMER_RETURN {
            TradeNotice::CustomerReturnPriceDiffers
        } else {
            TradeNotice::SupplierReturnPriceDiffers
        };
        out.push(Notice::on(code, FieldError::new(
            format!("goods[{i}].price"),
            format!(
                "«{}»: ціна повернення {} відрізняється від ціни в документі {title} ({}). Повернення коригує податкові зобов'язання й кредит за ціною постачання (п. 192.1 ПКУ), тож розрахунок коригування не збігатиметься з податковою накладною.{adjust}",
                ctx.repr(&item.to_string())?,
                format::price(price),
                format::price(base_price),
            ),
        )));
    }
    Ok(out)
}

/// Checks a return against its base document: that document is posted, the counterparty and
/// contract are the same, the return is not dated earlier, and the quantities are within what is
/// left to return.
pub fn check_base(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    base: &Document,
    field: &str,
    base_label: &str,
    return_type: &str,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let title = ctx
        .document_title(&base.id)?
        .unwrap_or_else(|| base.number.clone());
    if !base.is_posted() {
        errors.push(FieldError::new(
            field,
            format!("{title} не проведено. Проведіть документ {base_label} або очистьте поле."),
        ));
        return Ok(());
    }
    if base.org != doc.org {
        errors.push(FieldError::new(
            field,
            format!("{title} належить іншій організації"),
        ));
        return Ok(());
    }
    // Uses the texts and the field of the choice conditions of `field` (`return_base_field`), so
    // that a cause the choice check already reported on the base document is not repeated on
    // another field. Only the contract, a soft condition of the choice, gets a separate error here.
    let h = CustomerReturnHeader::F;
    if base.header.read(h.counterparty)? != doc.header.read(h.counterparty)? {
        errors.push(FieldError::new(
            field,
            format!("Повернення має бути за тим самим контрагентом, що й {title}"),
        ));
    } else if base.header.read(h.contract)? != doc.header.read(h.contract)? {
        errors.push(FieldError::new(
            h.contract.name(),
            format!("Повернення має бути за тим самим договором, що й {title}"),
        ));
    }
    // The engine rejects a base document dated after the return (`.base_date(…).field(…)` of the
    // type), on the same field with the same text. This counts what the other posted returns took
    // of the base document, of any date (the single count).
    let taken = Taken::of(ctx, engine::typed::AnyDocRef(base.id), &doc.id)?;
    let available = returnable_qty(base, return_type, taken.docs()?)?;
    let wanted = qty_by_item(doc, GOODS)?;
    for (item, qty) in wanted {
        let (base_qty, returned) = available
            .get(&item)
            .copied()
            // saturate: an item the base document did not hold has nothing to return, so any
            // quantity exceeds it (reported right below)
            .unwrap_or((Qty::ZERO, Qty::ZERO));
        let left = base_qty - returned;
        if qty > left {
            let index = doc
                .rows(GOODS)
                .iter()
                // saturate: a malformed item of a draft is refused by the check on save; it matches no row
                .position(|r| item_at(r).ok().flatten() == Some(item))
                // saturate: the row of the item exists (`wanted` was built from the rows): the first row is never taken
                .unwrap_or(0);
            errors.push(FieldError::new(
                format!("goods[{index}].qty"),
                format!(
                    "«{}»: повертається {}, а за документом {title} доступно до повернення {} (відвантажено {}, уже повернуто {})",
                    ctx.repr(&item.to_string())?,
                    format::qty(qty),
                    format::qty(left),
                    format::qty(base_qty),
                    format::qty(returned)
                ),
            ));
        }
    }
    Ok(())
}
