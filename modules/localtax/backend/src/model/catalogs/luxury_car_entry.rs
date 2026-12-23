//! «Автомобіль з переліку для транспортного податку» `localtax.luxury_car_entry`: the Ministry of
//! Economy's list of passenger cars for a tax year (пп. 267.2.1 ПКУ), imported by
//! `localtax.luxuryCar.import`.

use engine::prelude::*;
use engine::typed::{CatalogFields, FieldEnum};
use kernel::Year;

pub const LUXURY_ENTRY: &str = "localtax.luxury_car_entry";

engine::catalog_kind!(
    /// «Автомобіль з переліку для транспортного податку».
    pub LuxuryEntry = LUXURY_ENTRY
);
engine::typed_catalog!(LuxuryEntry => LuxuryEntryData);

/// Types of fuel of the list (`luxury_car_entry.fuel`): the list names only «газ».
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LuxuryFuel {
    #[value(code = "PETROL", label = "Бензин")]
    Petrol,
    #[value(code = "DIESEL", label = "Дизельне паливо")]
    Diesel,
    #[value(code = "ELECTRIC", label = "Електроенергія")]
    Electric,
    #[value(code = "PETROL_ELECTRIC", label = "Бензин і електроенергія")]
    PetrolElectric,
    #[value(code = "GAS", label = "Газ")]
    Gas,
    #[value(code = "DIESEL_ELECTRIC", label = "Дизельне паливо і електроенергія")]
    DieselElectric,
    #[value(code = "PETROL_GAS", label = "Бензин і газ")]
    PetrolGas,
    #[value(code = "DIESEL_GAS", label = "Дизельне паливо і газ")]
    DieselGas,
}

impl LuxuryFuel {
    /// Code of column 6 of J0303604 (примітка 10 до форми).
    pub fn form_code(self) -> u32 {
        match self {
            LuxuryFuel::Petrol => 1,
            LuxuryFuel::Diesel => 2,
            LuxuryFuel::Electric => 3,
            LuxuryFuel::PetrolElectric => 4,
            LuxuryFuel::Gas => 5,
            LuxuryFuel::DieselElectric => 6,
            LuxuryFuel::PetrolGas => 7,
            LuxuryFuel::DieselGas => 8,
        }
    }
}

/// A row of the list (`luxury_car_entry.data`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct LuxuryEntryData {
    #[field(label = "Податковий рік", ctor = int)]
    pub year: Year,
    #[field(label = "Марка", summary)]
    pub brand: String,
    #[field(label = "Модель", summary)]
    pub model: String,
    #[field(label = "Рік випуску")]
    pub manufacture_year: Option<i64>,
    #[field(label = "Об'єм двигуна, куб. см")]
    pub engine_cc: Option<i64>,
    #[field(label = "Тип пального")]
    pub fuel: Option<LuxuryFuel>,
    /// The file and the date of the list the entry comes from, as a text (stored as `source`).
    #[field(rename = "source", label = "Джерело (файл, дата)")]
    pub origin: Option<String>,
}

pub fn luxury_meta() -> CatalogTypeMeta {
    let f = LuxuryEntryData::F;
    CatalogTypeMeta::of(
        LUXURY_ENTRY,
        "Автомобіль з переліку для транспортного податку",
        "Перелік автомобілів (транспортний податок)",
    )
    .search_by(&["code", "name", f.brand.name(), f.model.name()])
    .data_of::<LuxuryEntryData>()
}
