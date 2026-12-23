//! «Повернення від служби доставки» (`retail.delivery_return`): the buyer refused a parcel (or did
//! not collect it) and the delivery service returned the goods. No revenue was recognized (a
//! provisional decision: the revenue comes when the goods are handed to the buyer), so the goods go
//! back at cost and nothing else is booked:
//!
//! | Dt | Ct | amount |
//! |---|---|---|
//! | 281 [товар, склад повернення] | 281 [товар, склад служби доставки] | the cost of the layers (`Valuation::Transfer`) |
//!
//! VAT: the handover was the first event (п. 187.1 «б» ПКУ) and its tax invoice stays; returning
//! the goods recalculates the consideration (п. 192.1 ПКУ: «перерахунок у випадках повернення
//! товарів»). The document writes the event `RETURN`, and «Сформувати ПН» draws up the decreasing
//! adjustment to the handover's tax invoice (the field «Передача службі доставки» is its base;
//! `mod-vat` finds the invoice by it). The seller adjusts a tax invoice that was not given to the
//! buyer (a non-payer) and registers the adjustment (п. 192.1 абз. 6; ЗІР 101.15 № 40242); the
//! registration closes the handover VAT on 643 (Дт 641 Кт 643).

/// Print forms of the document.
pub mod print {
    pub mod retail_delivery_return_act;
}

use std::collections::BTreeMap;

use engine::kinds::{Contract, Counterparty, Warehouse};
use engine::links::Returns;
use engine::prelude::*;
use engine::stock::register::StockRecord;
use engine::stock::{StockAccounts, StockPlace, Valuation, ValueExt};
use engine::typed::{
    AnyDocRef, DocDraft, DocFields, DocInvariants, FieldSet, FromBasis, Kind, Link, NoTables, Ref,
    Remainder, Taken, TypedRow,
};
use engine::vat::VatEvent;

use super::retail_agent_payment::AGENT_CONTRACTS;
use super::retail_delivery_handover::{HandoverHeader, RetailDeliveryHandover, goods_lines};
use super::retail_delivery_report::{posted_handover, taken_by};

engine::document_kind!(
    /// «Повернення від служби доставки».
    pub RetailDeliveryReturn = "retail.delivery_return"
);
engine::typed_document!(
    RetailDeliveryReturn => header = DeliveryReturnHeader, tables = NoTables, totals = DeliveryReturnTotals
);

/// Code of the document type.
pub const RETAIL_DELIVERY_RETURN: &str = RetailDeliveryReturn::CODE;

/// The header: the parcel returned, the service, the warehouse the goods come back to.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct DeliveryReturnHeader {
    #[field(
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
    /// The parcel's handover. It is the document's base: the VAT module adjusts the tax invoice of
    /// the document that a return is based on (`mod-vat` `generator::lookup::related_sources`).
    #[field(
        label = "Передача службі доставки",
        hint = "Відправлення, від якого відмовився покупець",
        meta = super::retail_delivery_handover::handover_choices
    )]
    pub handover: Link<Returns, RetailDeliveryHandover>,
    #[field(
        label = "Склад повернення",
        hint = "Типово — склад, з якого товари відправлено",
        derived(crate::documents::derived::RETURN_WAREHOUSE, &["handover"])
    )]
    pub return_warehouse: Option<Ref<Warehouse>>,
}

/// The totals (`fill`).
#[derive(engine::typed::DocTotals, Debug, Clone, PartialEq)]
pub struct DeliveryReturnTotals {
    #[field(no_meta)]
    pub vat: Option<Amount>,
    #[field(no_meta)]
    pub total: Option<Amount>,
}

pub struct RetailDeliveryReturnType;

impl DocumentType for RetailDeliveryReturnType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            RETAIL_DELIVERY_RETURN,
            "Повернення від служби доставки",
            "Повернення від служби доставки",
        )
        .total_labels(&[
            engine::meta::total_labels::VAT,
            engine::meta::total_labels::TOTAL,
        ])
        .moves(&[StockRecord::CODE, engine::vat::VAT_EVENTS])
        .number_prefix("ПВД-")
        .printable()
        .based_on_type::<RetailDeliveryHandover>()
        .base_date(BaseDate::consumes(
            "повертаються товари, передані службі доставки цим документом",
        ))
        .base_side_none("the handover fills the service, the field «Передача службі доставки» and the warehouse; that field is what the accounting reads")
        // The goods return from the deal of the handover they were handed over by.
        .capability(engine::Cap::Basis(engine::caps::BasisDeal::Sets))
        .header_of::<DeliveryReturnHeader>()
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let h = DeliveryReturnHeader::read_draft(&doc.header).value;
        let Some(sale) = h.handover else {
            return Ok(());
        };
        let Some(hd) = ctx.document_opt(&sale.id())? else {
            return Ok(());
        };
        // The handover is the return's base, so the VAT module adjusts its tax invoice.
        if doc.based_on.is_none() {
            doc.based_on = Some(hd.id);
        }
        // The warehouse of the return is a derived field: the warehouse of the handover
        // (`documents::derived`).
        let lines = goods_lines(ctx, &hd)?;
        let t = DeliveryReturnTotals::F;
        doc.totals
            .write(t.total, lines.iter().map(|l| l.gross).sum::<Amount>());
        doc.totals
            .write(t.vat, lines.iter().map(|l| l.vat).sum::<Amount>());
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = DeliveryReturnHeader::read(&doc.header)?;
        let hd = posted_handover(ctx, h.handover)?.ok_or_else(|| {
            Error::field(
                DeliveryReturnHeader::F.handover.name(),
                "Передачу службі доставки не проведено",
            )
        })?;
        let hh = HandoverHeader::read(&hd.header)?;
        // saturate: a blank value reads as its default; the document invariants reject fields that
        // must not be blank
        let back = h.return_warehouse.unwrap_or(hh.warehouse);
        let stock = StockAccounts::for_posting(ctx)?;
        let chart = ctx.chart()?;
        let content = format!(
            "Повернення товарів від служби доставки (відмова покупця), {}",
            doc.number
        );
        let lines = goods_lines(ctx, &hd)?;
        let mut set = MovementSet::new();
        for (i, l) in lines.iter().enumerate() {
            let account = stock.of(ctx, &l.item.id())?;
            set.value(
                &chart,
                Valuation::Transfer {
                    from: StockPlace::stock(hh.delivery_warehouse.id(), &account),
                    to: StockPlace::stock(back.id(), &account),
                    item: l.item.id(),
                    qty: l.qty,
                    content: content.clone(),
                    line: i64::try_from(i + 1).map_err(|_| Error::internal("забагато рядків"))?,
                },
            );
        }
        // Under п. 192.1 ПКУ the return recalculates the consideration of the handover's supply.
        if ctx.is_vat_payer(&doc.org, doc.date)? {
            let rates = engine::vat::VatRates::on(ctx, doc.date)?;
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
                    VatEvent::new(engine::vat::OUT, "RETURN")
                        .party(hh.counterparty.id(), hh.contract.id())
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

/// The invariants: a posted handover of the same service that was not handed to the buyer or
/// returned already, and is dated no later than the return.
impl DocInvariants for RetailDeliveryReturn {
    type Reading = DocDraft<RetailDeliveryReturn>;

    fn check_reads(
        draft: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        draft.strict_problems()?;
        let doc = &draft.doc;
        let field = DeliveryReturnHeader::F.handover.name();
        let Some(sale) = draft.header.handover else {
            return Ok(());
        };
        let Some(hd) = posted_handover(ctx, sale)? else {
            errors.push(FieldError::new(
                field,
                "Передачу службі доставки не проведено",
            ));
            return Ok(());
        };
        // saturate(input): `check_reads` reads a form, a card or a draft before it is saved; the
        // generic check on save reports a malformed field
        let hh = HandoverHeader::read_draft(&hd.header).value;
        if hh.delivery_service != draft.header.delivery_service {
            errors.push(FieldError::new(
                field,
                "Відправлення передано іншій службі доставки",
            ));
        }
        if hd.date > doc.date {
            errors.push(FieldError::new(
                field,
                "Передача службі доставки пізніша за дату повернення",
            ));
        }
        if let Some(other) = taken_by(ctx, &doc.org, &AnyDocRef(sale.id()), &AnyDocRef(doc.id))? {
            errors.push(FieldError::new(
                field,
                format!(
                    "Відправлення вже внесено в «{}»",
                    ctx.document_title(&other.id)?
                        .unwrap_or_else(|| other.number.clone())
                ),
            ));
        }
        Ok(())
    }
}

/// «Повернення від служби доставки» на підставі «Передачі службі доставки»: the service, the
/// handover and the warehouse it came from.
impl FromBasis<RetailDeliveryHandover> for RetailDeliveryReturn {
    fn from_basis(
        basis: &DocDraft<RetailDeliveryHandover>,
        taken: &Taken,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let f = DeliveryReturnHeader::F;
        doc.header
            .write_opt(f.delivery_service, basis.header.delivery_service);
        doc.header.write_opt(
            f.delivery_service_contract,
            basis.header.delivery_service_contract,
        );
        doc.header.write(f.handover, Link::new(basis.doc.id));
        doc.header
            .write_opt(f.return_warehouse, basis.header.warehouse);
        Ok(taken.whole())
    }
}

/// Registers the document type.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    use engine::stock::MovesStock;
    m.document(RetailDeliveryReturnType)
        .place(crate::model::MODULE, 87)
        .moves_stock()
        .typed::<RetailDeliveryReturn>()
        .invariants()
        .based_on::<RetailDeliveryHandover>();
}

/// Registers the print forms of the document.
pub(super) fn register_print_forms(m: &mut ModuleBuilder<'_>) {
    m.print_form(print::retail_delivery_return_act::DeliveryReturnAct);
}
