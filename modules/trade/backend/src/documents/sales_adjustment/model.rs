//! The structure of «Коригування реалізації»: the header [`SalesAdjustmentHeader`] (the sale, the
//! kind, the basis), the sale's rows with their quantities and prices before and after
//! ([`AdjustmentGoodsRow`], [`AdjustmentServiceRow`]) and the totals of a trade document
//! ([`TradeTotals`]).

use engine::kinds::{BankAccount, Contract, Counterparty, Item};
use engine::links::Corrects;
use engine::meta::Condition;
use engine::prelude::*;
use engine::settlements::Side;
use engine::typed::{DocFields, DocTables, FieldEnum, Link, Ref};
use engine::vat::VatRate;
use kernel::CurAmount;

use crate::documents::fields;
use crate::documents::model::{TradeTotals, VatMode};
use crate::documents::sales_invoice::SalesInvoice;

engine::document_kind!(
    /// «Коригування реалізації».
    pub SalesAdjustment = "trade.sales_adjustment"
);
engine::typed_document!(SalesAdjustment => header = SalesAdjustmentHeader, tables = SalesAdjustmentTables, totals = TradeTotals);

/// The direction of the price change (`kind`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AdjustmentKind {
    /// A discount, a bonus, a price concession for quality; of services also the volume.
    #[value(code = "DECREASE", label = "Зменшення ціни (кількості послуг)")]
    Decrease,
    /// A later revision of the price agreed by the parties (п. 192.1 ПКУ).
    #[value(code = "INCREASE", label = "Збільшення ціни")]
    Increase,
}

/// The fields taken from the sale (read-only).
const FROM_SALE: &str = "Береться з реалізації, ціна якої коригується";

/// The fields the price after of a row is derived from.
const PRICE_SOURCES: &[&str] = &[
    "item",
    "saleLine",
    "equivalentDifference",
    "equivalentRateShipment",
    "equivalentRatePayment",
    "equivalentPaid",
    "date",
];

/// The header of «Коригування реалізації».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct SalesAdjustmentHeader {
    #[field(
        label = "Реалізація",
        meta = super::meta::posted_sale,
        hint = "Проведена реалізація, ціна якої зменшується; покупець, договір і режим ПДВ беруться з неї"
    )]
    pub sale: Link<Corrects, SalesInvoice>,
    /// The buyer of the sale: the deal party.
    #[field(
        label = "Покупець",
        ctor = engine::core_catalogs::counterparty_ref(Self::F.contract.name()),
        read_only,
        computed,
        hint = FROM_SALE,
        party(role = BUYER, settles)
    )]
    pub counterparty: Ref<Counterparty>,
    #[field(
        label = "Договір",
        ctor = fields::deal_contract(Self::F.counterparty.name(), Side::Customer),
        read_only,
        computed,
        hint = FROM_SALE
    )]
    pub contract: Ref<Contract>,
    /// The account the buyer pays an increase to: that of the sale, else the
    /// default.
    #[field(
        label = "Банківський рахунок організації",
        meta = |_f| fields::adjustment_bank_account_field(),
        facet = "Розрахунки"
    )]
    pub bank_account: Option<Ref<BankAccount>>,
    #[field(label = "Ціни", read_only, computed, hint = FROM_SALE)]
    pub vat_mode: Option<VatMode>,
    #[field(
        label = "Вид коригування",
        default_value(json!(AdjustmentKind::Decrease.code())),
        hint = "Зменшення — знижка, бонус, уцінка за якість; збільшення — доплата за переглянутою ціною (п. 192.1 ПКУ)"
    )]
    pub kind: Option<AdjustmentKind>,
    #[field(
        label = "Через низьку якість або гарантійну заміну",
        hint = "Довідкова позначка: зниження ціни через низьку якість товару чи гарантійну заміну. Якщо покупець не був платником ПДВ на дату постачання, податкові зобов'язання не зменшуються і з нею — лише в разі повернення товару з повною компенсацією його вартості (п. 192.2 ПКУ)"
    )]
    pub quality_defect: bool,
    /// The overpayment after a decrease is the seller's debt until it is refunded
    /// or credited by the parties as the payment of the supplies to come.
    #[field(
        label = "Переплату зараховано в аванс",
        hint = "Покупець уже заплатив більше за нову ціну, і сторони документально зарахували переплату в оплату наступних поставок: переплата стає авансом одержаним, тією ж датою — податкова накладна на аванс (п. 187.1 «а» ПКУ) і розрахунок коригування. Без позначки переплата — борг перед покупцем до її повернення, розрахунок коригування складається датою повернення",
        facet = "Розрахунки"
    )]
    pub credit_as_advance: bool,
    /// The difference of a price in the equivalent of a foreign currency ([`super::equivalent`]).
    #[field(
        label = "Різниця курсу еквівалента ціни",
        hint = "Договір у гривні, ціна — в еквіваленті валюти, оплата — за курсом дня платежу: різниця між відвантаженням і оплатою — інший операційний дохід (Дт 361 Кт 719) або витрати (Дт 949 Кт 361) на дату оплати, а не дохід від реалізації. Документ складають датою оплати, до документа оплати",
        facet = "Ціни"
    )]
    pub equivalent_difference: bool,
    #[field(
        label = "Курс на дату реалізації",
        hint = "Курс, за яким ціну перераховано у відвантаженні. Порожньо — курс НБУ на дату реалізації",
        facet = "Ціни",
        visible_when(Condition::field_in(Self::F.equivalent_difference, &["true"]))
    )]
    pub equivalent_rate_shipment: Option<Rate>,
    #[field(
        label = "Курс на дату оплати",
        hint = "Курс, за яким покупець платить за договором. Порожньо — курс НБУ на дату документа",
        facet = "Ціни",
        visible_when(Condition::field_in(Self::F.equivalent_difference, &["true"]))
    )]
    pub equivalent_rate_payment: Option<Rate>,
    #[field(
        label = "Сплачено, грн",
        hint = "Сума оплати з ПДВ, якщо покупець платить частинами: різниця рахується лише на оплачену частину. Порожньо — оплачено всю реалізацію",
        facet = "Ціни",
        visible_when(Condition::field_in(Self::F.equivalent_difference, &["true"]))
    )]
    pub equivalent_paid: Option<Amount>,
    #[field(
        label = "Підстава",
        hint = "Домовленість сторін про зміну ціни: додаткова угода, протокол, лист-погодження (номер і дата)"
    )]
    pub basis: Option<String>,
}

/// A goods row of an adjustment: a row of the sale, the quantity and the price before and after
/// (the quantity stays the same, since a return is what changes it) and the change in the contract
/// currency.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct AdjustmentGoodsRow {
    /// A row added by hand takes the first free row of the sale with its item (`fill`).
    #[field(
        label = "Номенклатура",
        meta = super::meta::goods_item_of_sale,
        derived(super::ROW_FROM_SALE, &["saleLine"])
    )]
    pub item: Ref<Item>,
    #[field(
        label = "Рядок реалізації",
        read_only,
        hint = "Номер рядка в реалізації, ціна якого коригується"
    )]
    pub sale_line: Option<i64>,
    #[field(
        label = "Кількість до",
        read_only,
        hint = "Відвантажено за реалізацією мінус повернуто покупцем"
    )]
    pub qty_before: Option<Qty>,
    #[field(
        label = "Ціна до",
        read_only,
        hint = "За реалізацією або за попереднім коригуванням"
    )]
    pub price_before: Option<Price>,
    #[field(
        label = "Кількість після",
        hint = "Кількість товару не змінюється: повернення оформлюють документом «Повернення товарів від покупця»",
        derived(super::ROW_FROM_SALE, &["item", "saleLine"])
    )]
    pub qty: Qty,
    #[field(
        label = "Ціна після",
        hint = "Нова ціна за домовленістю сторін, у тому самому режимі ПДВ, що й реалізація",
        derived(super::ROW_FROM_SALE, PRICE_SOURCES)
    )]
    pub price: Price,
    #[field(flatten)]
    pub change: ChangeFields,
}

/// A service row of an adjustment; here the volume may decrease too.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct AdjustmentServiceRow {
    #[field(
        label = "Номенклатура",
        meta = super::meta::service_item_of_sale,
        derived(super::ROW_FROM_SALE, &["saleLine"])
    )]
    pub item: Ref<Item>,
    #[field(
        label = "Рядок реалізації",
        read_only,
        hint = "Номер рядка в реалізації, ціна якого коригується"
    )]
    pub sale_line: Option<i64>,
    #[field(
        label = "Кількість до",
        read_only,
        hint = "За реалізацією або за попереднім коригуванням"
    )]
    pub qty_before: Option<Qty>,
    #[field(
        label = "Ціна до",
        read_only,
        hint = "За реалізацією або за попереднім коригуванням"
    )]
    pub price_before: Option<Price>,
    #[field(
        label = "Кількість після",
        hint = "Обсяг послуги за домовленістю сторін; не більше, ніж до коригування",
        derived(super::ROW_FROM_SALE, &["item", "saleLine"])
    )]
    pub qty: Qty,
    #[field(
        label = "Ціна після",
        hint = "Нова ціна за домовленістю сторін, у тому самому режимі ПДВ, що й реалізація",
        derived(super::ROW_FROM_SALE, PRICE_SOURCES)
    )]
    pub price: Price,
    #[field(flatten)]
    pub change: ChangeFields,
}

/// The change of a row (before − after of a decrease, after − before of an increase), in the VAT
/// mode of the sale and the contract currency.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ChangeFields {
    #[field(label = "Ставка ПДВ", read_only)]
    pub vat_rate: Option<VatRate>,
    #[field(
        label = "Сума зміни",
        default,
        read_only,
        currency_of = SalesAdjustmentHeader::F.contract
    )]
    pub amount: CurAmount,
    #[field(
        label = "ПДВ зміни",
        default,
        read_only,
        currency_of = SalesAdjustmentHeader::F.contract
    )]
    pub vat: CurAmount,
    #[field(
        label = "Усього зміни з ПДВ",
        default,
        read_only,
        currency_of = SalesAdjustmentHeader::F.contract
    )]
    pub total: CurAmount,
}

/// The tables of «Коригування реалізації» (the same as in the sale).
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct SalesAdjustmentTables {
    #[table(label = "Товари")]
    pub goods: Vec<AdjustmentGoodsRow>,
    #[table(label = "Послуги")]
    pub services: Vec<AdjustmentServiceRow>,
}
