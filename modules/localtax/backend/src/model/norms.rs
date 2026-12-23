//! The norms of the legislation on local taxes as dated data («Норми законодавства — це дані з
//! датою дії»): typed keys ([`Key`]) that hold the code of a norm and the type of its value, so a
//! limit of a rate is read as a [`Percent`], the transport tax as an [`Amount`], a coefficient as
//! an [`Exact`] multiplier and a threshold in tonnes as [`Tonnes`]. The versions of the values come
//! with the program; the accountant changes them in «Норми законодавства». The module declares
//! every norm it has values for ([`NORM_DEFS`]; the lists of the rates of the rent for water are in
//! [`crate::model::water_rates`]): a norm that no module declares is not written (D11).

use chrono::NaiveDate;
use engine::norms::NUMBER as KD;
use engine::norms::NormDef;
use engine::norms::NormKind::{Amount as KA, Integer as KI};
use engine::norms::keys::{Norm, NotInForce, Unset, def};
use engine::norms::{NormChoice, NormVariant, NormVariants};
use engine::prelude::*;
use kernel::Year;
use kernel::{Days, Exact, Percent};

use crate::domain::units::{PerTonne, SquareMeters, Tonnes};
use crate::model::{eco_rates, water_rates};
use kernel::Rounding;

/// A norm of the module with its value type: the typed norm key (a number, read as the exact number
/// of its version) and how that number reads into the module's type. `A` is what a date without a
/// version means: with `engine::norms::keys::Unset` («не задано») reading is an error; with
/// `NotInForce` («норма не діє») reading returns `Option` and the code handles both branches.
pub struct Key<T, A = Unset> {
    norm: Norm<Exact, A>,
    value: fn(Exact) -> T,
}

impl<T, A> Clone for Key<T, A> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T, A> Copy for Key<T, A> {}

impl<T, A> Key<T, A> {
    /// The code of the parameter (`localtax.land_ngo_index`).
    pub const fn code(self) -> &'static str {
        self.norm.code()
    }

    /// The description of the norm (`norms.list`).
    pub const fn def(self) -> NormDef {
        self.norm.def()
    }

    /// The version in force on a date, with its value, or `None` if there is none. For code that
    /// reports a missing version as a separate problem (Кі of a year).
    pub fn version<C: BoundedReads + ?Sized>(self, ctx: &C, date: NaiveDate) -> Result<Option<T>> {
        Ok(self
            .norm
            .version(ctx, date)?
            .map(|(number, _)| (self.value)(number)))
    }

    /// Whether a version of the norm starts after `date` (a hole inside the series, not its end).
    pub fn later_version<C: PostingReads + ?Sized>(self, ctx: &C, date: NaiveDate) -> Result<bool> {
        Ok(self
            .norm
            .versions(ctx)?
            .iter()
            .any(|v| v.status.applies() && !v.withdrawn && v.valid_from > date))
    }
}

impl<T> Key<T, Unset> {
    pub(crate) const fn new(def: NormDef, value: fn(Exact) -> T) -> Self {
        Key {
            norm: Norm::number(def),
            value,
        }
    }

    /// The same norm, but a date without a version means «норма не діє».
    pub(crate) const fn or_not_in_force(self) -> Key<T, NotInForce> {
        Key {
            norm: self.norm.or_not_in_force(),
            value: self.value,
        }
    }

    /// The enacted value on a date, with an error naming it when it is not set.
    pub fn get<C: BoundedReads + ?Sized>(self, ctx: &C, date: NaiveDate) -> Result<T> {
        self.version(ctx, date)?
            .ok_or_else(|| missing(self.code(), date))
    }
}

impl<T> Key<T, NotInForce> {
    /// The enacted value on a date; `None` if the norm is not in force then.
    pub fn on<C: BoundedReads + ?Sized>(self, ctx: &C, date: NaiveDate) -> Result<Option<T>> {
        self.version(ctx, date)
    }
}

/// The result of looking up a card's rate in a norm list: the rate, or why there is none, as the
/// error text of the row (the card lacks a field, or the list lacks the row). This is not a program
/// error: an incomplete draft is filled without the rate and rejected on posting.
#[derive(Debug, Clone, PartialEq)]
pub enum Rated<T> {
    Found(T),
    Missing(String),
}

impl<T> Rated<T> {
    /// The rate when found.
    pub fn found(self) -> Option<T> {
        match self {
            Rated::Found(t) => Some(t),
            Rated::Missing(_) => None,
        }
    }
}

fn missing(code: &str, date: NaiveDate) -> Error {
    Error::business(format!(
        "Норму «{code}» на {} не задано: додайте її версію в «Нормах законодавства»",
        kernel::format_date_ua(date)
    ))
}

/// A rate limit set by the Code, % (of the НГО or of the minimum wage). A date without a version
/// means «не задано», and the rate check stops with an error naming the norm.
pub type Limit = Key<Percent>;

/// Reads a number as a rate in percent (`3` is 3 %).
fn percent(e: Exact) -> Percent {
    Percent::new(e.decimal())
}

/// A parameter's value as an amount, to the kopeck.
fn amount(e: Exact) -> Amount {
    e.round(Rounding::Kopeck)
}

/// An exact number of a parameter as it is (a coefficient, the minimum wage).
fn exact(e: Exact) -> Exact {
    e
}

/// Кі is the indexation coefficient of the normative monetary valuation (НГО) applied in a year
/// (ст. 289 ПКУ): one value per year, valid from 1 January to 31 December. A year without a version
/// is «Не діє». This covers the years when the law set two coefficients, one for agricultural lands
/// and one for other lands (the versions of 2016, 2017, 2022, 2023: п. 6, 8, 9 підрозд. 6 розд. XX
/// ПКУ): the program keeps one value a year, so it has no version, and the plot then needs its НГО
/// from an extract for the year ([`NGO_INDEX_TWO_VALUES`]). It also covers a year whose coefficient
/// is not published yet.
pub const NGO_INDEX: Key<Exact, NotInForce> = Key::new(
    def(
        "localtax.land_ngo_index",
        "Коефіцієнт індексації нормативної грошової оцінки землі (Кі), що застосовується в році (ст. 289 ПКУ)",
        KD,
        None,
    ),
    exact,
)
.or_not_in_force();
/// The program's message about a plot indexed through a year whose Кі has no version while a later
/// one has. This is a limitation of the program: the law set two values that year.
pub const NGO_INDEX_TWO_VALUES: &str = "На цей рік закон установив два коефіцієнти індексації — для сільськогосподарських угідь і для решти земель (п. 6, 8, 9 підрозд. 6 розд. XX ПКУ); програма веде один коефіцієнт на рік, тож вбудованої версії на цей рік немає. Укажіть у картці ділянки НГО з витягу на рік розрахунку";

/// The transport tax, грн a year (п. 267.4 ПКУ). «Не діє» before 01.01.2015: the Code had no
/// transport tax (ст. 267 ПКУ у ред. Закону № 71-VIII; before that ст. 267 was «Збір за провадження
/// деяких видів підприємницької діяльності»), so there is no object, no amount and no calendar
/// event ([`TRANSPORT_BEFORE_2015`]).
pub const TRANSPORT_RATE: Key<Amount, NotInForce> = Key::new(
    def(
        "localtax.transport_tax_rate",
        "Транспортний податок, грн на рік за легковий автомобіль (п. 267.4 ПКУ)",
        KA,
        Some(2),
    ),
    amount,
)
.or_not_in_force();
/// The program's message about the transport tax of a year before 2015.
pub const TRANSPORT_BEFORE_2015: &str = "Транспортного податку до 01.01.2015 не було (ст. 267 ПКУ в редакції Закону № 71-VIII): за роки до 2015 року його не нараховують";

/// The limit of the property tax rate for 1 м², % of the minimum wage on 1 January (пп. 266.5.1
/// ПКУ). «Не діє» before 01.01.2015 ([`PROPERTY_BEFORE_2015`]). Before 01.01.2013 the tax did not
/// exist (ст. 265 ПКУ took effect on 01.01.2013, п. 1 розд. XIX у ред. Закону № 4834-VI); in
/// 2013–2014 it was a different tax, on residential real estate only, at rates by the area of the
/// object (п. 265.5 ПКУ у ред. до Закону № 71-VIII), which the program does not compute. The
/// deadlines of the tax have the same interval ([`NEW_PROPERTY_DECLARATION_DAYS`],
/// [`QUARTER_ADVANCE_DAY_BEFORE`]), so this limit also answers whether the program computes the tax
/// of a year ([`property_in_force`]).
pub const PROPERTY_MAX_RATE: Key<Percent, NotInForce> = Key::new(
    def(
        "localtax.property_tax_max_rate",
        "Податок на нерухоме майно: гранична ставка, % мінімальної зарплати на 1 січня за 1 м² (пп. 266.5.1 ПКУ)",
        KD,
        None,
    ),
    percent,
)
.or_not_in_force();
/// The program's message about the property tax of a year before 2015 and about a council's rate
/// dated before 01.01.2015 (a limitation of the program).
pub const PROPERTY_BEFORE_2015: &str = "Податок на нерухоме майно, відмінне від земельної ділянки, програма розраховує з 01.01.2015. До 01.01.2013 такого податку не було (ст. 265 ПКУ набрала чинності 01.01.2013), а у 2013–2014 роках оподатковувалася лише житлова нерухомість за ставками, що залежали від площі об'єкта (п. 265.5 ПКУ в редакції до Закону № 71-VIII), — цього розрахунку програма не веде";

/// Whether the program computes the property tax of `year`, that is, whether the norms of the tax
/// are in force on its 1 January ([`PROPERTY_MAX_RATE`]; before 2015, [`PROPERTY_BEFORE_2015`]).
pub fn property_in_force(ctx: &dyn PostingReads, year: Year) -> Result<bool> {
    Ok(PROPERTY_MAX_RATE.on(ctx, jan1(year))?.is_some())
}

/// The surcharge of пп. 266.7.1-1 ПКУ, грн a year.
pub const LUXURY_SURCHARGE: Key<Amount, NotInForce> = Key::new(
    def(
        "localtax.property_luxury_surcharge",
        "Податок на нерухоме майно: додаткова сума за квартиру чи будинок понад граничну площу, грн на рік (пп. 266.7.1-1 ПКУ)",
        KA,
        Some(2),
    ),
    amount,
)
.or_not_in_force();
pub const LUXURY_AREA_APARTMENT: Key<SquareMeters, NotInForce> = Key::new(
    def(
        "localtax.property_luxury_area_apartment",
        "Податок на нерухоме майно: площа квартири, понад яку сплачується додаткова сума, м²",
        KD,
        None,
    ),
    SquareMeters::new,
)
.or_not_in_force();
pub const LUXURY_AREA_HOUSE: Key<SquareMeters, NotInForce> = Key::new(
    def(
        "localtax.property_luxury_area_house",
        "Податок на нерухоме майно: площа будинку, понад яку сплачується додаткова сума, м²",
        KD,
        None,
    ),
    SquareMeters::new,
)
.or_not_in_force();
/// The community card's message about a land tax rate dated before 01.01.2015, when the limits of
/// the council ([`LAND_MAX_RATE`], [`LAND_AGRI_MAX`], [`LAND_PERMANENT_USE_MAX`],
/// [`LAND_NO_NGO_MAX`], [`LAND_NO_NGO_AGRI_MAX`]) are not in force: the row is accepted and its
/// limit is not checked.
pub const LAND_RATE_BEFORE_2015: &str = "До 01.01.2015 ставку земельного податку встановлював Податковий кодекс, а не рада (ст. 272–280 ПКУ в редакції до Закону № 71-VIII). Укажіть ставку Кодексу для цієї ділянки — наприклад, 1 % НГО (п. 274.1), 0,1 % для ріллі, сіножатей і пасовищ, 0,03 % для багаторічних насаджень (п. 272.1). Програма цієї ставки не перевіряє";

/// The limit of a council's land tax rate, % НГО (п. 274.1 ПКУ). «Не діє» before 01.01.2015: the
/// Code itself set the rates then (1 % НГО, п. 274.1 у ред. до Закону № 71-VIII) and councils had
/// no limit, so the rate is not checked ([`LAND_RATE_BEFORE_2015`]). The same applies to
/// [`LAND_AGRI_MAX`] (п. 272.1: 0,1 % / 0,03 %), [`LAND_NO_NGO_MAX`], [`LAND_NO_NGO_AGRI_MAX`]
/// (ст. 275, 277–280) and [`LAND_PERMANENT_USE_MAX`] (п. 274.2, added by Закон № 71-VIII from
/// 01.01.2015).
pub const LAND_MAX_RATE: Key<Percent, NotInForce> = Key::new(
    def(
        "localtax.land_tax_max_rate",
        "Земельний податок: гранична ставка, % НГО (п. 274.1 ПКУ)",
        KD,
        None,
    ),
    percent,
)
.or_not_in_force();
pub const LAND_MAX_RATE_COMMON: Key<Percent, NotInForce> = Key::new(
    def(
        "localtax.land_tax_max_rate_common",
        "Земельний податок: гранична ставка для земель загального користування, % НГО (п. 274.1 ПКУ)",
        KD,
        None,
    ),
    percent,
)
.or_not_in_force();
pub const LAND_AGRI_MIN: Key<Percent, NotInForce> = Key::new(
    def(
        "localtax.land_tax_agri_min",
        "Земельний податок: найменша ставка для сільськогосподарських угідь, % НГО (п. 274.1 ПКУ)",
        KD,
        None,
    ),
    percent,
)
.or_not_in_force();
pub const LAND_AGRI_MAX: Key<Percent, NotInForce> = Key::new(
    def(
        "localtax.land_tax_agri_max",
        "Земельний податок: гранична ставка для сільськогосподарських угідь, % НГО (п. 274.1 ПКУ)",
        KD,
        None,
    ),
    percent,
)
.or_not_in_force();
pub const LAND_FOREST_MAX: Key<Percent, NotInForce> = Key::new(
    def(
        "localtax.land_tax_forest_max",
        "Земельний податок: гранична ставка для лісових земель, % НГО (п. 274.1, 277.1 ПКУ)",
        KD,
        None,
    ),
    percent,
)
.or_not_in_force();
pub const LAND_PERMANENT_USE_MAX: Key<Percent, NotInForce> = Key::new(
    def(
        "localtax.land_tax_permanent_use_max",
        "Земельний податок: гранична ставка для земель у постійному користуванні суб'єктів господарювання, % НГО (п. 274.2 ПКУ)",
        KD,
        None,
    ),
    percent,
)
.or_not_in_force();
pub const LAND_RENT_MAX: Limit = Key::new(
    def(
        "localtax.land_rent_max_rate",
        "Орендна плата за землю: гранична ставка, % НГО (пп. 288.5.2 ПКУ)",
        KD,
        None,
    ),
    percent,
);
pub const LAND_NO_NGO_MAX: Key<Percent, NotInForce> = Key::new(
    def(
        "localtax.land_no_ngo_max_rate",
        "Земельний податок за землі без НГО: гранична ставка, % НГО одиниці площі ріллі по області (п. 277.1 ПКУ)",
        KD,
        None,
    ),
    percent,
)
.or_not_in_force();
pub const LAND_NO_NGO_AGRI_MAX: Key<Percent, NotInForce> = Key::new(
    def(
        "localtax.land_no_ngo_agri_max",
        "Земельний податок за сільськогосподарські угіддя без НГО: гранична ставка, % НГО одиниці площі ріллі по області (п. 277.1 ПКУ)",
        KD,
        None,
    ),
    percent,
)
.or_not_in_force();
/// К of the minimum tax liability (пп. 38-1.1.1 ПКУ): a multiplier of the НГО (0,05). «Не діє»
/// before 2022: «першим роком, за який визначається мінімальне податкове зобов'язання, є 2022 рік»
/// (п. 64 підрозд. 10 розд. XX ПКУ), so there is no МПЗ for an earlier year ([`MPZ_BEFORE_2022`]).
pub const MPZ_COEFFICIENT: Key<Exact, NotInForce> = Key::new(
    def(
        "localtax.mpz_coefficient",
        "Мінімальне податкове зобов'язання: коефіцієнт до НГО (пп. 38-1.1.1 ПКУ)",
        KD,
        None,
    ),
    exact,
)
.or_not_in_force();
/// The program's message when the МПЗ of a year before 2022 is requested.
pub const MPZ_BEFORE_2022: &str = "Мінімальне податкове зобов'язання визначають починаючи з 2022 року (п. 64 підрозд. 10 розд. XX ПКУ)";

/// The floor of the minimum tax liability, грн з 1 га (п. 74 підрозд. 10 розд. XX ПКУ, Закон
/// № 4015-IX): from 2024 until the end of the year in which martial law ends, the МПЗ of a plot is
/// at least 700 грн per hectare. Before 2024 it is not in force.
pub const MPZ_MIN_PER_HA: Key<Exact, NotInForce> = Key::new(
    def(
        "localtax.mpz_min_per_ha",
        "Мінімальне податкове зобов'язання: не менше, грн з 1 га (п. 74 підрозд. 10 розд. XX ПКУ)",
        KD,
        None,
    ),
    exact,
)
.or_not_in_force();
/// The share of arable land in the area of a plot, in percent, from which the МПЗ floor is
/// [`MPZ_MIN_PER_HA_ARABLE`] (п. 74 підрозд. 10 розд. XX ПКУ: «не менше 50 відсотків»).
pub const MPZ_ARABLE_SHARE: Key<Percent, NotInForce> = Key::new(
    def(
        "localtax.mpz_arable_share",
        "Мінімальне податкове зобов'язання: частка ріллі в площі ділянки, від якої мінімум — 1 400 грн з 1 га, % (п. 74 підрозд. 10 розд. XX ПКУ)",
        KD,
        None,
    ),
    percent,
)
.or_not_in_force();
/// The same floor, in force for the same period, for a plot where arable land is at least 50 % of
/// the area: 1 400 грн per hectare.
pub const MPZ_MIN_PER_HA_ARABLE: Key<Exact, NotInForce> = Key::new(
    def(
        "localtax.mpz_min_per_ha_arable",
        "Мінімальне податкове зобов'язання: не менше, грн з 1 га, якщо частка ріллі в площі ділянки не менше 50 % (п. 74 підрозд. 10 розд. XX ПКУ)",
        KD,
        None,
    ),
    exact,
)
.or_not_in_force();
/// The environmental tax on CO₂, грн за 1 т (п. 243.4 ПКУ). «Не діє» before 01.01.2014 — as
/// the lists of [`crate::model::eco_rates`] ([`crate::model::eco_rates::RATES_BEFORE_2014`]).
pub const ECO_CO2_RATE: Key<PerTonne, NotInForce> = Key::new(
    def(
        "localtax.eco_co2_rate",
        "Екологічний податок за викиди двоокису вуглецю, грн за 1 т (п. 243.4 ПКУ)",
        KA,
        Some(2),
    ),
    PerTonne::new,
)
.or_not_in_force();
/// The yearly CO₂ volume below which the environmental tax is not paid (п. 240.7, 242.4 ПКУ; from
/// 01.01.2019, Закон № 2628-VIII). Before that date it is «норма не діє» and every tonne is taxed.
pub const ECO_CO2_THRESHOLD: Key<Tonnes, NotInForce> = Key::new(
    def(
        "localtax.eco_co2_threshold_t",
        "Екологічний податок: викиди CO₂ за рік, за яких податок не сплачується, т (п. 240.7, 242.4 ПКУ)",
        KD,
        None,
    ),
    Tonnes::new,
)
.or_not_in_force();
/// The multiplier of the rent for water above the limit (пп. 255.11.13 ПКУ).
pub const WATER_OVERLIMIT_MULT: Key<Exact> = Key::new(
    def(
        "localtax.water_rent_overlimit_mult",
        "Рентна плата за спеціальне використання води: кратність ставки понад ліміт (пп. 255.11.13 ПКУ)",
        KD,
        None,
    ),
    exact,
);
/// The age of a car, in full years, up to which the transport tax is paid (пп. 267.2.1 ПКУ: «з року
/// випуску яких минуло не більше п'яти років (включно)»; for the month, пп. 267.6.7 counts from the
/// month after the one in which the age is reached). «Не діє» before 01.01.2015, like
/// [`TRANSPORT_RATE`].
pub const TRANSPORT_CAR_AGE_YEARS: Norm<u32, NotInForce> = Norm::whole(def(
    "localtax.transport_car_age_years",
    "Транспортний податок: вік легкового автомобіля, до якого сплачується податок, повних років (пп. 267.2.1 ПКУ)",
    KI,
    None,
))
.or_not_in_force();

// The deadlines of the tax calendar of a legal entity: the days set by articles of ПКУ, which the
// calendar reads on the date of the obligation.
/// The annual return for the land payment is due no later than this day (ММ-ДД) of the year
/// (п. 286.2 ПКУ).
pub const ANNUAL_DECLARATION_DEADLINE: Norm<String> = Norm::code_value(def(
    "localtax.annual_declaration_deadline",
    "Річна декларація юридичної особи з плати за землю — не пізніше цього дня року, ММ-ДД (п. 286.2 ПКУ)",
    engine::norms::NormKind::Code,
    None,
));
/// The last day (ММ-ДД) of the year for filing the annual returns of the property tax and the
/// transport tax (пп. 266.7.5, 267.6.4 ПКУ). Before 23.05.2020 it was «до 20 лютого», so the last
/// day was 19 лютого (a provisional decision; ЗІР 106.08 № 28817); since Закон № 466-IX it is «не
/// пізніше 20 лютого». This is a norm per article: the land payment has its own,
/// `localtax.annual_declaration_deadline`. «Не діє» before 01.01.2015: the program computes neither
/// tax before that date ([`PROPERTY_BEFORE_2015`], [`TRANSPORT_BEFORE_2015`]), so the calendar has
/// no return.
pub const PROPERTY_TRANSPORT_DECLARATION_DEADLINE: Norm<String, NotInForce> = Norm::code_value(def(
    "localtax.property_transport_declaration_deadline",
    "Річна декларація юридичної особи з податку на нерухоме майно, транспортного податку — останній день подання, ММ-ДД (пп. 266.7.5, 267.6.4 ПКУ)",
    engine::norms::NormKind::Code,
    None,
))
.or_not_in_force();
/// A new land plot or lease contract: the return is due within this many calendar days of the month
/// after the month of the event (п. 286.4 ПКУ).
pub const NEW_OBJECT_DECLARATION_DAYS: Norm<u32> = Norm::whole(def(
    "localtax.new_object_declaration_days",
    "Нова земельна ділянка чи договір оренди: декларація протягом стількох календарних днів місяця, що настає за звітним (п. 286.4 ПКУ)",
    KI,
    None,
));
/// A new object of real estate of a legal entity: the return is due within this many calendar days
/// from the day the right of ownership arose (абз. 2 пп. 266.7.5 ПКУ). «Не діє» before 01.01.2015,
/// like [`PROPERTY_MAX_RATE`], so there is no calendar event. (In 2013–2014 the term was «протягом
/// місяця», for residential real estate only; the program does not compute that tax.)
pub const NEW_PROPERTY_DECLARATION_DAYS: Norm<Days, NotInForce> = Norm::days(def(
    "localtax.new_property_declaration_days",
    "Новий об'єкт нерухомості юридичної особи: декларація протягом стількох календарних днів з дня виникнення права власності (пп. 266.7.5 ПКУ)",
    KI,
    None,
))
.or_not_in_force();
/// The land payment for a month is due within this many calendar days after the last day of the
/// month (п. 287.3 ПКУ).
pub const LAND_PAYMENT_DAYS: Norm<Days> = Norm::days(def(
    "localtax.land_payment_days",
    "Плата за землю за місяць: сплата протягом стількох календарних днів, що настають за останнім днем місяця (п. 287.3 ПКУ)",
    KI,
    None,
));
/// Legal entities pay the advances of the property tax and the transport tax «до» this day of the
/// month after the quarter (пп. 266.10.1 «б», 267.8.1 «б» ПКУ): the last day is the day before it.
/// «Не діє» before 01.01.2015: the program computes neither tax before that date
/// ([`PROPERTY_BEFORE_2015`], [`TRANSPORT_BEFORE_2015`]), so the calendar has no advance.
pub const QUARTER_ADVANCE_DAY_BEFORE: Norm<u32, NotInForce> = Norm::whole(def(
    "localtax.quarter_advance_day_before",
    "Аванси податку на нерухоме майно й транспортного податку юридичної особи — до цього числа місяця, що настає за кварталом; останній день — попереднє число (пп. 266.10.1 «б», 267.8.1 «б» ПКУ)",
    KI,
    None,
))
.or_not_in_force();

/// What the object of the transport tax is (пп. 267.2.1 ПКУ): in 2015, a passenger car used for up
/// to five years with an engine volume above [`TRANSPORT_ENGINE_CC_MIN`] (ред. Закону № 71-VIII);
/// from 2016, a car on the list of the Ministry of Economy, by its market value (Закон № 909-VIII).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportObjectRule {
    EngineVolume,
    MarketValueList,
}

impl NormVariants for TransportObjectRule {
    const VARIANTS: &'static [NormVariant] = &[
        NormVariant {
            code: "ENGINE_OVER_3000_CC",
            label: "Легкові автомобілі до 5 років з об'ємом двигуна понад межу (ред. ПКУ 2015 року)",
        },
        NormVariant {
            code: "MARKET_VALUE_LIST",
            label: "Легкові автомобілі до 5 років із переліку Мінекономіки за середньоринковою вартістю",
        },
    ];

    fn of_code(code: &str) -> Option<Self> {
        match code {
            "ENGINE_OVER_3000_CC" => Some(TransportObjectRule::EngineVolume),
            "MARKET_VALUE_LIST" => Some(TransportObjectRule::MarketValueList),
            _ => None,
        }
    }
}

/// Transport tax: how the object of taxation is determined (пп. 267.2.1 ПКУ). «Не діє» before
/// 01.01.2015: the tax has no object ([`TRANSPORT_BEFORE_2015`]).
pub const TRANSPORT_OBJECT_RULE: NormChoice<TransportObjectRule, NotInForce> =
    NormChoice::new(def(
        "localtax.transport_object_rule",
        "Транспортний податок: як визначається об'єкт оподаткування (пп. 267.2.1 ПКУ)",
        engine::norms::NormKind::Code,
        None,
    ))
    .or_not_in_force();

/// The engine volume, см³, above which a passenger car was an object of the transport tax in 2015
/// (пп. 267.2.1 ПКУ у ред. Закону № 71-VIII). «Не діє» before 01.01.2015, when there was no
/// transport tax. From 01.01.2016 the object is the list of the Ministry of Economy (Закон
/// № 909-VIII) and the volume is not read ([`TRANSPORT_OBJECT_RULE`] decides; the version may end
/// 31.12.2015).
pub const TRANSPORT_ENGINE_CC_MIN: Norm<u32, NotInForce> = Norm::whole(def(
    "localtax.transport_engine_cc_min",
    "Транспортний податок: об'єм двигуна легкового автомобіля, понад який він був об'єктом у 2015 році, см³ (пп. 267.2.1 ПКУ)",
    KI,
    None,
))
.or_not_in_force();

/// The descriptions of the parameters of [`Key`] and [`Limit`] (`m.norms`: `norms.list`, the
/// check of `norms.versions.set` — a non-negative number; the amounts in hryvnias to the kopeck).
pub const NORM_DEFS: &[NormDef] = &engine::norms::in_group(
    engine::norms::NormGroup::LocalTaxes,
    [
        NGO_INDEX.def(),
        TRANSPORT_RATE.def(),
        PROPERTY_MAX_RATE.def(),
        LUXURY_SURCHARGE.def(),
        LUXURY_AREA_APARTMENT.def(),
        LUXURY_AREA_HOUSE.def(),
        LAND_MAX_RATE.def(),
        LAND_MAX_RATE_COMMON.def(),
        LAND_AGRI_MIN.def(),
        LAND_AGRI_MAX.def(),
        LAND_FOREST_MAX.def(),
        LAND_PERMANENT_USE_MAX.def(),
        LAND_RENT_MAX.def(),
        LAND_NO_NGO_MAX.def(),
        LAND_NO_NGO_AGRI_MAX.def(),
        MPZ_COEFFICIENT.def(),
        MPZ_MIN_PER_HA.def(),
        MPZ_MIN_PER_HA_ARABLE.def(),
        MPZ_ARABLE_SHARE.def(),
        ECO_CO2_RATE.def(),
        ECO_CO2_THRESHOLD.def(),
        WATER_OVERLIMIT_MULT.def(),
        TRANSPORT_CAR_AGE_YEARS.def(),
        ANNUAL_DECLARATION_DEADLINE.def(),
        PROPERTY_TRANSPORT_DECLARATION_DEADLINE.def(),
        NEW_OBJECT_DECLARATION_DAYS.def(),
        NEW_PROPERTY_DECLARATION_DAYS.def(),
        LAND_PAYMENT_DAYS.def(),
        QUARTER_ADVANCE_DAY_BEFORE.def(),
        TRANSPORT_OBJECT_RULE.def(),
        TRANSPORT_ENGINE_CC_MIN.def(),
        water_rates::UNDERGROUND_RATES.def(),
        water_rates::SURFACE_RATES.def(),
        water_rates::USE_RATES.def(),
        water_rates::THERMAL_COEFFICIENT.def(),
        water_rates::HOUSING_COEFFICIENT.def(),
        water_rates::HOUSING_SCOPE.def(),
        water_rates::NO_METER_MULTIPLIER.def(),
        water_rates::INTEGRATED_PERMIT.def(),
        eco_rates::AIR_RATES.def(),
        eco_rates::AIR_CLASS_RATES.def(),
        eco_rates::AIR_OBRV_RATES.def(),
        eco_rates::DISCHARGE_RATES.def(),
        eco_rates::DISCHARGE_GDK_RATES.def(),
        eco_rates::WASTE_RATES.def(),
        eco_rates::DISCHARGE_LAKE_COEFFICIENT.def(),
        eco_rates::WASTE_DUMP_COEFFICIENT.def(),
        eco_rates::WASTE_NEAR_COEFFICIENT.def(),
        eco_rates::WASTE_FAR_COEFFICIENT.def(),
        eco_rates::RADIATION_SOURCE_SHARE.def(),
        eco_rates::DISCHARGE_RATE_SHARE.def(),
    ],
);

fn jan1(year: Year) -> NaiveDate {
    year.first_day()
}

/// Кі applied in `year` (ст. 289 ПКУ), `None` when the norm is not in force that year (no
/// version: [`NGO_INDEX`]).
pub fn ngo_index(ctx: &dyn PostingReads, year: Year) -> Result<Option<Exact>> {
    NGO_INDEX.on(ctx, jan1(year))
}

/// Whether the missing Кі of `year` is a gap inside the series (a later year has its version)
/// rather than a year not published yet. Such gaps are the years of two coefficients
/// ([`NGO_INDEX_TWO_VALUES`]).
pub fn ngo_index_gap(ctx: &dyn PostingReads, year: Year) -> Result<bool> {
    NGO_INDEX.later_version(ctx, jan1(year))
}

/// A limit of a rate for messages: «3 %», «1,5 %».
pub fn percent_text(v: Percent) -> String {
    let s = v.value().normalize().to_string().replace('.', ",");
    format!("{s} %")
}

/// The minimum wage on 1 January of `year` (пп. 266.5.1 ПКУ: «встановленої законом на 1 січня
/// звітного (податкового) року»), or the module's error if it is not set. The property tax is
/// calculated from it: an exact value with the digits of the parameter (the return prints it, к. 15
/// J0312208).
pub fn min_wage_jan1(ctx: &dyn PostingReads, year: Year) -> Result<Exact> {
    let min_wage = engine::norms::keys::MIN_WAGE;
    let date = jan1(year);
    min_wage
        .version(ctx, date)?
        .map(|(amount, _)| amount.exact())
        .ok_or_else(|| missing(min_wage.code(), date))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn percent_text_uses_a_comma() {
        assert_eq!(percent_text(Percent::new(dec!(3))), "3 %");
        assert_eq!(percent_text(Percent::new(dec!(1.50))), "1,5 %");
        assert_eq!(percent_text(Percent::new(dec!(0.1))), "0,1 %");
    }
}
