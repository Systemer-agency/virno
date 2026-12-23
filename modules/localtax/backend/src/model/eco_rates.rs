//! Environmental tax rates (розділ VIII ПКУ) as dated norm lists: emissions into the air
//! (п. 243.1–243.3), discharges into water bodies (п. 245.1–245.3) and waste placement
//! (п. 246.1–246.3), with the coefficients of п. 245.4, 246.4, 246.5 and the share of п. 249.7. A
//! pollutant card says which rate applies to it (`rateBasis`); the rates themselves come from the
//! law, not the card. The data is in `norms/localtax.yaml`. The lists are «не діє» before
//! 01.01.2014 ([`RATES_BEFORE_2014`]).

use engine::norms::NUMBER as KD;
use engine::norms::keys::{NotInForce, def};
use engine::norms::{NormColumn, NormKind, NormList, NormRow, NormUnit};
use kernel::{Amount, Exact, Percent};

use crate::model::norms::Key;

/// A row of a list keyed by a substance or item code (п. 243.1, 245.1, 246.1–246.2): the code, the
/// text of the law and the rate, грн за 1 т (per unit under п. 246.1).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CodeRateRow {
    pub code: String,
    pub name: String,
    pub rate: Amount,
}

impl NormRow for CodeRateRow {
    const COLUMNS: &'static [NormColumn] = &[
        NormColumn {
            name: "code",
            label: "Код",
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
    ];
}

/// The program's message about the environmental tax of a quarter before 2014, when the rate lists
/// (and [`crate::model::norms::ECO_CO2_RATE`]) are not in force. This is a limitation of the
/// program: in 2011–2013 the rates of ст. 243, 244, 245, 246 ПКУ applied at 50 % (2011–2012) and 75
/// % (2013), under п. 2 підрозд. 5 розд. XX ПКУ; the program does not keep that share (it would
/// need a norm for it).
pub const RATES_BEFORE_2014: &str = "екологічний податок за 2011–2013 роки програма не рахує: ставки тоді застосовувались у розмірі 50 % (2011–2012 роки) і 75 % (2013 рік) від ставок статей 243, 244, 245 і 246 ПКУ (п. 2 підрозд. 5 розд. XX ПКУ). Нарахуйте податок за ці квартали ручною операцією";

/// Rates of the environmental tax for emissions of individual pollutants, грн за 1 т (п. 243.1
/// ПКУ); the code follows the return's codifier (243.1.001 …).
pub const AIR_RATES: NormList<CodeRateRow, NotInForce> = NormList::new(def(
    "localtax.eco_air_rates",
    "Екологічний податок: ставки за викиди окремих забруднюючих речовин, грн за 1 т (п. 243.1 ПКУ)",
    NormKind::List,
    None,
))
.or_not_in_force();

/// Rates for emissions of substances not named in п. 243.1, by hazard class I–IV, грн за 1 т
/// (п. 243.2 ПКУ; under п. 243.5, without a class or ОБРВ, as class I); the code is `I` … `IV`.
pub const AIR_CLASS_RATES: NormList<CodeRateRow, NotInForce> = NormList::new(def(
    "localtax.eco_air_class_rates",
    "Екологічний податок: ставки за викиди речовин за класом небезпечності, грн за 1 т (п. 243.2 ПКУ)",
    NormKind::List,
    None,
))
.or_not_in_force();

/// Rates for emissions of substances without a class, by the approximately safe exposure level
/// (ОБРВ, мг/м³), грн за 1 т (п. 243.3 ПКУ); the code is the range (`BELOW_0_0001` … `ABOVE_0_1`).
pub const AIR_OBRV_RATES: NormList<CodeRateRow, NotInForce> = NormList::new(def(
    "localtax.eco_air_obrv_rates",
    "Екологічний податок: ставки за викиди речовин без класу за ОБРВ, грн за 1 т (п. 243.3 ПКУ)",
    NormKind::List,
    None,
))
.or_not_in_force();

/// За скиди окремих забруднюючих речовин у водні об'єкти, грн за 1 т (п. 245.1 ПКУ).
pub const DISCHARGE_RATES: NormList<CodeRateRow, NotInForce> = NormList::new(def(
    "localtax.eco_discharge_rates",
    "Екологічний податок: ставки за скиди окремих забруднюючих речовин у водні об'єкти, грн за 1 т (п. 245.1 ПКУ)",
    NormKind::List,
    None,
))
.or_not_in_force();

/// Rates for discharges of substances not named in п. 245.1, by ГДК or ОБРВ (мг/л), грн за 1 т
/// (п. 245.2 ПКУ; under п. 245.3, without ГДК and ОБРВ, by the lowest ГДК, the row `UP_TO_0_001`).
pub const DISCHARGE_GDK_RATES: NormList<CodeRateRow, NotInForce> = NormList::new(def(
    "localtax.eco_discharge_gdk_rates",
    "Екологічний податок: ставки за скиди речовин за ГДК або ОБРВ, грн за 1 т (п. 245.2, 245.3 ПКУ)",
    NormKind::List,
    None,
))
.or_not_in_force();

/// Rates for waste placement: per unit (п. 246.1; the code is the kind of waste) and per 1 т by
/// hazard class (п. 246.2; the codes `CLASS_I` … `CLASS_IV_MINING`; under п. 246.3, without a class
/// as class I).
pub const WASTE_RATES: NormList<CodeRateRow, NotInForce> = NormList::new(def(
    "localtax.eco_waste_rates",
    "Екологічний податок: ставки за розміщення відходів, грн за 1 т або за одиницю (п. 246.1, 246.2 ПКУ)",
    NormKind::List,
    None,
))
.or_not_in_force();

/// The coefficient of the discharges into ponds and lakes (п. 245.4, «Кос» п. 249.5 ПКУ).
pub const DISCHARGE_LAKE_COEFFICIENT: Key<Exact> = Key::new(
    def(
        "localtax.eco_discharge_lake_coefficient",
        "Екологічний податок: коефіцієнт за скиди у ставки й озера (п. 245.4 ПКУ)",
        KD,
        None,
    ),
    |e| e,
);

/// The coefficient of a dump that does not exclude the pollution fully (п. 246.4, «Ко» п. 249.6).
pub const WASTE_DUMP_COEFFICIENT: Key<Exact> = Key::new(
    def(
        "localtax.eco_waste_dump_coefficient",
        "Екологічний податок: коефіцієнт за розміщення відходів на звалищах без повного виключення забруднення (п. 246.4 ПКУ)",
        KD,
        None,
    ),
    |e| e,
);

/// The coefficient for a waste site within a settlement or less than 3 km from it (п. 246.5, «Кт»
/// п. 249.6 ПКУ).
pub const WASTE_NEAR_COEFFICIENT: Key<Exact> = Key::new(
    def(
        "localtax.eco_waste_near_coefficient",
        "Екологічний податок: коефіцієнт за розміщення відходів у межах населеного пункту або на відстані менше 3 км від його меж (п. 246.5 ПКУ)",
        KD,
        None,
    ),
    |e| e,
);

/// The coefficient for a waste site 3 km or more from a settlement (п. 246.5 ПКУ).
pub const WASTE_FAR_COEFFICIENT: Key<Exact> = Key::new(
    def(
        "localtax.eco_waste_far_coefficient",
        "Екологічний податок: коефіцієнт за розміщення відходів на відстані від 3 км від меж населеного пункту (п. 246.5 ПКУ)",
        KD,
        None,
    ),
    |e| e,
);

/// The share of the rates of п. 245.1, 245.2 applied to the liabilities of 2022–2024, % (п. 37
/// підрозд. 5 розд. XX ПКУ, Закон № 1914-IX: 30 % / 60 % / 90 %, 100 % from 2025). Before 2022 it
/// is «норма не діє» and the rates apply in full.
pub const DISCHARGE_RATE_SHARE: Key<Percent, NotInForce> = Key::new(
    def(
        "localtax.eco_discharge_rate_share",
        "Екологічний податок: частка ставок за скиди п. 245.1, 245.2 ПКУ за зобов'язаннями 2022–2024 років, % (п. 37 підрозд. 5 розд. XX ПКУ)",
        KD,
        None,
    ),
    |e| Percent::new(e.decimal()),
)
.or_not_in_force();

/// The share of the cost (without VAT) of a source of ionizing radiation paid by the other
/// payers (п. 249.7 абз. останній ПКУ), %.
pub const RADIATION_SOURCE_SHARE: Key<Percent> = Key::new(
    def(
        "localtax.eco_radiation_source_share",
        "Екологічний податок: частка вартості (без ПДВ) джерела іонізуючого випромінювання для інших суб'єктів, % (п. 249.7 ПКУ)",
        KD,
        None,
    ),
    |e| Percent::new(e.decimal()),
);
