//! «Вхідний розрахунок коригування» as a structure: the header [`IncomingTaxAdjustmentHeader`], the
//! rows [`InvoiceTables`] and the totals [`InvoiceTotals`]. The form metadata is generated from
//! them.

use chrono::NaiveDate;
use engine::kinds::{Contract, Counterparty};
use engine::links::{Corrects, TaxDocument};
use engine::prelude::*;
use engine::typed::{AnyDoc, DocFields, Kind, Link, Ref};

use crate::invoices::documents::incoming_tax_invoice::{
    IncomingTaxInvoice, IncomingTaxInvoiceHeader,
};
use crate::invoices::documents::rows::{InvoiceTables, InvoiceTotals};
use crate::model::codes::{ADJUSTMENT_KINDS_IN, AdjustmentKind, AdjustmentReason};

engine::document_kind!(
    /// «Вхідний розрахунок коригування» (`vat.incoming_tax_adjustment`): an adjustment of
    /// a supplier's tax invoice registered in ЄРПН. A decrease reduces the tax credit in the
    /// period of its registration: Dt 644 Ct 641; an increase adds to it: Dt 641 Ct 644.
    pub IncomingTaxAdjustment = "vat.incoming_tax_adjustment"
);
engine::typed_document!(IncomingTaxAdjustment => header = IncomingTaxAdjustmentHeader, tables = InvoiceTables, totals = InvoiceTotals);

/// The header of «Вхідний розрахунок коригування».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct IncomingTaxAdjustmentHeader {
    #[field(
        key,
        label = "Вхідна податкова накладна, що коригується",
        // A reference as the hand-written field had it (no `refKind`).
        ctor = reference(<IncomingTaxInvoice as Kind>::CODE),
        meta = super::adjusted_invoice_choices
    )]
    pub tax_invoice: Link<Corrects, IncomingTaxInvoice>,
    #[field(
        label = "Вид коригування",
        ctor = enumeration(ADJUSTMENT_KINDS_IN),
        default_value(json!(AdjustmentKind::Decrease.code())),
        hint = "РК на зменшення реєструє в ЄРПН покупець, тобто наше підприємство"
    )]
    pub kind: AdjustmentKind,
    #[field(
        label = "Причина коригування",
        default_value(json!(AdjustmentReason::Return.code()))
    )]
    pub reason: AdjustmentReason,
    #[field(
        key,
        label = "Постачальник",
        fill_from(Self::F.tax_invoice, IncomingTaxInvoiceHeader::F.counterparty),
        party(role = SUPPLIER, settles)
    )]
    pub counterparty: Ref<Counterparty>,
    #[field(key, label = "Договір", meta = super::incoming_adjustment_contract)]
    pub contract: Option<Ref<Contract>>,
    #[field(key, label = "Номер РК постачальника")]
    pub supplier_number: String,
    #[field(key, label = "Дата складання РК")]
    pub supplier_date: NaiveDate,
    #[field(
        label = "Дата отримання РК",
        hint = "Для РК на зменшення: реєстрація в ЄРПН — протягом 15 календарних днів з дати отримання (18 днів у період воєнного стану; п. 201.10, п. 89 підрозд. 2 розд. XX ПКУ). Якщо не заповнено — дата складання",
        derived(
            crate::invoices::documents::derived::RECEIVED_DATE,
            &["supplierDate", "kind"]
        )
    )]
    pub received_date: Option<NaiveDate>,
    // Defaults to the date of the document until the accountant changes it.
    #[field(
        label = "Дата реєстрації в ЄРПН",
        hint = "Поки документ не записано — дата документа; потім — та, що записана. Перенесення податкового кредиту на інший період змінює дату документа, а не дату реєстрації",
        derived(crate::invoices::documents::derived::REGISTRATION_DATE, &["date"])
    )]
    pub registration_date: Option<NaiveDate>,
    #[field(
        label = crate::invoices::documents::incoming_tax_invoice::SUSPENDED_FROM_LABEL,
        hint = crate::invoices::documents::incoming_tax_invoice::SUSPENDED_FROM_HINT
    )]
    pub suspended_from: Option<NaiveDate>,
    #[field(
        key,
        label = "Документ-підстава коригування",
        ctor = reference("document"),
        read_only,
        hint = "Заповнюється, коли розрахунок коригування реєструють на підставі повернення постачальнику"
    )]
    pub source_document: Option<Link<TaxDocument, AnyDoc>>,
    /// A registration of a supplier's document does not show the «VIN / IMEI» column of the rows
    /// ([`crate::invoices::documents::rows::InvoiceRow`]): the codes are a detail of the seller's
    /// tax invoice (пп. «е» п. 201.1 ПКУ), not of the buyer's credit. Never set.
    #[field(label = "Товари з VIN-кодом або IMEI", read_only, hidden)]
    pub unit_codes_shown: bool,
}
