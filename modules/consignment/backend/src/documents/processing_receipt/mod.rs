//! «Надходження з переробки» (`consignment.processing_receipt`): the processor's report on the use
//! of our materials (ЦКУ ст. 840 ч. 1) and the act of the products and services received; the
//! products are entered at the warehouse (МР № 2 п. 3.6).
//!
//! * Дт <рахунок продукції> Кт 206: the cost of the materials of every material row (the layers at
//!   the processor, FIFO in the order of the rows), less its returnable waste; the quantity of the
//!   product goes on the first material row of the product;
//! * Дт 209 (the account of the waste) Кт 206: the returnable waste at the price of possible use
//!   (МР № 2 п. 2.13);
//! * Дт <рахунок продукції> Кт 631: the processor's services go directly to the product (Інструкція
//!   № 291, субрах. 206: «безпосередньо за дебетом рахунків, на яких ведеться облік виробів»); Дт
//!   644 Кт 631: their VAT when both are VAT payers.
//!
//! The products are valued by the issues of the same document (`Valuation::ReceiptOfIssues`): the
//! batch of a product is the document itself. The services are an incoming supply from the
//! processor (`Cap::VatInput`: the rows of the incoming tax invoice, п. 198.1, 198.6 ПКУ).

mod invariants;
mod posting;

/// Print forms of the document.
pub mod print {
    pub mod processing_receipt_act;
}

use engine::accounting::registers::vat_events::VatEventRecord;
use engine::document::BasedOnCheck;
use engine::kinds::{Contract, Counterparty, Item, Warehouse};
use engine::prelude::*;
use engine::settlements::register::SettlementRecord;
use engine::stock::MovesStock;
use engine::stock::register::StockRecord;
use engine::typed::{
    DocDraft, DocFields, DocTables, DocTotals, FromBasis, Kind, Ref, Remainder, Taken, TypedRow,
};
use engine::vat::VatRate;
use engine::vat::input::VatInput;

use super::codes::{ProcessingReceipt, ProcessingTransfer};
use super::common::{draft_rate, service_item, stock_item, stock_item_with};
use crate::model::AgentKind;
use crate::registers::AgentStockRecord;

engine::typed_document!(
    ProcessingReceipt => header = ProcessingReceiptHeader, tables = ProcessingReceiptTables, totals = ProcessingReceiptTotals
);

/// A product's item: an inventory, not a service.
fn product_item(f: FieldMeta) -> FieldMeta {
    stock_item_with(
        f,
        "«{value}» — послуга: продукція з переробки має бути запасом (не послугою)",
    )
}

/// The item of a processor's service: services only.
fn processor_service(f: FieldMeta) -> FieldMeta {
    service_item(f, "У таблиці «Послуги переробника» — лише послуги")
}

/// The line a row names (`productLine`, `materialLine`): 1 when blank.
pub(crate) fn line_or_first(line: Option<i64>) -> i64 {
    // saturate: a blank line is the first (the doc comment above)
    line.unwrap_or(1)
}

/// The header of «Надходження з переробки».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ProcessingReceiptHeader {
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
    #[field(label = "Склад", hint = "Куди оприбутковуються продукція й відходи")]
    pub warehouse: Ref<Warehouse>,
    #[field(label = "Номер звіту переробника")]
    pub processor_report_number: Option<String>,
    #[field(label = "Дата звіту переробника")]
    pub processor_report_date: Option<Date>,
}

/// A product received.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ProductLine {
    #[field(label = "Номенклатура", meta = product_item)]
    pub item: Ref<Item>,
    #[field(label = "Кількість")]
    pub qty: Qty,
}

/// A material that the processor used for the products.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct MaterialLine {
    #[field(label = "Номенклатура", meta = stock_item)]
    pub item: Ref<Item>,
    #[field(label = "Кількість")]
    pub qty: Qty,
    #[field(
        label = "Рядок продукції",
        min(1),
        default_value(serde_json::json!(1)),
        hint = "Номер рядка таблиці «Продукція», на яку витрачено сировину; порожньо — 1"
    )]
    pub product_line: Option<i64>,
}

/// A service of the processor.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ServiceLine {
    #[field(label = "Послуга", meta = processor_service)]
    pub item: Ref<Item>,
    #[field(label = "Кількість", default)]
    pub qty: Qty,
    #[field(label = "Ціна", default)]
    pub price: Price,
    #[field(label = "Сума", default, read_only)]
    pub amount: Amount,
    /// The rate of the service: derived from the item and the VAT status of the processor
    /// (`engine::vat::derive_line_rate`; п. 198.6 ПКУ).
    #[field(
        label = "Ставка ПДВ",
        hint = "Береться з картки послуги й статусу переробника; змінену вручну програма не перезаписує",
        derived(engine::vat::LINE_RATE_RULE, &["item", "counterparty", "contract"])
    )]
    pub vat_rate: Option<VatRate>,
    #[field(label = "ПДВ", default, read_only)]
    pub vat_amount: Amount,
    #[field(
        label = "Рядок продукції",
        min(1),
        default_value(serde_json::json!(1)),
        hint = "Номер рядка таблиці «Продукція», до вартості якої належить послуга; порожньо — 1"
    )]
    pub product_line: Option<i64>,
}

/// The returnable waste of a material.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct WasteLine {
    #[field(label = "Номенклатура", meta = stock_item)]
    pub item: Ref<Item>,
    #[field(label = "Кількість")]
    pub qty: Qty,
    #[field(
        label = "Ціна можливого використання",
        default,
        hint = "МР № 2 п. 2.13: відходи оцінюються за ціною можливого використання або чистою вартістю реалізації"
    )]
    pub price: Price,
    #[field(label = "Сума", default, read_only)]
    pub amount: Amount,
    #[field(
        label = "Рядок сировини",
        min(1),
        default_value(serde_json::json!(1)),
        hint = "Номер рядка таблиці «Витрачена сировина», з якої утворилися відходи; порожньо — 1"
    )]
    pub material_line: Option<i64>,
}

/// The tables of «Надходження з переробки».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct ProcessingReceiptTables {
    /// The products received.
    #[table(label = "Продукція")]
    pub products: Vec<ProductLine>,
    /// The materials that the processor used for the products.
    #[table(label = "Витрачена сировина")]
    pub materials: Vec<MaterialLine>,
    /// The services of the processor.
    #[table(label = "Послуги переробника")]
    pub services: Vec<ServiceLine>,
    /// The returnable waste.
    #[table(label = "Зворотні відходи")]
    pub waste: Vec<WasteLine>,
}

/// The totals of «Надходження з переробки».
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct ProcessingReceiptTotals {
    #[field(label = "Послуги переробника з ПДВ", default)]
    pub total: Amount,
    #[field(label = "ПДВ", default)]
    pub vat: Amount,
}

/// «Надходження з переробки».
pub struct ProcessingReceiptType;

impl DocumentType for ProcessingReceiptType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            ProcessingReceipt::CODE,
            "Надходження з переробки",
            "Надходження з переробки")
        .moves(&[
            StockRecord::CODE,
            AgentStockRecord::CODE,
            SettlementRecord::CODE,
            VatEventRecord::CODE,
        ])
        .capability(Cap::VatInput)
        // The processor sells its services: the rate of the lines follows its status.
        .capability(Cap::VatSide(engine::caps::VatSide::SUPPLIER))
        .number_prefix("НЗП-")
        .printable()
        .based_on_type::<ProcessingTransfer>()
        // The transfer only fills the processor: the services are settled by the balance of the
        // contract.
        .capability(engine::Cap::Basis(engine::caps::BasisDeal::Fills))
        // The transfer only fills the rows: the goods at the processor form one pool per contract,
        // so a document may take goods of an earlier transfer. Stock control rejects taking more
        // than is there on the document's date.
        .base_date(BaseDate::may_precede("the transfer only fills the rows: the goods at the processor are kept by the counterparty and the contract, not by the transfer, and the stock control refuses more than is there on the date"))
        // The transfer only fills the processor, the contract and the rows; the stock at the
        // processor and the settlements are kept by the counterparty and contract of the receipt.
        .base_side_none("the transfer only fills the processor, the contract and the rows; the stock at the processor and the settlements are booked by the counterparty and the contract of the receipt")
        .header_of::<ProcessingReceiptHeader>()
        .tables_of::<ProcessingReceiptTables>()
        .totals_of::<ProcessingReceiptTotals>()
    }

    /// «На підставі» a transfer: the materials of the transfer as the materials used.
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
                .reason("Надходження з переробки складається за проведеною передачею в переробку")
        })
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let t = ProcessingReceiptTables::F;
        let s = ServiceLine::F;
        let prices = posting::service_prices(ctx, doc)?;
        let rates = engine::vat::VatRates::on(ctx, doc.date)?;
        let (mut total, mut vat_total) = (Amount::ZERO, Amount::ZERO);
        let mut services = std::mem::take(doc.rows_mut(t.services.name()));
        let mut lines = Vec::with_capacity(services.len());
        for row in services.iter_mut() {
            // The row's rate is derived (`engine::vat::derive_line_rate`).
            let (rate, _) = draft_rate(ctx, &rates, row, s.vat_rate, s.item)?;
            let amount =
                // saturate: a blank field of a draft counts as zero, as in the form and in the
                // recalculation
                row.read(s.price)?.unwrap_or_default() * row.read(s.qty)?.unwrap_or_default();
            lines.push((amount, rate));
        }
        // The VAT of each rate is computed on the total amount at that rate, over the rows.
        for ((row, (amount, _)), (vat, gross)) in services
            .iter_mut()
            .zip(&lines)
            .zip(prices.vats_of(&rates, &lines))
        {
            let amount = *amount;
            row.write(s.amount, amount);
            row.write(s.vat_amount, vat);
            total += gross;
            vat_total += vat;
        }
        *doc.rows_mut(t.services.name()) = services;
        // A blank «Рядок продукції» / «Рядок сировини» means line 1, the field's `default_value`
        // (`posting::line_or_first`).
        let w = WasteLine::F;
        for row in doc.rows_mut(t.waste.name()).iter_mut() {
            let amount =
                // saturate: a blank field of a draft counts as zero, as in the form and in the
                // recalculation
                row.read(w.price)?.unwrap_or_default() * row.read(w.qty)?.unwrap_or_default();
            row.write(w.amount, amount);
        }
        let totals = ProcessingReceiptTotals::F;
        doc.totals.write(totals.total, total);
        doc.totals.write(totals.vat, vat_total);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        posting::post(ctx, doc)
    }
}

/// The input VAT of a receipt from processing: the services of the processor (п. 198.1, 198.6
/// ПКУ).
fn input_vat(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<VatInput> {
    let prices = posting::service_prices(ctx, doc)?;
    let rates = engine::vat::VatRates::on(ctx, doc.date)?;
    let s = ServiceLine::F;
    let mut rows = Vec::new();
    let (mut gross_total, mut vat_total) = (Amount::ZERO, Amount::ZERO);
    let source = doc.rows(ProcessingReceiptTables::F.services.name());
    let mut lines = Vec::with_capacity(source.len());
    for r in source {
        let (rate, _) = draft_rate(ctx, &rates, r, s.vat_rate, s.item)?;
        // saturate: a blank field of a draft counts as zero, as in the form and in the
        // recalculation
        lines.push((r.read(s.amount)?.unwrap_or_default(), rate));
    }
    // The VAT of each rate is computed on the total amount at that rate, over the rows.
    for ((r, (_, rate)), (vat, gross)) in source
        .iter()
        .zip(&lines)
        .zip(prices.vats_of(&rates, &lines))
    {
        let rate = *rate;
        let mut row = r.clone();
        row.write(s.amount, gross - vat);
        row.write(s.vat_amount, vat);
        if let Some(rate) = rate {
            row.write(s.vat_rate, rate);
        }
        rows.push(row);
        gross_total += gross;
        vat_total += vat;
    }
    Ok(VatInput {
        rows,
        gross: gross_total,
        vat: vat_total,
    })
}

/// Registers the document type with its print form and the rows of its input VAT.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(ProcessingReceiptType)
        .print(print::processing_receipt_act::ProcessingReceiptAct)
        .typed::<ProcessingReceipt>()
        .invariants()
        .based_on::<ProcessingTransfer>()
        // The stock of the core leaves for the agent (or returns from it), so this is a legal
        // operation of the stock mirror.
        .moves_stock()
        // The receipt from processing (the services of the processor, 631) moves the settlements of
        // the core.
        .legal_paths(engine::settlements::register::RULES);
    // The rows of the supplier's tax invoice that carry its input VAT (`engine::vat::input`). By
    // the capability `VAT_INPUT` the document is also a legal operation of the rule of mod-vat
    // (D06): the fee of an agent or a processor who is not a VAT payer gives no input VAT (п. 198.6
    // ПКУ).
    let rows: engine::vat::input::InputRows = input_vat;
    m.contribute::<engine::vat::input::VatInputRows>(
        engine::app::ByDocType::of::<ProcessingReceipt>(rows),
    );
}

/// «Надходження з переробки» на підставі «Передачі в переробку»: the processor, the contract,
/// the warehouse and the materials of the transfer, each spent on the first product.
impl FromBasis<ProcessingTransfer> for ProcessingReceipt {
    fn from_basis(
        basis: &DocDraft<ProcessingTransfer>,
        taken: &Taken,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let f = ProcessingReceiptHeader::F;
        super::processing_transfer::copy_deal(basis, doc, f.counterparty, f.contract, f.warehouse);
        super::processing_transfer::copy_materials(
            basis,
            doc,
            ProcessingReceiptTables::F.materials,
            |row| row.write(MaterialLine::F.product_line, 1),
        );
        Ok(taken.whole())
    }
}
