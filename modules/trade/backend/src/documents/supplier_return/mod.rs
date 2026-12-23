//! «Повернення товарів постачальнику» (`trade.supplier_return`): goods are written off at cost by
//! costing requests Dt 631 Ct 281; VAT Dt 631 Ct 644; the difference between the return price and
//! the cost is booked by the calculator `trade.return_diff`
//! ([`crate::calculators::trade_return_diff::ReturnPriceDifference`]: Dt 631 Ct 719 or Dt 949 Ct
//! 631); returns above the debt become an advance issued (Dt 371 Ct 631); `settlements` (−,
//! supplier), `vat_events` (in, return; `attrs.creditAsAdvance` when the money paid for the
//! returned goods is credited as the payment for future supplies, and the first event of purchases
//! then rises again by it).
//!
//! For foreign-currency contracts the costing requests debit the debt 632 with the currency amount
//! of the row (`attrs.drCurrency`): the goods go back at cost, without the clearing account 949.
//! The return price takes the rate of the receipt (the goods are a non-monetary item, НП(С)БО 21
//! п. 7 «б»), so the calculator books only the price difference (719 / 949). The part of the debt
//! reduction that arises from the rate (the book value of the settled debt, revalued at a balance
//! date, or the claim at the rate of the day on an overpayment) is an exchange difference booked by
//! the posting: Dt 632 Ct 714 or Dt 945 Ct 632 (НП(С)БО 21 п. 4, 8). Without a receipt the return
//! price takes the rate of the document.
//!
//! The posting is in `posting.rs`. The print form «Накладна на повернення» is the one of
//! `trade.customer_return`.

mod invariants;
pub mod model;
pub(crate) mod posting;

use std::collections::BTreeMap;

use engine::document::Phase;
use engine::format;
use engine::prelude::*;
use engine::typed::{DocDraft, FromBasis, Remainder, Taken, TypedRow};

use super::codes::{PURCHASE_RECEIPT, SUPPLIER_RETURN};
use super::common::{
    GOODS, ReturnBase, fill_prices_from_base, fill_return_from_base, forced_vat_mode_states,
    non_payer_supplier_warning, recalc_tables, return_price_warnings, row_index, row_label,
};
use super::model::TradeTotals;
use super::purchase_receipt::PurchaseReceipt;
use crate::rules::TradeNotice;
use engine::notice::Notice;
pub use model::{SupplierReturn, SupplierReturnHeader, SupplierReturnTables};

/// Attribute of costing requests of supplier returns read by the price-difference calculator.
pub const RETURN_ATTR: &str = "tradeReturn";

/// Attribute of the costing requests of supplier returns: the batch (receipt) to write off,
/// the costing protocol of the core.
pub use engine::stock::BATCH as BATCH_ATTR;

/// Registers the document type.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    use crate::documents::legal;
    use engine::stock::MovesStock;
    m.document(SupplierReturnType)
        .legal_paths(legal::DEAL)
        .legal_path(legal::FX_DIFFERENCE)
        .moves_stock()
        .typed::<SupplierReturn>()
        .invariants()
        .based_on::<PurchaseReceipt>()
        .basis_field::<PurchaseReceipt, _>(
            SupplierReturnHeader::F.receipt,
            &[SupplierReturnTables::F
                .goods
                .column(model::SupplierReturnGoodsRow::F.item)],
        );
}

/// «Повернення постачальнику» на підставі «Надходження»: takes the supplier, the contract, the
/// warehouse and the VAT mode of the receipt and its goods left to return
/// (`common::fill_return_from_base`). The same factory fills a return whose receipt the user
/// chooses in the field «Надходження», and serves the command «Заповнити за надходженням» (the type
/// handle's `basis_field`).
impl FromBasis<PurchaseReceipt> for SupplierReturn {
    fn from_basis(
        basis: &DocDraft<PurchaseReceipt>,
        taken: &Taken,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let h = &basis.header;
        let base = ReturnBase {
            doc: &basis.doc,
            counterparty: h.counterparty,
            contract: h.contract,
            vat_mode: h.prices.vat_mode,
            goods: &basis.tables.goods,
        };
        // The warehouse is derived: of the receipt, else the default one
        // (`common::returns::WAREHOUSE_RULE`).
        fill_return_from_base(ctx, &base, taken, doc, SUPPLIER_RETURN)
    }
}

/// The receipt in a return's «Надходження» field.
fn receipt_of(doc: &Document) -> Result<Option<Id>> {
    Ok(doc
        .header
        .read(SupplierReturnHeader::F.receipt)?
        .map(|r| r.id()))
}

/// «Повернення товарів постачальнику» — see the module documentation.
pub struct SupplierReturnType;

impl DocumentType for SupplierReturnType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            SUPPLIER_RETURN,
            "Повернення товарів постачальнику",
            "Повернення товарів постачальникам"
        )
.total_labels(&crate::documents::model::TradeTotals::LABELS)
        .moves(&["stock", "settlements", "vat_events"])
        .capability(Cap::SupplyReturn(engine::settlements::Side::Supplier))
        .capability(Cap::VatSide(engine::caps::VatSide::SUPPLIER))
        .number_prefix("ПВ-")
        .printable()
        .based_on(&[PURCHASE_RECEIPT])
        // A return settles the deal of the receipt it returns.
        .capability(engine::Cap::Basis(engine::caps::BasisDeal::Sets))
        // A return gives back the goods of its receipt, so it cannot be dated before the receipt;
        // the error is on «Надходження», where another receipt is picked.
        .base_date(
            BaseDate::consumes("повертають товари, отримані цим надходженням")
                .field("receipt")
                .message("Документ «{base}» пізніший за дату повернення {date}. Оберіть документ надходження не пізніше {date} або змініть дату повернення."),
        )
        // A return «на підставі» a receipt returns that very supply, to its supplier under its
        // contract (the base prints as «Підстава» of the return waybill, and the return's incoming
        // adjustment looks for the incoming tax invoice of the base); the supplier and the contract
        // are read-only while the receipt is its base document.
        .base_side(
            BaseSide::header("counterparty")
                .fixed()
                .message("Повернення введено на підставі «{base}», де постачальник — «{expected}»: воно повертає товари саме цього надходження, а не «{value}»"),
        )
        .base_side(
            BaseSide::header("contract")
                .fixed()
                .message("Повернення має бути за тим самим договором, що й {base}: «{expected}», а не «{value}»"),
        )
        .command(
            DocumentCommand::new(crate::usecases::BASIS_FILL, "Заповнити за надходженням")
                .hint("Рядки — товари надходження, ще не повернуті постачальнику, за цінами надходження; наявні рядки замінюються (Alt+F)")
                .needs(&["receipt"]),
        )
        .header_of::<SupplierReturnHeader>()
        // Semantic groups; the supplier, the contract and the warehouse are the return itself, the
        // receipt is its basis.
        .facet("Підстава", &["receipt", "reason"])
        .facet("Податки", &["vatMode"])
        .facet("Розрахунки", &["currency", "currencyRate", "creditAsAdvance"])
        .tables_of::<SupplierReturnTables>()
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
        fill_prices_from_base(ctx, doc, SUPPLIER_RETURN)?;
        recalc_tables(ctx, doc, &[GOODS])
    }

    /// The warnings of the return ([`Phase::Edit`]): a supplier who is not a VAT payer, goods not
    /// from the batch of the receipt, the prices against the base document; there is nothing to
    /// reject on posting or withdrawing.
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
        out.notices(non_payer_supplier_warning(ctx, doc)?);
        out.notices(other_batch_warnings(ctx, doc)?);
        out.notices(return_price_warnings(ctx, doc, SUPPLIER_RETURN)?);
        // Warns about a missing NBU rate on the date with the very text that posting rejects with.
        out.notices(super::common::currency_rate_warning(ctx, doc)?);
        Ok(())
    }

    /// On posting: the terms of the adjustments to the supplier's tax invoices
    /// ([`tax_invoice_term_warnings`]; they read the registrations of other documents).
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase == Phase::Commit && out.shows_warnings() {
            out.notices(tax_invoice_term_warnings(ctx, doc)?);
            out.notices(super::common::reverse_charge_warning(ctx, doc)?);
        }
        Ok(())
    }

    fn view(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        out: &mut DocView,
    ) -> Result<()> {
        out.states(forced_vat_mode_states(ctx, doc)?);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        posting::post(ctx, doc)
    }
}

/// The VAT module's warnings on the adjustments to the supplier's tax invoices of the receipt that
/// the return gives goods back from (its field «Надходження», or else its base): a tax invoice
/// older than 1095 days on the date of the return, or one whose adjustment must be registered
/// before the usual term. An adjustment to the former «не може бути зареєстрований … пізніше 1095
/// календарних днів з дати складання податкової накладної» (п. 192.1 абз. 2 ПКУ); the tax service
/// holds such a return to be a supply of the buyer (ЗІР 101.15 № 44888, an auxiliary source), while
/// the program reduces the tax credit by line 15 (an open question). The texts and the term come
/// from the VAT module (`engine::ports::PurchaseTaxInvoices`).
fn tax_invoice_term_warnings(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<Notice>> {
    let Some(receipt) = receipt_of(doc)?.or(doc.based_on) else {
        return Ok(Vec::new());
    };
    let Some(invoices) = ctx.port::<dyn engine::ports::PurchaseTaxInvoices>() else {
        return Ok(Vec::new());
    };
    invoices.return_warnings(ctx, &receipt, doc.date)
}

/// Warnings for a posted return whose goods were not all taken from the batch of its receipt: the
/// batch was already sold or written off, so the rest was valued by the inventory method and the
/// difference went to 719 / 949.
fn other_batch_warnings(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<Notice>> {
    let Some(receipt) = receipt_of(doc)? else {
        return Ok(Vec::new());
    };
    if !doc.is_posted() {
        return Ok(Vec::new());
    }
    let wanted = receipt.to_string();
    let mut other: BTreeMap<i64, Qty> = BTreeMap::new();
    let mut any_batch = false;
    for m in ctx.recorder_movements(&doc.id)? {
        if m.register != "stock" || m.sign >= 0 || m.source == "primary" {
            continue;
        }
        match m.row.dim("batch") {
            Some(b) if b == wanted => any_batch = true,
            Some(_) => {
                *other.entry(m.line_no).or_insert(Qty::ZERO) += m
                    .row
                    .qty(engine::stock::register::StockRecord::F.qty.name())?
            }
            None => {}
        }
    }
    // The average method keeps no batches, so there is nothing to report.
    if !any_batch && other.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for (line, qty) in other {
        let i = row_index(line);
        out.push(Notice::on(TradeNotice::ReturnFromOtherBatch, FieldError::new(
            format!("goods[{i}].qty"),
            format!(
                "{}: {} од. уже немає в партії надходження — їх списано за методом оцінки запасів, різницю віднесено на 719 / 949",
                row_label("Товари", i),
                format::qty(qty)
            ),
        )));
    }
    Ok(out)
}
