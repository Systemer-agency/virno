//! «Податкова накладна» as a structure: the header [`TaxInvoiceHeader`], the rows [`InvoiceTables`]
//! and the totals [`InvoiceTotals`]. The metadata of the form is generated from them; the choice
//! conditions of the counterparty and the contract are the functions of [`super::meta`].

use chrono::NaiveDate;
use engine::kinds::{Contract, Counterparty};
use engine::links::{Consolidates, TaxDocument};
use engine::meta::Condition;
use engine::prelude::*;
use engine::typed::{AnyDoc, DocFields, Link, Ref};

use crate::invoices::documents::rows::{InvoiceTables, InvoiceTotals};
use crate::invoices::queries::compensating::{USAGE_HINT, USAGE_LABEL};
use crate::model::codes::{Consolidated, CreditUsage, FirstEvent};
use crate::model::reasons::ReasonType;

engine::document_kind!(
    /// «Податкова накладна» (`vat.tax_invoice`). Posting writes `vat.invoices` (out, invoice) but
    /// no entry for the VAT amount: the document of the first event booked the liability. The
    /// exception is a tax invoice of type 14: it books its liability and, once registered, gives
    /// the tax credit.
    pub TaxInvoice = "vat.tax_invoice"
);
engine::typed_document!(TaxInvoice => header = TaxInvoiceHeader, tables = InvoiceTables, totals = InvoiceTotals);

/// The header of «Податкова накладна».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct TaxInvoiceHeader {
    /// The deal party: for type 14 only a nonresident (п. 208.2 ПКУ), filled from the contract
    /// while blank. Its role follows the type of the reason
    /// ([`crate::model::reasons::recipient_role`]: the buyer; for type 14, the nonresident supplier
    /// of the services; none when the payer itself is the recipient). The label «Отримувач
    /// (покупець)», the wording of the form, is kept for a value without a role.
    #[field(
        key,
        label = "Отримувач (покупець)",
        ctor = engine::core_catalogs::counterparty_ref(Self::F.contract.name()),
        hint = "Покупець, якому видається ПН. Для ПН типу 14 (послуги нерезидента) тут — нерезидент-постачальник. Порожнім лишається лише для ПН, отримувачем якої є сам платник (типи 03–06, 08–10, 13, 15)",
        meta = super::meta::counterparty_choices,
        party(
            by = Self::F.reason_type,
            roles = crate::model::reasons::recipient_role,
            settles
        )
    )]
    pub counterparty: Option<Ref<Counterparty>>,
    #[field(key, label = "Договір", meta = super::meta::contract_choices)]
    pub contract: Option<Ref<Contract>>,
    #[field(
        label = "Порядковий номер ПН",
        plain,
        hint = "Якщо не заповнено — цифри номера документа; за нумерацією в межах місяця (облікова політика) — наступний номер місяця"
    )]
    pub serial_number: Option<i64>,
    #[field(
        label = "Перша подія",
        default_value(json!(FirstEvent::Shipment.code()))
    )]
    pub first_event: FirstEvent,
    // The value is derived from the status of the buyer on the date, the contract and the rows
    // until the accountant changes it (`based_on::auto_reason_type`).
    #[field(
        label = "Не видається покупцю: тип причини",
        hint = "Порожньо для покупця — платника ПДВ. 02 — неплатник, 07 — експорт товарів, 14 — ви отримали послуги нерезидента, 21 — послуги нерезиденту в Україні",
        derived(
            crate::invoices::documents::derived::REASON_TYPE,
            &["counterparty", "contract", "date"]
        )
    )]
    pub reason_type: Option<ReasonType>,
    #[field(
        label = "Зведена податкова накладна",
        hint = "1, 2 — за п. 198.5, 199.1 ПКУ (типи причини 04, 06, 08–10, 13); 3 — на перевищення ціни придбання (тип 15); 4 — на безперервне (ритмічне) постачання за місяць (п. 19 Порядку № 1307)"
    )]
    pub consolidated: Option<Consolidated>,
    // The field records the use of the services of a nonresident (п. 198.5 «а», ст. 199 ПКУ): the
    // tax credit of type 14 is a credit of a purchase like any other.
    #[field(
        label = USAGE_LABEL,
        hint = USAGE_HINT,
        visible_when(Condition::field_in(Self::F.reason_type, &[ReasonType::NonresidentServices.code()]))
    )]
    pub credit_usage: Option<CreditUsage>,
    #[field(
        label = "Митна декларація: номер",
        hint = "Для експорту (тип 07): номер МД, на дату якої виникли ПЗ (п. 187.1 ПКУ)"
    )]
    pub customs_declaration_number: Option<String>,
    #[field(label = "Митна декларація: дата")]
    pub customs_declaration_date: Option<NaiveDate>,
    #[field(
        label = "Документ першої події",
        ctor = reference("document"),
        read_only,
        hint = "Заповнює програма, коли складає ПН за документом першої події"
    )]
    pub source_document: Option<Link<TaxDocument, AnyDoc>>,
    /// The documents of the first event of a consolidated tax invoice (п. 201.4 ПКУ, type 11 of
    /// the retail days): written by the generator, not a field of the form.
    #[field(no_meta, default)]
    pub source_documents: Vec<Link<Consolidates, AnyDoc>>,
    /// The goods of a row need the VIN codes or IMEI of their units
    /// ([`crate::invoices::documents::unit_codes::shown`]): shows the column «VIN / IMEI».
    #[field(label = "Товари з VIN-кодом або IMEI", read_only, hidden)]
    pub unit_codes_shown: bool,
}

impl TaxInvoiceHeader {
    /// Whether the tax invoice is drawn up by the recipient of a nonresident's services (type
    /// 14, п. 208.2 ПКУ).
    pub fn is_reverse_charge(&self) -> bool {
        self.reason_type == Some(ReasonType::NonresidentServices)
    }
}
