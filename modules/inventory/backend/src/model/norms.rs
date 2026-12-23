//! The legislation norms of «Склад». The module declares each norm (its code, label, group, form);
//! its versions with their dates and bases are data (`norms/inventory.yaml`, compiled in;
//! `norms.versions.set` for the accountant's own).
//!
//! * п. 32-1 підрозд. 2 розд. XX ПКУ: goods destroyed by hostilities during martial law
//!   ([`MARTIAL_DESTRUCTION`], абз. 2) and free transfers to the Defence Forces
//!   ([`DEFENSE_TRANSFER`], абз. 4). Both are switches: п. 198.5 ПКУ does not apply to them
//!   (абз. 5), and the transfer is not a supply;
//! * the acts that set the norms of natural loss of grain and of petroleum products. These are
//!   choices: which act is in force on the date of the count ([`GRAIN_ACT`], [`PETROLEUM_ACT`]).
//!   Between the acts there were no norms, and a loss is then a shortage beyond the norm (Положення
//!   № 879, розд. IV п. 4);
//! * the seasons of the petroleum product norms (постанова КМУ № 686, р. I п. 4): the first month
//!   of the autumn-winter and of the spring-summer period ([`PETROLEUM_WINTER_FROM`],
//!   [`PETROLEUM_SUMMER_FROM`]).

use engine::norms::keys::{Multiple, NotInForce, def};
use engine::norms::{
    Norm, NormChoice, NormDef, NormGroup, NormKind, NormSwitch, NormVariant, NormVariants, in_group,
};

/// Goods destroyed (lost) by hostilities during martial law do not count as used outside business
/// activity; п. 198.5 ПКУ does not apply (п. 32-1 підрозд. 2 розд. XX ПКУ, абз. 2, 5).
pub const MARTIAL_DESTRUCTION: NormSwitch = NormSwitch::new(def(
    "inventory.martial_destruction_32_1",
    "Знищені внаслідок бойових дій у період воєнного стану запаси — без ПЗ за п. 198.5 ПКУ (п. 32-1 підрозд. 2 розд. XX ПКУ)",
    NormKind::Integer,
    None,
));

/// A free transfer of goods to the Defence Forces for defence needs is not a supply; п. 198.5 ПКУ
/// does not apply (п. 32-1 підрозд. 2 розд. XX ПКУ, абз. 4, 5).
pub const DEFENSE_TRANSFER: NormSwitch = NormSwitch::new(def(
    "inventory.defense_transfer_32_1",
    "Безоплатна передача запасів Силам оборони — не постачання (п. 32-1 підрозд. 2 розд. XX ПКУ, абз. 4)",
    NormKind::Integer,
    None,
));

/// The act in force that sets the norms of natural loss of grain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrainAct {
    /// Наказ Мінхлібопродуктів СРСР від 28.01.1986 № 23: the program does not compute its norms.
    UssrMkhp23,
    /// No norms in force: a loss is a shortage beyond the norm.
    None,
    /// Наказ Мінагрополітики від 12.06.2019 № 316, Порядок розрахунку (z0743-19).
    Order316,
}

impl NormVariants for GrainAct {
    const VARIANTS: &'static [NormVariant] = &[
        NormVariant {
            code: "USSR_MKHP_23",
            label: "наказ Мінхлібопродуктів СРСР № 23",
        },
        NormVariant {
            code: "NONE",
            label: "норм немає — нестача понад норму",
        },
        NormVariant {
            code: "ORDER_316",
            label: "наказ Мінагрополітики № 316",
        },
    ];

    fn of_code(code: &str) -> Option<Self> {
        match code {
            "USSR_MKHP_23" => Some(GrainAct::UssrMkhp23),
            "NONE" => Some(GrainAct::None),
            "ORDER_316" => Some(GrainAct::Order316),
            _ => None,
        }
    }
}

/// Which act sets the norms of natural loss of grain on a given date.
pub const GRAIN_ACT: NormChoice<GrainAct> = NormChoice::new(def(
    "inventory.natural_loss_grain",
    "Акт норм природних втрат зерна",
    NormKind::Code,
    None,
));

/// The act in force that sets the norms of natural loss of petroleum products.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PetroleumAct {
    /// Постанова Держпостачу СРСР від 26.03.1986 № 40: the program does not compute its norms.
    UssrGossnab40,
    /// No norms in force: a loss is a shortage beyond the norm.
    None,
    /// Постанова КМУ від 05.08.2020 № 686.
    Kmu686,
}

impl NormVariants for PetroleumAct {
    const VARIANTS: &'static [NormVariant] = &[
        NormVariant {
            code: "USSR_GOSSNAB_40",
            label: "постанова Держпостачу СРСР № 40",
        },
        NormVariant {
            code: "NONE",
            label: "норм немає — нестача понад норму",
        },
        NormVariant {
            code: "KMU_686",
            label: "постанова КМУ № 686",
        },
    ];

    fn of_code(code: &str) -> Option<Self> {
        match code {
            "USSR_GOSSNAB_40" => Some(PetroleumAct::UssrGossnab40),
            "NONE" => Some(PetroleumAct::None),
            "KMU_686" => Some(PetroleumAct::Kmu686),
            _ => None,
        }
    }
}

/// Which act sets the norms of natural loss of petroleum products on a given date.
pub const PETROLEUM_ACT: NormChoice<PetroleumAct> = NormChoice::new(def(
    "inventory.natural_loss_petroleum",
    "Акт норм втрат нафтопродуктів",
    NormKind::Code,
    None,
));

/// The daily coefficient in the grain norm formula for a term of up to three months: X = (б − m) ×
/// k × в + m (Порядок № 316, розд. II п. 3; k = 0,011). «Не діє» before 06.08.2019, because the
/// formula is a parameter of Порядок № 316 (наказ Мінагрополітики від 12.06.2019 № 316). Before
/// that came the order of the USSR (до 16.03.2017, the program does not compute it) and then no
/// norms at all, so this norm gives nothing ([`GRAIN_ACT`] says which act is in force).
pub const GRAIN_DAILY: Norm<Multiple, NotInForce> = Norm::multiple(def(
    "inventory.grain_daily_coefficient",
    "Коефіцієнт за добу у формулі норми природних втрат зерна до трьох місяців (Порядок № 316)",
    engine::norms::NUMBER,
    Some(4),
))
.or_not_in_force();

/// The longest term of storage, days, the formula of [`GRAIN_DAILY`] applies to (three months,
/// Порядок № 316, розд. II п. 3). «Не діє» before 06.08.2019, as [`GRAIN_DAILY`].
pub const GRAIN_FORMULA_DAYS: Norm<u32, NotInForce> = Norm::count(def(
    "inventory.grain_formula_days",
    "Найбільший термін зберігання для формули норми зерна «до трьох місяців», діб (Порядок № 316)",
    NormKind::Integer,
    None,
))
.or_not_in_force();

/// The first month of the autumn-winter period in the petroleum product norms (постанова КМУ № 686,
/// р. I п. 4: 1 October — 31 March). «Не діє» before 07.08.2020, because the seasons are parameters
/// of постанова КМУ від 05.08.2020 № 686. Before that came the resolution of the USSR (до
/// 16.03.2017, the program does not compute it) and then no norms, so this norm gives nothing
/// ([`PETROLEUM_ACT`]).
pub const PETROLEUM_WINTER_FROM: Norm<u32, NotInForce> = Norm::count(def(
    "inventory.petroleum_winter_from_month",
    "Перший місяць осінньо-зимового періоду норм втрат нафтопродуктів (номер місяця)",
    NormKind::Integer,
    None,
))
.or_not_in_force();

/// The first month of the spring-summer period in the petroleum product norms (постанова КМУ № 686,
/// р. I п. 4: 1 April — 30 September). «Не діє» before 07.08.2020, like [`PETROLEUM_WINTER_FROM`].
pub const PETROLEUM_SUMMER_FROM: Norm<u32, NotInForce> = Norm::count(def(
    "inventory.petroleum_summer_from_month",
    "Перший місяць весняно-літнього періоду норм втрат нафтопродуктів (номер місяця)",
    NormKind::Integer,
    None,
))
.or_not_in_force();

/// Descriptions of the module's norms, in the group «Запаси і паливо».
pub const DEFS: &[NormDef] = &in_group(
    NormGroup::Inventory,
    [
        MARTIAL_DESTRUCTION.def(),
        DEFENSE_TRANSFER.def(),
        GRAIN_ACT.def(),
        PETROLEUM_ACT.def(),
        GRAIN_DAILY.def(),
        GRAIN_FORMULA_DAYS.def(),
        PETROLEUM_WINTER_FROM.def(),
        PETROLEUM_SUMMER_FROM.def(),
    ],
);

/// Declares the module's norms and supplies their built-in versions from the data file
/// `norms/inventory.yaml`, compiled in.
pub(crate) fn register(m: &mut engine::ModuleBuilder<'_>) {
    m.norms(DEFS);
    m.norm_data(engine::norm_data!("norms/inventory.yaml"));
}
