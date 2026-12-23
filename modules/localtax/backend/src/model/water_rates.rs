//! Rates of rent for special water use (ст. 255 ПКУ) as dated norm lists. A version holds the whole
//! table of a subparagraph as one wording of the law set it, with rows keyed by region
//! (пп. 255.5.2), basin (пп. 255.5.1) or water use (пп. 255.5.5–255.5.7). The data is in
//! `norms/localtax.yaml` (five versions: 2015, 2016, 2017, 2018–2021, from 2022); the accountant
//! adds a version in «Норми законодавства».

use engine::norms::NUMBER as KD;
use engine::norms::keys::def;
use engine::norms::{NormChoice, NormSwitch, NormVariant, NormVariants};
use engine::norms::{NormColumn, NormKind, NormList, NormRow, NormUnit};
use kernel::{Amount, Exact};

use crate::model::norms::Key;

/// A row of [`UNDERGROUND_RATES`]: the region (a code of `WaterRegion`), its part (`WHOLE`; before
/// 2022 eight regions have two rows, `LISTED_DISTRICTS` (the districts named in the subparagraph)
/// and `OTHER`), the text of the law, the rate and its unit V, м³ (100: «гривень за 100 куб.
/// метрів»).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UndergroundRow {
    pub region: String,
    pub part: String,
    pub name: String,
    pub rate: Amount,
    pub divisor: u32,
}

/// The part of a row of [`UNDERGROUND_RATES`] that is the whole region (the parts of a split
/// region before 2022 are the codes of the card, `RegionPart`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
#[code_enum(closed)]
pub enum RatesPart {
    #[value(code = "WHOLE", label = "Уся область")]
    Whole,
}

/// The part of a row that is the whole region.
pub const WHOLE_REGION: &str = RatesPart::Whole.code();

impl NormRow for UndergroundRow {
    const COLUMNS: &'static [NormColumn] = &[
        NormColumn {
            name: "region",
            label: "Регіон (код)",
            unit: NormUnit::Code,
        },
        NormColumn {
            name: "part",
            label: "Частина області (WHOLE — уся; LISTED_DISTRICTS — названі райони; OTHER — інші одиниці)",
            unit: NormUnit::Code,
        },
        NormColumn {
            name: "name",
            label: "Найменування регіону в ПКУ",
            unit: NormUnit::Code,
        },
        NormColumn {
            name: "rate",
            label: "Ставка, грн за 100 м³",
            unit: NormUnit::Uah,
        },
        NormColumn {
            name: "divisor",
            label: "Одиниця ставки, м³ (V р. 11 додатка 5)",
            unit: NormUnit::Count,
        },
    ];
}

/// A row of [`SURFACE_RATES`]: the scheme of the version (`BASIN`: river basins, until 31.12.2021;
/// `DISTRICT`: river basin districts, from 01.01.2022), the code of the basin or district, the text
/// of the law, the rate and its unit V, м³ (100: «гривень за 100 куб. метрів»).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SurfaceRow {
    pub scheme: String,
    pub basin: String,
    pub name: String,
    pub rate: Amount,
    pub divisor: u32,
}

/// The scheme of the rows of a redaction of [`SURFACE_RATES`].
pub const SCHEME_BASIN: &str = "BASIN";
pub const SCHEME_DISTRICT: &str = "DISTRICT";

impl NormRow for SurfaceRow {
    const COLUMNS: &'static [NormColumn] = &[
        NormColumn {
            name: "scheme",
            label: "Будова (BASIN — басейни річок до 2022; DISTRICT — райони річкових басейнів)",
            unit: NormUnit::Code,
        },
        NormColumn {
            name: "basin",
            label: "Басейн або район басейну (код)",
            unit: NormUnit::Code,
        },
        NormColumn {
            name: "name",
            label: "Найменування в ПКУ",
            unit: NormUnit::Code,
        },
        NormColumn {
            name: "rate",
            label: "Ставка, грн за 100 м³",
            unit: NormUnit::Uah,
        },
        NormColumn {
            name: "divisor",
            label: "Одиниця ставки, м³ (V р. 11 додатка 5)",
            unit: NormUnit::Count,
        },
    ];
}

/// A row of [`USE_RATES`]: the water use (`BEVERAGES`: пп. 255.5.6; `FISHERY`: пп. 255.5.5;
/// `MINE_WATER`: пп. 255.5.7), the kind of water (`SURFACE`, `UNDERGROUND`, `ANY`), the text, the
/// rate and the divisor V of р. 11 додатка 5 (примітка 16: 1 for beverages, 10 000 for fish
/// farming, 100 for mine water).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UseRow {
    #[serde(rename = "use")]
    pub water_use: String,
    pub kind: String,
    pub name: String,
    pub rate: Amount,
    pub divisor: u32,
}

impl NormRow for UseRow {
    const COLUMNS: &'static [NormColumn] = &[
        NormColumn {
            name: "use",
            label: "Напрям використання (BEVERAGES, FISHERY, MINE_WATER)",
            unit: NormUnit::Code,
        },
        NormColumn {
            name: "kind",
            label: "Вид води (SURFACE, UNDERGROUND, ANY)",
            unit: NormUnit::Code,
        },
        NormColumn {
            name: "name",
            label: "Найменування в ПКУ",
            unit: NormUnit::Code,
        },
        NormColumn {
            name: "rate",
            label: "Ставка, грн",
            unit: NormUnit::Uah,
        },
        NormColumn {
            name: "divisor",
            label: "Одиниця ставки, м³ (V р. 11 додатка 5)",
            unit: NormUnit::Count,
        },
    ];
}

/// Ставки рентної плати за спеціальне використання підземних вод за регіонами (пп. 255.5.2 ПКУ).
pub const UNDERGROUND_RATES: NormList<UndergroundRow> = NormList::new(def(
    "localtax.water_rent_underground_rates",
    "Рентна плата: ставки за спеціальне використання підземних вод за регіонами, грн за 100 м³ (пп. 255.5.2 ПКУ)",
    NormKind::List,
    None,
));

/// Ставки рентної плати за спеціальне використання поверхневих вод за басейнами (пп. 255.5.1 ПКУ).
pub const SURFACE_RATES: NormList<SurfaceRow> = NormList::new(def(
    "localtax.water_rent_surface_rates",
    "Рентна плата: ставки за спеціальне використання поверхневих вод за басейнами річок (до 2022) і районами річкових басейнів, грн за 100 м³ (пп. 255.5.1 ПКУ)",
    NormKind::List,
    None,
));

/// Ставки рентної плати за напрямами використання води: напої, рибництво, шахтна вода
/// (пп. 255.5.5–255.5.7 ПКУ).
pub const USE_RATES: NormList<UseRow> = NormList::new(def(
    "localtax.water_rent_use_rates",
    "Рентна плата: ставки за воду в складі напоїв, для рибництва, шахтну, кар'єрну й дренажну воду (пп. 255.5.5–255.5.7 ПКУ)",
    NormKind::List,
    None,
));

/// The coefficient of the thermal power plants with a direct-flow water supply (п. 255.6 ПКУ,
/// р. 10.1 додатка 5).
pub const THERMAL_COEFFICIENT: Key<Exact> = Key::new(
    def(
        "localtax.water_rent_thermal_coefficient",
        "Рентна плата: коефіцієнт для теплоелектростанцій з прямоточною системою водопостачання (п. 255.6 ПКУ)",
        KD,
        None,
    ),
    |e| e,
);

/// The coefficient of the housing and utility enterprises (п. 255.7 ПКУ, р. 10.2 додатка 5).
pub const HOUSING_COEFFICIENT: Key<Exact> = Key::new(
    def(
        "localtax.water_rent_housing_coefficient",
        "Рентна плата: коефіцієнт для житлово-комунальних підприємств (п. 255.7 ПКУ)",
        KD,
        None,
    ),
    |e| e,
);

/// The volume the coefficient of п. 255.7 ПКУ applies to: before 2022, the whole volume of a
/// housing and utility enterprise; from 01.01.2022, only the volume within the technological
/// standards of drinking water (Закон № 1914-IX). The program does not split the volume, the
/// accountant does it with the cards (4.x.x and 1.x.x); under the variant in force from 2022 the
/// calculation gives a warning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HousingScope {
    WholeVolume,
    DrinkingWaterNormatives,
}

impl NormVariants for HousingScope {
    const VARIANTS: &'static [NormVariant] = &[
        NormVariant {
            code: "WHOLE_VOLUME",
            label: "На весь обсяг води житлово-комунального підприємства",
        },
        NormVariant {
            code: "DRINKING_WATER_NORMATIVES",
            label: "Лише на обсяг у межах технологічних нормативів використання питної води",
        },
    ];

    fn of_code(code: &str) -> Option<Self> {
        match code {
            "WHOLE_VOLUME" => Some(HousingScope::WholeVolume),
            "DRINKING_WATER_NORMATIVES" => Some(HousingScope::DrinkingWaterNormatives),
            _ => None,
        }
    }
}

/// На який обсяг житлово-комунального підприємства діє коефіцієнт 0,3 (п. 255.7 ПКУ).
pub const HOUSING_SCOPE: NormChoice<HousingScope> = NormChoice::new(def(
    "localtax.water_rent_housing_scope",
    "Рентна плата: на який обсяг води житлово-комунального підприємства діє коефіцієнт п. 255.7 ПКУ",
    NormKind::Code,
    None,
));

/// The multiplier of the rent without the means of measurement that can be installed
/// (пп. 255.11.10 абз. 2 ПКУ, р. 10.3 додатка 5).
pub const NO_METER_MULTIPLIER: Key<Exact> = Key::new(
    def(
        "localtax.water_rent_no_meter_multiplier",
        "Рентна плата: кратність без засобів вимірювальної техніки, якщо їх можна встановити (пп. 255.11.10 ПКУ)",
        KD,
        None,
    ),
    |e| e,
);

/// From 08.08.2025 an integrated environmental permit counts as a document with water use limits
/// (пп. 255.11.15 ПКУ у ред. Закону № 4536-IX). Before that date, a card whose limits come from
/// such a permit counts as having no permit with limits: the whole volume is above the limit.
pub const INTEGRATED_PERMIT: NormSwitch = NormSwitch::new(def(
    "localtax.water_rent_integrated_permit",
    "Рентна плата: інтегрований довкіллєвий дозвіл — дозвільний документ з лімітами використання води (пп. 255.11.15 ПКУ)",
    NormKind::Integer,
    None,
));
