//! Natural loss of a warehouse write-off: with the reason «Природний убуток у межах норм», only
//! what the norms of the catalog «Норма природного убутку» allow is written off as natural loss;
//! the rest of the shortage is a shortage beyond the norms.
//!
//! - Положення № 879, розд. IV п. 4: «нестача запасів у межах установлених норм природного убутку,
//!   виявлена під час інвентаризації, списується …»; «За відсутності норм природного убутку втрата
//!   розглядається як нестача понад норму»; a shortage beyond the norms without culprits goes to
//!   the off-balance account (072, П(С)БО 9 п. 27).
//! - Наказ Мінторгу СРСР від 02.04.1987 № 88, дод. 4 п. 4: «Норми природного убутку застосовуються
//!   до товарів, відпущених зі складу за період між двома суміжними інвентаризаціями з врахуванням
//!   терміну їх зберігання»; by п. 3 they do not apply to goods received and issued without
//!   weighing (piece and packaged goods, as п. 7 Інструкції says for a shop).
//!
//! The base of a warehouse norm is the quantity issued (`LossBase::WarehouseIssued`): the expense
//! of the `stock` register of the warehouse after its previous count through the day of this count,
//! excluding transfers between the warehouses of the enterprise and the write-offs of shortages,
//! spoilage and natural loss (they are losses, not issues). The allowed loss is
//! `issued × percent / 100` to 0,001 of the unit. There is one norm for the count: the natural loss
//! that other posted write-offs of the same count took is subtracted from it.

use crate::rules::notices::InventoryNotice;
use engine::notice::Notice;
use std::collections::BTreeMap;

use engine::core_catalogs::ItemData;
use engine::kinds::Item;
use engine::ports::natural_loss::norm_of_item;
use engine::ports::{LossBase, LossNorm};
use engine::prelude::*;
use engine::stock::register::StockRecord;
use engine::typed::{Kind, Ref, RegisterRecord, TypedRow};

use super::model::{
    NaturalLossLine, StockWriteoff, StockWriteoffHeader, StockWriteoffTables, WriteoffReason,
};
use crate::documents::inventory_count::{InventoryCount, InventoryCountHeader};
use crate::documents::stock_surplus::StockSurplus;
use crate::documents::stock_transfer::StockTransfer;
use crate::model::catalogs::natural_loss_norm;

#[path = "natural_loss_kinds.rs"]
pub mod kinds;

/// One norm of the calculation.
#[derive(Debug, Clone, PartialEq)]
pub struct NormCalc {
    pub norm: LossNorm,
    /// Quantity of the group's goods issued between the counts.
    pub issued: Qty,
    /// Figures of the grain and petroleum product norms ([`kinds::Figures`]).
    pub figures: kinds::Figures,
    /// `issued × percent / 100`, to 0,001.
    pub allowed: Qty,
    /// Quantity of the group's goods in the rows of the document.
    pub shortage: Qty,
    /// The natural loss of the group that other posted write-offs of the same count took.
    pub used_elsewhere: Qty,
    /// `min(allowed − used_elsewhere, shortage)`, not below zero.
    pub applied: Qty,
}

/// The calculation of a write-off with the reason «Природний убуток у межах норм».
#[derive(Debug, Clone, PartialEq)]
pub struct Calc {
    /// The count the write-off is entered «на підставі».
    pub count: Document,
    pub norms: Vec<NormCalc>,
    /// The norm of each goods row (`None` if the item has no norm: the whole row is beyond the
    /// norms).
    pub rows: Vec<Option<usize>>,
}

/// The split of one row of the goods: natural loss within the norm and the shortage beyond it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RowSplit {
    pub natural: Qty,
    pub beyond: Qty,
}

/// The message of a natural loss written off without a count (Положення № 879, розд. IV п. 4).
pub const NO_COUNT: &str = "Природний убуток списується лише за нестачею, виявленою інвентаризацією (Положення № 879 розд. IV п. 4): введіть списання на підставі інвентаризації";

/// The count a write-off is entered «на підставі» (`None` for another base document or none).
pub fn base_count(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<Document>> {
    let Some(base) = doc.based_on else {
        return Ok(None);
    };
    Ok(ctx
        .document_opt(&base)?
        .filter(|d| d.doc_type == InventoryCount::CODE))
}

/// The previous count of the same warehouse: the latest one before the count (not deleted).
fn previous_count(
    ctx: &dyn engine::BoundedReads,
    count: &Document,
    warehouse: Ref<engine::kinds::Warehouse>,
) -> Result<Option<Document>> {
    // Finds the counts of the warehouse through the index of references.
    let mut found: Option<Document> = None;
    for d in ctx.documents_naming(
        &count.org,
        warehouse.into(),
        InventoryCount::CODE,
        InventoryCountHeader::F.warehouse.name(),
    )? {
        if d.id == count.id || d.deletion_mark || d.moment() >= count.moment() {
            continue;
        }
        if found.as_ref().is_none_or(|f| f.moment() < d.moment()) {
            found = Some(d);
        }
    }
    Ok(found)
}

/// Whether a document that moves `stock` is an operation of receipt or issue of the warehouse: not
/// a transfer between warehouses, not a surplus of a count and not a write-off of a loss.
fn is_issue(doc: &Document) -> Result<bool> {
    if doc.doc_type == StockTransfer::CODE || doc.doc_type == StockSurplus::CODE {
        return Ok(false);
    }
    if doc.doc_type == StockWriteoff::CODE {
        let reason = doc.header.read(StockWriteoffHeader::F.reason)?;
        return Ok(!WriteoffReason::is_loss(reason));
    }
    Ok(true)
}

/// Whether the item is subject to natural loss: piece and packaged goods are not (наказ № 88,
/// дод. 4 п. 3: goods received and issued without weighing).
fn weighed(ctx: &dyn engine::BoundedReads, item: &Id) -> Result<bool> {
    let Some(it) = ctx.catalog_item_opt(item)? else {
        return Ok(false);
    };
    Ok(it.data.read(ItemData::F.packaged)? != Some(true))
}

/// The norm of an item among the norms of the calculation.
fn item_norm(
    ctx: &dyn engine::BoundedReads,
    norms: &[LossNorm],
    item: &Id,
) -> Result<Option<usize>> {
    if !weighed(ctx, item)? {
        return Ok(None);
    }
    Ok(norm_of_item(ctx, norms, item)?.and_then(|n| norms.iter().position(|x| x.id == n.id)))
}

/// Calculates the natural loss of a write-off (`None` if it is not entered «на підставі» a count:
/// the checks reject natural loss then).
pub fn calculate(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    warehouse: Ref<engine::kinds::Warehouse>,
    rows: &[(Ref<Item>, Qty)],
) -> Result<Option<Calc>> {
    let Some(count) = base_count(ctx, doc)? else {
        return Ok(None);
    };
    // Warehouse norms, while the act of the norm is in force: a percentage of the issued quantity
    // (наказ № 88), grain (наказ № 316) and petroleum products (постанова КМУ № 686).
    let mut norms = Vec::new();
    for base in [
        LossBase::WarehouseIssued,
        LossBase::Grain316,
        LossBase::Petroleum686,
    ] {
        if kinds::act_in_force(ctx, base, count.date)? {
            norms.extend(natural_loss_norm::in_effect(
                ctx,
                count.date,
                base,
                Some(warehouse.id()),
            )?);
        }
    }
    let mut calcs: Vec<NormCalc> = norms
        .iter()
        .map(|norm| NormCalc {
            norm: norm.clone(),
            issued: Qty::ZERO,
            figures: kinds::Figures::default(),
            allowed: Qty::ZERO,
            shortage: Qty::ZERO,
            used_elsewhere: Qty::ZERO,
            applied: Qty::ZERO,
        })
        .collect();
    let mut row_norms = Vec::with_capacity(rows.len());
    for (item, qty) in rows {
        let pos = item_norm(ctx, &norms, &item.id())?;
        if let Some(p) = pos
            && let Some(c) = calcs.get_mut(p)
        {
            c.shortage += *qty;
        }
        row_norms.push(pos);
    }
    if calcs.is_empty() {
        return Ok(Some(Calc {
            count,
            norms: calcs,
            rows: row_norms,
        }));
    }
    // The quantity issued between the counts (наказ № 88, дод. 4 п. 4).
    let previous = previous_count(ctx, &count, warehouse)?;
    // Reads the movements of the warehouse within that window of dates.
    let moves = ctx.movements_of_period(
        StockRecord::CODE,
        &doc.org,
        // saturate: with no previous count, takes the movements from the open start
        previous.as_ref().map_or(kernel::dates::OPEN_START, |p| {
            kernel::dates::next_day(p.date)
        }),
        count.date,
        &DimFilter::new().dim(StockRecord::F.warehouse, &warehouse),
    )?;
    let mut items: BTreeMap<Ref<Item>, Option<usize>> = BTreeMap::new();
    let mut issues: BTreeMap<Id, bool> = BTreeMap::new();
    for m in moves {
        if m.sign >= 0 || m.recorder_id == doc.id {
            continue;
        }
        let rec = StockRecord::from_reg_row(&m.row)?;
        let Some(item) = rec.item else {
            continue;
        };
        let pos = match items.get(&item) {
            Some(p) => *p,
            None => {
                let p = item_norm(ctx, &norms, &item.id())?;
                items.insert(item, p);
                p
            }
        };
        let Some(p) = pos else {
            continue;
        };
        let issue = match issues.get(&m.recorder_id) {
            Some(i) => *i,
            None => {
                let i = match ctx.document_opt(&m.recorder_id)? {
                    Some(d) => is_issue(&d)?,
                    None => true,
                };
                issues.insert(m.recorder_id, i);
                i
            }
        };
        if issue && let Some(c) = calcs.get_mut(p) {
            c.issued += rec.qty.abs();
        }
    }
    for c in calcs.iter_mut() {
        // `fraction` is the percent / 100 (наказ № 88: the norm is a percentage of the issued)
        c.allowed = c
            .issued
            .mul_dec(c.norm.percent.fraction())
            .max_of(Qty::ZERO);
    }
    // Grain and petroleum products: the formulas of their acts over the daily flows.
    kinds::apply(
        ctx,
        doc,
        &count,
        warehouse,
        previous.as_ref().map(|p| p.date),
        &norms,
        &mut calcs,
    )?;
    // There is one norm of the count for all its write-offs.
    for other in other_writeoffs(ctx, doc, &count)? {
        let t = other
            .table_draft(StockWriteoffTables::F.natural_loss)
            .strict()?;
        for line in t {
            let Some(norm) = line.norm else { continue };
            if let Some(c) = calcs.iter_mut().find(|c| c.norm.id == norm.id())
                && let Some(applied) = line.applied
            {
                c.used_elsewhere += applied;
            }
        }
    }
    for c in calcs.iter_mut() {
        c.applied = (c.allowed - c.used_elsewhere)
            .min_of(c.shortage)
            .max_of(Qty::ZERO);
    }
    Ok(Some(Calc {
        count,
        norms: calcs,
        rows: row_norms,
    }))
}

/// The other posted write-offs of natural loss entered «на підставі» the same count.
fn other_writeoffs(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    count: &Document,
) -> Result<Vec<Document>> {
    // The documents entered on the basis of the count.
    ctx.documents_based_on(&count.id)?
        .into_iter()
        .filter(|d| {
            d.doc_type == StockWriteoff::CODE
                && d.status == DocStatus::Posted
                && d.date >= count.date
        })
        .filter(|d| d.id != doc.id && !d.deletion_mark && d.based_on == Some(count.id))
        .filter_map(|d| match d.header.read(StockWriteoffHeader::F.reason) {
            Ok(Some(WriteoffReason::NaturalLoss)) => Some(Ok(d)),
            Ok(
                Some(
                    WriteoffReason::Shortage
                    | WriteoffReason::Spoilage
                    | WriteoffReason::Admin
                    | WriteoffReason::Selling
                    | WriteoffReason::Production
                    | WriteoffReason::Overhead
                    | WriteoffReason::MartialDestruction
                    | WriteoffReason::DefenseTransfer,
                )
                | None,
            ) => None,
            Err(e) => Some(Err(e)),
        })
        .collect::<Result<Vec<_>>>()
}

impl Calc {
    /// Splits the rows in their order: each row with a norm takes what is left of the norm; the
    /// rest of that row, and every row without a norm, is beyond the norms.
    pub fn split(&self, rows: &[(Ref<Item>, Qty)]) -> Vec<RowSplit> {
        let mut left: Vec<Qty> = self.norms.iter().map(|c| c.applied).collect();
        rows.iter()
            .zip(&self.rows)
            .map(|((_, qty), pos)| {
                let natural = match pos.and_then(|p| left.get_mut(p)) {
                    Some(l) => {
                        let n = (*qty).min_of(*l).max_of(Qty::ZERO);
                        *l -= n;
                        n
                    }
                    None => Qty::ZERO,
                };
                RowSplit {
                    natural,
                    beyond: *qty - natural,
                }
            })
            .collect()
    }

    /// The rows of the table «Розрахунок природного убутку».
    pub fn lines(&self) -> Vec<NaturalLossLine> {
        self.norms
            .iter()
            .filter(|c| !c.issued.is_zero() || !c.shortage.is_zero())
            .map(|c| NaturalLossLine {
                norm: Some(Ref::new(c.norm.id)),
                issued: Some(c.issued),
                receipt_qty: c.figures.receipt,
                base_qty: c.figures.base,
                batch_storage_days: c.figures.storage_days,
                storage_qty_days: c.figures.storage_qty_days,
                percent: match c.norm.base {
                    LossBase::Grain316 => c.figures.percent,
                    LossBase::Petroleum686 => None,
                    LossBase::RetailTurnover | LossBase::WarehouseIssued => Some(c.norm.percent),
                },
                allowed: Some(c.allowed),
                shortage: Some(c.shortage),
                used_elsewhere: Some(c.used_elsewhere),
                applied: Some(c.applied),
            })
            .collect()
    }
}

/// The goods rows of a draft (`item`, `qty`), the rows without them skipped.
pub fn goods_rows(doc: &Document) -> Result<Vec<(Ref<Item>, Qty)>> {
    let rows = doc.table_draft(StockWriteoffTables::F.goods).strict()?;
    Ok(rows
        .into_iter()
        .filter_map(|r| Some((r.item?, r.qty?)))
        .collect())
}

/// Fills the table «Розрахунок природного убутку» of a write-off: computed for the
/// reason «Природний убуток у межах норм», cleared for another reason.
pub fn fill_table(ctx: &dyn engine::BoundedReads, doc: &mut Document) -> Result<()> {
    let table = StockWriteoffTables::F.natural_loss;
    let h = StockWriteoffHeader::F;
    // For an unknown reason or warehouse the save is rejected, so the table stays blank.
    let lines = if let (Ok(Some(WriteoffReason::NaturalLoss)), Ok(Some(wh))) =
        (doc.header.read(h.reason), doc.header.read(h.warehouse))
    {
        let rows = goods_rows(doc)?;
        calculate(ctx, doc, wh, &rows)?.map(|c| c.lines())
    } else {
        None
    };
    doc.rows_mut(table.name()).clear();
    if let Some(lines) = lines {
        doc.set_table(table, &lines);
    }
    Ok(())
}

/// Warnings for the rows whose item has no norm on the date of the count: the whole row is a
/// shortage beyond the norms (ПЗ з ПДВ and 072).
pub fn no_norm_warnings(ctx: &dyn engine::PostingReads, doc: &Document) -> Result<Vec<Notice>> {
    let h = StockWriteoffHeader::F;
    let Some(wh) = doc.header.read(h.warehouse)? else {
        return Ok(Vec::new());
    };
    let rows = goods_rows(doc)?;
    let Some(calc) = calculate(ctx, doc, wh, &rows)? else {
        return Ok(Vec::new());
    };
    let goods = StockWriteoffTables::F.goods;
    let item = super::model::WriteoffLine::F.item;
    let mut out = Vec::new();
    for (i, ((it, _), pos)) in rows.iter().zip(&calc.rows).enumerate() {
        if let Some(note) = pos
            .and_then(|p| calc.norms.get(p))
            .and_then(|c| c.figures.note.as_ref())
        {
            out.push(
                Notice::new(InventoryNotice::NaturalLossNoNorm, note.clone()).at(format!(
                    "{}[{i}].{}",
                    goods.name(),
                    item.name()
                )),
            );
            continue;
        }
        if pos.is_some() || !weighed(ctx, &it.id())? {
            continue;
        }
        out.push(
            Notice::new(
                InventoryNotice::NaturalLossNoNorm,
                format!(
                    "Для товару «{}» на складі «{}» на {} норми природного убутку немає: за Положенням № 879 розд. IV п. 4 втрата — нестача понад норму (ПЗ з ПДВ і рахунок 072)",
                    ctx.repr(&it.id().to_string())?,
                    ctx.repr(&wh.id().to_string())?,
                    calc.count.date.format("%d.%m.%Y")
                ),
            )
            .at(format!("{}[{i}].{}", goods.name(), item.name())),
        );
    }
    Ok(out)
}
