//! «Вхідна податкова накладна» as a structure: the header [`IncomingTaxInvoiceHeader`], the rows
//! [`IncomingInvoiceTables`] and the totals [`InvoiceTotals`]. The form metadata is generated from
//! them.

use chrono::NaiveDate;
use engine::caps::refs::SupplySupplier;
use engine::core_catalogs::SUPPLIER_SIDE;
use engine::kinds::{Contract, Counterparty};
use engine::links::TaxDocument;
use engine::meta::ValueOutcome;
use engine::typed::{ByCap, DocFields, Link, Ref};

use crate::invoices::documents::rows::{IncomingInvoiceTables, InvoiceTotals};
use crate::invoices::queries::compensating::{USAGE_HINT, USAGE_LABEL};
use crate::model::codes::CreditUsage;

/// The label of the date the registration of the supplier's document in ЄРПН was suspended from.
pub const SUSPENDED_FROM_LABEL: &str = "Реєстрацію зупинено з";
/// The hint of [`SUSPENDED_FROM_LABEL`]: the days of the suspension lengthen the right to the tax
/// credit (п. 198.6 ПКУ).
pub const SUSPENDED_FROM_HINT: &str = "Якщо реєстрацію документа постачальника в ЄРПН зупиняли (п. 201.16 ПКУ): дата зупинення. Коли накладну зареєструють за рішенням, вкажіть «Дату реєстрації в ЄРПН». Дні зупинення (з дати зупинення до дня перед реєстрацією) подовжують строк права на податковий кредит (п. 198.6 ПКУ)";

engine::document_kind!(
    /// «Вхідна податкова накладна» (`vat.incoming_tax_invoice`). Confirms the tax
    /// credit: Dt 641 (ПДВ) Ct 644 (counterparty, contract) + `vat.invoices` (in, invoice). The
    /// amount is checked against the first event of purchases (`vat_events` in).
    pub IncomingTaxInvoice = "vat.incoming_tax_invoice"
);
engine::typed_document!(IncomingTaxInvoice => header = IncomingTaxInvoiceHeader, tables = IncomingInvoiceTables, totals = InvoiceTotals);

/// The header of «Вхідна податкова накладна». The supplier and the contract are
/// filled from the purchase (its deal party `counterparty` and its `contract`).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct IncomingTaxInvoiceHeader {
    #[field(
        key,
        label = "Постачальник",
        ctor = engine::core_catalogs::counterparty_ref(Self::F.contract.name()),
        fill_from(Self::F.purchase, Self::F.counterparty),
        party(role = SUPPLIER, settles)
    )]
    pub counterparty: Ref<Counterparty>,
    #[field(
        key,
        label = "Договір",
        ctor = engine::core_catalogs::contract_ref(Self::F.counterparty.name(), SUPPLIER_SIDE),
        fill_from(Self::F.purchase, Self::F.contract)
    )]
    pub contract: Option<Ref<Contract>>,
    /// Any purchase from the supplier: a receipt of goods and services, of non-current assets, …
    /// (`Cap::Supply(Supplier)`, the predicate `@purchasesOf`). A link by the capability names
    /// every type with it (`refTypes`); the link is the «податковий документ до» the purchase.
    #[field(
        label = "Документ надходження",
        meta = super::purchase_choices,
        hint = "Надходження від постачальника, за яким отримано його ПН (товарів і послуг, необоротних активів тощо): постачальник, договір, дата і рядки беруться з нього («Заповнити за надходженням», Alt+F)"
    )]
    pub purchase: Option<Link<TaxDocument, ByCap<SupplySupplier>>>,
    #[field(key, label = "Номер ПН постачальника")]
    pub supplier_number: String,
    // The date of the purchase named in [`Self::purchase`] until the accountant changes it.
    #[field(
        key,
        label = "Дата складання ПН",
        derived(crate::invoices::documents::derived::SUPPLIER_DATE, &["purchase"])
    )]
    pub supplier_date: NaiveDate,
    #[field(
        label = "Дата реєстрації в ЄРПН",
        hint = "З квитанції або витягу з ЄРПН; порожньо, поки накладну не зареєстровано. Період податкового кредиту — це дата документа: ПН, зареєстровану в строк у наступному місяці, можна провести місяцем складення, а зареєстровану із запізненням — не раніше реєстрації"
    )]
    pub registration_date: Option<NaiveDate>,
    #[field(
        label = "Стан в ЄРПН",
        hint = "Податковий кредит дає лише зареєстрована накладна (п. 198.6 ПКУ). Поки її не зареєстровано, документ проводиться без кредиту: ПДВ залишається на рахунку 644. Коли вказати «Дату реєстрації в ЄРПН», стан стане «Зареєстровано»",
        derived(crate::invoices::documents::derived::REGISTRATION_STATE, &["registrationDate"]),
        outcomes(&[
            (super::RegistrationState::NotRegistered.code(), ValueOutcome::Pending),
            (super::RegistrationState::Registered.code(), ValueOutcome::Done),
            (super::RegistrationState::Suspended.code(), ValueOutcome::Attention),
            (super::RegistrationState::Refused.code(), ValueOutcome::Failed),
        ])
    )]
    pub registration_state: Option<super::RegistrationState>,
    #[field(
        label = SUSPENDED_FROM_LABEL,
        hint = SUSPENDED_FROM_HINT
    )]
    pub suspended_from: Option<NaiveDate>,
    #[field(label = USAGE_LABEL, hint = USAGE_HINT, key)]
    pub credit_usage: Option<CreditUsage>,
    /// A registration of a supplier's document does not show the «VIN / IMEI» column of the rows
    /// ([`crate::invoices::documents::rows::InvoiceRow`]): the codes are a detail of the seller's
    /// tax invoice (пп. «е» п. 201.1 ПКУ), not of the buyer's credit. Never set.
    #[field(label = "Товари з VIN-кодом або IMEI", read_only, hidden)]
    pub unit_codes_shown: bool,
}
