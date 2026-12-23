//! Register `vat.invoices`: amounts of issued and received tax invoices and adjustments by VAT
//! rate. It is written by the module's documents and read by the declaration, the controls and the
//! reports.
//!
//! * `direction` = `OUT` (issued tax invoices / adjustments) or `IN` (registered incoming);
//! * `kind` = `INVOICE` or `ADJUSTMENT`; an adjustment that decreases liabilities is an expense
//!   movement (`sign = −1`), everything else is a receipt;
//! * `rate` — VAT rate code (`20`, `14`, `7`, `0_export`, `0_domestic`, `EXEMPT`);
//! * `basis` — `SHIPMENT` / `PAYMENT` (first event), `OTHER` (not a first-event invoice),
//!   `NON_BUSINESS` (п. 198.5, 199.1 ПКУ: lines 4.x of the return), `MIN_BASE` (п. 188.1),
//!   `REVERSE_CHARGE` (services of a nonresident, п. 208.2: lines 6.1 and 13.1).
//!
//! The record is the structure [`VatInvoiceRecord`]: the definition of the register is generated
//! from it, the documents write it, the readers of the module read their rows back as it.

use engine::kinds::{Contract, Counterparty};
use engine::prelude::*;
use engine::typed::{FieldEnum, Ref, RegisterRecord};
use engine::vat::VatRate;

use crate::domain::rows::RateSums;
use crate::model::codes::FirstEvent;

/// The direction of a document (the dimension `direction`): issued documents are the tax
/// liabilities, and registered incoming ones are the tax credit (п. 201.1, 198.6 ПКУ).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InvoiceDirection {
    #[value(code = "OUT", label = "Видані (податкові зобов'язання)")]
    Out,
    #[value(code = "IN", label = "Отримані (податковий кредит)")]
    In,
}

/// The kind of a document (the dimension `kind`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InvoiceKind {
    #[value(code = "INVOICE", label = "Податкова накладна")]
    Invoice,
    #[value(code = "ADJUSTMENT", label = "Розрахунок коригування")]
    Adjustment,
}

engine::labelled_codes!(InvoiceKind, "VatInvoiceKind");

/// What the liabilities of a tax invoice arise from (the dimension `basis`,
/// [`crate::invoices::documents::common::invoice_basis`]): the first event of a supply (п. 187.1
/// ПКУ), a tax invoice without one, and the special lines of the return (наказ № 21 у ред.
/// наказу № 400).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InvoiceBasis {
    #[value(code = "SHIPMENT", label = "Відвантаження (перша подія, п. 187.1 ПКУ)")]
    Shipment,
    #[value(code = "PAYMENT", label = "Оплата (перша подія, п. 187.1 ПКУ)")]
    Payment,
    #[value(code = "OTHER", label = "Інша підстава (без першої події)")]
    Other,
    #[value(
        code = "NON_BUSINESS",
        label = "Нарахування податкових зобов'язань за п. 198.5, 199.1 ПКУ"
    )]
    NonBusiness,
    #[value(
        code = "MIN_BASE",
        label = "Мінімальна база оподаткування (п. 188.1 ПКУ)"
    )]
    MinBase,
    #[value(
        code = "REVERSE_CHARGE",
        label = "Послуги нерезидента в Україні (п. 208.2 ПКУ)"
    )]
    ReverseCharge,
}

impl InvoiceBasis {
    /// The basis of a tax invoice from its first event (`OTHER` if the first event is blank).
    pub const fn of_first_event(event: Option<FirstEvent>) -> Self {
        match event {
            Some(FirstEvent::Shipment) => InvoiceBasis::Shipment,
            Some(FirstEvent::Payment) => InvoiceBasis::Payment,
            Some(FirstEvent::Other) | None => InvoiceBasis::Other,
        }
    }
}

/// A record of `vat.invoices`: the base and the VAT of one rate of a tax document for a
/// counterparty and contract, with its direction, kind and basis.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "vat.invoices",
    label = "Податкові накладні та розрахунки коригування",
    turnover
)]
pub struct VatInvoiceRecord {
    #[dim(label = "Контрагент")]
    pub counterparty: Option<Ref<Counterparty>>,
    #[dim(label = "Договір")]
    pub contract: Option<Ref<Contract>>,
    #[dim(label = "Напрям")]
    pub direction: InvoiceDirection,
    #[dim(label = "Вид документа")]
    pub kind: InvoiceKind,
    #[dim(label = "Ставка ПДВ")]
    pub rate: VatRate,
    #[dim(label = "Підстава")]
    pub basis: InvoiceBasis,
    /// The volume of supply without VAT (графа 10 ПН).
    #[resource(label = "Обсяг без ПДВ")]
    pub base: Amount,
    #[resource(label = "ПДВ")]
    pub vat: Amount,
}

pub const REGISTER: &str = VatInvoiceRecord::CODE;

pub fn register_def() -> RegisterDef {
    VatInvoiceRecord::register_def()
}

/// Movement description common to the documents.
#[derive(Debug, Clone, Copy)]
pub struct InvoiceMovement {
    pub counterparty: Option<Ref<Counterparty>>,
    pub contract: Option<Ref<Contract>>,
    pub direction: InvoiceDirection,
    pub kind: InvoiceKind,
    pub basis: InvoiceBasis,
    /// `false` for adjustments that decrease liabilities.
    pub positive: bool,
}

/// One register movement per VAT rate, in the order of the rates ([`RateSums`] of
/// [`crate::domain::rows::sums_by_vat_rate`]).
pub fn movements(m: &InvoiceMovement, sums: &[(VatRate, RateSums)]) -> Vec<RegMovement> {
    sums.iter()
        .filter(|(_, s)| !s.base.is_zero() || !s.vat.is_zero())
        .map(|(rate, s)| {
            let record = VatInvoiceRecord {
                counterparty: m.counterparty,
                contract: m.contract,
                direction: m.direction,
                kind: m.kind,
                rate: *rate,
                basis: m.basis,
                base: s.base,
                vat: s.vat,
            };
            if m.positive {
                record.receipt()
            } else {
                record.expense()
            }
        })
        .collect()
}

/// The movements `IN` (the tax credit) of a counterparty and contract.
pub fn credit_filter(
    counterparty: Option<Ref<Counterparty>>,
    contract: Option<Ref<Contract>>,
) -> DimFilter {
    let r = VatInvoiceRecord::F;
    DimFilter::new()
        .dim(r.direction, &InvoiceDirection::In)
        .dim_opt(r.counterparty, counterparty.as_ref())
        .dim_opt(r.contract, contract.as_ref())
}

/// The base plus the VAT of a row of the register.
pub fn gross_of(row: &RegRow) -> Result<Amount> {
    let r = VatInvoiceRecord::F;
    Ok(row.amount(r.base.name())? + row.amount(r.vat.name())?)
}
