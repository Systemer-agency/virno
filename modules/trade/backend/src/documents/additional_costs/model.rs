//! The data structure of «Додаткові витрати на придбання»: the header [`AdditionalCostsHeader`]
//! (the kind of costs, the supplier of the service or the customs, their document, the amount, the
//! VAT and the distribution method), the rows of the received goods that the costs belong to
//! ([`AdditionalCostsRow`]: the receipt, which is the batch, the item, its quantity, amount and
//! weight, and the share of the costs) and the totals [`AdditionalCostsTotals`].

use engine::kinds::{Contract, Counterparty, Item, Warehouse};
use engine::links::Mentions;
use engine::meta::Condition;
use engine::prelude::*;
use engine::settlements::Side;
use engine::typed::{DocFields, DocTables, DocTotals, FieldEnum, Link, Ref};
use engine::vat::VatRate;

use crate::documents::fields;
use crate::documents::purchase_receipt::PurchaseReceipt;

engine::document_kind!(
    /// «Додаткові витрати на придбання».
    pub AdditionalCosts = "trade.additional_costs"
);
engine::typed_document!(AdditionalCosts => header = AdditionalCostsHeader, tables = AdditionalCostsTables, totals = AdditionalCostsTotals);

/// What the costs are.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CostKind {
    /// Services of a third party bought for the goods: delivery, carriage insurance, forwarding, a
    /// broker (НП(С)БО 9 п. 9: «транспортно-заготівельні витрати»). Settlements are with the
    /// supplier (631), and the VAT of a payer becomes a tax credit by the supplier's tax invoice.
    #[value(
        code = "SERVICES",
        label = "Послуги: доставка, страхування, експедирування"
    )]
    Services,
    /// The customs payments of a correction sheet of a customs declaration drawn up after the goods
    /// arrived (the customs value corrected, Митний кодекс ст. 55, 269 ч. 1, 2, 7; the sheet is a
    /// part of the same declaration, Положення № 450 п. 37). The duty goes into the cost of the
    /// goods (НП(С)БО 9 п. 9), and the VAT on import is a tax credit by the declaration on the date
    /// of the payment (п. 187.8, 198.2 абз. 4, 198.6 абз. 1, 201.12 ПКУ). Settlements are with the
    /// customs (377).
    #[value(
        code = "CUSTOMS",
        label = "Доплата мита й ПДВ за аркушем коригування МД"
    )]
    Customs,
}

/// How the costs are split between the rows.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Allocation {
    /// In proportion to the amounts of the rows of the receipts (without VAT, in hryvnias).
    #[value(code = "BY_AMOUNT", label = "За сумою")]
    ByAmount,
    /// In proportion to the quantities of the rows.
    #[value(code = "BY_QTY", label = "За кількістю")]
    ByQty,
    /// In proportion to the weights entered in the rows (a waybill, a CMR).
    #[value(code = "BY_WEIGHT", label = "За вагою")]
    ByWeight,
}

/// The header of «Додаткові витрати на придбання».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct AdditionalCostsHeader {
    #[field(label = "Вид витрат", default_value(json!("SERVICES")))]
    pub kind: CostKind,
    /// The supplier of the service (a carrier, an insurer, a forwarder) or the customs: the deal
    /// party.
    #[field(
        label = "Постачальник",
        ctor = engine::core_catalogs::counterparty_ref(Self::F.contract.name()),
        party(role = SUPPLIER, settles),
        hint = "Перевізник, страховик, експедитор — або митниця для доплати за аркушем коригування митної декларації. Дата документа — дата отримання послуги або дата сплати доплати митниці (п. 198.2 ПКУ)"
    )]
    pub counterparty: Ref<Counterparty>,
    #[field(
        label = "Договір",
        ctor = fields::deal_contract(Self::F.counterparty.name(), Side::Supplier),
        meta = engine::settlements::main_contract::deal_field
    )]
    pub contract: Ref<Contract>,
    /// The supplier's primary document (ст. 9 Закону № 996-XIV): an act, an invoice, a policy.
    #[field(
        label = "Документ постачальника: номер",
        hint = "Акт, рахунок, страховий поліс постачальника послуги (ст. 9 Закону № 996-XIV)",
        visible_when(Condition::field_in(Self::F.kind, &["SERVICES"]))
    )]
    pub supplier_number: Option<String>,
    #[field(
        label = "Документ постачальника: дата",
        visible_when(Condition::field_in(Self::F.kind, &["SERVICES"]))
    )]
    pub supplier_date: Option<Date>,
    /// The customs declaration the correction sheet belongs to (its number: the sheet is a part
    /// of the declaration, Положення № 450 п. 37; п. 201.12 ПКУ).
    #[field(
        label = "Номер митної декларації",
        hint = "Номер митної декларації, до якої складено аркуш коригування (аркуш — частина тієї самої декларації, Положення № 450 п. 37): 18 знаків з графи A, наприклад 26UA1001500004151A",
        visible_when(Condition::field_in(Self::F.kind, &["CUSTOMS"]))
    )]
    pub declaration_number: Option<String>,
    /// The costs without VAT: the services, or the duty of the correction sheet.
    #[field(
        label = "Сума без ПДВ, грн",
        hint = "Вартість послуг без ПДВ або сума доплати мита за аркушем коригування — розподіляється на рядки «Товари»"
    )]
    pub amount: Amount,
    /// The VAT rate of the services (from the supplier's tax invoice) or of the import.
    #[field(
        label = "Ставка ПДВ",
        meta = fields::supply_rates,
        hint = "Порожнє — без ПДВ (постачальник не є платником ПДВ)"
    )]
    pub vat_rate: Option<VatRate>,
    /// The VAT base of the correction sheet (the change of the customs value plus the duty; ПКУ
    /// п. 190.1).
    #[field(
        label = "База ПДВ",
        hint = "Зміна бази ПДВ (митна вартість з митом) за аркушем коригування митної декларації (п. 190.1 ПКУ)",
        visible_when(Condition::field_in(Self::F.kind, &["CUSTOMS"]))
    )]
    pub vat_base: Option<Amount>,
    #[field(
        label = "ПДВ",
        default,
        read_only,
        hint = "Рахується за ставкою: від суми без ПДВ (послуги) або від бази ПДВ доплати (аркуш коригування МД)"
    )]
    pub vat: Amount,
    #[field(label = "Розподіл", default_value(json!("BY_AMOUNT")))]
    pub allocation: Allocation,
}

/// A row: the goods of a receipt that the costs belong to (НП(С)БО 9 п. 9: «тих запасів, яких вони
/// стосуються»): their batch, the item, the quantity and amount of the receipt, the weight for
/// distribution by weight, and the share of the costs.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct AdditionalCostsRow {
    #[field(
        label = "Надходження",
        meta = super::meta::posted_receipt,
        hint = "Документ надходження товарів, до вартості яких належать витрати (партія)"
    )]
    /// A «Згадує» link to the batch, like the one a row of a manual operation has: the costs show
    /// under the receipt in «Пов'язаних документах».
    pub receipt: Link<Mentions, PurchaseReceipt>,
    #[field(label = "Номенклатура", meta = super::meta::goods_of_receipt)]
    pub item: Ref<Item>,
    #[field(label = "Склад", read_only, skip_on_tab)]
    pub warehouse: Option<Ref<Warehouse>>,
    #[field(
        label = "Кількість",
        read_only,
        skip_on_tab,
        hint = "Кількість товару в надходженні"
    )]
    pub qty: Option<Qty>,
    #[field(
        label = "Сума надходження",
        read_only,
        skip_on_tab,
        hint = "Вартість товару в надходженні без ПДВ, грн"
    )]
    pub received: Option<Amount>,
    #[field(
        label = "Вага, кг",
        hint = "Для розподілу за вагою: вага товару рядка за товарно-транспортною накладною чи CMR"
    )]
    pub weight: Option<Qty>,
    #[field(
        label = "Частка витрат",
        default,
        read_only,
        skip_on_tab,
        hint = "Частка суми витрат, що припадає на рядок за обраним розподілом"
    )]
    pub cost_share: Amount,
}

/// The tables of «Додаткові витрати на придбання».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct AdditionalCostsTables {
    #[table(label = "Товари")]
    pub goods: Vec<AdditionalCostsRow>,
}

/// The totals: the costs without VAT, the VAT and the total.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct AdditionalCostsTotals {
    #[field(no_meta, default)]
    pub amount: Amount,
    #[field(no_meta, default)]
    pub vat: Amount,
    #[field(no_meta, default)]
    pub total: Amount,
}
