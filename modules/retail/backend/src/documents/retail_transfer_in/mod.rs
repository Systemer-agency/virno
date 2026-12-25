//! «Передача товарів у магазин» (`retail.transfer_in`): goods move from a wholesale warehouse (281,
//! at cost) into a store kept at sale prices (282/285).
//!
//! For each row, posting writes a costing request `Dt 282 [item, store] Ct 281 [item, from]` with
//! the quantity (no `transferTo`: the store has no `stock`), marked `retailTransferIn` with the
//! sale value. The `inventory.costing` calculator of the costing port's provider (`engine::stock`)
//! values it (FIFO / average) and shows its estimate before posting. The calculator
//! [`crate::calculators::TransferMarkup`] then writes the markup Dt 282 Ct 285 = sale − cost, so
//! that the item's 282 equals the sale value whatever the cost turns out to be (back-dated receipts
//! on the wholesale warehouse recompute it). `retail.stock` + (qty, sale).
//!
//! If the new price differs from the accounting price of the goods already in the store, they are
//! revalued (`autoRevalueOnReceipt`, by the price setting rules).

/// Print forms of the document.
pub mod print {
    pub mod retail_transfer_waybill;
}

mod store_receipt;

pub use store_receipt::StoreReceipt;

use engine::core_catalogs::{WarehouseData, WarehouseKind};
use engine::document::Phase;
use engine::kinds::{Item, Warehouse};
use engine::prelude::*;
use engine::typed::{DocDraft, DocInvariants};

use engine::typed::{DocFields, DocTables, DocTotals, FieldSet, Kind, Ref, TypedRow};
use serde::{Deserialize, Serialize};

use super::common::{
    GOODS_LABEL, check_store_item, cost_into, path, row_msg, s282, store_field_name,
    store_for_recalc, store_for_validation, store_of,
};
use super::fields::{StoreField, store_item};
use crate::model::catalogs::{RetailStore, Store};
use crate::model::policy::RetailPolicy;
use crate::queries::prices::current_price;
use crate::queries::stock::{doc_moment, stock_balances};
use crate::registers::{RetailStockRecord, stock_movement};
use crate::rules::notices::RetailNotice;
use engine::notice::Notice;

engine::document_kind!(
    /// «Передача товарів у магазин».
    pub RetailTransferIn = "retail.transfer_in"
);
engine::typed_document!(
    RetailTransferIn => header = TransferInHeader, tables = TransferInTables, totals = TransferInTotals
);

/// Code of the document type.
pub const RETAIL_TRANSFER_IN: &str = RetailTransferIn::CODE;

/// Attribute of a costing request of a transfer into a store ([`TransferAttrs`]).
pub const TRANSFER_ATTR: &str = "retailTransferIn";

/// The attributes of a costing request of a transfer into a store: read by the calculator of
/// the markup ([`crate::calculators::TransferMarkup`]) and by the costing of the core
/// (`debitQty`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TransferAttrs {
    /// Always `true`: the request's marker ([`TRANSFER_ATTR`]).
    pub retail_transfer_in: bool,
    /// The sale value of the row.
    pub sale: Amount,
    pub store: Ref<RetailStore>,
    /// НТТ: 282 without quantities.
    #[serde(default)]
    pub debit_qty: bool,
}

/// The header: the wholesale warehouse the goods come from and the store.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct TransferInHeader {
    #[field(
        label = "Склад-відправник",
        choice(
            ChoiceParam::values(
                <WarehouseData as FieldSet>::F.kind.name(),
                &[WarehouseKind::Wholesale.code()]
            )
            .soft()
            .message("Склад «{value}» — роздрібний: товари передають у магазин з оптового складу")
        )
    )]
    pub warehouse_from: Ref<Warehouse>,
    #[field(flatten)]
    pub store: StoreField,
}

/// The table parts: the goods.
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct TransferInTables {
    #[table(label = GOODS_LABEL)]
    pub goods: Vec<TransferInLine>,
}

/// A row: the item, its quantity and its new retail price; the estimate of the cost.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct TransferInLine {
    #[field(label = "Номенклатура", meta = store_item)]
    pub item: Ref<Item>,
    #[field(label = "Кількість")]
    pub qty: Qty,
    #[field(
        label = "Роздрібна ціна",
        hint = "З ПДВ; типово — ціна магазину або ціна з картки номенклатури"
    )]
    pub price: Price,
    #[field(label = "Сума в цінах продажу", read_only, default)]
    pub sale: Amount,
    #[field(
        label = "Собівартість",
        read_only,
        hint = "У проведеному документі — собівартість за проводками (ФІФО або середня), у чернетці — орієнтовна",
        default
    )]
    pub cost_estimate: Amount,
    #[field(
        label = "Торгова націнка",
        read_only,
        hint = "Сума в цінах продажу мінус собівартість",
        default
    )]
    pub markup_estimate: Amount,
}

/// The totals: sums of the lines (`engine.document_lines_equal_totals`).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct TransferInTotals {
    #[field(no_meta)]
    pub sale: Amount,
    #[field(no_meta)]
    pub cost_estimate: Amount,
    #[field(no_meta)]
    pub markup_estimate: Amount,
    #[field(no_meta)]
    pub total: Amount,
}

pub struct RetailTransferInType;

/// The estimated cost of the rows issued from the wholesale warehouse `from` (zero for a row
/// without an item or a warehouse), by the costing port of the core.
fn estimate(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    from: Option<Ref<Warehouse>>,
) -> Result<Vec<engine::stock::Estimated<Amount>>> {
    Ok(engine::stock::estimate_issues(
        ctx,
        doc,
        TransferInTables::F.goods.name(),
        from.map(|w| w.id()),
    )?
    .into_iter()
    // saturate: a row the estimate cannot cost (no item or quantity yet) shows zero cost, as the form shows it
    .map(Option::unwrap_or_default)
    .collect())
}

impl DocumentType for RetailTransferInType {
    fn meta(&self) -> DocumentTypeMeta {
        let (t, goods, l) = (
            TransferInTotals::F,
            TransferInTables::F.goods.name(),
            TransferInLine::F,
        );
        DocumentTypeMeta::of(
            RETAIL_TRANSFER_IN,
            "Передача товарів у магазин",
            "Передачі товарів у магазин",
        )
        .total_labels(&[
            ("sale", "У цінах продажу"),
            ("costEstimate", "Собівартість"),
            ("markupEstimate", "Націнка"),
            engine::meta::total_labels::TOTAL,
        ])
        .moves(&[engine::stock::STOCK, RetailStockRecord::CODE])
        .number_prefix("ПМР-")
        // The totals are sums of the lines (`engine.document_lines_equal_totals`).
        .lines_total(t.sale.name(), goods, l.sale.name())
        .lines_total(t.cost_estimate.name(), goods, l.cost_estimate.name())
        .lines_total(t.markup_estimate.name(), goods, l.markup_estimate.name())
        .lines_total(t.total.name(), goods, l.sale.name())
        .header_of::<TransferInHeader>()
        .tables_of::<TransferInTables>()
        // The cost of a posted transfer is that of its entries, and the markup is the sale value
        // less it (as the calculator `retail.transfer_markup` books it).
        .cost_column(
            goods,
            l.cost_estimate.name(),
            t.cost_estimate.name(),
            engine::stock::COSTING,
        )
        .cost_rest(
            l.markup_estimate.name(),
            l.sale.name(),
            t.markup_estimate.name(),
        )
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let h = TransferInHeader::read_draft(&doc.header).value;
        let store = store_for_recalc(ctx, doc, h.store.store)?;
        let goods = TransferInTables::F.goods.name();
        let f = TransferInLine::F;
        if let Some(store) = &store {
            let balances = stock_balances(
                ctx,
                &doc.org,
                store.warehouse,
                MomentBound::Before(doc_moment(doc)),
            )?;
            let (org, date, wh) = (doc.org, doc.date, store.warehouse);
            for row in doc.rows_mut(goods) {
                // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
                // check on save reports a malformed field
                let l = TransferInLine::read_draft(row).value;
                // saturate: a blank price of a draft is zero; the fill gives it the store's current
                // price
                if l.price.unwrap_or_default().is_zero()
                    && let Some(item) = l.item
                {
                    // saturate: an item with no stock in the store has a zero balance; the current
                    // price comes from the card
                    let balance = balances.get(&Some(item)).copied().unwrap_or_default();
                    let price = current_price(ctx, &org, wh, item, balance, date)?;
                    if price.is_positive() {
                        row.write(f.price, price);
                    }
                }
            }
        }
        let costs = estimate(ctx, doc, h.warehouse_from)?;
        let (mut sale_total, mut cost_total) = (Amount::ZERO, Amount::ZERO);
        for (row, cost) in doc.rows_mut(goods).iter_mut().zip(costs) {
            let cost = cost.estimate();
            // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
            // check on save reports a malformed field
            let l = TransferInLine::read_draft(row).value;
            // saturate: a blank price or quantity of a draft counts as zero in the recalculation,
            // as the form shows it
            let sale = l.price.unwrap_or_default() * l.qty.unwrap_or_default();
            row.write(f.sale, sale);
            row.write(f.cost_estimate, cost);
            row.write(f.markup_estimate, sale - cost);
            sale_total += sale;
            cost_total += cost;
        }
        let t = TransferInTotals::F;
        doc.totals.write(t.sale, sale_total);
        doc.totals.write(t.cost_estimate, cost_total);
        doc.totals.write(t.markup_estimate, sale_total - cost_total);
        doc.totals.write(t.total, sale_total);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = TransferInHeader::read(&doc.header)?;
        let store = store_of(ctx, doc, h.store.store)?;
        store.require_sale_prices(store_field_name())?;
        let from = h.warehouse_from;
        let policy = RetailPolicy::for_org(ctx, &doc.org, doc.date)?;
        let content = format!(
            "Передача в магазин {}: {} → {}",
            doc.number,
            ctx.repr(&from.to_string())?,
            store.name
        );
        let mut receipt = StoreReceipt::new(ctx, doc, store, policy)?;
        let store = receipt.store.clone();
        let mut set = MovementSet::new();
        // The account the item is kept on in the warehouse: 281 goods, 26 own products.
        let stock = engine::stock::StockAccounts::for_posting(ctx)?;
        let rows = doc.table(TransferInTables::F.goods)?;
        let n = rows.len();
        for (i, row) in rows.into_iter().enumerate() {
            let (item, qty, price) = (row.item, row.qty, row.price);
            let sale = price * qty;
            // Revaluation of the goods already in the store at the new price (once per item).
            receipt.revalue_on_receipt(ctx, &mut set, doc, item, price)?;
            let attrs = TransferAttrs {
                retail_transfer_in: true,
                sale,
                store: store.id,
                debit_qty: store.item_accounting,
            };
            set.cost(
                cost_into(
                    &stock.of(ctx, &item.id())?.into_account(),
                    s282(&store, Some(item)),
                    from,
                    item,
                    qty,
                )
                .attrs(serde_json::to_value(&attrs)?)
                .content(content.clone())
                // Points to the row's line in the cost table.
                .line(engine::document::cost_columns::cost_line(n, i, 0)?),
            );
            let stock_qty = if store.item_accounting {
                qty
            } else {
                Qty::ZERO
            };
            let stock_item = store.item_accounting.then_some(item);
            set.movement(stock_movement(
                store.warehouse,
                stock_item,
                1,
                stock_qty,
                sale,
            ));
            receipt.record_price(&mut set, doc, item, price);
        }
        Ok(set)
    }

    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        out.notices(edit_warnings(ctx, doc)?);
        Ok(())
    }
}

/// The warnings of the document ([`Phase::Edit`]).
fn edit_warnings(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<Notice>> {
    let mut out = Vec::new();
    let goods = TransferInTables::F.goods;
    let f = TransferInLine::F;
    // saturate(input): `edit_warnings` reads the input of a form, a card or a draft before it is
    // saved; the generic check on save reports a malformed field
    for (i, row) in doc.table_draft(goods).value.iter().enumerate() {
        // saturate: a blank field of a draft counts as zero in the totals, as the form shows it
        let sale = row.sale.unwrap_or_default();
        // saturate: a blank estimate of a draft counts as zero in the totals, as the form shows it
        let cost = row.cost_estimate.unwrap_or_default();
        if cost > sale && sale.is_positive() {
            out.push(Notice::on(RetailNotice::TransferPriceBelowCost, FieldError::new(
                path(goods, i, f.price),
                row_msg(
                    GOODS_LABEL,
                    i,
                    &format!(
                        "роздрібна ціна нижча за собівартість ({}): різницю буде списано на 946 \
                         (НП(С)БО 9 п. 25)",
                        kernel::format_amount_ua(cost)
                    ),
                ),
            )));
        }
    }
    let _ = ctx;
    Ok(out)
}

/// The invariants of «Передача товарів у магазин» (`engine::typed::DocInvariants`): the
/// store at sale prices, a sender that is not a store, the rows with one price per item.
impl DocInvariants for RetailTransferIn {
    type Reading = DocDraft<RetailTransferIn>;

    fn check_reads(
        draft: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        draft.strict_problems()?;
        let doc = &draft.doc;
        let h = &draft.header;
        let store = store_for_validation(ctx, doc, h.store.store, errors)?;
        if let Some(s) = &store
            && let Err(Error::Validation { messages }) = s.require_sale_prices(store_field_name())
        {
            errors.extend(messages);
        }
        let from_field = TransferInHeader::F.warehouse_from.name();
        if let Some(from) = h.warehouse_from {
            if store.as_ref().is_some_and(|s| s.warehouse == from) {
                errors.push(FieldError::new(
                    from_field,
                    "Склад-відправник має відрізнятися від складу магазину",
                ));
            } else if let Some(other) = Store::by_warehouse(ctx, from)?
                && other.at_sale_prices
            {
                errors.push(FieldError::new(
                    from_field,
                    format!(
                        "Склад «{}» — склад магазину «{}» у цінах продажу: передачу між магазинами \
                         оформлюють документом «Повернення товарів з магазину» (в інший магазин)",
                        ctx.repr(&from.to_string())?,
                        other.name
                    ),
                ));
            }
        }
        let goods = TransferInTables::F.goods;
        let rows = &draft.tables.goods;
        if rows.is_empty() {
            errors.push(FieldError::new(
                goods.name(),
                "Додайте хоча б один рядок товарів",
            ));
        }
        let f = TransferInLine::F;
        let mut prices: Vec<(Ref<Item>, Price, usize)> = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            let msg = |m: &str| row_msg(GOODS_LABEL, i, m);
            // saturate: a blank price is zero here and rejected just below as not positive
            let price = row.price.unwrap_or_default();
            if let Some(item) = row.item {
                check_store_item(ctx, item, path(goods, i, f.item), msg, errors)?;
                if let Some((_, p, first)) = prices.iter().find(|(id, _, _)| *id == item) {
                    if *p != price {
                        errors.push(FieldError::new(
                            path(goods, i, f.price),
                            msg(&format!(
                                "ціна відрізняється від ціни того самого товару в рядку {}: \
                                 у магазині товар має одну роздрібну ціну",
                                first + 1
                            )),
                        ));
                    }
                } else {
                    prices.push((item, price, i));
                }
            }
            // saturate: a blank quantity is zero here and rejected right here as not positive
            if !row.qty.unwrap_or_default().is_positive() {
                errors.push(FieldError::new(
                    path(goods, i, f.qty),
                    msg("кількість має бути більшою за нуль"),
                ));
            }
            if !price.is_positive() {
                errors.push(FieldError::new(
                    path(goods, i, f.price),
                    msg("роздрібна ціна має бути більшою за нуль"),
                ));
            }
        }
        Ok(())
    }
}

/// Registers the document type.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    use engine::stock::MovesStock;
    m.document(RetailTransferInType)
        .place(crate::model::MODULE, 10)
        .moves_stock()
        .typed::<RetailTransferIn>()
        .invariants();
}

/// Registers the print forms of the document.
pub(super) fn register_print_forms(m: &mut ModuleBuilder<'_>) {
    m.print_form(print::retail_transfer_waybill::TransferWaybill);
}
