//! «Реалізація товарів і послуг»:
//! * advance offset Dt 681 Ct 361 on `min(advance, total)` from the settlements balance;
//! * revenue Dt 361 Ct 702 (goods) / 703 (services) with VAT; VAT Dt 70x Ct 643;
//! * costing requests Dt 902 Ct 281 for goods;
//! * `settlements` (+, customer), `vat_events` (out, shipment).
//!
//! Export of goods: under a contract with `vatMode = EXPORT` (the contract's mode decides, not the
//! buyer's residence: `common::is_export_sale`) every goods row bears the zero rate `0_export`
//! (пп. 195.1.1 ПКУ), so there is no Dt 70x Ct 643 for them; services keep the rate of their row.
//! The event `vat_events` carries the hryvnia revenue (at the advance rate where an advance is
//! offset, П(С)БО 21 п. 5) with `attrs.vatRate = 0_export`. The header keeps the number and date of
//! the customs declaration: `mod-vat` dates the liabilities by it and values the base of the tax
//! invoice of type 07 at the NBU rate of that date (п. 187.1, п. 188.1 ПКУ).
//!
//! The checks of an export's customs declaration are in `invariants.rs`, the posting in
//! `posting.rs`, and the costs a sale wrote off (read by its returns and adjustments) in [`costs`].

pub mod costs;
mod invariants;
pub mod model;
pub(crate) mod posting;
mod unit_codes;

pub mod print {
    pub mod sales_waybill;
    pub mod services_act;
}

use engine::document::Phase;
use engine::prelude::*;
use engine::typed::{DocDraft, FromBasis, Remainder, Taken, TypedRow};

use super::codes::{CUSTOMER_INVOICE, SALES_INVOICE};
use super::common::{GOODS, SERVICES, is_export_sale, lines_from, recalc_tables};
use super::customer_invoice::CustomerInvoice;
use super::model::{PricesFields, TradeTotals};
use super::sales_adjustment::lines::adjustments_of;
use crate::rules::TradeNotice;
use engine::notice::Notice;
pub use model::{SalesInvoice, SalesInvoiceHeader, SalesInvoiceTables};

/// Header field: number of the customs declaration of an export sale.
pub const CUSTOMS_NUMBER: &str = SalesInvoiceHeader::F.customs_declaration_number.name();
/// Header field: date of the customs declaration of an export sale.
pub const CUSTOMS_DATE: &str = SalesInvoiceHeader::F.customs_declaration_date.name();
/// Hidden header flag: the sale is an export of goods (`common::is_export_sale`).
pub const EXPORT_SALE: &str = SalesInvoiceHeader::F.export_sale.name();

/// Registers the document type.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    use crate::documents::legal;
    use engine::stock::MovesStock;
    m.document(SalesInvoiceType)
        .legal_paths(legal::DEAL)
        .moves_stock()
        .typed::<SalesInvoice>()
        .supply_lines(&[engine::vat::supply::SellerCap::Sells])
        .invariants()
        .based_on::<CustomerInvoice>();
}

/// «Реалізація» на підставі «Рахунку покупцю»: takes the invoice's header (the same fields) and its
/// rows (item, quantity, price, rate; the amounts are recalculated).
impl FromBasis<CustomerInvoice> for SalesInvoice {
    fn from_basis(
        basis: &DocDraft<CustomerInvoice>,
        taken: &Taken,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let (h, b) = (SalesInvoiceHeader::F, &basis.header);
        if let Some(v) = b.counterparty {
            doc.header.write(h.counterparty, v);
        }
        if let Some(v) = b.contract {
            doc.header.write(h.contract, v);
        }
        if let Some(v) = b.warehouse {
            doc.header.write(h.warehouse, v);
        }
        // Copies the invoice's «Ціни» on purpose; from now on they are set by hand.
        if let Some(v) = b.prices.vat_mode {
            doc.header.write(PricesFields::F.vat_mode, v);
            engine::meta::derived::set_manual(
                &mut doc.header,
                PricesFields::F.vat_mode.name(),
                true,
            );
        }
        if let Some(v) = b.due_date {
            doc.header.write(h.due_date, v);
        }
        if let Some(v) = b.bank_account {
            doc.header.write(h.bank_account, v);
        }
        let t = SalesInvoiceTables::F;
        *doc.rows_mut(t.goods.name()) = lines_from(&basis.tables.goods);
        *doc.rows_mut(t.services.name()) = lines_from(&basis.tables.services);
        // For an invoice without a warehouse the derived one applies, as without a base document
        // (`common::returns::WAREHOUSE_RULE`).
        Ok(taken.whole())
    }
}

/// «Реалізація товарів і послуг» — see the module documentation.
pub struct SalesInvoiceType;

impl DocumentType for SalesInvoiceType {
    /// The withdrawal rule reads the adjustments of the sale (`sales_adjustment`, field `sale`) by
    /// the reference key: «Ціну цієї реалізації змінено документом …».
    fn withdrawal_reads_referrers(&self) -> bool {
        true
    }

    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            SALES_INVOICE,
            "Реалізація товарів і послуг",
            "Реалізації товарів і послуг"
        )
.total_labels(&crate::documents::model::TradeTotals::LABELS).moves(&["stock", "settlements", "vat_events", "trade.services"])
        .capability(Cap::Supply(engine::settlements::Side::Customer))
        .capability(Cap::VatFirstEvent(engine::settlements::Side::Customer))
        .capability(Cap::GoodsSale)
        .number_prefix("РН-")
        .printable()
        .based_on(&[CUSTOMER_INVOICE])
        // A sale on the basis of an invoice for payment is the supply of that invoice.
        .capability(engine::Cap::Basis(engine::caps::BasisDeal::Sets))
        // An invoice for payment accrues nothing: the sale is the shipment, and its debt arises on
        // its own date; an invoice issued after the shipment is a normal order of paperwork.
        .base_date(BaseDate::may_precede("an invoice for payment accrues nothing the sale spends: the debt of the sale arises on the date of the shipment, whatever the date of the invoice"))
        // A sale «на підставі» an invoice for payment ships what the invoice offered to its buyer
        // (the waybill prints the invoice as its «Підстава»); the buyer is read-only while the
        // invoice is the sale's base. Goods for another buyer are shipped by a separate sale.
        .base_side(
            BaseSide::header("counterparty")
                .fixed()
                .message("Реалізацію введено на підставі «{base}», виставленого покупцеві «{expected}»: вона відвантажує товари за цим рахунком, а не «{value}»"),
        )
        .header_of::<SalesInvoiceHeader>()
        // Semantic groups; the buyer, the contract and the warehouse are the sale itself. The
        // customs declaration of an export confirms the zero VAT rate.
        .facet("Податки", &["vatMode", CUSTOMS_NUMBER, CUSTOMS_DATE])
        .facet("Розрахунки", &["bankAccount", "currency", "currencyRate", "dueDate"])
        .tables_of::<SalesInvoiceTables>()
        .totals_of::<TradeTotals>()
    }

    /// The hryvnia VAT base and VAT of a document in its contract's currency (`totals.baseUah`,
    /// `totals.vatUah`) come from the document's own supply events. The advance it offsets changes
    /// them, so they are derived again before every posting, including a group repost after the
    /// advance has changed (`common::put_uah_vat`).
    fn derive_totals(&self, ctx: &ReadCtx<'_>, doc: &mut Document) -> Result<()> {
        super::common::put_uah_vat(ctx, doc)
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        recalc_tables(ctx, doc, &[GOODS, SERVICES])?;
        let export = is_export_sale(ctx, doc)?;
        doc.header.put(EXPORT_SALE, export);
        unit_codes::normalize(doc);
        // Written only when shown, so that documents without such goods stay as they were.
        if unit_codes::shown(ctx, doc)? {
            doc.header.put(unit_codes::SHOWN, true);
        } else {
            doc.header.unset(SalesInvoiceHeader::F.unit_codes_shown);
        }
        Ok(())
    }

    /// [`Phase::Edit`]: the warnings about an export sale and about the contract terms ([`edit_warnings`]).
    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase == Phase::Edit {
            edit_warnings(ctx, doc, out)?;
        }
        Ok(())
    }

    /// [`Phase::Withdraw`] refuses while a posted «Коригування реалізації» changes the price
    /// ([`unpost_refusal`]); posting gives the warnings of п. 198.5 ПКУ that read the purchases of
    /// the goods ([`posting_warnings`]).
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Withdraw => unpost_refusal(ctx, doc),
            Phase::Commit if out.shows_warnings() => {
                out.notices(posting_warnings(ctx, doc)?);
                Ok(())
            }
            Phase::Commit | Phase::Edit => Ok(()),
        }
    }

    /// Under a blank «Оплатити до», shows the date that follows from the contract.
    fn view(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        out: &mut DocView,
    ) -> Result<()> {
        out.states(super::common::due_date_state(ctx, doc)?);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        posting::post(ctx, doc)
    }
}

/// The warning for a VAT payer about a service marked «Безоплатно».
pub const FREE_SERVICE_WARNING: &str = "послугу буде проведено як безоплатну: доходу немає, податкові зобов'язання з ПДВ з бази, не нижчої за ціну придбання послуги (п. 188.1 ПКУ), — на рахунок за призначенням: стимулювання збуту — 93, інше безоплатне надання — 949; «Сформувати ПН» складе дві податкові накладні — одержувачу з нульовою ціною і типу 15 на перевищення (п. 15 Порядку № 1307)";

/// The warnings of a sale ([`Phase::Edit`]): an export of goods without the number of the
/// customs declaration, goods sold where they lie outside the customs territory, the
/// terms of the contract.
fn edit_warnings(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    out: &mut DocChecks,
) -> Result<()> {
    let payer = ctx.is_vat_payer(&doc.org, doc.date)?;
    let not_object = |r: &Row| -> Result<bool> {
        Ok(r.read(super::model::LineFields::F.vat_rate)? == Some(engine::vat::VatRate::NotObject))
    };
    let mut exported = false;
    for r in doc.rows(GOODS) {
        exported |= !not_object(r)?;
    }
    // Applies to goods taken out of Ukraine, not to those sold where they lie abroad, which are not
    // an export.
    if exported && doc.header.is_blank(CUSTOMS_NUMBER) && payer && is_export_sale(ctx, doc)? {
        out.notice(Notice::new(
            TradeNotice::ExportCustomsNumberMissing,
            "Експорт товарів оподатковується за нульовою ставкою за умови вивезення, підтвердженого митною декларацією (пп. 195.1.1 ПКУ): вкажіть номер МД — він потрапить у податкову накладну типу 07",
        ).at(CUSTOMS_NUMBER));
    }
    // A goods row «Не є об'єктом оподаткування» means goods sold where they lie outside the customs
    // territory. They are not in the VAT return (ЗІР 101.24 № 42881, № 43591), but the compensating
    // liabilities of пп. «а» п. 198.5 stay; the accountant is told, as in «Вибуття необоротних
    // активів».
    if payer {
        for (i, row) in doc.rows(GOODS).iter().enumerate() {
            if not_object(row)? {
                out.notice(engine::vat::conditional::goods_abroad_warning(
                    engine::vat::conditional::GoodsAbroad::Goods,
                    |w| {
                        FieldError::new(
                            format!(
                                "{GOODS}[{i}].{}",
                                super::model::LineFields::F.vat_rate.name()
                            ),
                            format!("{}: {w}", super::common::row_label("Товари", i)),
                        )
                    },
                ));
            }
        }
    }
    // A service marked «Безоплатно» brings no revenue; the liabilities of the minimum base arise on
    // the expenses. The tax invoice of the recipient at the zero price is not drawn up yet.
    if payer {
        let free = crate::documents::model::SaleServiceRow::F.free_of_charge;
        for (i, row) in doc.rows(super::common::SERVICES).iter().enumerate() {
            if row.read(free)? == Some(true) {
                out.notice(Notice::on(
                    TradeNotice::FreeService,
                    FieldError::new(
                        format!("{}[{i}].{}", super::common::SERVICES, free.name()),
                        format!(
                            "{}: {FREE_SERVICE_WARNING}",
                            super::common::row_label("Послуги", i)
                        ),
                    ),
                ));
            }
        }
    }
    out.notices(unit_codes::warnings(ctx, doc)?);
    out.notices(super::common::contract_terms_warnings(ctx, doc)?);
    Ok(())
}

/// The warnings of the posting of a sale (they read the purchases of its goods) under п. 198.5 ПКУ:
/// goods without the tax credit yet, and goods bought before the registration as a VAT payer
/// (`engine::vat::compensated`). A purchase entered after the sale names the sale that must be
/// reposted (`engine.untaxed_uses_to_repost`), so the sale just posted is never stale.
fn posting_warnings(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<Notice>> {
    let mut out = Vec::new();
    // п. 198.5 ПКУ: the goods sold untaxed (`engine::vat::compensated`)
    if ctx.is_vat_payer(&doc.org, doc.date)? {
        let mut untaxed: Vec<Id> = Vec::new();
        for r in doc.rows(GOODS) {
            let rate = r.read(super::model::LineFields::F.vat_rate)?;
            if engine::vat::conditional::Use::of_supply_rate(rate).is_some()
                && let Some(item) = r.read(crate::documents::model::GoodsRow::F.item)?
            {
                untaxed.push(item.id());
            }
        }
        // For goods bought with VAT that is not yet in the tax credit, the option
        // `vat.compensatingLiabilityTiming` sets when their liabilities are charged; the accountant
        // is told.
        if let Some(n) = engine::vat::compensated::pending_credit_warning(ctx, doc, &untaxed)? {
            out.push(n.at(GOODS));
        }
        // Goods bought with VAT before the registration as a VAT payer charge nothing, against the
        // letter of абз. 1 п. 198.5 ПКУ; the accountant is told.
        if let Some(n) = engine::vat::compensated::before_registration_warning(ctx, doc, &untaxed)?
        {
            out.push(n.at(GOODS));
        }
    }
    Ok(out)
}

/// A sale whose price was lowered by a posted «Коригування реалізації» stays posted: the adjustment
/// reduces its revenue and debt and takes its «до» prices from it.
fn unpost_refusal(ctx: &dyn PostingReads, doc: &Document) -> Result<()> {
    let Some(adj) = adjustments_of(ctx, doc)?.into_iter().next() else {
        return Ok(());
    };
    let title = ctx
        .document_title(&adj.id)?
        .unwrap_or_else(|| adj.number.clone());
    Err(Error::business(format!(
        "Ціну цієї реалізації змінено документом {title}. Спершу скасуйте проведення коригування реалізації"
    )))
}

/// The document's supply lines for its tax invoice (`engine::vat::supply`): its goods and services.
impl engine::vat::supply::SupplyLines for SalesInvoice {
    fn supply_lines(
        ctx: &dyn engine::BoundedReads,
        doc: &engine::document::Document,
    ) -> engine::error::Result<Vec<engine::vat::supply::SupplyLine>> {
        engine::vat::supply::item_lines(ctx, doc, &[])
    }
}
