//! «Розрахунок коригування» as a structure: the header [`TaxAdjustmentHeader`], the rows
//! [`AdjustmentTables`] and the totals [`InvoiceTotals`]. The metadata of the form is generated
//! from them.

use chrono::NaiveDate;
use engine::kinds::{Contract, Counterparty};
use engine::links::{Corrects, TaxDocument};
use engine::prelude::*;
use engine::typed::{AnyDoc, DocFields, Kind, Link, Ref};

use crate::invoices::documents::rows::{AdjustmentTables, InvoiceTotals};
use crate::invoices::documents::tax_invoice::{TaxInvoice, TaxInvoiceHeader};
use crate::model::codes::{AdjustmentKind, AdjustmentReason};

engine::document_kind!(
    /// «Розрахунок коригування» (`vat.tax_adjustment`). An increase books nothing, because the
    /// document that raised the price or the quantity has already booked its liability (an
    /// adjustment to a tax invoice of a nonresident's services is the exception). A decrease leaves
    /// the VAT on Dt 643 («ПЗ не підтверджені», booked by the return / refund) until the buyer
    /// registers the adjustment in ЄРПН; Dt 641 Ct 643 is dated with that registration date (see
    /// [`super::decrease_entry`]).
    pub TaxAdjustment = "vat.tax_adjustment"
);
engine::typed_document!(TaxAdjustment => header = TaxAdjustmentHeader, tables = AdjustmentTables, totals = InvoiceTotals);

/// The header of «Розрахунок коригування».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct TaxAdjustmentHeader {
    #[field(
        label = "Податкова накладна, що коригується",
        // A reference as the hand-written field had it (no `refKind`).
        ctor = reference(<TaxInvoice as Kind>::CODE),
        meta = super::adjusted_invoice_choices
    )]
    pub tax_invoice: Option<Link<Corrects, TaxInvoice>>,
    #[field(
        label = "Вид коригування",
        default_value(json!(AdjustmentKind::Decrease.code())),
        hint = "РК на зменшення реєструє в ЄРПН покупець"
    )]
    pub kind: AdjustmentKind,
    #[field(
        label = "Причина коригування",
        default_value(json!(AdjustmentReason::Return.code()))
    )]
    pub reason: AdjustmentReason,
    /// The recipient of the adjusted tax invoice is the deal party. Its role is that of the
    /// recipient of that tax invoice, which depends on the reason type
    /// ([`crate::model::reasons::recipient_role`]: the buyer; for type 14, the nonresident
    /// supplier; none when the payer itself is the recipient).
    #[field(
        key,
        label = "Отримувач (покупець)",
        hint = "Той самий, що в податковій накладній",
        fill_from(Self::F.tax_invoice, TaxInvoiceHeader::F.counterparty),
        party(
            via = Self::F.tax_invoice,
            by = TaxInvoiceHeader::F.reason_type,
            roles = crate::model::reasons::recipient_role,
            settles
        )
    )]
    pub counterparty: Option<Ref<Counterparty>>,
    #[field(key, label = "Договір", meta = crate::invoices::documents::common::adjustment_contract)]
    pub contract: Option<Ref<Contract>>,
    #[field(
        label = "Порядковий номер РК",
        plain,
        hint = "Якщо не заповнено — цифри номера документа"
    )]
    pub serial_number: Option<i64>,
    #[field(
        label = "Документ-підстава коригування",
        ctor = reference("document"),
        read_only,
        hint = "Заповнює програма, коли складає розрахунок коригування за документом повернення чи зміни ціни"
    )]
    pub source_document: Option<Link<TaxDocument, AnyDoc>>,
    /// The adjusted tax invoice is redundant: it was drawn up on an operation that another tax
    /// invoice covers (Порядок № 1307 п. 25: «тип причини 20»). The adjustment decreases it in full
    /// and books nothing, and both it and the tax invoice stay out of every period's return,
    /// regardless of the month of the adjustment.
    #[field(
        key,
        label = "Зайво складена ПН (тип причини 20)",
        default_value(json!(false)),
        hint = "Податкову накладну складено на операцію, на яку складено іншу (правильну) накладну — наприклад, датою відвантаження, хоча першою подією була оплата (п. 25 Порядку № 1307). РК реєструє покупець, проводок він не дає; зайва ПН і цей РК у декларацію не йдуть",
        facet = "Підстава"
    )]
    pub redundant: bool,
    #[field(
        label = "Правильно складена ПН",
        ctor = reference(<TaxInvoice as Kind>::CODE),
        meta = super::adjusted_invoice_choices,
        hint = "Податкова накладна, складена й зареєстрована на ту саму операцію: її дата й номер ідуть в інформаційне поле РК (п. 25 Порядку № 1307)",
        facet = "Підстава"
    )]
    pub correct_invoice: Option<Link<Corrects, TaxInvoice>>,
    /// The adjusted tax invoice was drawn up in the previous program, before the start of
    /// accounting. It is the tax invoice on the advance of the opening balances, and the row of
    /// «Введення залишків» holds its rate, number and date. Its number and date name it in the
    /// adjustment (графи HPODNUM, HPODFILL of J1201216; Порядок № 1307 п. 21) instead of
    /// [`Self::tax_invoice`]; one of the two is filled.
    #[field(
        label = "Номер ПН попередньої програми",
        hint = "Лише якщо ПН, що коригується, складено до початку обліку в програмі: її порядковий номер у ЄРПН",
        facet = "Підстава"
    )]
    pub previous_invoice_number: Option<String>,
    #[field(
        label = "Дата ПН попередньої програми",
        hint = "Дата складання ПН попередньої програми, що коригується",
        facet = "Підстава"
    )]
    pub previous_invoice_date: Option<NaiveDate>,
    /// Set when the goods of a row need the VIN codes or IMEI of their units
    /// ([`crate::invoices::documents::unit_codes::shown`]); it shows the column «VIN / IMEI» (the
    /// same field as on the tax invoice).
    #[field(label = "Товари з VIN-кодом або IMEI", read_only, hidden)]
    pub unit_codes_shown: bool,
}
