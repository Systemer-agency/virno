//! «Уцінка запасів до чистої вартості реалізації» (`inventory.writedown`).
//!
//! **Basis.** П(С)БО 9 «Запаси», п. 24–28: on the balance sheet date inventories are carried at the
//! lower of their cost and net realisable value (ЧВР). A write-down is an expense of the period: Dt
//! 946 «Втрати від знецінення запасів» Ct the stock account (Інструкція 291, рахунки 28, 946). When
//! the NRV of inventories written down earlier rises, their value is restored within the earlier
//! write-down: Dt the stock account Ct 719 (п. 28: «інший операційний дохід»; the income item of
//! the document chooses the account, 719 by default). The subaccount is the one МР № 2 п. 5.8
//! абз. 2 names: «за кредитом субрахунку 719 “Інші доходи від операційної діяльності”». It is not
//! 716: by Інструкція 291 that one collects «суми відшкодування підприємству вартості раніше
//! списаних оборотних активів», a recovery from someone (a culpable person), whereas a restoration
//! of the NRV is a revaluation nobody pays.
//!
//! **Document.** A warehouse and rows `item`, `qty`, `nrvPrice` (NRV per unit, set by the
//! commission). Posting emits one costing request per row with `attrs.revalue`: the
//! `inventory.costing` calculator of this module revalues the carrying amount of `qty` units in
//! FIFO order (under the average method, out of the whole stock) at the document's moment and
//! writes amount-only `stock` movements and the entries. So the amounts always follow the final
//! cost: a back-dated receipt, a production cost adjustment (closing steps 32–39) or a policy
//! change recalculates them, and the next issue takes the written-down value (100 kg × 200,00, NRV
//! 150,00 → Dt 946 Ct 281 5 000,00; the sale of the 100 kg: Dt 902 Ct 281 15 000,00).
//!
//! The book amount and the estimated write-down / restoration of the rows are shown before posting.
//! The command «Заповнити за залишками» (`inventory.writedown.fill`) adds every item in stock with
//! its book unit cost as the NRV, so the commission changes only the impaired ones.

/// Print forms of the document.
pub mod print {
    pub mod writedown_act;
}

mod estimate;
mod fill;
mod meta;

pub use estimate::{RowEstimate, row_effects};
pub use fill::fill_writedown;
pub use meta::{
    InventoryWritedown, WritedownHeader, WritedownLine, WritedownTables, WritedownTotals,
};

use std::collections::HashMap;

use engine::acc;
use engine::core_catalogs::{IncomeItemData, Item};
use engine::prelude::*;
use engine::stock::MovesStock;
use engine::typed::{DocDraft, DocInvariants, FieldSet, Ref, TableSet, TypedRow};

use super::common::{GoodsRow, check_goods_rows, clear, stock_moment};
use crate::domain::costing::RevalueAttrs;
use crate::model::accounts::{StockAccounts, refuse_sale_store};
use crate::queries::book_balances::book_balances;

/// RPC method of the form command «Заповнити за залишками».
pub const FILL_WRITEDOWN: &str = "inventory.writedown.fill";
/// Account of write-downs to NRV: 946 «Втрати від знецінення запасів».
pub const WRITEDOWN_ACCOUNT: &str = acc::INVENTORY_IMPAIRMENT.code();
/// Default account of restorations: 719 (МР № 2 п. 5.8 абз. 2).
pub const RESTORATION_ACCOUNT: &str = acc::OTHER_OPERATING_INCOME_ITEMS.code();

/// «Уцінка запасів до чистої вартості реалізації».
pub struct InventoryWritedownType;

impl DocumentType for InventoryWritedownType {
    fn meta(&self) -> DocumentTypeMeta {
        meta::meta()
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let est = row_effects(ctx, doc)?;
        let l = WritedownLine::F;
        let (mut down, mut up) = (Amount::ZERO, Amount::ZERO);
        let rows = doc
            .tables
            .entry(WritedownTables::F.goods.name().to_string())
            .or_default();
        for (row, e) in rows.iter_mut().zip(est) {
            // saturate: a blank quantity of a draft recalculates as zero
            let qty = row.read(l.qty)?.unwrap_or_default();
            match row.read(l.nrv_price)? {
                Some(p) => row.write(l.nrv_amount, p * qty),
                None => clear(row, l.nrv_amount),
            }
            match e {
                Some(e) => {
                    row.write(l.book_qty, e.book_qty);
                    row.write(l.book_amount, e.book_amount);
                    if e.book_qty.is_positive()
                        && let Some(p) = e.book_amount.unit_price(e.book_qty)
                    {
                        row.write(l.book_price, p);
                    } else {
                        clear(row, l.book_price);
                    }
                    row.write(l.writedown, e.writedown);
                    row.write(l.restoration, e.restoration);
                    down += e.writedown;
                    up += e.restoration;
                }
                None => {
                    clear(row, l.book_qty);
                    clear(row, l.book_amount);
                    clear(row, l.book_price);
                    clear(row, l.writedown);
                    clear(row, l.restoration);
                }
            }
        }
        let t = WritedownTotals::F;
        doc.totals.write(t.writedown, down);
        doc.totals.write(t.restoration, up);
        doc.totals.write(t.total, down);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = WritedownHeader::read(&doc.header)?;
        let goods = WritedownTables::read(&doc.tables)?.goods;
        let chart = ctx.chart()?;
        let gain_account = ctx
            .catalog_item_opt(&h.income_item.id())?
            .map(|i| income_account(&i))
            .transpose()?
            .flatten()
            .filter(|a| a.starts_with(INCOME_CLASS) && chart.is_leaf(a))
            .unwrap_or_else(|| RESTORATION_ACCOUNT.to_string());
        let stock = StockAccounts::for_posting(ctx)?;
        let mut set = MovementSet::new();
        for (i, row) in goods.iter().enumerate() {
            let item = row.item.id();
            // saturate: a row index fits i64 (a document has far fewer rows)
            let line_no = i64::try_from(i + 1).unwrap_or(i64::MAX);
            let revalue = RevalueAttrs {
                nrv: Some(row.nrv_price),
                batch: None,
                gain_account: Some(gain_account.clone()),
                gain_sub: Some(h.income_item.id().to_string()),
                gain_content: Some(format!(
                    "Відновлення вартості запасів у межах попередньої уцінки, {}",
                    doc.number
                )),
            };
            set.cost(
                CostingRequest::of_stock(
                    h.warehouse,
                    row.item,
                    row.qty,
                    acc::INVENTORY_IMPAIRMENT.account(),
                )
                .dr_subs([h.expense_item.id()])
                .cr_account(&stock.of(ctx, &item)?)
                .attrs(revalue.attrs())
                .content(format!(
                    "Уцінка запасів до чистої вартості реалізації, {}",
                    doc.number
                ))
                .line(line_no),
            );
        }
        Ok(set)
    }
}

/// The invariants of «Уцінка запасів до чистої вартості реалізації» (`engine::typed::DocInvariants`):
/// the goods rows, the NRV, one row per item within the book stock, the expense and
/// income items.
impl DocInvariants for InventoryWritedown {
    type Reading = DocDraft<InventoryWritedown>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        // The materially responsible person of the warehouse signs the act separately, not as a
        // commission member (Положення № 879 розд. II п. 2.4).
        engine::people::check_commission(
            WritedownTables::F.commission,
            &doc.tables.commission,
            engine::people::warehouse_mvo(ctx, doc.header.warehouse)?,
            errors,
        );
        let f = WritedownHeader::F;
        let h = &doc.header;
        let goods = WritedownTables::F.goods;
        let rows = &doc.tables.goods;
        let l = WritedownLine::F;
        let goods_rows: Vec<GoodsRow> = rows
            .iter()
            .map(|r| GoodsRow {
                item: r.item,
                // saturate: a blank quantity is zero here: `check_goods_rows` reports a quantity that is not positive
                qty: r.qty.unwrap_or_default(),
            })
            .collect();
        check_goods_rows(ctx, goods, (l.item, l.qty), &goods_rows, errors)?;
        refuse_sale_store(ctx, &doc.doc.org, f.warehouse, h.warehouse, errors)?;
        let books = match h.warehouse {
            Some(w) => book_balances(ctx, &doc.doc.org, w, stock_moment(&doc.doc))?,
            None => HashMap::new(),
        };
        let mut seen: HashMap<Ref<Item>, usize> = HashMap::new();
        for (i, row) in rows.iter().enumerate() {
            if row.nrv_price.is_some_and(|p| p.is_negative()) {
                errors.push(goods.row_error(
                    i,
                    l.nrv_price,
                    "чиста вартість реалізації не може бути від'ємною",
                ));
            }
            let Some(item) = row.item else {
                continue;
            };
            if let Some(first) = seen.insert(item, i) {
                errors.push(goods.row_error(
                    i,
                    l.item,
                    format!(
                        "номенклатура «{}» уже є в рядку {}",
                        ctx.repr(&item.id().to_string())?,
                        first + 1
                    ),
                ));
                continue;
            }
            // saturate: a blank quantity is reported by `check_goods_rows` above; zero exceeds no stock
            let qty = row.qty.unwrap_or_default();
            // The book stock before the document (a saved document does not change it, because it
            // moves no quantity).
            // saturate: an item with no book stock before the document has zero, so any quantity
            // exceeds it (reported right below)
            let (book, _) = books.get(&item).copied().unwrap_or_default();
            if qty.is_positive() && qty > book {
                errors.push(goods.row_error(
                    i,
                    l.qty,
                    format!(
                        "на складі за обліком {book} од. «{}», оцінити більше неможливо",
                        ctx.repr(&item.id().to_string())?
                    ),
                ));
            }
        }
        for (field, id, label) in [
            (
                f.expense_item.name(),
                h.expense_item.map(|r| r.id()),
                "статей витрат",
            ),
            (
                f.income_item.name(),
                h.income_item.map(|r| r.id()),
                "статей доходів",
            ),
        ] {
            if let Some(id) = id
                && let Some(it) = ctx.catalog_item_opt(&id)?
                && it.is_group
            {
                errors.push(FieldError::new(
                    field,
                    format!("«{}» — група {label}, оберіть статтю", it.name),
                ));
            }
        }
        if let Some(id) = h.income_item
            && let Some(it) = ctx.catalog_item_opt(&id.id())?
            && let Some(acc) = income_account(&it)?
            && !acc.starts_with(INCOME_CLASS)
        {
            errors.push(FieldError::new(
                f.income_item.name(),
                format!(
                    "Відновлення вартості запасів — інший операційний дохід (рахунок 71), а стаття «{}» має рахунок {acc}",
                    it.name
                ),
            ));
        }
        Ok(())
    }
}

/// The class of other operating income (71, П(С)БО 9 п. 28: «інший операційний дохід»).
const INCOME_CLASS: &str = "71";

/// The account on the card of an income item. If it is blank, there is none, and the restoration
/// falls back to 719 (МР № 2 п. 5.8); a damaged value is an error of the field.
fn income_account(item: &CatalogItem) -> Result<Option<String>> {
    Ok(item
        .data
        .read(IncomeItemData::F.account)?
        .map(|a| a.code().to_string()))
}

/// Registers the document type with its print form.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(InventoryWritedownType)
        .place(crate::model::SECTION, 50)
        .print(print::writedown_act::WritedownAct)
        .moves_stock()
        .typed::<InventoryWritedown>()
        .invariants();
}
