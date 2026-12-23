//! «Повернення від комісіонера» (`consignment.return`): the agent returns unsold goods to our
//! warehouse (ЦКУ ст. 1025 ч. 3, 1026 ч. 2; МР № 2 п. 3.6).
//!
//! * Дт 281 [номенклатура; склад] Кт 283 [номенклатура; комісіонер; договір] at the cost of the
//!   layers at the agent: the batches come back with their original arrival at the enterprise
//!   (`Valuation::Transfer` back, НП(С)БО 9 п. 20).
//! * VAT: the return lowers the compensation of the supply (п. 192.1 ПКУ): `vat_events` OUT RETURN
//!   at the price of the transfer. The generator of the VAT module draws up the calculation of
//!   adjustment of the tax invoice of the transfer. While the agent's advance covers it, there is
//!   none, because the first event remains the payment.
//! * The minimum base (п. 188.1, 192.1 ПКУ): the returned share of the liabilities on the
//!   difference that its transfer booked (a transfer below the purchase price) is reversed, with Dt
//!   643 Ct 949 and the event `MIN_BASE` with the sign −1 for the calculation of adjustment of the
//!   transfer's type 15 tax invoice ([`super::min_base::returned`]).

/// Print forms of the document.
pub mod print {
    pub mod consignment_return_waybill;
}

use std::collections::BTreeMap;

use engine::accounting::registers::vat_events::{VatDirection, VatEventRecord};
use engine::document::BasedOnCheck;
use engine::kinds::{Contract, Counterparty, Warehouse};
use engine::prelude::*;
use engine::stock::MovesStock;
use engine::stock::register::StockRecord;
use engine::stock::{StockAccounts, StockPlace, Valuation, ValueExt};
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTables, DocTotals, FieldSet, FromBasis, Kind, Ref,
    Remainder, TableSet, Taken, TypedRow,
};
use engine::vat::min_base::{self, ByRate};

use super::codes::{ConsignmentReturn, ConsignmentTransfer};
use super::common::{
    A, DealDraft, EventExtra, G, GoodsItem, PricedAmounts, Prices, RETURN, VatEvents, check_agent,
    check_goods, draft_rate, load_agent, priced_lines, prices, prices_of_doc, recalc_priced,
};
use super::min_base::Part;
use crate::model::AgentKind;
use crate::queries::transfers::{open_layers, take};
use crate::registers::AgentStockRecord;

engine::typed_document!(
    ConsignmentReturn => header = ConsignmentReturnHeader, tables = ConsignmentReturnTables, totals = ConsignmentReturnTotals
);

/// The header of «Повернення від комісіонера».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ConsignmentReturnHeader {
    /// The commission agent, the deal party; filled from the contract while blank.
    #[field(
        label = "Комісіонер",
        ctor = engine::core_catalogs::counterparty_ref(Self::F.contract.name()),
        party(role = crate::model::roles::COMMISSION_AGENT, settles)
    )]
    pub counterparty: Ref<Counterparty>,
    #[field(
        label = "Договір",
        ctor = crate::documents::common::contract_of(Self::F.counterparty.name(), &[AgentKind::Commission])
    )]
    pub contract: Ref<Contract>,
    #[field(label = "Склад", hint = "Куди повертаються товари")]
    pub warehouse: Ref<Warehouse>,
}

/// A row of goods that the agent returned, at the price of the transfer.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ReturnLine {
    #[field(flatten)]
    pub goods: GoodsItem,
    #[field(
        label = "Ціна передачі",
        hint = "Ціна, за якою товар передано комісіонеру (база розрахунку коригування, п. 192.1 ПКУ); порожньо — ціна передач договору за ФІФО"
    )]
    pub price: Option<Price>,
    #[field(flatten)]
    pub amounts: PricedAmounts,
}
super::common::priced_row!(ReturnLine);
super::common::goods_line_draft!(ReturnLineDraft);

/// The tables of «Повернення від комісіонера».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct ConsignmentReturnTables {
    #[table(label = "Товари")]
    pub goods: Vec<ReturnLine>,
}

/// The totals of «Повернення від комісіонера».
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct ConsignmentReturnTotals {
    #[field(label = "Сума за цінами передачі", default)]
    pub total: Amount,
    #[field(label = "ПДВ", default)]
    pub vat: Amount,
}

/// «Повернення від комісіонера».
pub struct ConsignmentReturnType;

impl DocumentType for ConsignmentReturnType {
    fn meta(&self) -> DocumentTypeMeta {
        let f = ConsignmentReturnHeader::F;
        DocumentTypeMeta::of(
            ConsignmentReturn::CODE,
            "Повернення від комісіонера",
            "Повернення від комісіонерів")
        .moves(&[
            StockRecord::CODE,
            AgentStockRecord::CODE,
            VatEventRecord::CODE,
        ])
        // The goods are the organization's: the rate of the lines follows its status.
        .number_prefix("ПКМ-")
        .printable()
        .based_on_type::<ConsignmentTransfer>()
        // The transfer only fills the rows: the goods at the commission agent form one pool per
        // contract, so a document may take goods of an earlier transfer. Stock control rejects
        // taking more than is there on the document's date.
        .base_date(BaseDate::may_precede("the transfer only fills the rows: the goods at the commission agent are kept by the counterparty and the contract, not by the transfer, and the stock control refuses more than is there on the date"))
        // The transfer only fills the agent, the contract and the goods; the stock at the agent is
        // kept by the counterparty and contract of the return itself.
        .base_side_none("the transfer only fills the commission agent, the contract and the goods; the stock at the agent is booked by the counterparty and the contract of the return")
        // The transfer only fills the agent and the goods: the return is booked by the contract of
        // commission.
        .capability(engine::Cap::Basis(engine::caps::BasisDeal::Fills))
        .header_of::<ConsignmentReturnHeader>()
        .command(
            DocumentCommand::new(
                crate::usecases::GOODS_FILL,
                "Заповнити залишком у контрагента",
            )
            .hint("Рядки — залишок запасів у контрагента за договором на дату документа")
            .needs(&[f.counterparty.name(), f.contract.name()]),
        )
        .tables_of::<ConsignmentReturnTables>()
        .totals_of::<ConsignmentReturnTotals>()
    }

    fn based_on_check(
        &self,
        _ctx: &dyn engine::InteractiveReads,
        src: &Document,
    ) -> Result<BasedOnCheck> {
        Ok(if src.is_posted() {
            BasedOnCheck::available()
        } else {
            BasedOnCheck::available()
                .needs_post()
                .reason("Повернення складається за проведеною передачею на комісію")
        })
    }

    /// A row without a price gets the price of the contract's transfers still at the agent (FIFO),
    /// so that the VAT adjustment is at the price of the supply.
    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let f = ConsignmentReturnHeader::F;
        let goods = ConsignmentReturnTables::F.goods;
        let price = ReturnLine::F.price;
        let prices = prices_of_doc(ctx, doc, f.contract)?;
        let rates = engine::vat::VatRates::on(ctx, doc.date)?;
        if let Some(contract) = doc.header.read(f.contract)? {
            let mut rows = std::mem::take(doc.rows_mut(goods.name()));
            for row in rows.iter_mut() {
                // saturate: a blank field of a draft counts as zero, as in the form and in the
                // recalculation
                let (Some(item), qty) = (row.read(G.item)?, row.read(G.qty)?.unwrap_or_default())
                else {
                    continue;
                };
                if !row.blank_at(price) || !qty.is_positive() {
                    continue;
                }
                let mut layers = open_layers(ctx, doc, contract, item)?;
                let taken = take(&mut layers, qty);
                let gross: Amount = taken.iter().map(|t| t.gross).sum();
                let net = match prices {
                    Prices::Excluded => {
                        let (rate, _) = draft_rate(ctx, &rates, row, A.vat_rate, G.item)?;
                        gross - Prices::vat_in(&rates, gross, rate)
                    }
                    Prices::Included | Prices::Without => gross,
                };
                if let Some(p) = net.unit_price(qty) {
                    row.write(price, p);
                }
            }
            *doc.rows_mut(goods.name()) = rows;
        }
        let (total, vat) = recalc_priced(ctx, doc, prices, goods, price)?;
        let t = ConsignmentReturnTotals::F;
        doc.totals.write(t.total, total);
        doc.totals.write(t.vat, vat);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = ConsignmentReturnHeader::read(&doc.header)?;
        let goods = ConsignmentReturnTables::read(&doc.tables)?.goods;
        let agent = load_agent(ctx, h.counterparty, h.contract, doc.date)?;
        let stock = StockAccounts::for_posting(ctx)?;
        let chart = ctx.chart()?;
        let content = format!("Повернення товарів від комісіонера, {}", doc.number);
        let mut set = MovementSet::new();
        let mut events = VatEvents::default();
        let payer = ctx.is_vat_payer(&doc.org, doc.date)?;
        let mut min_base: BTreeMap<Ref<ConsignmentTransfer>, ByRate> = BTreeMap::new();
        let prices = prices(ctx, &doc.org, doc.date, Some(h.contract))?;
        let vat_rates = engine::vat::VatRates::on(ctx, doc.date)?;
        let (mut gross_total, mut vat_total) = (Amount::ZERO, Amount::ZERO);
        for l in priced_lines(ctx, &vat_rates, prices, &goods)? {
            gross_total += l.gross;
            vat_total += l.vat;
            // The transfers the returned units came by (FIFO of the transfers, as the price).
            if payer {
                let mut layers = open_layers(ctx, doc, agent.contract, l.item)?;
                let parts: Vec<Part> = take(&mut layers, l.qty)
                    .into_iter()
                    .map(|t| Part {
                        transfer: t.transfer,
                        qty: t.qty,
                        sold_net: Amount::ZERO,
                    })
                    .collect();
                super::min_base::returned(ctx, l.item, l.rate, &parts, &mut min_base)?;
            }
            let account = stock.of(ctx, &l.item.id())?;
            set.value(
                &chart,
                Valuation::Transfer {
                    from: agent.place(),
                    to: StockPlace::stock(h.warehouse.id(), &account),
                    item: l.item.id(),
                    qty: l.qty,
                    content: content.clone(),
                    line: l.line_no(),
                },
            );
            events.add(l.rate, l.gross, l.vat);
        }
        // Records the decrease of the supply's compensation (п. 192.1 ПКУ).
        if payer {
            // For рядок 17 of the declaration: the goods are no longer at the agent, so the VAT on
            // the transfer price of the returned goods leaves «товари в комісіонера». The part that
            // decreases the first event waits for the adjustment (пп. 192.1.1 ПКУ, останній абзац);
            // the part that a payment of the agent still covers is the VAT of an advance again.
            use engine::vat::{Kind643, balance_kind};
            let decrease = engine::vat::liability::return_decrease(
                ctx,
                &doc.org,
                (
                    &agent.counterparty.id(),
                    &agent.contract.id(),
                    engine::settlements::invoice_key(ctx, doc, agent.counterparty)?,
                ),
                MomentBound::Before(doc.moment()),
                gross_total,
                doc.date,
            )?;
            let decrease_vat = engine::vat::liability::share(vat_total, decrease, gross_total);
            let parties = || {
                [
                    Some(agent.counterparty.id().to_string()),
                    Some(agent.contract.id().to_string()),
                ]
            };
            for (to, vat, what) in [
                (
                    Kind643::PendingAdjustment,
                    decrease_vat,
                    "чекає реєстрації розрахунку коригування (п. 192.1 ПКУ)",
                ),
                (
                    Kind643::Advance,
                    vat_total - decrease_vat,
                    "знову ПДВ авансу комісіонера",
                ),
            ] {
                if let Some(e) = balance_kind::transition(
                    ctx,
                    parties(),
                    Kind643::Consignment,
                    to,
                    vat,
                    format!(
                        "ПДВ товарів, повернених комісіонером, {what}, {}",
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
                RETURN,
                ConsignmentReturn::CODE,
                EventExtra::None,
            );
            // Books the returned share of the minimum base of each transfer.
            for (transfer, by_rate) in &min_base {
                min_base::book(
                    ctx,
                    &mut set,
                    by_rate,
                    agent.counterparty,
                    agent.contract,
                    -1,
                    doc,
                    Some(transfer.id()),
                )?;
            }
        }
        Ok(set)
    }
}

/// Registers the document type with its print form.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(ConsignmentReturnType)
        .print(print::consignment_return_waybill::ConsignmentReturnWaybill)
        .typed::<ConsignmentReturn>()
        .supply_lines(&[engine::vat::supply::SellerCap::Sells])
        .invariants()
        .based_on::<ConsignmentTransfer>()
        // The stock of the core leaves for the agent (or returns from it), so this is a legal
        // operation of the stock mirror.
        .moves_stock();
}

/// Invariants of a return on its structure (`engine::typed::DocInvariants`): the agent's commission
/// contract and goods of the kind that a commission agent keeps. The document is read as a draft,
/// so these errors come together with the generic ones.
impl DocInvariants for ConsignmentReturn {
    type Reading = DocDraft<ConsignmentReturn>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let f = ConsignmentReturnHeader::F;
        let deal = DealDraft {
            contract: doc.header.contract,
            counterparty: doc.header.counterparty,
        };
        let kinds = [AgentKind::Commission];
        check_agent(ctx, doc.doc.date, deal, f.contract, &kinds, errors)?;
        check_goods(
            ctx,
            (&doc.doc.org, doc.doc.date),
            ConsignmentReturnTables::F.goods,
            &doc.tables.goods,
            Some(AgentKind::Commission),
            errors,
        )?;
        Ok(())
    }
}

/// «Повернення від комісіонера» на підставі «Передачі на комісію»: the agent, the contract, the
/// warehouse and the goods of the transfer at its prices.
impl FromBasis<ConsignmentTransfer> for ConsignmentReturn {
    fn from_basis(
        basis: &DocDraft<ConsignmentTransfer>,
        taken: &Taken,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let f = ConsignmentReturnHeader::F;
        super::consignment_transfer::copy_deal(basis, doc, f.counterparty, f.contract);
        super::consignment_transfer::copy_warehouse(basis, doc, f.warehouse);
        // What is left at the agent: the transfer minus what the agent's posted reports and returns
        // on it have taken.
        let left = taken
            .rest(|took| super::consignment_transfer::goods_left(ctx, basis, doc.date, took))?;
        super::consignment_transfer::copy_goods_left(
            basis,
            left.get(),
            doc,
            ConsignmentReturnTables::F.goods,
            ReturnLine::F.price,
        );
        Ok(left.map(|_| ()))
    }
}

/// The document's supply lines for its tax invoice (`engine::vat::supply`): the goods the agent
/// returned.
impl engine::vat::supply::SupplyLines for ConsignmentReturn {
    fn supply_lines(
        ctx: &dyn engine::BoundedReads,
        doc: &engine::document::Document,
    ) -> engine::error::Result<Vec<engine::vat::supply::SupplyLine>> {
        engine::vat::supply::item_lines(ctx, doc, &[])
    }
}
