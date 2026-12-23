//! «Вид відходів» `localtax.waste_kind`: waste for whose placement the environmental tax is paid
//! (ст. 246 ПКУ), by hazard class (п. 246.2; without a class it counts as class I, п. 246.3) or as
//! an item paid per unit (п. 246.1). The rates are the norm `localtax.eco_waste_rates`.

use engine::prelude::*;
use engine::typed::{CatalogFields, FieldEnum};

pub const WASTE_KIND: &str = "localtax.waste_kind";

engine::catalog_kind!(
    /// «Вид відходів».
    pub WasteKind = WASTE_KIND
);
engine::typed_catalog!(WasteKind => WasteKindData);

/// The hazard class of waste (п. 246.2 ПКУ).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WasteClass {
    #[value(code = "I", label = "I клас небезпеки")]
    I,
    #[value(code = "II", label = "II клас небезпеки")]
    Ii,
    #[value(code = "III", label = "III клас небезпеки")]
    Iii,
    #[value(code = "IV", label = "IV клас небезпеки")]
    Iv,
    #[value(
        code = "IV_MINING",
        label = "IV клас — малонебезпечні нетоксичні відходи гірничодобувної промисловості"
    )]
    IvMining,
}

impl WasteClass {
    /// The code of the row of `localtax.eco_waste_rates`.
    pub fn rate_code(self) -> &'static str {
        match self {
            WasteClass::I => "CLASS_I",
            WasteClass::Ii => "CLASS_II",
            WasteClass::Iii => "CLASS_III",
            WasteClass::Iv => "CLASS_IV",
            WasteClass::IvMining => "CLASS_IV_MINING",
        }
    }
}

/// An item paid per unit (п. 246.1 ПКУ).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WasteItem {
    #[value(
        code = "MERCURY_EQUIPMENT",
        label = "Обладнання з ртуттю, елементи з іонізуючим випромінюванням"
    )]
    MercuryEquipment,
    #[value(code = "FLUORESCENT_LAMPS", label = "Люмінесцентні лампи")]
    FluorescentLamps,
}

/// The card of a kind of waste (`waste_kind.data`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct WasteKindData {
    #[field(
        label = "Клас небезпеки",
        hint = "Без класу й без одиниці п. 246.1 — ставка I класу (п. 246.3 ПКУ)",
        summary
    )]
    pub waste_class: Option<WasteClass>,
    #[field(
        label = "Податок за одиницю (п. 246.1 ПКУ)",
        hint = "Ртутні лампи, обладнання з ртуттю — за штуку, а не за тонну"
    )]
    pub listed_item: Option<WasteItem>,
}

impl WasteKindData {
    /// The rate's row code: an item of п. 246.1, else the class (class I if there is no class,
    /// п. 246.3).
    pub fn rate_code(&self) -> &'static str {
        match (self.listed_item, self.waste_class) {
            (Some(item), _) => item.code(),
            (None, Some(class)) => class.rate_code(),
            (None, None) => WasteClass::I.rate_code(),
        }
    }

    /// Whether the waste is counted in units (п. 246.1), not in tonnes.
    pub fn per_unit(&self) -> bool {
        self.listed_item.is_some()
    }
}

pub fn waste_kind_meta() -> CatalogTypeMeta {
    CatalogTypeMeta::of(WASTE_KIND, "Вид відходів", "Види відходів")
        .search_by(&["code", "name"])
        .data_of::<WasteKindData>()
}
