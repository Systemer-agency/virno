//! «Переміщення товарів» (`inventory.stock_transfer`): goods move from one warehouse to another at
//! cost.
//!
//! Posting emits one costing request per row with `attrs.transferTo`. The `inventory.costing`
//! calculator writes the expense of the sending warehouse, the derived receipt of the receiving
//! warehouse (same batches, same cost) and the entry Dt 281 (item, receiver) Ct 281 (item, sender),
//! using the stock account of the item's kind (201 materials, 26 products, …). Shops at sale prices
//! receive and return goods through the documents of `mod-retail`.
//!
//! The document is a structure: the header [`StockTransferHeader`] with two warehouses, named by
//! their roles «From» / «To» (one warehouse is `warehouse`, two are `warehouseFrom` /
//! `warehouseTo`), and the rows [`TransferLine`].

/// Print forms of the document.
pub mod print {
    pub mod transfer_waybill;
}

use engine::kinds::{Item, Warehouse};
use engine::prelude::*;
use engine::stock::MovesStock;
use engine::stock::register::StockRecord;
use engine::typed::{
    Account, DocDraft, DocFields, DocInvariants, DocTables, FieldSet, Kind, Ref, TableSet, TypedRow,
};

use super::common::{
    GOODS_LABEL, GoodsRow, IssueTotals, check_goods_rows, estimate_issue_amounts, stock_item,
};
use crate::model::accounts::{StockAccounts, refuse_sale_store};

engine::document_kind!(
    /// «Переміщення товарів».
    pub StockTransfer = "inventory.stock_transfer"
);
engine::typed_document!(
    StockTransfer => header = StockTransferHeader, tables = StockTransferTables, totals = IssueTotals
);

/// The message for a transfer to the same warehouse (used by the choice and the check).
const SAME_WAREHOUSE: &str = "Склад-отримувач має відрізнятися від складу-відправника";

/// The header of «Переміщення товарів».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct StockTransferHeader {
    #[field(label = "Склад-відправник")]
    pub warehouse_from: Ref<Warehouse>,
    #[field(
        label = "Склад-отримувач",
        choice(
            ChoiceParam::same_as(Self::F.warehouse_from.name())
                .negate()
                .message(SAME_WAREHOUSE)
        )
    )]
    pub warehouse_to: Ref<Warehouse>,
}

/// A goods row of a transfer.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct TransferLine {
    #[field(label = "Номенклатура", meta = stock_item)]
    pub item: Ref<Item>,
    #[field(label = "Кількість")]
    pub qty: Qty,
    #[field(
        label = "Сума за собівартістю",
        read_only,
        hint = "Оцінка за даними обліку на дату документа; остаточну собівартість розраховує проведення"
    )]
    pub amount: Option<Amount>,
}

/// The table parts of «Переміщення товарів».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct StockTransferTables {
    #[table(label = GOODS_LABEL)]
    pub goods: Vec<TransferLine>,
}

/// «Переміщення товарів».
pub struct StockTransferType;

impl DocumentType for StockTransferType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            StockTransfer::CODE,
            "Переміщення товарів",
            "Переміщення товарів",
        )
        .total_labels(&[engine::meta::total_labels::TOTAL])
        .moves(&[StockRecord::CODE])
        .number_prefix("ПМ-")
        .printable()
        .header_of::<StockTransferHeader>()
        .tables_of::<StockTransferTables>()
        // A posted transfer's cost is the cost in its entries.
        .cost_column(
            StockTransferTables::F.goods.name(),
            TransferLine::F.amount.name(),
            IssueTotals::F.total.name(),
            engine::stock::COSTING,
        )
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let from = doc.header.read(StockTransferHeader::F.warehouse_from)?;
        let goods = StockTransferTables::F.goods;
        let total = estimate_issue_amounts(ctx, doc, goods, TransferLine::F.amount, from)?;
        doc.totals.write(IssueTotals::F.total, total.estimate());
        Ok(())
    }

    /// The warnings under the goods rows that cover a negative balance of their item on the
    /// receiving warehouse (`engine::stock::negative_cover_warnings`).
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: engine::document::Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase == engine::document::Phase::Commit
            && out.shows_warnings()
            && let Some(warehouse) = doc.header.read(StockTransferHeader::F.warehouse_to)?
        {
            out.notices(engine::stock::negative_cover_row_warnings(
                ctx,
                doc,
                (
                    StockTransferTables::F.goods.name(),
                    TransferLine::F.item.name(),
                ),
                "Товари",
                warehouse.id(),
            )?);
        }
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = StockTransferHeader::read(&doc.header)?;
        let goods = StockTransferTables::read(&doc.tables)?.goods;
        let (from, to) = (h.warehouse_from, h.warehouse_to);
        let content = format!(
            "Переміщення {}: {} → {}",
            doc.number,
            ctx.repr(&from.id().to_string())?,
            ctx.repr(&to.id().to_string())?
        );
        let stock = StockAccounts::for_posting(ctx)?;
        let chart = ctx.chart()?;
        let mut set = MovementSet::new();
        for (i, row) in goods.iter().enumerate() {
            let item = row.item.id();
            let account = stock.of(ctx, &item)?;
            set.cost(
                CostingRequest::of_stock(from, row.item, row.qty, Account::clone(&account))
                    .cr_account(&account)
                    .dr_by_kind(&chart, [(Item::CODE, item), (Warehouse::CODE, to.id())])
                    .transfer_to(to.id())
                    .content(content.clone())
                    // Gives the row's line number in the cost table.
                    .line(engine::document::cost_columns::cost_line(
                        goods.len(),
                        i,
                        0,
                    )?),
            );
        }
        Ok(set)
    }
}

/// The invariants of «Переміщення товарів» (`engine::typed::DocInvariants`): two
/// different warehouses, neither of them a shop at sale prices, the goods rows.
impl DocInvariants for StockTransfer {
    type Reading = DocDraft<StockTransfer>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let f = StockTransferHeader::F;
        let goods = StockTransferTables::F.goods;
        let (from, to) = (doc.header.warehouse_from, doc.header.warehouse_to);
        if from.is_some() && from == to {
            errors.push(f.warehouse_to.error(SAME_WAREHOUSE));
        }
        let goods_rows: Vec<GoodsRow> = doc
            .tables
            .goods
            .iter()
            .map(|r| GoodsRow {
                item: r.item,
                // saturate: a blank quantity is zero here: `check_goods_rows` reports a quantity that is not positive
                qty: r.qty.unwrap_or_default(),
            })
            .collect();
        let l = TransferLine::F;
        check_goods_rows(ctx, goods, (l.item, l.qty), &goods_rows, errors)?;
        refuse_sale_store(ctx, &doc.doc.org, f.warehouse_from, from, errors)?;
        refuse_sale_store(ctx, &doc.doc.org, f.warehouse_to, to, errors)
    }
}

/// Registers the document type with its print form and invariants.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(StockTransferType)
        .print(print::transfer_waybill::TransferWaybill)
        .moves_stock()
        .typed::<StockTransfer>()
        .invariants();
}
