//! The structure and metadata of «Уцінка запасів до чистої вартості реалізації»: the warehouse, the
//! basis, the expense and income items ([`WritedownHeader`]), the rows with the NRV per unit and
//! the estimated write-down and restoration ([`WritedownLine`]), and the commission
//! ([`WritedownTables::commission`]).

use engine::core_catalogs::{IncomeItem, Item, Warehouse};
use engine::kinds::ExpenseItem;
use engine::people::CommissionMember;
use engine::prelude::*;
use engine::stock::register::StockRecord;
use engine::typed::{DocFields, DocTables, DocTotals, Kind, Ref};

use super::FILL_WRITEDOWN;
use crate::documents::common::{GOODS_LABEL, not_group, stock_item};

engine::document_kind!(
    /// «Уцінка запасів до чистої вартості реалізації».
    pub InventoryWritedown = "inventory.writedown"
);
engine::typed_document!(
    InventoryWritedown => header = WritedownHeader, tables = WritedownTables, totals = WritedownTotals
);

/// The header of a write-down.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct WritedownHeader {
    #[field(label = "Склад")]
    pub warehouse: Ref<Warehouse>,
    #[field(
        label = "Підстава",
        hint = "Наказ про проведення оцінки, протокол комісії, джерело цін (прайс-листи, ціни угод після дати балансу)"
    )]
    pub basis: Option<String>,
    #[field(
        label = "Стаття витрат (уцінка)",
        choice(not_group("«{value}» — група статей витрат, оберіть статтю")),
        hint = "Втрати від знецінення запасів — рахунок 946",
        derived(crate::documents::derived::WRITEDOWN_EXPENSE_ITEM, &["org"])
    )]
    pub expense_item: Ref<ExpenseItem>,
    #[field(
        label = "Стаття доходів (відновлення)",
        choice(not_group("«{value}» — група статей доходів, оберіть статтю")),
        hint = "Відновлення вартості в межах попередньої уцінки (НП(С)БО 9 п. 28) — рахунок статті, типово 719",
        derived(crate::documents::derived::WRITEDOWN_INCOME_ITEM, &["org"])
    )]
    pub income_item: Ref<IncomeItem>,
}

/// A row of a write-down: the item and the quantity assessed, the NRV per unit set by the
/// commission, and what the recalculation shows of the book value and the estimate.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct WritedownLine {
    #[field(label = "Номенклатура", meta = stock_item)]
    pub item: Ref<Item>,
    #[field(
        label = "Кількість",
        hint = "Кількість, яку оцінено; без партії — найстаріші одиниці (ФІФО) або весь залишок за середньою"
    )]
    pub qty: Qty,
    #[field(label = "Залишок за обліком", read_only)]
    pub book_qty: Option<Qty>,
    #[field(label = "Вартість за обліком", read_only)]
    pub book_amount: Option<Amount>,
    #[field(label = "Собівартість одиниці", read_only)]
    pub book_price: Option<Price>,
    #[field(
        label = "Чиста вартість реалізації одиниці",
        hint = "Очікувана ціна продажу мінус очікувані витрати на завершення і збут (НП(С)БО 9 п. 4)"
    )]
    pub nrv_price: Price,
    #[field(label = "Чиста вартість реалізації", read_only)]
    pub nrv_amount: Option<Amount>,
    #[field(
        label = "Уцінка",
        read_only,
        hint = "Оцінка за даними обліку на дату документа; остаточну суму розраховує проведення"
    )]
    pub writedown: Option<Amount>,
    #[field(label = "Відновлення", read_only)]
    pub restoration: Option<Amount>,
}

/// The table parts of a write-down.
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct WritedownTables {
    #[table(label = GOODS_LABEL)]
    pub goods: Vec<WritedownLine>,
    /// The commission that sets the net realizable value and signs the act: employee records
    /// with the chairman (`engine::people::commission`).
    #[table(label = engine::people::COMMISSION_LABEL)]
    pub commission: Vec<CommissionMember>,
}

/// The totals of a write-down: the estimated write-down and restoration (the label of the
/// restoration is shown: no key shown as is).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct WritedownTotals {
    #[field(no_meta)]
    pub writedown: Option<Amount>,
    #[field(label = "Відновлення")]
    pub restoration: Option<Amount>,
    #[field(no_meta)]
    pub total: Option<Amount>,
}

/// The metadata of the document type.
pub(super) fn meta() -> DocumentTypeMeta {
    DocumentTypeMeta::of(
        InventoryWritedown::CODE,
        "Уцінка запасів до чистої вартості реалізації",
        "Уцінки запасів")
.total_labels(&[("writedown", "Уцінка нижче собівартості"), engine::meta::total_labels::TOTAL]).moves(&[StockRecord::CODE])
    .number_prefix("УЦ-")
    // Gives the label of the total that `fill` computes.
    .totals_of::<WritedownTotals>()
    .printable()
    .command(
        DocumentCommand::new(FILL_WRITEDOWN, "Заповнити за залишками")
            .hint("Додає всі товари із залишком на складі на дату документа; чиста вартість реалізації нових рядків дорівнює обліковій собівартості одиниці")
            .needs(&[WritedownHeader::F.warehouse.name()]),
    )
    .header_of::<WritedownHeader>()
    .tables_of::<WritedownTables>()
}
