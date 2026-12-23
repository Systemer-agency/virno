//! The section «Транспортний податок» of the core's shared vehicle catalog (`vehicle`, the
//! extension `Of<Vehicle>`). A passenger car is an object of the transport tax (пп. 267.2.1 ПКУ;
//! the rows of J0303604) when its card is marked `transportTax`.

use engine::core_catalogs::{Vehicle, VehicleData, VehicleFuel, VehicleType};
use engine::extension::{ExtDecl, ExtRow, Extension, Of, Read, TargetField};
use engine::kinds::ExpenseItem;
use engine::meta::Condition;
use engine::prelude::*;
use engine::typed::{CatalogFields, DocFields, DocTables, FieldSet, Ref, TypedRow};
use kernel::{Month, Year};

use crate::model::catalogs::common::{CardTable, typed_text};
use crate::model::catalogs::luxury_car_entry::LuxuryEntry;
use crate::model::catalogs::place;
use crate::model::catalogs::territorial_community::TerritorialCommunity;

/// The shared catalog of vehicles (core); the module adds the section «Транспортний податок».
pub use engine::core_catalogs::VEHICLE;

/// The `transportTax` values for which the section's fields are shown.
const TAX: &[&str] = &["true"];

/// The section «Транспортний податок» of the shared vehicle card (`vehicle` of the core, its
/// extension): the J0303604 details that the core card does not have (the month of manufacture, the
/// registration, the community) and the marks of the Ministry of Economy's list (`luxuryList`).
/// None of them is checked without `transportTax`.
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct TransportTaxOnVehicle {
    #[field(
        label = "Транспортний податок (легковий автомобіль)",
        visible_when(Condition::field_in(VehicleData::F.vehicle_type, &[VehicleType::Car.code()])),
        hint = "Легковий автомобіль, який перевіряють за переліком Мінекономіки (пп. 267.2.1 ПКУ): з'являється розділ «Транспортний податок»",
        facet = "Податки"
    )]
    pub transport_tax: bool,
    #[field(
        label = "Місяць виготовлення (1–12)",
        ctor = int,
        visible_when(Condition::field_in(Self::F.transport_tax, TAX)),
        hint = "З роком випуску — графа 5 декларації J0303604 (мм.рррр); від нього рахують п'ять років",
        facet = "Характеристики"
    )]
    pub manufacture_month: Option<Month>,
    #[field(
        label = "Дата державної реєстрації",
        visible_when(Condition::field_in(Self::F.transport_tax, TAX)),
        facet = "Податки"
    )]
    pub registered_on: Option<Date>,
    #[field(
        label = "Знято з обліку (втрата права)",
        visible_when(Condition::field_in(Self::F.transport_tax, TAX)),
        facet = "Податки"
    )]
    pub deregistered_on: Option<Date>,
    #[field(
        label = "Громада за місцем реєстрації",
        visible_when(Condition::field_in(Self::F.transport_tax, TAX)),
        facet = "Податки"
    )]
    pub community: Option<Ref<TerritorialCommunity>>,
    #[field(
        label = "Стаття витрат транспортного податку",
        hint = "Порожньо — стаття «Транспортний податок»",
        visible_when(Condition::field_in(Self::F.transport_tax, TAX)),
        facet = "Податки"
    )]
    pub tax_expense_item: Option<Ref<ExpenseItem>>,
}

/// A mark of the list of the Ministry of Economy for a year (`luxuryList`).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct LuxuryMarkRow {
    #[field(label = "Рік переліку", ctor = int)]
    pub year: Year,
    #[field(label = "Є в переліку")]
    pub listed: bool,
    #[field(label = "Рядок переліку")]
    pub list_entry: Option<Ref<LuxuryEntry>>,
}

/// The marks of the list by year.
pub const LUXURY_LIST: CardTable<LuxuryMarkRow> =
    CardTable::new("luxuryList", "Перелік автомобілів (транспортний податок)");

/// [`is_tax_object`] of the card being saved (the hooks of the section): a malformed flag is off
/// here.
fn is_tax_object_input(data: &Row) -> bool {
    TransportTaxOnVehicle::read_draft(data)
        // saturate(input): the hooks read the card being saved; the generic save check reports a
        // malformed flag
        .value
        .transport_tax
        // saturate: a blank flag in a draft is off
        .unwrap_or(false)
}

/// The vehicle card is kept for the transport tax (`transportTax`).
pub fn is_tax_object(data: &Row) -> Result<bool> {
    Ok(TransportTaxOnVehicle::read_draft(data)
        .strict()?
        .transport_tax
        // saturate: a blank flag in a draft is off
        .unwrap_or(false))
}

/// Code of column 6 of J0303604 (примітка 10 до форми) for the fuel type of the shared vehicle
/// card (`fuelType`): both gases are «газ», код 5.
pub fn declaration_fuel_code(fuel: VehicleFuel) -> u32 {
    match fuel {
        VehicleFuel::Petrol => 1,
        VehicleFuel::Diesel => 2,
        VehicleFuel::Electric => 3,
        VehicleFuel::PetrolElectric => 4,
        VehicleFuel::Lpg | VehicleFuel::Cng => 5,
        VehicleFuel::DieselElectric => 6,
        VehicleFuel::PetrolGas => 7,
        VehicleFuel::DieselGas => 8,
    }
}

/// Errors in the J0303604 details of a car kept for the transport tax: VIN, month and year of
/// manufacture (графа 5, мм.рррр), fuel type (примітка 10), registration and community. They are
/// checked together before the generic checks (the extension's `fill`), so the accountant sees all
/// of them at once.
fn vehicle_errors(d: &Row) -> Vec<FieldError> {
    let v = VehicleData::F;
    let t = TransportTaxOnVehicle::F;
    // saturate(input): `vehicle_errors` reads a form, card or draft input before it is saved; the
    // generic save check reports a malformed field
    let card = VehicleData::read_draft(d).value;
    // saturate(input): `vehicle_errors` reads a form, card or draft input before it is saved; the
    // generic save check reports a malformed field
    let ext = TransportTaxOnVehicle::read_draft(d).value;
    let mut errors = Vec::new();
    let path = |name: &str| format!("data.{name}");
    let missing = |errors: &mut Vec<FieldError>, blank: bool, name: &str, label: &str| {
        if blank {
            errors.push(FieldError::new(
                path(name),
                format!("Не заповнено поле «{label}» (транспортний податок)"),
            ));
        }
    };
    match card.vehicle_type {
        Some(VehicleType::Car) => {}
        // Only a passenger car is an object of the transport tax; all other types are treated
        // alike.
        Some(
            VehicleType::Bus | VehicleType::Truck | VehicleType::DumpTruck | VehicleType::Special,
        )
        | None => errors.push(FieldError::new(
            path(v.vehicle_type.name()),
            "Транспортний податок сплачують лише за легкові автомобілі (пп. 267.2.1 ПКУ): оберіть тип «Легковий автомобіль» або зніміть позначку «Транспортний податок»",
        )),
    }
    // saturate: a blank VIN on a card stays blank
    let vin = card.vin.unwrap_or_default();
    if !engine::core_catalogs::vin_ok(vin.trim()) {
        errors.push(FieldError::new(
            path(v.vin.name()),
            engine::core_catalogs::vin_message(vin.trim()),
        ));
    }
    missing(
        &mut errors,
        d.blank_at(v.brand),
        v.brand.name(),
        v.brand.label(),
    );
    missing(
        &mut errors,
        d.blank_at(v.model),
        v.model.name(),
        v.model.label(),
    );
    if !card
        .manufacture_year
        .is_some_and(|y| (1000..=9999).contains(&y))
    {
        errors.push(FieldError::new(
            path(v.manufacture_year.name()),
            "Вкажіть рік випуску — чотири цифри (графа 5 форми J0303604)",
        ));
    }
    if ext.manufacture_month.is_none() {
        errors.push(FieldError::new(
            path(t.manufacture_month.name()),
            format!(
                "Місяць виготовлення — число від 1 до 12 (графа 5 форми J0303604, мм.рррр), а не «{}»",
                typed_text(d, t.manufacture_month)
            ),
        ));
    }
    if card.fuel_type.is_none() {
        errors.push(FieldError::new(
            path(v.fuel_type.name()),
            format!(
                "Вид пального — для графи 6 форми J0303604 оберіть одне з: {}",
                VehicleFuel::ALL
                    .iter()
                    .map(|f| format!("{} (код {})", f.label(), declaration_fuel_code(*f)))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    }
    missing(
        &mut errors,
        d.blank_at(t.registered_on),
        t.registered_on.name(),
        t.registered_on.label(),
    );
    missing(
        &mut errors,
        d.blank_at(t.community),
        t.community.name(),
        t.community.label(),
    );
    errors
}

/// The section's table parts: the marks of the Ministry of Economy's list by year
/// ([`LUXURY_LIST`]).
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct TransportTaxTables {
    #[table(
        label = "Перелік автомобілів (транспортний податок)",
        rename = "luxuryList"
    )]
    pub luxury_list: Vec<LuxuryMarkRow>,
}

/// Passenger cars: the section «Транспортний податок» of the core's shared vehicle card, with its
/// fields at the end of the card, the list marks, its checks and the place of passenger cars in the
/// module's section.
impl Extension for TransportTaxOnVehicle {
    type On = Of<Vehicle>;
    type Fields = Self;
    type Tables = TransportTaxTables;
    /// The core card fields that the J0303604 checks read (`vehicle_errors`).
    const GUARDS: &'static [TargetField<Of<Vehicle>>] = &[
        TargetField::owner(VehicleData::F.vehicle_type),
        TargetField::owner(VehicleData::F.vin),
        TargetField::owner(VehicleData::F.brand),
        TargetField::owner(VehicleData::F.model),
        TargetField::owner(VehicleData::F.manufacture_year),
        TargetField::owner(VehicleData::F.fuel_type),
    ];

    fn declare(d: &mut ExtDecl<'_, Self>) {
        d.place(place(
            30,
            "catalogs",
            Some("Легкові автомобілі (транспортний податок)"),
        ));
    }

    /// The section's checks, run all together before the generic card checks (where
    /// `catalog_before_save` runs), only for a car kept for the tax.
    fn fill(_r: &dyn PostingReads, on: &Read<Self>, _ext: &mut ExtRow<'_, Self>) -> Result<()> {
        if !is_tax_object_input(&on.item.data) {
            return Ok(());
        }
        Error::check(vehicle_errors(&on.item.data))
    }
}
