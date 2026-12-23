//! The structure of «Надходження товарів і послуг»: the header [`PurchaseReceiptHeader`], the goods
//! with their sale prices in a shop at sale prices ([`ReceiptGoodsRow`]), the services with their
//! cost address ([`ReceiptServiceRow`]) and the totals of a trade document ([`TradeTotals`]).

use engine::analytics::CostAddress;
use engine::kinds::{Contract, Counterparty, Item, Warehouse};
use engine::meta::Condition;
use engine::prelude::*;
use engine::settlements::Side;
use engine::typed::{Account, DocFields, DocTables, Ref};

use super::meta;
use crate::documents::fields;
use crate::documents::model::{LineFields, PricesFields, TradeTotals};

engine::document_kind!(
    /// «Надходження товарів і послуг».
    pub PurchaseReceipt = "trade.purchase_receipt"
);
engine::typed_document!(PurchaseReceipt => header = PurchaseReceiptHeader, tables = PurchaseReceiptTables, totals = TradeTotals);

/// The header of «Надходження товарів і послуг».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct PurchaseReceiptHeader {
    /// The supplier (the deal party), filled from the contract while blank.
    #[field(
        key,
        label = "Постачальник",
        ctor = engine::core_catalogs::counterparty_ref(Self::F.contract.name()),
        party(role = SUPPLIER, settles)
    )]
    pub counterparty: Ref<Counterparty>,
    #[field(
        key,
        label = "Договір",
        ctor = fields::deal_contract(Self::F.counterparty.name(), Side::Supplier),
        meta = engine::settlements::main_contract::deal_field
    )]
    pub contract: Ref<Contract>,
    #[field(
        label = "Склад",
        hint = "Обов'язковий, якщо є товари",
        derived(
            crate::documents::common::returns::WAREHOUSE_RULE,
            &["date"]
        )
    )]
    pub warehouse: Option<Ref<Warehouse>>,
    #[field(flatten)]
    pub prices: PricesFields,
    #[field(label = "Вхідний номер")]
    pub supplier_number: Option<String>,
    #[field(label = "Вхідна дата")]
    pub supplier_date: Option<Date>,
    #[field(
        label = "Оплатити до",
        hint = "Порожнє — дата документа плюс строк оплати за договором"
    )]
    pub due_date: Option<Date>,
    /// Movable property sold by a natural-person supplier and the taxes withheld from that income
    /// (п. 173.3 ПКУ; the core service `engine::movable_sale`).
    #[field(flatten)]
    pub person_sale: engine::movable_sale::PersonSaleFields,
}

/// A row of goods of a receipt: into a shop at sale prices with its sale price (a wholesale organization does not see retail columns).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ReceiptGoodsRow {
    #[field(label = "Номенклатура", meta = fields::goods_item)]
    pub item: Ref<Item>,
    #[field(flatten)]
    pub line: LineFields,
    #[field(
        label = "Роздрібна ціна",
        hint = "Лише для магазину в цінах продажу: ціна продажу з ПДВ; порожнє — поточна ціна магазину",
        visible_when(Condition::field_in(Self::F.sale_store, &["true"])),
        derived(super::shop_receipt::RETAIL_PRICE_RULE, &["item", "warehouse"])
    )]
    pub retail_price: Option<Price>,
    /// In hryvnias: the prices of a shop are hryvnias.
    #[field(
        label = "Сума в цінах продажу",
        read_only,
        hint = "Кількість × роздрібна ціна: облікова вартість товару в магазині (рахунок 282)",
        visible_when(Condition::field_in(Self::F.sale_store, &["true"]))
    )]
    pub retail_amount: Option<Amount>,
    /// The warehouse is a shop at sale prices (`fill`).
    #[field(label = "Магазин у цінах продажу", read_only, hidden)]
    pub sale_store: bool,
}

/// A service row of a receipt: «Адреса витрат» says where the services are charged, that is, the
/// expense account (set by the rule while the accountant keeps it), the expense item, the division,
/// the product and the organization's analytic types on the account.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ReceiptServiceRow {
    #[field(label = "Номенклатура", meta = fields::service_item)]
    pub item: Ref<Item>,
    #[field(flatten)]
    pub line: LineFields,
    /// «Адреса витрат» of a row with «Розподілити рядок»: the parts, each with its full address,
    /// split the expense of the row, while the settlements with the supplier and the tax credit
    /// remain single (a direct expense between cost objects by a measured base: А; between the
    /// accounts of the functions: Г; between the values of a dimension: В).
    #[field(label = "Рахунок витрат", split, meta = meta::service_address)]
    pub expense: Option<CostAddress>,
    /// The account the rule gave the row (`fill`): while the account of the row equals it, the
    /// account follows the item of expenses and the division.
    #[field(label = "Рахунок витрат за правилом", read_only, hidden)]
    pub account_auto: Option<Account>,
}

/// The tables of «Надходження товарів і послуг».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct PurchaseReceiptTables {
    #[table(label = "Товари")]
    pub goods: Vec<ReceiptGoodsRow>,
    #[table(label = "Послуги")]
    pub services: Vec<ReceiptServiceRow>,
}
