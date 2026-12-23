//! «Передача службі доставки» (`retail.delivery_handover`): goods of an order sent to a buyer
//! through a delivery service with cash on delivery (накладений платіж). The goods leave the
//! warehouse for the warehouse «Товари у службі доставки» at cost. They stay ours until they are
//! handed to the buyer (П(С)БО 15 п. 8: the buyer may refuse them; a provisional decision):
//!
//! | Dt | Ct | amount |
//! |---|---|---|
//! | 281 [товар, склад служби доставки] | 281 [товар, склад] | the cost of the layers (the costing provider, `Valuation::Transfer`) |
//! | 643 [покупець, договір] | 641 [ПДВ] | the VAT on the order price, a liability ahead of the revenue |
//!
//! VAT (п. 187.1 «б» ПКУ: «дата відвантаження товарів»): the handover to the carrier is the
//! shipment, the first event of the supply on its date (ЗІР 101.15 № 40242: a tax invoice is drawn
//! up on the goods shipped but not received by the buyer, then an adjustment). The document writes
//! the event `SHIPMENT` for the buyer's contract; the liability is booked on the part that is a new
//! first event (an advance received earlier booked the rest). The revenue and the cost come with
//! «Звіт служби доставки», the buyer's refusal with «Повернення від служби доставки» (the
//! adjustment the seller registers, п. 192.1 ПКУ).

/// Print forms of the document.
pub mod print {
    pub mod retail_delivery_waybill;
}

use std::collections::BTreeMap;

use engine::core_catalogs::ItemData;
use engine::kinds::{Contract, Counterparty, Item, Warehouse};
use engine::meta::PartyRole;
use engine::prelude::*;
use engine::settlements::Side;
use engine::stock::register::StockRecord;
use engine::stock::{StockAccounts, StockPlace, Valuation, ValueExt};
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTables, DocTotals, FieldSet, Kind, Ref, TableSet,
    TypedRow,
};
use engine::vat::{VatEvent, VatRate};
use kernel::GrossAmount;

use super::common::{path, row_msg};
use super::retail_agent_payment::AGENT_CONTRACTS;

engine::document_kind!(
    /// «Передача службі доставки».
    pub RetailDeliveryHandover = "retail.delivery_handover"
);
engine::typed_document!(
    RetailDeliveryHandover => header = HandoverHeader, tables = HandoverTables, totals = HandoverTotals
);

/// Code of the document type.
pub const RETAIL_DELIVERY_HANDOVER: &str = RetailDeliveryHandover::CODE;

pub(crate) const GOODS_LABEL: &str = "Товари";

/// The header: the buyer and the contract of the order, the delivery service, the warehouses, the
/// number of the waybill (експрес-накладна) of the service.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct HandoverHeader {
    #[field(
        label = "Покупець",
        ctor = engine::core_catalogs::counterparty_ref(Self::F.contract.name()),
        party(role = PartyRole::BUYER, settles)
    )]
    pub counterparty: Ref<Counterparty>,
    #[field(
        label = "Договір",
        ctor = engine::core_catalogs::contract_ref(Self::F.counterparty.name(), engine::core_catalogs::SALE_CONTRACTS)
    )]
    pub contract: Ref<Contract>,
    #[field(
        key,
        label = "Служба доставки",
        ctor = engine::core_catalogs::counterparty_ref(Self::F.delivery_service_contract.name()),
        party(role = crate::model::roles::CARRIER, extra)
    )]
    pub delivery_service: Ref<Counterparty>,
    #[field(
        label = "Договір зі службою доставки",
        ctor = engine::core_catalogs::contract_ref(Self::F.delivery_service.name(), AGENT_CONTRACTS)
    )]
    pub delivery_service_contract: Ref<Contract>,
    #[field(label = "Склад", hint = "Звідки відправлено товари")]
    pub warehouse: Ref<Warehouse>,
    #[field(
        label = "Склад «Товари у службі доставки»",
        hint = "Окремий склад, де товари обліковуються до вручення покупцеві (281 за собівартістю)"
    )]
    pub delivery_warehouse: Ref<Warehouse>,
    #[field(label = "Номер експрес-накладної")]
    pub tracking_number: Option<String>,
}

/// A goods row at the order price with VAT.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct HandoverLine {
    #[field(label = "Номенклатура", meta = super::fields::store_item)]
    pub item: Ref<Item>,
    #[field(label = "Кількість")]
    pub qty: Qty,
    #[field(label = "Ціна з ПДВ", hint = "Ціна замовлення для покупця")]
    pub price: Price,
    /// The rate of the row: derived from the item and the VAT status of the organization
    /// (`engine::vat::derive_line_rate`).
    #[field(
        label = "Ставка ПДВ",
        hint = "Береться з картки номенклатури; змінену вручну програма не перезаписує — очистіть поле, щоб повернути типову",
        derived(engine::vat::LINE_RATE_RULE, &["item"])
    )]
    pub vat_rate: Option<VatRate>,
    #[field(label = "Сума з ПДВ", read_only, default)]
    pub total: Amount,
    #[field(label = "ПДВ", read_only, default)]
    pub vat: Amount,
}

/// The tables: the goods.
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct HandoverTables {
    #[table(label = GOODS_LABEL)]
    pub goods: Vec<HandoverLine>,
}

/// The totals (`fill`).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct HandoverTotals {
    #[field(no_meta)]
    pub vat: Option<Amount>,
    #[field(no_meta)]
    pub total: Option<Amount>,
}

/// A reference to a handover in a delivery service document (its report or return): a posted
/// handover of the same delivery service.
pub(crate) fn handover_choices(f: FieldMeta) -> FieldMeta {
    let service = HandoverHeader::F.delivery_service.name();
    f.choice(ChoiceParam::status_in(&[DocStatus::Posted]).message("{value} не проведено"))
        .choice(
            ChoiceParam::field(service, service)
                .message("Відправлення передано іншій службі доставки"),
        )
}

/// A goods line of a handover with its amounts.
#[derive(Debug, Clone, PartialEq)]
pub struct GoodsLine {
    pub row: usize,
    pub item: Ref<Item>,
    pub qty: Qty,
    pub price: Price,
    pub rate: VatRate,
    /// The order price with VAT.
    pub gross: Amount,
    pub vat: Amount,
}

/// The goods of a handover (of a draft: the rows that read), at the rates of its date; the VAT of
/// an organization that is no VAT payer is zero.
pub fn goods_lines(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<GoodsLine>> {
    let rates = engine::vat::VatRates::on(ctx, doc.date)?;
    let payer = ctx.is_vat_payer(&doc.org, doc.date)?;
    let mut out = Vec::new();
    for (i, r) in doc
        .table_draft(HandoverTables::F.goods)
        .strict()?
        .into_iter()
        .enumerate()
    {
        let Some(item) = r.item else { continue };
        // saturate: a blank quantity or price is zero (the invariants reject it)
        let qty = r.qty.unwrap_or_default();
        // saturate: a blank value reads as its default; the document invariants reject fields that
        // must not be blank
        let price = r.price.unwrap_or_default();
        let rate = match r.vat_rate {
            Some(rate) => rate,
            // Uses the shared item rate rule (`engine::vat::item_rate`, пп. «а» п. 193.1 ПКУ).
            None => engine::vat::item_rate_of(ctx, item, &rates)?,
        };
        let gross = price * qty;
        let vat = if payer {
            rates.in_gross(rate, GrossAmount::from_amount(gross)).vat()
        } else {
            Amount::ZERO
        };
        out.push(GoodsLine {
            row: i,
            item,
            qty,
            price,
            rate,
            gross,
            vat,
        });
    }
    Ok(out)
}

pub struct RetailDeliveryHandoverType;

impl DocumentType for RetailDeliveryHandoverType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            RETAIL_DELIVERY_HANDOVER,
            "Передача службі доставки",
            "Передачі службі доставки",
        )
        .total_labels(&[
            engine::meta::total_labels::VAT,
            engine::meta::total_labels::TOTAL,
        ])
        .moves(&[StockRecord::CODE, engine::vat::VAT_EVENTS])
        // The shipment of the seller: the first event of the supply (п. 187.1 «б» ПКУ).
        .capability(Cap::VatFirstEvent(Side::Customer))
        .number_prefix("ПСД-")
        .printable()
        .header_of::<HandoverHeader>()
        .tables_of::<HandoverTables>()
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let lines = goods_lines(ctx, doc)?;
        let f = HandoverLine::F;
        let (mut total, mut vat) = (Amount::ZERO, Amount::ZERO);
        for l in &lines {
            if let Some(row) = doc.rows_mut(HandoverTables::F.goods.name()).get_mut(l.row) {
                row.write(f.total, l.gross);
                row.write(f.vat, l.vat);
            }
            total += l.gross;
            vat += l.vat;
        }
        let t = HandoverTotals::F;
        doc.totals.write(t.total, total);
        doc.totals.write(t.vat, vat);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = HandoverHeader::read(&doc.header)?;
        HandoverTables::read(&doc.tables)?;
        let lines = goods_lines(ctx, doc)?;
        let stock = StockAccounts::for_posting(ctx)?;
        let content = format!("Передача службі доставки, {}", doc.number);
        let chart = ctx.chart()?;
        let mut set = MovementSet::new();
        for (i, l) in lines.iter().enumerate() {
            let account = stock.of(ctx, &l.item.id())?;
            set.value(
                &chart,
                Valuation::Transfer {
                    from: StockPlace::stock(h.warehouse.id(), &account),
                    to: StockPlace::stock(h.delivery_warehouse.id(), &account),
                    item: l.item.id(),
                    qty: l.qty,
                    content: content.clone(),
                    line: i64::try_from(i + 1).map_err(|_| Error::internal("забагато рядків"))?,
                },
            );
        }
        if ctx.is_vat_payer(&doc.org, doc.date)? {
            let (cp, contract) = (h.counterparty.id(), h.contract.id());
            let rates = engine::vat::VatRates::on(ctx, doc.date)?;
            let gross: Amount = lines.iter().map(|l| l.gross).sum();
            let vat: Amount = lines.iter().map(|l| l.vat).sum();
            // The first-event liability ahead of the revenue is booked as Дт 643 Кт 641 and closed
            // by the revenue of «Звіт служби доставки» (Дт 70х Кт 643), as for a transfer to a
            // commission agent. An advance received earlier has already booked its part.
            let new_part = engine::vat::liability::first_event_part(
                ctx,
                &doc.org,
                (
                    &cp,
                    &contract,
                    engine::settlements::invoice_key(ctx, doc, engine::typed::Ref::new(cp))?,
                ),
                MomentBound::Before(doc.moment()),
                gross,
            )?;
            // A shipment whose revenue is not recognized yet has the liability kind «Товари в
            // комісіонера», as a transfer to a commission agent does.
            if let Some(e) = engine::vat::liability::advance(
                engine::vat::balance_kind::subs(
                    cp,
                    contract,
                    &engine::vat::balance_kind::kind_id(ctx, engine::vat::Kind643::Consignment)?,
                ),
                engine::vat::liability::share(vat, new_part, gross),
                engine::vat::liability::vat_tax_id(ctx)?.as_deref(),
                format!(
                    "Податкові зобов'язання з ПДВ на передачу товарів службі доставки (п. 187.1 «б» ПКУ), {}",
                    doc.number
                ),
            ) {
                set.entry(e);
            }
            let mut by_rate: BTreeMap<engine::vat::VatRate, (Amount, Amount)> = BTreeMap::new();
            for l in &lines {
                let e = by_rate.entry(l.rate).or_default();
                e.0 += l.gross;
                e.1 += l.vat;
            }
            for (rate, (g, v)) in by_rate {
                if g.is_zero() {
                    continue;
                }
                set.movement(
                    VatEvent::new(engine::vat::OUT, "SHIPMENT")
                        .party(cp, contract)
                        .amounts(g, v)
                        .rate(&rates, rate.code())
                        .attrs(engine::vat::attrs::VatEventAttrs {
                            vat_rate: Some(rate),
                            ..Default::default()
                        })
                        .movement(),
                );
            }
        }
        Ok(set)
    }
}

/// The invariants: two different warehouses, goods with a positive quantity and price.
impl DocInvariants for RetailDeliveryHandover {
    type Reading = DocDraft<RetailDeliveryHandover>;

    fn check_reads(
        draft: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        draft.strict_problems()?;
        let h = &draft.header;
        if h.warehouse.is_some() && h.warehouse == h.delivery_warehouse {
            errors.push(FieldError::new(
                HandoverHeader::F.delivery_warehouse.name(),
                "Склад «Товари у службі доставки» має відрізнятися від складу відправлення: до вручення покупцеві товари обліковуються окремо",
            ));
        }
        let table = HandoverTables::F.goods.name();
        let f = HandoverLine::F;
        if draft.tables.goods.is_empty() {
            errors.push(FieldError::new(table, "Додайте товари відправлення"));
        }
        for (i, r) in draft.tables.goods.iter().enumerate() {
            let msg = |m: &str| row_msg(GOODS_LABEL, i, m);
            if let Some(item) = r.item {
                let it = ctx.catalog_item_of(Item::CODE, &item.id())?;
                if it.is_group
                    || it.data.read(ItemData::F.kind)?
                        == Some(engine::core_catalogs::ItemKind::Service)
                {
                    errors.push(FieldError::new(
                        path(table, i, f.item),
                        msg(&format!(
                            "«{}» — не товар: службі доставки передають товари",
                            it.name
                        )),
                    ));
                }
            }
            // saturate: a blank value reads as its default; the document invariants reject fields that
            // must not be blank
            if !r.qty.unwrap_or_default().is_positive() {
                errors.push(FieldError::new(
                    path(table, i, f.qty),
                    msg("кількість має бути більшою за нуль"),
                ));
            }
            // saturate: a blank value reads as its default; the document invariants reject fields that
            // must not be blank
            if !r.price.unwrap_or_default().is_positive() {
                errors.push(FieldError::new(
                    path(table, i, f.price),
                    msg("ціна має бути більшою за нуль"),
                ));
            }
        }
        Ok(())
    }
}

/// Registers the document type.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    use engine::stock::MovesStock;
    m.document(RetailDeliveryHandoverType)
        .place(crate::model::MODULE, 85)
        // The goods move between the warehouses at cost.
        .moves_stock()
        .typed::<RetailDeliveryHandover>()
        .supply_lines(&[engine::vat::supply::SellerCap::Sells])
        .invariants();
}

/// Registers the print forms of the document.
pub(super) fn register_print_forms(m: &mut ModuleBuilder<'_>) {
    m.print_form(print::retail_delivery_waybill::DeliveryWaybill);
}

/// The document's supply lines for its tax invoice (`engine::vat::supply`): the goods handed over
/// to the buyer.
impl engine::vat::supply::SupplyLines for RetailDeliveryHandover {
    fn supply_lines(
        ctx: &dyn engine::BoundedReads,
        doc: &engine::document::Document,
    ) -> engine::error::Result<Vec<engine::vat::supply::SupplyLine>> {
        engine::vat::supply::item_lines(ctx, doc, &[])
    }
}
