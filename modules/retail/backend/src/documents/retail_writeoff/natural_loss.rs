//! The natural loss of a write-off (наказ Мінторгу СРСР від 02.04.1987 № 88 та Інструкція до
//! нього): the group norms on the turnover between two counts, what other write-offs of the same
//! count already took, and the form command `retail.writeoff.fillNaturalLoss`, which splits the
//! shortage rows at the norm boundary.

use std::collections::BTreeMap;

use engine::kinds::Item;
use engine::ports::natural_loss::norm_of_item;
use engine::ports::{LossBase, LossNorm, NaturalLossNorms};
use engine::prelude::*;
use engine::typed::{CapRef, FieldSet, Ref, RegisterRecord, TypedRow};
use kernel::{Exact, Rounding};

use super::{
    LossKind, NaturalLossLine, OffLine, RETAIL_WRITEOFF, WriteoffHeader, WriteoffLine,
    WriteoffTables, off_lines,
};
use crate::documents::common::{item_info, store_field_name, store_of};
use crate::documents::retail_inventory::{InventoryHeader, previous_inventory};
use crate::model::catalogs::{RetailStore, Store};
use crate::model::policy::RetailPolicy;
use crate::registers::RetailSalesRecord;

/// One norm of the natural loss calculation.
#[derive(Debug, Clone, PartialEq)]
pub struct NormCalc {
    pub norm: LossNorm,
    /// The group's retail turnover at sale prices between the counts, under п. 9 of the Instruction
    /// to наказ № 88: the actual balance at the start + the receipts − the issues of п. 8 − the
    /// actual balance at the end ([`natural_loss`]).
    pub turnover: Amount,
    pub allowed: Amount,
    /// Shortage of the group in the document (sale value).
    pub shortage: Amount,
    /// Natural loss of the group written off by the other posted write-offs of the same count.
    pub used_elsewhere: Amount,
    /// `min(allowed − used_elsewhere, shortage)`, not below zero.
    pub applied: Amount,
}

/// The period of the turnover: after the previous count up to the count of the write-off.
fn turnover_period(
    ctx: &dyn engine::BoundedReads,
    inventory: &Document,
    store: Ref<RetailStore>,
) -> Result<(Option<Date>, Date)> {
    let previous = InventoryHeader::read_draft(&inventory.header)
        .strict()?
        .previous_inventory;
    let prev = match previous {
        Some(p) => ctx.document_opt(&p.id())?,
        None => previous_inventory(ctx, inventory, store)?,
    };
    Ok((prev.map(|p| p.date), inventory.date))
}

/// A line's norm: that of its item's group; for a store without item accounting, the row's norm, or
/// the only norm with a turnover.
pub(super) fn line_norm(
    ctx: &dyn engine::BoundedReads,
    norms: &[NormCalc],
    line: &OffLine,
) -> Result<Option<usize>> {
    if let Some(n) = line.norm {
        return Ok(norms.iter().position(|c| c.norm.id == n.id()));
    }
    if let Some(item) = line.item {
        // п. 7 Інструкції № 88: piece and packaged goods are not subject to natural loss
        if item_info(ctx, item)?.packaged {
            return Ok(None);
        }
        let list: Vec<LossNorm> = norms.iter().map(|c| c.norm.clone()).collect();
        return Ok(norm_of_item(ctx, &list, &item.id())?
            .and_then(|n| norms.iter().position(|c| c.norm.id == n.id)));
    }
    let with_turnover: Vec<usize> = (0..norms.len())
        .filter(|&i| norms[i].turnover.is_positive())
        .collect();
    Ok(match with_turnover.as_slice() {
        [only] => Some(*only),
        _ => None,
    })
}

/// The norm of an item's group (its index in `calcs`), cached: none for piece and packaged goods
/// (п. 7 Інструкції № 88) and for an item in no group that has a norm.
fn group_of(
    ctx: &dyn engine::BoundedReads,
    calcs: &[NormCalc],
    list: &[LossNorm],
    cache: &mut BTreeMap<Ref<Item>, Option<usize>>,
    item: Ref<Item>,
) -> Result<Option<usize>> {
    if let Some(p) = cache.get(&item) {
        return Ok(*p);
    }
    // п. 7: piece and packaged goods are not subject to natural loss
    let packaged = item_info(ctx, item)?.packaged;
    let p = if packaged {
        None
    } else {
        norm_of_item(ctx, list, &item.id())?
            .and_then(|n| calcs.iter().position(|c| c.norm.id == n.id))
    };
    cache.insert(item, p);
    Ok(p)
}

/// Whether a `retail.sales` return (its attributes include `saleDate`, the sale day of a return of
/// goods sold on an earlier day) returns goods sold on or before `count`, the day of the previous
/// count (a provisional decision); false for a return without the day of its sale (a same-day one)
/// or without a previous count.
fn sold_before(attrs: Option<&serde_json::Value>, count: Option<Date>) -> Result<bool> {
    let (Some(count), Some(day)) = (
        count,
        attrs
            .and_then(|a| a.get("saleDate"))
            .and_then(serde_json::Value::as_str),
    ) else {
        return Ok(false);
    };
    // The Z-report writes the day of the sale (`ReturnAttrs`); another text is a broken movement.
    let day = day
        .parse::<Date>()
        .map_err(|e| Error::internal(format!("дата продажу повернення «{day}»: {e}")))?;
    Ok(day <= count)
}

/// The natural loss calculation of a write-off (`None` without an inventory count).
pub fn natural_loss(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    store: &Store,
    lines: &[OffLine],
) -> Result<Option<Vec<NormCalc>>> {
    let Some(inv) = WriteoffHeader::read_draft(&doc.header).strict()?.inventory else {
        return Ok(None);
    };
    let Some(inventory) = ctx.document_opt(&inv.id())? else {
        return Ok(None);
    };
    let (from, to) = turnover_period(ctx, &inventory, store.id)?;
    // Reads the shop's «% до товарообороту» norms from the catalog of «Склад» (through the port); a
    // card for the shop's warehouse takes priority over a card for every warehouse.
    let norms = ctx.service::<dyn NaturalLossNorms>()?.in_effect(
        ctx,
        to,
        LossBase::RetailTurnover,
        Some(store.warehouse.id()),
    )?;
    let mut calcs: Vec<NormCalc> = norms
        .into_iter()
        .map(|norm| NormCalc {
            norm,
            turnover: Amount::ZERO,
            allowed: Amount::ZERO,
            shortage: Amount::ZERO,
            used_elsewhere: Amount::ZERO,
            applied: Amount::ZERO,
        })
        .collect();
    if calcs.is_empty() {
        return Ok(Some(calcs));
    }
    // The sales of the store after the previous count through the day of this one: the movements of
    // that window of dates.
    let sales = ctx.movements_of_period(
        RetailSalesRecord::CODE,
        &doc.org,
        // saturate: without a previous count, the sales are taken from the open start
        from.map_or(kernel::dates::OPEN_START, kernel::dates::next_day),
        to,
        &DimFilter::new().dim(RetailSalesRecord::F.warehouse, &store.warehouse),
    )?;
    let list: Vec<LossNorm> = calcs.iter().map(|c| c.norm.clone()).collect();
    let mut cache: BTreeMap<Ref<Item>, Option<usize>> = BTreeMap::new();
    for m in sales {
        let sale = RetailSalesRecord::from_reg_row(&m.row)?;
        let Some(item) = sale.item else {
            continue;
        };
        // A provisional decision: a return of goods sold on or before the day of the previous count
        // is a receipt of the period, «товари, що надійшли за цей же період» of п. 9, not a
        // decrease of its sales (п. 6: the norms apply «лише до товарів, проданих за звітний
        // період»; the returns are not among the issues of п. 8). A return of goods sold after that
        // count lowers the period's sales (two readings of п. 9, unverified).
        if m.sign < 0 && sold_before(m.attrs.as_ref(), from)? {
            continue;
        }
        if let Some(p) = group_of(ctx, &calcs, &list, &mut cache, item)? {
            let gross = sale.gross;
            calcs[p].turnover += if m.sign < 0 { -gross } else { gross };
        }
    }
    // The base of the norm is the retail turnover of п. 9 of the Instruction (додаток № 2 до наказу
    // № 88): «До суми природного убутку на фактичні залишки товарів за даними інвентаризації на
    // початок звітного періоду додається сума обчисленого убутку за документами на товари, що
    // надійшли за цей же період, і віднімається убуток, обчислений за документами на товари,
    // перелічені у п. 8 цієї Інструкції, а також на фактичний залишок товарів за інвентарним описом
    // на кінець звітного періоду»: the balance at the start + the receipts − the issues of п. 8 (to
    // other shops, back to suppliers, written off by acts: not sales) − the actual balance at the
    // end. The book balance at the end is the start + the receipts − the issues of п. 8 − the
    // sales, so the turnover is the sales (above) plus the count's shortage less its surplus: sales
    // of 800,00 and a shortage of 20,00 give 820,00, not 800,00. A count row without an item (a
    // shop without item accounting) goes to the only norm with a turnover, like a write-off row
    // ([`line_norm`]). Price changes between the counts are not included: the norm applies to the
    // retail turnover (п. 2) of goods sold (п. 6), and a revaluation is neither.
    let with_sales: Vec<usize> = (0..calcs.len())
        .filter(|&i| calcs[i].turnover.is_positive())
        .collect();
    for row in crate::documents::retail_inventory::count_rows(ctx, &inventory, store)? {
        let pos = match row.item {
            Some(item) => group_of(ctx, &calcs, &list, &mut cache, item)?,
            None => match with_sales.as_slice() {
                [only] => Some(*only),
                _ => None,
            },
        };
        if let Some(p) = pos {
            // `diff_sale` is `actual − book`, so a shortage adds to the turnover and a surplus
            // subtracts from it.
            calcs[p].turnover -= row.diff_sale;
        }
    }
    for c in calcs.iter_mut() {
        // The allowed loss: round2(turnover × percent / 100) (наказ № 88, Інструкція п. 5).
        c.allowed = c
            .turnover
            .percent(c.norm.percent, Rounding::Kopeck)
            .max_of(Amount::ZERO);
    }
    for l in lines.iter().filter(|l| l.kind.is_shortage()) {
        if let Some(p) = line_norm(ctx, &calcs, l)? {
            calcs[p].shortage += l.sale;
        }
    }
    // The norm of the count is shared by all its write-offs (п. 5, 6 Інструкції № 88).
    let policy = RetailPolicy::for_org(ctx, &doc.org, doc.date)?;
    // The posted write-offs of the count, by the index of the links.
    for other in ctx.documents_referring(
        &inv.id(),
        RETAIL_WRITEOFF,
        WriteoffHeader::F.inventory.name(),
    )? {
        if other.id == doc.id || other.status != DocStatus::Posted {
            continue;
        }
        for l in off_lines(ctx, &other, store, &policy)?
            .iter()
            .filter(|l| l.kind == LossKind::NaturalLoss)
        {
            if let Some(p) = line_norm(ctx, &calcs, l)? {
                calcs[p].used_elsewhere += l.sale;
            }
        }
    }
    for c in calcs.iter_mut() {
        c.applied = (c.allowed - c.used_elsewhere)
            .min_of(c.shortage)
            .max_of(Amount::ZERO);
    }
    Ok(Some(calcs))
}

/// Splits the shortage rows of a write-off into natural loss, up to the applied amount of each
/// norm, and the rest, splitting the boundary row (`retail.writeoff.fillNaturalLoss`). Natural loss
/// rows beyond the norm become «винних не встановлено» unless they name a culpable person.
pub fn apply_natural_loss(ctx: &dyn PostingReads, doc: &mut Document) -> Result<()> {
    let h = WriteoffHeader::read_draft(&doc.header).strict()?;
    let store_ref = h.store.store.ok_or_else(|| {
        Error::field(
            store_field_name(),
            format!(
                "Не заповнено поле «{}»",
                super::super::fields::StoreField::F.store.label()
            ),
        )
    })?;
    let store = store_of(ctx, doc, store_ref)?;
    store.require_sale_prices(store_field_name())?;
    let policy = RetailPolicy::for_org(ctx, &doc.org, doc.date)?;
    if h.inventory.is_none() {
        return Err(Error::field(
            WriteoffHeader::F.inventory.name(),
            "Природний убуток списується лише за результатами інвентаризації (п. 5 Інструкції № 88): вкажіть інвентаризацію",
        ));
    }
    let goods = WriteoffTables::F.goods.name();
    let f = WriteoffLine::F;
    // Natural loss rows are first turned back into plain shortage rows, then re-split.
    for row in doc.rows_mut(goods) {
        if row.read(f.kind)? == Some(LossKind::NaturalLoss) {
            row.write(f.kind, LossKind::Unknown);
        }
    }
    let lines = off_lines(ctx, doc, &store, &policy)?;
    let Some(calcs) = natural_loss(ctx, doc, &store, &lines)? else {
        return Ok(());
    };
    let mut remaining: Vec<Amount> = calcs.iter().map(|c| c.applied).collect();
    let old_rows = doc.rows(goods).to_vec();
    let mut new_rows: Vec<Row> = Vec::new();
    let mut by_row: BTreeMap<usize, &OffLine> = BTreeMap::new();
    for l in &lines {
        by_row.insert(l.row, l);
    }
    for (i, row) in old_rows.into_iter().enumerate() {
        let Some(l) = by_row.get(&i) else {
            new_rows.push(row);
            continue;
        };
        let pos = if l.kind.is_shortage() {
            line_norm(ctx, &calcs, l)?
        } else {
            None
        };
        let Some(p) = pos else {
            new_rows.push(row);
            continue;
        };
        let left = remaining[p];
        if !left.is_positive() || !l.sale.is_positive() {
            new_rows.push(row);
            continue;
        }
        let mut natural = row.clone();
        natural.write(f.kind, LossKind::NaturalLoss);
        // The key order of the row is kept (`TypedRow::unset` would move the last key).
        natural.shift_remove(f.culpable_person.name());
        natural.shift_remove(f.recovery_amount.name());
        natural.write(f.norm, CapRef::new(calcs[p].norm.id));
        if l.sale <= left {
            remaining[p] -= l.sale;
            new_rows.push(natural);
            continue;
        }
        // The boundary row is split: the natural loss part never exceeds what is left of the norm.
        if store.item_accounting {
            // The unit sale value, unrounded; a row without a quantity is not split.
            let Some(unit) = l.sale.exact().checked_div(Exact::from(l.qty)) else {
                new_rows.push(row);
                continue;
            };
            let value_of = |q: Qty| (Exact::from(q) * unit).round(Rounding::Kopeck);
            // The quantity is rounded down to what the norm allows (3 decimals).
            let fits = left
                .exact()
                .checked_div(unit)
                // saturate: a unit of zero value (rejected earlier) fits no quantity
                .unwrap_or(Exact::ZERO)
                .min_of(Exact::from(l.qty));
            let mut q = Qty::new(fits.decimal().trunc_with_scale(3));
            while q.is_positive() && value_of(q) > left {
                q -= Qty::from_scaled(1);
            }
            if q.is_positive() {
                natural.write(f.qty, q);
                remaining[p] -= value_of(q);
                new_rows.push(natural);
            }
            let mut rest = row.clone();
            rest.write(f.qty, l.qty - q);
            new_rows.push(rest);
        } else {
            natural.write(f.sale, left);
            remaining[p] = Amount::ZERO;
            new_rows.push(natural);
            let mut rest = row.clone();
            rest.write(f.sale, l.sale - left);
            new_rows.push(rest);
        }
    }
    *doc.rows_mut(goods) = new_rows;
    fill_calc_table(doc, &calcs);
    Ok(())
}

/// The table «Розрахунок природного убутку» of a write-off from a calculation.
pub(super) fn fill_calc_table(doc: &mut Document, calcs: &[NormCalc]) {
    let rows: Vec<NaturalLossLine> = calcs
        .iter()
        .filter(|c| !c.turnover.is_zero() || !c.shortage.is_zero())
        .map(|c| NaturalLossLine {
            norm: Some(CapRef::new(c.norm.id)),
            turnover: Some(c.turnover),
            percent: Some(c.norm.percent),
            allowed: Some(c.allowed),
            shortage_of_group: Some(c.shortage),
            used_elsewhere: Some(c.used_elsewhere),
            applied: Some(c.applied),
        })
        .collect();
    // The table is computed, so it is written anew, row by row.
    let table = WriteoffTables::F.natural_loss;
    doc.rows_mut(table.name()).clear();
    doc.set_table(table, &rows);
}
