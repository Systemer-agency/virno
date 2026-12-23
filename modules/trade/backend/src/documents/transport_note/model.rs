//! The structure of «Товарно-транспортна накладна»: the header [`TransportNoteHeader`] with the
//! details of a consignment note (Закон № 2344-III «Про автомобільний транспорт» ст. 48 ч. 3), the
//! goods [`TransportGoodsRow`] (графи 1–10 of the form № 1-ТН, Правила № 363 п. 11.6) and the
//! totals [`TransportNoteTotals`].

use engine::kinds::{Contract, Counterparty, Item};
use engine::people::person::Person;
use engine::prelude::*;
use engine::typed::{DocFields, DocTables, DocTotals, Ref};

use crate::documents::fields;

engine::document_kind!(
    /// «Товарно-транспортна накладна».
    pub TransportNote = "trade.transport_note"
);
engine::typed_document!(TransportNote => header = TransportNoteHeader, tables = TransportNoteTables, totals = TransportNoteTotals);

/// The header of «Товарно-транспортна накладна»: the parties of the carriage, the driver, the
/// vehicle and the trailer with their dimensions, the points of loading and unloading.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct TransportNoteHeader {
    /// The consignee; by default, the buyer of the sale.
    #[field(label = "Вантажоодержувач", party())]
    pub counterparty: Ref<Counterparty>,
    /// The contract of the sale the goods go under (for the reference of the print form).
    #[field(label = "Договір", read_only)]
    pub contract: Option<Ref<Contract>>,
    #[field(label = "Місце складання")]
    pub place_of_issue: Option<String>,
    /// The goods are carried by the vehicle of the organization: it is the carrier itself.
    #[field(label = "Власний транспорт")]
    pub own_transport: bool,
    #[field(
        label = "Автомобільний перевізник",
        party(),
        hint = "Обов'язковий реквізит ТТН, якщо вантаж везе не власний транспорт організації"
    )]
    pub carrier: Option<Ref<Counterparty>>,
    /// The driver: a natural person card, not an employee record, because the driver often works
    /// for the carrier, not the organization. The form prints the full name from the card (Закон
    /// № 2344-III ст. 48 ч. 3: прізвище, ім'я, по батькові водія); the licence number stays a text
    /// field of the note.
    #[field(
        label = "Водій",
        hint = "Картка фізичної особи — водій перевізника чи власний; друк бере прізвище, ім'я, по батькові з картки"
    )]
    pub driver: Option<Ref<Person>>,
    #[field(label = "Водій: номер посвідчення")]
    pub driver_license: Option<String>,
    #[field(label = "Автомобіль: марка", facet = "Автомобіль")]
    pub vehicle_make: Option<String>,
    #[field(label = "Автомобіль: модель", facet = "Автомобіль")]
    pub vehicle_model: Option<String>,
    #[field(label = "Автомобіль: тип", facet = "Автомобіль")]
    pub vehicle_type: Option<String>,
    #[field(label = "Автомобіль: реєстраційний номер", facet = "Автомобіль")]
    pub vehicle_reg_number: Option<String>,
    #[field(label = "Причіп: марка", facet = "Причіп")]
    pub trailer_make: Option<String>,
    #[field(label = "Причіп: модель", facet = "Причіп")]
    pub trailer_model: Option<String>,
    #[field(label = "Причіп: тип", facet = "Причіп")]
    pub trailer_type: Option<String>,
    #[field(label = "Причіп: реєстраційний номер", facet = "Причіп")]
    pub trailer_reg_number: Option<String>,
    #[field(label = "Довжина, м", facet = "Характеристики")]
    pub length: Option<Qty>,
    #[field(label = "Ширина, м", facet = "Характеристики")]
    pub width: Option<Qty>,
    #[field(label = "Висота, м", facet = "Характеристики")]
    pub height: Option<Qty>,
    #[field(label = "Загальна вага з вантажем, кг", facet = "Характеристики")]
    pub gross_weight_with_cargo: Option<Qty>,
    #[field(label = "Пункт завантаження")]
    pub loading_point: Option<String>,
    #[field(label = "Пункт розвантаження")]
    pub unloading_point: Option<String>,
    #[field(label = "Супровідні документи на вантаж")]
    pub accompanying_documents: Option<String>,
}

/// A row of the goods: the item, its quantity, the price and the amount with VAT (as the sale
/// has them), the packaging, the places and the gross weight.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct TransportGoodsRow {
    #[field(label = "Номенклатура", meta = fields::goods_item)]
    pub item: Ref<Item>,
    #[field(label = "Кількість")]
    pub qty: Qty,
    #[field(label = "Ціна з ПДВ")]
    pub price: Option<Price>,
    #[field(label = "Сума з ПДВ", default, read_only, skip_on_tab)]
    pub amount: Amount,
    #[field(label = "У т. ч. ПДВ", default)]
    pub vat: Amount,
    #[field(label = "Вид пакування")]
    pub packaging: Option<String>,
    #[field(
        label = "Кількість місць",
        hint = "Порожнє — кількість, якщо вона ціла",
        derived(super::PLACES, &["qty"])
    )]
    pub places: Option<Qty>,
    #[field(
        label = "Маса брутто, кг",
        hint = "Порожнє — кількість × маса одиниці з картки номенклатури",
        derived(super::GROSS_WEIGHT, &["qty", "item"])
    )]
    pub gross_weight_kg: Option<Qty>,
}

/// The tables of «Товарно-транспортна накладна».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct TransportNoteTables {
    #[table(label = "Відомості про вантаж")]
    pub goods: Vec<TransportGoodsRow>,
}

/// The totals: the gross weight and the places of the cargo, the amount with VAT and the VAT.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct TransportNoteTotals {
    #[field(no_meta, default)]
    pub gross_weight_kg: Qty,
    #[field(no_meta, default)]
    pub places: Qty,
    #[field(no_meta, default)]
    pub total: Amount,
    #[field(no_meta, default)]
    pub vat: Amount,
}

impl TransportNoteTotals {
    /// The labels of the totals (the line under the form).
    pub const LABELS: [(&'static str, &'static str); 4] = [
        ("grossWeightKg", "Маса брутто, кг"),
        ("places", "Кількість місць"),
        engine::meta::total_labels::TOTAL,
        engine::meta::total_labels::VAT,
    ];
}
