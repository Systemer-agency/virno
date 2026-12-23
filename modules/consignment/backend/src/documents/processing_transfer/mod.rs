//! «Передача в переробку» (`consignment.processing_transfer`): our materials leave the warehouse
//! for a processor who makes products of them and returns them to us (давальницька сировина,
//! пп. 14.1.41 ПКУ; ЦКУ ст. 840; МР № 2 дод. 3 п. 26).
//!
//! * Дт 206 [номенклатура; переробник; договір] Кт 20х [номенклатура; склад] at cost: the layers
//!   move to the processor (`Valuation::Transfer`); only within account 20 (Інструкція № 291,
//!   субрах. 206).
//! * No VAT: ownership does not pass (пп. 14.1.41, 14.1.191 абз. 1 ПКУ), so there is no first event
//!   and no tax invoice «на підставі».

/// Print forms of the document.
pub mod print {
    pub mod processing_transfer_act;
}

use engine::kinds::{Contract, Counterparty, Warehouse};
use engine::prelude::*;
use engine::stock::MovesStock;
use engine::stock::register::StockRecord;
use engine::stock::{StockAccounts, StockPlace, Valuation, ValueExt};
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTables, FieldId, FieldSet, Kind, NoFields, Ref, TableId,
    TableSet, TypedRow,
};

use super::codes::ProcessingTransfer;
use super::common::{DealDraft, G, GoodsItem, check_agent, check_goods, line_no, load_agent};
use crate::model::AgentKind;
use crate::registers::AgentStockRecord;

engine::typed_document!(
    ProcessingTransfer => header = ProcessingTransferHeader, tables = ProcessingTransferTables, totals = NoFields
);

/// The header of «Передача в переробку».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ProcessingTransferHeader {
    /// The processor, the deal party; filled from the contract while blank.
    #[field(
        label = "Переробник",
        ctor = engine::core_catalogs::counterparty_ref(Self::F.contract.name()),
        party(role = crate::model::roles::PROCESSOR, settles)
    )]
    pub counterparty: Ref<Counterparty>,
    #[field(
        label = "Договір",
        ctor = crate::documents::common::contract_of(Self::F.counterparty.name(), &[AgentKind::Processing])
    )]
    pub contract: Ref<Contract>,
    #[field(label = "Склад", hint = "Звідки передається сировина")]
    pub warehouse: Ref<Warehouse>,
}

/// The tables of «Передача в переробку».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct ProcessingTransferTables {
    #[table(label = "Сировина")]
    pub goods: Vec<GoodsItem>,
}

/// «Передача в переробку».
pub struct ProcessingTransferType;

impl DocumentType for ProcessingTransferType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            ProcessingTransfer::CODE,
            "Передача в переробку",
            "Передачі в переробку",
        )
        .moves(&[StockRecord::CODE, AgentStockRecord::CODE])
        .number_prefix("ППР-")
        .printable()
        .header_of::<ProcessingTransferHeader>()
        .tables_of::<ProcessingTransferTables>()
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = ProcessingTransferHeader::read(&doc.header)?;
        let goods = ProcessingTransferTables::read(&doc.tables)?.goods;
        let agent = load_agent(ctx, h.counterparty, h.contract, doc.date)?;
        let stock = StockAccounts::for_posting(ctx)?;
        let chart = ctx.chart()?;
        let content = format!(
            "Передача давальницької сировини в переробку, {}",
            doc.number
        );
        let mut set = MovementSet::new();
        for (i, row) in goods.iter().enumerate() {
            let account = stock.of(ctx, &row.item.id())?;
            set.value(
                &chart,
                Valuation::Transfer {
                    from: StockPlace::stock(h.warehouse.id(), &account),
                    to: agent.place(),
                    item: row.item.id(),
                    qty: row.qty,
                    content: content.clone(),
                    line: line_no(i),
                },
            );
        }
        Ok(set)
    }
}

/// A transfer to processing read as a draft: the base document of the ones entered «на підставі»
/// it.
pub(crate) type TransferDraft = DocDraft<ProcessingTransfer>;

/// «На підставі» a transfer to processing: the processor, the contract and (`warehouse`) the
/// warehouse of the transfer into the fields of the new document.
pub(crate) fn copy_deal(
    src: &TransferDraft,
    doc: &mut Document,
    counterparty: FieldId<Ref<Counterparty>, impl Sized>,
    contract: FieldId<Ref<Contract>, impl Sized>,
    warehouse: FieldId<Ref<Warehouse>, impl Sized>,
) {
    let h = &src.header;
    if let Some(v) = h.counterparty {
        doc.header.write(counterparty, v);
    }
    if let Some(v) = h.contract {
        doc.header.write(contract, v);
    }
    if let Some(v) = h.warehouse {
        doc.header.write(warehouse, v);
    }
}

/// «На підставі» a transfer to processing: copies its materials (the item and the quantity) into
/// the rows of the table `table` of the new document, writing `extra` to each.
pub(crate) fn copy_materials<R>(
    src: &TransferDraft,
    doc: &mut Document,
    table: TableId<R, impl Sized>,
    extra: impl Fn(&mut Row),
) {
    let rows: Vec<Row> = src
        .tables
        .goods
        .iter()
        .map(|r| {
            let mut row = Row::new();
            row.write_opt(G.item, r.item);
            row.write_opt(G.qty, r.qty);
            extra(&mut row);
            row
        })
        .collect();
    *doc.rows_mut(table.name()) = rows;
}

/// Invariants of a transfer to processing on its structure (`engine::typed::DocInvariants`): the
/// processing contract and the production stock that a processor takes. The document is read as a
/// draft, so these errors come together with the generic ones.
impl DocInvariants for ProcessingTransfer {
    type Reading = DocDraft<ProcessingTransfer>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let f = ProcessingTransferHeader::F;
        let deal = DealDraft {
            contract: doc.header.contract,
            counterparty: doc.header.counterparty,
        };
        let kinds = [AgentKind::Processing];
        check_agent(ctx, doc.doc.date, deal, f.contract, &kinds, errors)?;
        check_goods(
            ctx,
            (&doc.doc.org, doc.doc.date),
            ProcessingTransferTables::F.goods,
            &doc.tables.goods,
            Some(AgentKind::Processing),
            errors,
        )?;
        Ok(())
    }
}

/// Registers the document type with its print form.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(ProcessingTransferType)
        .print(print::processing_transfer_act::ProcessingTransferAct)
        .typed::<ProcessingTransfer>()
        .invariants()
        // The stock of the core leaves for the agent (or returns from it), so this is a legal
        // operation of the stock mirror.
        .moves_stock();
}
