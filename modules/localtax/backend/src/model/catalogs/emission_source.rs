//! «Стаціонарне джерело забруднення» `localtax.emission_source`: an organization's source for the
//! environmental tax, of emissions, of discharges (into a pond or lake, п. 245.4 ПКУ) or a waste
//! site (п. 246.4, 246.5 ПКУ). The return J0302006 has an annex for every source (п. 250.1, 250.2
//! ПКУ).

use engine::prelude::*;
use engine::typed::{CatalogFields, Ref};
use kernel::Katottg;

use super::common::KATOTTG_PATTERN;
use super::territorial_community::TerritorialCommunity;

pub const EMISSION_SOURCE: &str = "localtax.emission_source";

engine::catalog_kind!(
    /// «Стаціонарне джерело забруднення».
    pub EmissionSource = EMISSION_SOURCE
);
engine::typed_catalog!(EmissionSource => EmissionSourceData);

/// The card of an emission source (`emission_source.data`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct EmissionSourceData {
    #[field(label = "Територіальна громада")]
    pub community: Ref<TerritorialCommunity>,
    #[field(
        label = "Код АТО за КАТОТТГ (місце джерела)",
        hint = "UA і 17 цифр за Кодифікатором КАТОТТГ",
        semantic(FieldSemantic::Code),
        pattern(KATOTTG_PATTERN)
    )]
    pub katottg: Option<Katottg>,
    #[field(label = "Дозвіл на викиди (скиди)", summary)]
    pub permit: Option<String>,
    #[field(
        label = "Скид у ставки й озера",
        hint = "Податок за скиди у ставки й озера — з коефіцієнтом 1,5 (п. 245.4 ПКУ)"
    )]
    pub pond_or_lake: bool,
    #[field(
        label = "Місце розміщення відходів у межах населеного пункту або ближче 3 км",
        hint = "Коефіцієнт Кт: 3 — у межах населеного пункту або на відстані менше 3 км від його меж, 1 — далі (п. 246.5 ПКУ)"
    )]
    pub within_settlement: bool,
    #[field(
        label = "Звалище не забезпечує повного виключення забруднення",
        hint = "Коефіцієнт Ко = 3 для звалищ, які не забезпечують повного виключення забруднення атмосферного повітря або водних об'єктів (п. 246.4 ПКУ)"
    )]
    pub dump_without_full_protection: bool,
}

pub fn emission_source_meta() -> CatalogTypeMeta {
    let f = EmissionSourceData::F;
    CatalogTypeMeta::of(
        EMISSION_SOURCE,
        "Стаціонарне джерело забруднення",
        "Стаціонарні джерела забруднення",
    )
    .search_by(&["code", "name", f.permit.name()])
    .org_scoped()
    .data_of::<EmissionSourceData>()
}
