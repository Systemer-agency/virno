//! «Реалізація товарів і послуг» as a structure: the header [`SalesInvoiceHeader`], the tables
//! [`SalesInvoiceTables`] and the totals of a trade document ([`TradeTotals`]). The metadata of the
//! form is generated from them.

use engine::analytics::Analytics;
use engine::kinds::{BankAccount, Contract, Counterparty, Warehouse};
use engine::meta::Condition;
use engine::prelude::*;
use engine::settlements::Side;
use engine::typed::{DocFields, DocTables, Ref};

use crate::documents::fields;
use crate::documents::model::{PricesFields, SaleGoodsRow, SaleServiceRow, TradeTotals};

engine::document_kind!(
    /// «Реалізація товарів і послуг».
    pub SalesInvoice = "trade.sales_invoice"
);
engine::typed_document!(SalesInvoice => header = SalesInvoiceHeader, tables = SalesInvoiceTables, totals = TradeTotals);

/// The header of «Реалізація товарів і послуг».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct SalesInvoiceHeader {
    /// The buyer (the deal party), filled from the contract while blank.
    #[field(
        key,
        label = "Покупець",
        ctor = engine::core_catalogs::counterparty_ref(Self::F.contract.name()),
        party(role = BUYER, settles)
    )]
    pub counterparty: Ref<Counterparty>,
    /// Of the buyer and the organization, of a sale kind.
    #[field(
        key,
        label = "Договір",
        ctor = fields::deal_contract(Self::F.counterparty.name(), Side::Customer),
        meta = engine::settlements::main_contract::deal_field
    )]
    pub contract: Ref<Contract>,
    /// «Банківський рахунок організації»: the account the buyer pays to.
    #[field(
        label = "Банківський рахунок організації",
        meta = |_f| fields::org_bank_account_field()
    )]
    pub bank_account: Option<Ref<BankAccount>>,
    #[field(
        label = "Склад",
        meta = fields::sale_warehouse,
        hint = "Обов'язковий, якщо є товари",
        derived(crate::documents::common::returns::WAREHOUSE_RULE, &["date"])
    )]
    pub warehouse: Option<Ref<Warehouse>>,
    #[field(flatten)]
    pub prices: PricesFields,
    #[field(
        label = "Оплатити до",
        hint = "Порожнє — дата документа плюс строк оплати за договором"
    )]
    pub due_date: Option<Date>,
    /// The customs declaration is only for an export (`exportSale`, set by `fill`). Documents saved
    /// before the flag existed have it blank, and the fields are shown.
    #[field(
        label = "Митна декларація: номер",
        hint = "Для експорту (договір «Експорт» або покупець-нерезидент): номер МД, 18 знаків, наприклад 26UA100026000123A1. Нульова ставка підтверджується митною декларацією (пп. 195.1.1 ПКУ)",
        visible_when(Condition::field_in(Self::F.export_sale, &["", "true"]))
    )]
    pub customs_declaration_number: Option<String>,
    #[field(
        label = "Митна декларація: дата",
        hint = "Порожнє — дата документа. Податкові зобов'язання з експорту виникають на дату оформлення МД (п. 187.1 ПКУ)",
        visible_when(Condition::field_in(Self::F.export_sale, &["", "true"]))
    )]
    pub customs_declaration_date: Option<Date>,
    /// The sale is an export of goods (`common::is_export_sale`).
    #[field(label = "Експорт товарів", read_only, hidden)]
    pub export_sale: bool,
    /// The goods of a row need the VIN codes or IMEI of their units (`unit_codes::shown`): shows
    /// the column «VIN / IMEI» of the goods.
    #[field(label = "Товари з VIN-кодом або IMEI", read_only, hidden)]
    pub unit_codes_shown: bool,
    /// The «Аналітика» block: the values of the organization's analytic types for the whole
    /// document. The core puts each on the sides whose account the type's rule allows (the revenue
    /// 70x, the cost of sales 90x: the point of sale, the project) and nowhere on the others (the
    /// settlements, the stock, VAT).
    #[field(label = "Аналітика")]
    pub analytics: Option<Analytics>,
}

/// The tables of «Реалізація товарів і послуг».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct SalesInvoiceTables {
    #[table(label = "Товари")]
    pub goods: Vec<SaleGoodsRow>,
    #[table(label = "Послуги")]
    pub services: Vec<SaleServiceRow>,
}

/// The totals of a sale are those of a trade document.
pub type SalesInvoiceTotals = TradeTotals;
