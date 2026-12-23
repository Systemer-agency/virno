//! «Передача на комісію» (`consignment.transfer`): goods leave our warehouse for a commission agent
//! who sells them in its own name on our behalf (ЦКУ ст. 1011); they stay our goods (Інструкція
//! № 291, субрах. 283).
//!
//! * Дт 283 [номенклатура; комісіонер; договір] Кт 281 [номенклатура; склад] at cost: the warehouse
//!   layers move to the agent with their batches and their arrival at the enterprise
//!   (`Valuation::Transfer`, НП(С)БО 9 п. 16, 20).
//! * The price is the contract price at which the agent sells (ЦКУ ст. 1012 ч. 3); no income is
//!   recognized (НП(С)БО 15 п. 8).
//! * VAT: a transfer under a contract with a commission fee is a supply (пп. «е» пп. 14.1.191 ПКУ):
//!   the seller's first event is on the date of the transfer (`Cap::VatFirstEvent`, `vat_events`
//!   OUT SHIPMENT, п. 187.1 «б», 188.1, 189.4 ПКУ). The document books the liability ahead of the
//!   revenue, Дт 643 [комісіонер; договір] Кт 641 (ПДВ) (`engine::vat::liability`), and the agent's
//!   report closes it (Дт 70х Кт 643); the tax invoice books nothing.
//! * The base is not lower than the purchase price (п. 188.1 абз. 2 ПКУ): a line transferred below
//!   the cost written off gets the liabilities on the difference, Дт 949 Кт 641 (ПДВ) and the event
//!   `MIN_BASE` of the type 15 tax invoice. The core calculator
//!   `engine::vat::min_base::MinBaseSupply` does this (`consignment.min_base`, with the same rules
//!   as a sale of trade).

/// Print forms of the document.
pub mod print {
    pub mod consignment_waybill;
}

use engine::accounting::registers::vat_events::{VatDirection, VatEventRecord};
use engine::kinds::{Contract, Counterparty, Item, Warehouse};
use engine::prelude::*;
use engine::settlements::Side;
use engine::stock::MovesStock;
use engine::stock::register::StockRecord;
use engine::stock::{StockAccounts, StockPlace, Valuation, ValueExt};
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTables, DocTotals, FieldId, FieldSet, Kind, Ref,
    TableId, TableSet, TypedRow,
};
use engine::vat::min_base;

use super::codes::ConsignmentTransfer;
use super::common::{
    A, DealDraft, G, GoodsItem, PricedAmounts, SHIPMENT, VatEvents, check_agent, check_goods,
    load_agent, priced_lines, prices, prices_of_doc, recalc_priced,
};
use crate::model::AgentKind;
use crate::registers::AgentStockRecord;

engine::typed_document!(
    ConsignmentTransfer => header = ConsignmentTransferHeader, tables = ConsignmentTransferTables, totals = ConsignmentTransferTotals
);

/// The header of «Передача на комісію».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ConsignmentTransferHeader {
    /// The commission agent, filled from the contract while blank: the deal party.
    #[field(
        label = "Комісіонер",
        ctor = engine::core_catalogs::counterparty_ref(Self::F.contract.name()),
        party(role = crate::model::roles::COMMISSION_AGENT, settles)
    )]
    pub counterparty: Ref<Counterparty>,
    /// A commission contract of the organization with the agent.
    #[field(
        label = "Договір",
        ctor = crate::documents::common::contract_of(Self::F.counterparty.name(), &[AgentKind::Commission])
    )]
    pub contract: Ref<Contract>,
    #[field(label = "Склад", hint = "Звідки передаються товари комісіонеру")]
    pub warehouse: Ref<Warehouse>,
}

/// A goods row of a transfer, at the price of the contract.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct TransferLine {
    #[field(flatten)]
    pub goods: GoodsItem,
    #[field(
        label = "Ціна за договором комісії",
        hint = "Ціна, за якою комісіонер продає товар (ЦКУ ст. 1012 ч. 3); з ПДВ чи без — за полем договору «Ціни»",
        derived(crate::documents::derived::ITEM_PRICE, &["item"])
    )]
    pub price: Option<Price>,
    #[field(flatten)]
    pub amounts: PricedAmounts,
}
super::common::priced_row!(TransferLine);
super::common::goods_line_draft!(TransferLineDraft);

/// The tables of «Передача на комісію».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct ConsignmentTransferTables {
    #[table(label = "Товари")]
    pub goods: Vec<TransferLine>,
}

/// The totals of «Передача на комісію».
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct ConsignmentTransferTotals {
    #[field(label = "Сума за цінами договору", default)]
    pub total: Amount,
    #[field(label = "ПДВ", default)]
    pub vat: Amount,
}

/// «Передача на комісію».
pub struct ConsignmentTransferType;

impl DocumentType for ConsignmentTransferType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            ConsignmentTransfer::CODE,
            "Передача на комісію",
            "Передачі на комісію",
        )
        .moves(&[
            StockRecord::CODE,
            AgentStockRecord::CODE,
            VatEventRecord::CODE,
        ])
        .capability(Cap::VatFirstEvent(Side::Customer))
        // The organization sells the goods: the rate of the lines
        // (`engine::vat::apply_line_rates`).
        .number_prefix("ПК-")
        .printable()
        .header_of::<ConsignmentTransferHeader>()
        .tables_of::<ConsignmentTransferTables>()
        .totals_of::<ConsignmentTransferTotals>()
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let goods = ConsignmentTransferTables::F.goods;
        // The price of the contract is a derived field: the price of the item
        // (`documents::derived`).
        let prices = prices_of_doc(ctx, doc, ConsignmentTransferHeader::F.contract)?;
        let (total, vat) = recalc_priced(ctx, doc, prices, goods, TransferLine::F.price)?;
        let t = ConsignmentTransferTotals::F;
        doc.totals.write(t.total, total);
        doc.totals.write(t.vat, vat);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = ConsignmentTransferHeader::read(&doc.header)?;
        let goods = ConsignmentTransferTables::read(&doc.tables)?.goods;
        let agent = load_agent(ctx, h.counterparty, h.contract, doc.date)?;
        let stock = StockAccounts::for_posting(ctx)?;
        let chart = ctx.chart()?;
        let content = format!("Передача на комісію, {}", doc.number);
        let mut set = MovementSet::new();
        let mut events = VatEvents::default();
        let payer = ctx.is_vat_payer(&doc.org, doc.date)?;
        let mut vat_total = Amount::ZERO;
        let mut events_gross = Amount::ZERO;
        let prices = prices(ctx, &doc.org, doc.date, Some(h.contract))?;
        let vat_rates = engine::vat::VatRates::on(ctx, doc.date)?;
        for l in priced_lines(ctx, &vat_rates, prices, &goods)? {
            let account = stock.of(ctx, &l.item.id())?;
            set.value(
                &chart,
                Valuation::Transfer {
                    from: StockPlace::stock(h.warehouse.id(), &account),
                    to: agent.place(),
                    item: l.item.id(),
                    qty: l.qty,
                    content: content.clone(),
                    line: l.line_no(),
                },
            );
            // The base of the supply is not lower than the purchase price (п. 188.1 ПКУ), so the
            // line's request carries its base for the core service (`consignment.min_base`).
            if payer && let Some(req) = set.costing.pop() {
                // A line without a rate of the law has no base to compare (the marker would carry
                // none).
                set.cost(match l.rate {
                    Some(rate) => min_base::mark(req, l.net(), rate, ""),
                    None => req,
                });
            }
            events.add(l.rate, l.gross, l.vat);
            vat_total += l.vat;
            events_gross += l.gross;
        }
        // The first event of the supply (пп. «е» пп. 14.1.191, п. 187.1 «б», 189.4 ПКУ).
        if payer {
            // Books the liability of the first event ahead of the revenue, Дт 643 Кт 641, which the
            // agent's report closes (Дт 70х Кт 643), as the VAT of an advance. An advance received
            // from the agent earlier was the first event of its part (п. 187.1 ПКУ) and has already
            // booked its liability.
            let gross_total: Amount = events_gross;
            let new_part = engine::vat::liability::first_event_part(
                ctx,
                &doc.org,
                (
                    &agent.counterparty.id(),
                    &agent.contract.id(),
                    engine::settlements::invoice_key(ctx, doc, agent.counterparty)?,
                ),
                MomentBound::Before(doc.moment()),
                gross_total,
            )?;
            use engine::vat::{Kind643, balance_kind};
            let [cp, contract] = agent.parties();
            let new_vat = engine::vat::liability::share(vat_total, new_part, gross_total);
            // рядок 13 of the declaration: the liability of the transfer is «товари в комісіонера»
            if let Some(e) = engine::vat::liability::advance(
                balance_kind::subs(
                    cp,
                    contract,
                    &balance_kind::kind_id(ctx, Kind643::Consignment)?,
                ),
                new_vat,
                engine::vat::liability::vat_tax_id(ctx)?.as_deref(),
                format!(
                    "Податкові зобов'язання з ПДВ на передачу на комісію, {}",
                    doc.number
                ),
            ) {
                set.entry(e);
            }
            // For рядок 14: the part that an agent's advance covered is a supply now, so its VAT
            // (booked by the payment as «ПДВ авансу») becomes «товари в комісіонера», and the
            // agent's report closes one kind (пп. «е» пп. 14.1.191 ПКУ). It never exceeds what the
            // advance kind holds.
            let covered = vat_total - new_vat;
            if covered.is_positive() {
                let held = balance_kind::kind_balance(
                    ctx,
                    &doc.org,
                    &cp.to_string(),
                    &contract.to_string(),
                    Kind643::Advance,
                    MomentBound::Before(doc.moment()),
                )?;
                if let Some(e) = balance_kind::transition(
                    ctx,
                    [Some(cp.to_string()), Some(contract.to_string())],
                    Kind643::Advance,
                    Kind643::Consignment,
                    covered.min_of(held.max_of(Amount::ZERO)),
                    format!(
                        "ПДВ авансу комісіонера — на товари, передані на комісію, {}",
                        doc.number
                    ),
                )? {
                    set.entry(e);
                }
            }
            events.emit(
                &vat_rates,
                &mut set,
                &agent,
                VatDirection::Out,
                SHIPMENT,
                ConsignmentTransfer::CODE,
                super::common::EventExtra::None,
            );
        }
        Ok(set)
    }
}

/// Invariants of a transfer on its structure (`engine::typed::DocInvariants`): the agent's
/// commission contract and goods of the kind that a commission agent takes. The document is read as
/// a draft, so these errors come together with the generic ones.
impl DocInvariants for ConsignmentTransfer {
    type Reading = DocDraft<ConsignmentTransfer>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let f = ConsignmentTransferHeader::F;
        let deal = DealDraft {
            contract: doc.header.contract,
            counterparty: doc.header.counterparty,
        };
        let kinds = [AgentKind::Commission];
        check_agent(ctx, doc.doc.date, deal, f.contract, &kinds, errors)?;
        check_goods(
            ctx,
            (&doc.doc.org, doc.doc.date),
            ConsignmentTransferTables::F.goods,
            &doc.tables.goods,
            Some(AgentKind::Commission),
            errors,
        )?;
        Ok(())
    }
}

/// Registers the document type with its print form.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(ConsignmentTransferType)
        .print(print::consignment_waybill::ConsignmentWaybill)
        .typed::<ConsignmentTransfer>()
        .supply_lines(&[engine::vat::supply::SellerCap::Sells])
        .invariants()
        // The stock of the core leaves for the agent (or returns from it), so this is a legal
        // operation of the stock mirror.
        .moves_stock();
}

/// A transfer read as a draft: the base document of the ones entered «на підставі» it.
pub(crate) type TransferDraft = DocDraft<ConsignmentTransfer>;

/// «На підставі» a transfer: the commission agent and the contract of the transfer into the
/// fields `counterparty` and `contract` of the new document.
pub(crate) fn copy_deal(
    src: &TransferDraft,
    doc: &mut Document,
    counterparty: FieldId<Ref<Counterparty>, impl Sized>,
    contract: FieldId<Ref<Contract>, impl Sized>,
) {
    if let Some(v) = src.header.counterparty {
        doc.header.write(counterparty, v);
    }
    if let Some(v) = src.header.contract {
        doc.header.write(contract, v);
    }
}

/// «На підставі» a transfer: its warehouse into the field `warehouse` of the new document.
pub(crate) fn copy_warehouse(
    src: &TransferDraft,
    doc: &mut Document,
    warehouse: FieldId<Ref<Warehouse>, impl Sized>,
) {
    if let Some(v) = src.header.warehouse {
        doc.header.write(warehouse, v);
    }
}

/// Returns what is left at the agent of each goods row of the transfer `src` on `date`: its
/// quantity minus what the agent's posted reports and returns on the transfer took of the item
/// (`took`: the documents of `engine::typed::Taken`, of any date, apart from the document being
/// entered). The taken quantity is deducted from the rows of the item starting with the first. A
/// row gets no more than the agent holds of the item under the contract on `date` (a shortage
/// written off at the agent names no transfer). A row that the agent sold, returned or lost in full
/// is left with zero.
pub(crate) fn goods_left(
    ctx: &dyn engine::BoundedReads,
    src: &TransferDraft,
    date: Date,
    took: &[Document],
) -> Result<Vec<Qty>> {
    use super::codes::{ConsignmentReport, ConsignmentReturn};
    let mut taken: Vec<(Ref<Item>, Qty)> = Vec::new();
    for d in took {
        let table = if d.doc_type == ConsignmentReport::CODE {
            super::consignment_report::ConsignmentReportTables::F
                .goods
                .name()
        } else if d.doc_type == ConsignmentReturn::CODE {
            super::consignment_return::ConsignmentReturnTables::F
                .goods
                .name()
        } else {
            continue;
        };
        for r in d.rows(table) {
            if let (Some(item), Some(q)) = (r.read(G.item)?, r.read(G.qty)?) {
                match taken.iter_mut().find(|(i, _)| *i == item) {
                    Some(t) => t.1 += q,
                    None => taken.push((item, q)),
                }
            }
        }
    }
    // What the agent holds under the contract, per item.
    let mut held: Option<Vec<(Ref<Item>, Qty)>> = None;
    if let (Some(counterparty), Some(contract)) = (src.header.counterparty, src.header.contract) {
        let agent = super::common::load_agent(ctx, counterparty, contract, date)?;
        let items = crate::queries::agent_stock::agent_items(
            ctx,
            &src.doc.org,
            &agent,
            MomentBound::end_of_day(date),
        )?;
        held = Some(items.into_iter().map(|i| (i.item, i.qty)).collect());
    }
    let mut out = Vec::with_capacity(src.tables.goods.len());
    for r in &src.tables.goods {
        let (Some(item), Some(qty)) = (r.goods.item, r.goods.qty) else {
            out.push(Qty::ZERO);
            continue;
        };
        let mut left = match taken.iter_mut().find(|(i, _)| *i == item) {
            Some(t) => {
                let used = t.1.min_of(qty);
                t.1 -= used;
                qty - used
            }
            None => qty,
        };
        if let Some(held) = held.as_mut() {
            match held.iter_mut().find(|(i, _)| *i == item) {
                Some(h) => {
                    left = left.min_of(h.1);
                    h.1 -= left;
                }
                // The agent holds none of the item under the contract.
                None => left = Qty::ZERO,
            }
        }
        out.push(left);
    }
    Ok(out)
}

/// «На підставі» a transfer: copies its goods (the item, the quantity, the price of the transfer
/// and the rate) into the rows of the table `table` of the new document (`price` is its price
/// field), with the quantities `left` ([`goods_left`]). A row with nothing left is skipped.
pub(crate) fn copy_goods_left<R>(
    src: &TransferDraft,
    left: &[Qty],
    doc: &mut Document,
    table: TableId<R, impl Sized>,
    price: FieldId<Price, impl Sized>,
) {
    let rows: Vec<Row> = src
        .tables
        .goods
        .iter()
        .zip(left)
        .filter(|(_, q)| q.is_positive())
        .map(|(r, q)| {
            let mut row = Row::new();
            row.write_opt(G.item, r.goods.item);
            row.write(G.qty, *q);
            row.write_opt(price, r.price);
            // Copies the rate of the base document on purpose: it becomes the row's own.
            if let Some(rate) = r.amounts.vat_rate {
                row.write(A.vat_rate, rate);
                engine::meta::derived::set_manual(&mut row, A.vat_rate.name(), true);
            }
            row
        })
        .collect();
    *doc.rows_mut(table.name()) = rows;
}

/// The document's supply lines for its tax invoice (`engine::vat::supply`): the goods handed over
/// to the agent (п. 187.1, пп. «е» пп. 14.1.191 ПКУ).
impl engine::vat::supply::SupplyLines for ConsignmentTransfer {
    fn supply_lines(
        ctx: &dyn engine::BoundedReads,
        doc: &engine::document::Document,
    ) -> engine::error::Result<Vec<engine::vat::supply::SupplyLine>> {
        engine::vat::supply::item_lines(ctx, doc, &[])
    }
}
