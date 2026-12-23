//! «Рахунок покупцю» as a structure: the header [`CustomerInvoiceHeader`], the tables
//! [`CustomerInvoiceTables`] and the totals of a trade document ([`TradeTotals`]).

use engine::kinds::{BankAccount, Contract, Counterparty, Warehouse};
use engine::prelude::*;
use engine::settlements::Side;
use engine::typed::{DocFields, DocTables, Ref};

use crate::documents::fields;
use crate::documents::model::{GoodsRow, PricesFields, ServiceRow, TradeTotals};

engine::document_kind!(
    /// «Рахунок покупцю».
    pub CustomerInvoice = "trade.customer_invoice"
);
engine::typed_document!(CustomerInvoice => header = CustomerInvoiceHeader, tables = CustomerInvoiceTables, totals = TradeTotals);

/// The header of «Рахунок покупцю».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct CustomerInvoiceHeader {
    /// The buyer the invoice is issued to, filled from the contract while blank.
    #[field(
        key,
        label = "Покупець",
        ctor = engine::core_catalogs::counterparty_ref(Self::F.contract.name()),
        party(role = BUYER, settles)
    )]
    pub counterparty: Ref<Counterparty>,
    #[field(
        key,
        label = "Договір",
        ctor = fields::deal_contract(Self::F.counterparty.name(), Side::Customer),
        meta = engine::settlements::main_contract::unsettled_field
    )]
    pub contract: Ref<Contract>,
    /// The account the buyer pays to.
    #[field(
        label = "Банківський рахунок організації",
        meta = |_f| fields::org_bank_account_field()
    )]
    pub bank_account: Option<Ref<BankAccount>>,
    #[field(
        label = "Склад",
        meta = fields::sale_warehouse,
        derived(crate::documents::common::returns::WAREHOUSE_RULE, &["date"])
    )]
    pub warehouse: Option<Ref<Warehouse>>,
    #[field(flatten)]
    pub prices: PricesFields,
    #[field(label = "Оплатити до")]
    pub due_date: Option<Date>,
}

/// The tables of «Рахунок покупцю».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct CustomerInvoiceTables {
    #[table(label = "Товари")]
    pub goods: Vec<GoodsRow>,
    #[table(label = "Послуги")]
    pub services: Vec<ServiceRow>,
}
