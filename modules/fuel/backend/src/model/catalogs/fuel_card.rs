//! «Паливна картка» (`fuel.card`): the card of a fuel card of a supplier ([`FuelCardData`]).

use engine::core_catalogs::{PURCHASE_CONTRACTS, Vehicle};
use engine::kinds::{Contract, Counterparty, Employee, Warehouse};
use engine::prelude::*;
use engine::typed::{CatalogFields, FieldEnum, FieldSet, Kind, Ref};

use super::warehouse::{FUEL_PLACE, FuelPlace};

engine::catalog_kind!(
    /// «Паливна картка».
    pub FuelCard = "fuel.card"
);
engine::typed_catalog!(FuelCard => FuelCardData);

/// Catalog of fuel cards.
pub const FUEL_CARD: &str = FuelCard::CODE;

/// The kind of a fuel card (`fuel_card.kind`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FuelCardKind {
    #[value(code = "LITRES", label = "Літрова (кількість пального передоплачено)")]
    Litres,
    #[value(code = "HRYVNIA", label = "Гривнева (передоплата грошима)")]
    Hryvnia,
}

/// The card of a fuel card (`fuel_card.data`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct FuelCardData {
    #[field(
        label = "Номер картки (останні 4–6 цифр)",
        hint = "Повний номер картки не зберігаємо",
        summary
    )]
    pub number: String,
    #[field(label = "Вид картки", default_value(json!(FuelCardKind::Litres.code())))]
    pub kind: FuelCardKind,
    // A field of a card is not a party of a document (`party` is refused by `CatalogFields`): the
    // issuer is the supplier the contract is filtered by.
    #[field(label = "Постачальник (емітент)")]
    pub supplier: Option<Ref<Counterparty>>,
    #[field(
        label = "Договір",
        ctor = engine::core_catalogs::contract_ref(Self::F.supplier.name(), PURCHASE_CONTRACTS)
    )]
    pub contract: Option<Ref<Contract>>,
    #[field(key,
        label = "Місце зберігання пального",
        choice(
            ChoiceParam::values(FUEL_PLACE, &[FuelPlace::Card.code()])
                .message("Склад «{value}» не літрова паливна картка: у картці складу вкажіть вид місця «Літрова паливна картка»")
        ),
        hint = "Для літрової картки: склад виду «Літрова паливна картка», на якому лежить передоплачене пальне"
    )]
    pub place: Option<Ref<Warehouse>>,
    #[field(label = "Транспортний засіб")]
    pub vehicle: Option<Ref<Vehicle>>,
    #[field(label = "Водій")]
    pub driver: Option<Ref<Employee>>,
    #[field(label = "Дійсна до")]
    pub valid_to: Option<Date>,
    #[field(label = "Заблокована")]
    pub blocked: bool,
}

/// «Паливна картка».
pub fn fuel_card_meta() -> CatalogTypeMeta {
    let f = FuelCardData::F;
    CatalogTypeMeta::of(FUEL_CARD, "Паливна картка", "Паливні картки")
        .search_by(&["code", "name", f.number.name()])
        .org_scoped()
        .data_of::<FuelCardData>()
        // Semantic groups: the number, the kind, the vehicle and the driver are the card itself.
        .facet("Розрахунки", &[f.supplier.name(), f.contract.name()])
        .facet("Облік", &[f.place.name()])
        .facet("Строки", &[f.valid_to.name(), f.blocked.name()])
}

/// The data of a stored fuel card (every field may be blank; a malformed one is an error of its
/// field).
pub fn card_of(item: &CatalogItem) -> Result<<FuelCardData as FieldSet>::Draft> {
    item.data_draft::<FuelCardData>().strict()
}
