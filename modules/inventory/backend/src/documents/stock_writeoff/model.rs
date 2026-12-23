//! The structure of «Списання товарів»: the header [`StockWriteoffHeader`] (warehouse, reason, the
//! conditional supply, the culpable person and the amount to recover) and the goods rows
//! [`WriteoffLine`] with the write-off account and its subconto. The reason [`WriteoffReason`] and
//! the account of a row [`WriteoffAccount`] are enums of codes.

use engine::acc;
use engine::analytics::CostAddress;
use engine::core_catalogs::{CounterpartyData, CounterpartyKind, IncomeItem, Item, Warehouse};
use engine::kinds::Counterparty;
use engine::meta::PartyRole;
use engine::prelude::*;
use engine::typed::{DocFields, DocTables, FieldEnum, Ref};
use kernel::Percent;

use crate::documents::common::{GOODS_LABEL, not_group, stock_item};
use crate::model::catalogs::NaturalLossNorm;

pub use crate::documents::common::IssueTotals;

engine::document_kind!(
    /// «Списання товарів».
    pub StockWriteoff = "inventory.stock_writeoff"
);
engine::typed_document!(
    StockWriteoff => header = StockWriteoffHeader, tables = StockWriteoffTables, totals = IssueTotals
);

/// The reason of a write-off: it suggests the account and the expense item of new rows
/// ([`WriteoffReason::defaults`](super::WriteoffReason)) and decides the conditional supply.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WriteoffReason {
    #[value(code = "SHORTAGE", label = "Нестача за результатами інвентаризації")]
    Shortage,
    #[value(code = "SPOILAGE", label = "Псування, втрата якості")]
    Spoilage,
    /// The natural loss within the norms (947 «Природний убуток у межах норм»): part of the
    /// business activity, never a conditional supply.
    #[value(code = "NATURAL_LOSS", label = "Природний убуток у межах норм")]
    NaturalLoss,
    #[value(code = "ADMIN", label = "Використання на адміністративні потреби")]
    Admin,
    #[value(code = "SELLING", label = "Використання для збуту (реклама, зразки)")]
    Selling,
    #[value(code = "PRODUCTION", label = "Передача у виробництво")]
    Production,
    #[value(code = "OVERHEAD", label = "Загальновиробничі потреби")]
    Overhead,
    /// Goods destroyed (lost) by hostilities during martial law (947 «Втрати внаслідок воєнних
    /// дій»). This is not use outside the business activity, so there are no VAT liabilities; nor
    /// is it a shortage awaiting culprits, so there is no 072 (п. 32-1 підрозд. 2 розд. XX ПКУ,
    /// абз. 2, 5).
    #[value(
        code = "MARTIAL_DESTRUCTION",
        label = "Знищення (руйнування) внаслідок бойових дій"
    )]
    MartialDestruction,
    /// The free transfer to the Defence Forces (949 «Безоплатна передача для потреб оборони»):
    /// not a supply, no tax invoice, п. 198.5 ПКУ does not apply (п. 32-1 підрозд. 2 розд. XX
    /// ПКУ, абз. 4, 5). A free transfer to anyone else is «Безоплатна передача запасів».
    #[value(
        code = "DEFENSE_TRANSFER",
        label = "Безоплатна передача для потреб оборони"
    )]
    DefenseTransfer,
}

/// Accounts a write-off may debit, taken from the accounts that correspond with a credit of the
/// stock accounts in Інструкція № 291 (the «кореспондує» tables of рах. 20, 22, 26, 28): 15 for
/// capital investments (materials for construction or a fixed asset, НП(С)БО 7 п. 8), 23 for
/// production, 24 for spoilage in production, 47 for the use of a provision (473 warranty repairs,
/// 474 others), 80x / 84 for expenses by elements (class 8 if the enterprise so decides, розд. I of
/// the Instruction), 91–93 for overhead, administrative and selling expenses, 947 for shortages and
/// losses, and 949 for other operating expenses (free transfer, charity, entertainment…). Not
/// included: 943 (the cost of materials *sold*: «Реалізація товарів і послуг»), 946 (a write-down:
/// «Уцінка запасів»), 375 (damages owed by a culpable person: the header of this document). The
/// value of the issue follows the method of НП(С)БО 9 п. 16 (the calculator `inventory.costing`).
///
/// The codes are those of the chart of accounts (`engine::acc`): an account the chart does not have
/// cannot be written here.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WriteoffAccount {
    #[value(
        code = acc::SHORTAGES_AND_SPOILAGE.code(),
        label = "947 Нестачі і втрати від псування цінностей"
    )]
    ShortagesAndSpoilage,
    #[value(code = acc::PRODUCTION.code(), label = "23 Виробництво")]
    Production,
    #[value(code = acc::OVERHEADS.code(), label = "91 Загальновиробничі витрати")]
    Overheads,
    #[value(code = acc::ADMINISTRATIVE_EXPENSES.code(), label = "92 Адміністративні витрати")]
    AdministrativeExpenses,
    #[value(code = acc::SELLING_EXPENSES.code(), label = "93 Витрати на збут")]
    SellingExpenses,
    #[value(
        code = acc::OTHER_OPERATING_EXPENSE_ITEMS.code(),
        label = "949 Інші витрати операційної діяльності"
    )]
    OtherOperatingExpenses,
    #[value(code = acc::PRODUCTION_DEFECTS.code(), label = "24 Брак у виробництві")]
    ProductionDefects,
    #[value(code = acc::CAPITAL_CONSTRUCTION.code(), label = "151 Капітальне будівництво")]
    CapitalConstruction,
    #[value(
        code = acc::FIXED_ASSET_ACQUISITION.code(),
        label = "152 Придбання (виготовлення) основних засобів"
    )]
    FixedAssetAcquisition,
    #[value(
        code = acc::OTHER_TANGIBLE_ASSET_ACQUISITION.code(),
        label = "153 Придбання (виготовлення) інших необоротних матеріальних активів"
    )]
    OtherTangibleAssetAcquisition,
    #[value(
        code = acc::WARRANTY_PROVISION.code(),
        label = "473 Забезпечення гарантійних зобов'язань"
    )]
    WarrantyProvision,
    #[value(
        code = acc::OTHER_PROVISIONS.code(),
        label = "474 Забезпечення інших витрат і платежів"
    )]
    OtherProvisions,
    #[value(
        code = acc::RAW_MATERIAL_COSTS.code(),
        label = "801 Витрати сировини й матеріалів"
    )]
    RawMaterialCosts,
    #[value(
        code = acc::COMPONENT_COSTS.code(),
        label = "802 Витрати купівельних напівфабрикатів та комплектуючих виробів"
    )]
    ComponentCosts,
    #[value(code = acc::FUEL_AND_ENERGY_COSTS.code(), label = "803 Витрати палива й енергії")]
    FuelAndEnergyCosts,
    #[value(
        code = acc::PACKAGING_COSTS.code(),
        label = "804 Витрати тари й тарних матеріалів"
    )]
    PackagingCosts,
    #[value(
        code = acc::CONSTRUCTION_MATERIAL_COSTS.code(),
        label = "805 Витрати будівельних матеріалів"
    )]
    ConstructionMaterialCosts,
    #[value(code = acc::SPARE_PART_COSTS.code(), label = "806 Витрати запасних частин")]
    SparePartCosts,
    #[value(
        code = acc::AGRICULTURAL_MATERIAL_COSTS.code(),
        label = "807 Витрати матеріалів сільськогосподарського призначення"
    )]
    AgriculturalMaterialCosts,
    #[value(code = acc::GOODS_COSTS.code(), label = "808 Витрати товарів")]
    GoodsCosts,
    #[value(
        code = acc::OTHER_MATERIAL_COSTS.code(),
        label = "809 Інші матеріальні витрати"
    )]
    OtherMaterialCosts,
    #[value(code = acc::OTHER_OPERATING_COSTS.code(), label = "84 Інші операційні витрати")]
    OtherOperatingCosts,
}

/// Analytics of a row's account beyond the expense item (Інструкція № 291): 23 =
/// [expense item, division, product], 24 = [division, product], 91 = [expense item, division], 92 /
/// 93 / 947 / 949 / 80x / 84 = [expense item], 15x = [object], 47x = [term of the provision].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountAnalytics {
    /// 23, 24: the division and the product.
    Production,
    /// 91: the division.
    Overhead,
    /// 15x: the object of capital investments.
    Capital,
    /// 47x: the term of the provision.
    Provision,
    /// The expense item only.
    ExpenseItem,
}

impl WriteoffAccount {
    /// The analytics of the account.
    pub fn analytics(self) -> AccountAnalytics {
        match self {
            WriteoffAccount::Production | WriteoffAccount::ProductionDefects => {
                AccountAnalytics::Production
            }
            WriteoffAccount::Overheads => AccountAnalytics::Overhead,
            WriteoffAccount::CapitalConstruction
            | WriteoffAccount::FixedAssetAcquisition
            | WriteoffAccount::OtherTangibleAssetAcquisition => AccountAnalytics::Capital,
            WriteoffAccount::WarrantyProvision | WriteoffAccount::OtherProvisions => {
                AccountAnalytics::Provision
            }
            WriteoffAccount::ShortagesAndSpoilage
            | WriteoffAccount::AdministrativeExpenses
            | WriteoffAccount::SellingExpenses
            | WriteoffAccount::OtherOperatingExpenses
            | WriteoffAccount::RawMaterialCosts
            | WriteoffAccount::ComponentCosts
            | WriteoffAccount::FuelAndEnergyCosts
            | WriteoffAccount::PackagingCosts
            | WriteoffAccount::ConstructionMaterialCosts
            | WriteoffAccount::SparePartCosts
            | WriteoffAccount::AgriculturalMaterialCosts
            | WriteoffAccount::GoodsCosts
            | WriteoffAccount::OtherMaterialCosts
            | WriteoffAccount::OtherOperatingCosts => AccountAnalytics::ExpenseItem,
        }
    }

    /// Whether the account has the subconto «стаття витрат» (23, 80x, 84, 91–93, 94x).
    pub fn needs_expense_item(self) -> bool {
        match self {
            WriteoffAccount::ProductionDefects
            | WriteoffAccount::CapitalConstruction
            | WriteoffAccount::FixedAssetAcquisition
            | WriteoffAccount::OtherTangibleAssetAcquisition
            | WriteoffAccount::WarrantyProvision
            | WriteoffAccount::OtherProvisions => false,
            WriteoffAccount::ShortagesAndSpoilage
            | WriteoffAccount::Production
            | WriteoffAccount::Overheads
            | WriteoffAccount::AdministrativeExpenses
            | WriteoffAccount::SellingExpenses
            | WriteoffAccount::OtherOperatingExpenses
            | WriteoffAccount::RawMaterialCosts
            | WriteoffAccount::ComponentCosts
            | WriteoffAccount::FuelAndEnergyCosts
            | WriteoffAccount::PackagingCosts
            | WriteoffAccount::ConstructionMaterialCosts
            | WriteoffAccount::SparePartCosts
            | WriteoffAccount::AgriculturalMaterialCosts
            | WriteoffAccount::GoodsCosts
            | WriteoffAccount::OtherMaterialCosts
            | WriteoffAccount::OtherOperatingCosts => true,
        }
    }
}

/// The header of «Списання товарів».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct StockWriteoffHeader {
    #[field(label = "Склад")]
    pub warehouse: Ref<Warehouse>,
    #[field(
        label = "Підстава списання",
        // «Нестача» by default; the platform also sets it when a write-off without a reason is
        // saved.
        default_value(json!(WriteoffReason::Shortage.code())),
        hint = "Визначає рахунок і статтю витрат нових рядків"
    )]
    pub reason: WriteoffReason,
    /// The mark of the conditional supply: derived from the reason once the goods are entered,
    /// after that it is what the accountant chose.
    #[field(
        label = "Нараховувати ПЗ з ПДВ (п. 198.5 ПКУ)",
        // A VAT payer's on the document date.
        applies = engine::Visibility::flag(engine::ProfileFlag::VatPayer),
        hint = "Використання не в господарській діяльності (п. 198.5 ПКУ): нестача понад норми природного убутку без документів про знищення, крадіжку чи форс-мажор — позначка стоїть сама, її можна зняти; псування за актом — без позначки (поставте, якщо дотримуєтеся позиції ДПС). ПЗ на ПДВ від собівартості списання (не нижче ціни придбання, п. 189.1 ПКУ) — Дт рахунку витрат Кт 641 (ПДВ) і зведена податкова накладна типу 13 останнім днем місяця",
        derived(
            crate::documents::derived::WRITEOFF_CONDITIONAL_SUPPLY,
            &["reason", "date"]
        )
    )]
    pub conditional_supply: Option<bool>,
    /// The person who repays the loss: an additional party of the document.
    #[field(
        label = "Винна особа",
        choice(
            ChoiceParam::values(
                CounterpartyData::F.kind.name(),
                &[CounterpartyKind::Person.code(), CounterpartyKind::Fop.code()]
            )
                .soft()
                .message("Винна особа «{value}» — не фізична особа: нестачу зазвичай відшкодовує працівник чи інша фізична особа")
        ),
        hint = "Особа, яка відшкодовує нестачу чи псування понад норми природного убутку: сума до відшкодування проводиться Дт 375 Кт 716",
        party(role = PartyRole::CULPABLE_PERSON, extra)
    )]
    pub culpable_person: Option<Ref<Counterparty>>,
    #[field(
        label = "Сума до відшкодування",
        hint = "Сума, яку відшкодовує винна особа (як правило, за ринковою вартістю нестачі)"
    )]
    pub recovery_amount: Option<Amount>,
    /// The military unit (a body of the Defence Forces) the goods are transferred to (the reason
    /// «Безоплатна передача для потреб оборони»): an additional party.
    #[field(
        label = "Одержувач",
        hint = "Для підстави «Безоплатна передача для потреб оборони»: військова частина чи інше формування Сил оборони (п. 32-1 підрозд. 2 розд. XX ПКУ, абз. 4)",
        party(role = crate::model::roles::DONEE, extra)
    )]
    pub recipient: Option<Ref<Counterparty>>,
    /// The document that confirms the destruction or the transfer.
    #[field(
        label = "Підтвердний документ",
        hint = "Знищення внаслідок бойових дій — акт комісії і документ органу, що зафіксував подію (ДСНС, поліція, військова адміністрація); передача Силам оборони — акт приймання-передачі й запит отримувача"
    )]
    pub supporting_document: Option<String>,
    #[field(
        label = "Стаття доходів (відшкодування)",
        choice(not_group("«{value}» — група статей доходів, оберіть статтю")),
        derived(crate::documents::derived::RECOVERY_INCOME_ITEM, &["culpablePerson"])
    )]
    pub recovery_income_item: Option<Ref<IncomeItem>>,
}

/// A goods row of a write-off: the item, the quantity, the cost address (the account and its
/// analytics), the estimated cost and the VAT base of a conditional supply.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct WriteoffLine {
    #[field(label = "Номенклатура", meta = stock_item)]
    pub item: Ref<Item>,
    #[field(label = "Кількість")]
    pub qty: Qty,
    /// «Адреса витрат» of the row: the write-off account and its analytics, that is the expense
    /// item (all but 15x, 24, 47x), the division (23, 24, 91), the product (23, 24), the object of
    /// capital investments (151–153), the term of the provision (473, 474) and the organization's
    /// own types of analytics on the account.
    #[field(
        label = "Рахунок витрат",
        meta = super::meta::writeoff_address,
        derived(super::ROW_ADDRESS, &["reason"])
    )]
    pub expense: CostAddress,
    #[field(
        label = "Сума за собівартістю",
        read_only,
        hint = "Оцінка за даними обліку на дату документа; остаточну собівартість розраховує проведення"
    )]
    pub amount: Option<Amount>,
    /// The VAT base of a conditional supply (the purchase price).
    #[field(
        label = "База ПДВ (ціна придбання)",
        applies = engine::Visibility::flag(engine::ProfileFlag::VatPayer),
        hint = "Лише для ПЗ за п. 198.5 ПКУ. Порожнє — собівартість списання; для уцінених запасів вкажіть ціну їх придбання: база не нижча за неї (п. 189.1 ПКУ)"
    )]
    pub vat_base: Option<Amount>,
}

impl WriteoffLine {
    /// The write-off account of the row, or `None` for an account outside [`WriteoffAccount`] (the
    /// choice of the address rejects it on save).
    pub fn account(&self) -> Option<WriteoffAccount> {
        WriteoffAccount::parse(self.expense.account.code())
    }
}

/// A row of «Розрахунок природного убутку» of a write-off with the reason «Природний убуток у межах
/// норм» (computed on save): one norm from the catalog, the quantity issued from the warehouse
/// between the previous count and the count of the write-off (наказ № 88, дод. 4 п. 4), and how
/// much of the shortage of its group fits within the norm (Положення № 879, розд. IV п. 4).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct NaturalLossLine {
    #[field(label = "Норма", read_only)]
    pub norm: Option<Ref<NaturalLossNorm>>,
    #[field(label = "Відпущено між інвентаризаціями", read_only)]
    pub issued: Option<Qty>,
    /// Petroleum products: the quantity received between the counts (постанова КМУ № 686).
    #[field(label = "Прийнято між інвентаризаціями", read_only)]
    pub receipt_qty: Option<Qty>,
    /// Grain: the issued and the actual balance of the count (Порядок № 316, розд. II п. 4).
    #[field(label = "База норми (видаток і фактичний залишок)", read_only)]
    pub base_qty: Option<Qty>,
    /// For grain: the batch's days of storage, «в» in the formula of Порядок № 316.
    #[field(label = "Термін зберігання партії, діб", read_only)]
    pub batch_storage_days: Option<i64>,
    /// Petroleum products: the sum of the actual daily balances (kg × days).
    #[field(label = "Сума добових залишків", read_only)]
    pub storage_qty_days: Option<Qty>,
    #[field(label = "Норма, %", ctor = decimal, read_only)]
    pub percent: Option<Percent>,
    #[field(label = "Природний убуток за нормою", read_only)]
    pub allowed: Option<Qty>,
    #[field(label = "Нестача групи", read_only)]
    pub shortage: Option<Qty>,
    #[field(
        label = "Списано іншими документами за цією інвентаризацією",
        read_only
    )]
    pub used_elsewhere: Option<Qty>,
    #[field(label = "Списано в межах норми", read_only)]
    pub applied: Option<Qty>,
}

/// The label of the natural loss calculation table (on the form and the act).
pub const NATURAL_LOSS_LABEL: &str = "Розрахунок природного убутку";

/// The table parts of «Списання товарів».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct StockWriteoffTables {
    #[table(label = GOODS_LABEL)]
    pub goods: Vec<WriteoffLine>,
    #[table(label = NATURAL_LOSS_LABEL)]
    pub natural_loss: Vec<NaturalLossLine>,
}
