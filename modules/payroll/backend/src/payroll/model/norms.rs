//! Legal norms of the payroll: the typed keys that the wage calculations read. The module owns
//! them; the core declares only the norms that several areas read (the minimum wage, the
//! subsistence minimum for the able-bodied, the rates of ЄСВ, ПДФО and the military levy). Their
//! built-in versions, with references to the law, are in the module's data file
//! `modules/payroll/backend/norms/payroll.yaml`. A new version of the law is a line there; the
//! accountant's own versions go through `norms.versions.set`.
//!
//! The norms of the HR records are in [`crate::hr::model::norms::keys`].

use chrono::NaiveDate;
use engine::norms::keys::{Norm, NormChoice, NormSeries, NormVariants, def};
use engine::norms::{Multiple, NormColumn, NormList, NormRow, NormSwitch, NotInForce};

use crate::payroll::domain::rules::DiiaIndexation;
use engine::norms::{NUMBER as KD, NormGroup, NormKind, NormUnit, NormVariant};
use engine::prelude::*;
use kernel::trace::Source;
use kernel::{CurAmount, Days, Exact, Hours, PerHour, Percent, Share};

use NormGroup::{DiiaCity, Payroll};
use NormKind::{Amount as KA, Code as KC, Integer as KI, List as KL, MonthlySeries as KS};

/// Мінімальна заробітна плата (погодинна) (ст. 3-1 Закону «Про оплату праці»).
pub const MIN_WAGE_HOURLY: Norm<PerHour> = Norm::per_hour(
    def(
        "payroll.min_wage_hourly",
        "Мінімальна заробітна плата (погодинна)",
        KA,
        Some(2),
    )
    .group(Payroll),
);
/// Прожитковий мінімум для дітей віком до 6 років (закон про Державний бюджет, ст. 7).
pub const SUBSISTENCE_MIN_CHILD_0_6: Norm<Amount> = Norm::amount(
    def(
        "payroll.subsistence_min_child_0_6",
        "Прожитковий мінімум для дітей віком до 6 років",
        KA,
        Some(2),
    )
    .group(Payroll),
);
/// Прожитковий мінімум для дітей віком від 6 до 18 років.
pub const SUBSISTENCE_MIN_CHILD_6_18: Norm<Amount> = Norm::amount(
    def(
        "payroll.subsistence_min_child_6_18",
        "Прожитковий мінімум для дітей віком від 6 до 18 років",
        KA,
        Some(2),
    )
    .group(Payroll),
);
/// Податкова соціальна пільга (пп. 169.1.1 ПКУ).
pub const PSP_AMOUNT: Norm<Amount> = Norm::amount(
    def(
        "payroll.psp_amount",
        "Податкова соціальна пільга (100 %)",
        KA,
        Some(2),
    )
    .group(Payroll),
);
/// Граничний дохід для застосування ПСП (пп. 169.4.1 ПКУ).
pub const PSP_INCOME_LIMIT: Norm<Amount> = Norm::amount(
    def(
        "payroll.psp_income_limit",
        "Граничний дохід для застосування ПСП",
        KA,
        Some(2),
    )
    .group(Payroll),
);
/// Ставка ЄСВ для осіб з інвалідністю (ч. 13 ст. 8 Закону № 2464-VI).
pub const ESV_RATE_DISABLED: Norm<Percent> = Norm::rate(
    def(
        "payroll.esv_rate_disabled",
        "Ставка ЄСВ для осіб з інвалідністю",
        KD,
        None,
    )
    .group(Payroll),
);
/// Поріг індексації (Закон № 1282-XII, ч. 1 ст. 4).
pub const INDEXATION_THRESHOLD: Norm<Percent> = Norm::percent(
    def(
        "payroll.indexation_threshold",
        "Поріг індексації, %",
        KD,
        None,
    )
    .group(Payroll),
);
/// The indexation base month set by a budget law (a reset). Before the first such law there is
/// none, so the norm is not in force.
pub const INDEXATION_RESET_MONTH: Norm<Period, NotInForce> = Norm::month(
    def(
        "payroll.indexation_reset_month",
        "Базовий місяць індексації (обнулення)",
        KC,
        None,
    )
    .group(Payroll),
)
.or_not_in_force();
/// Індекс споживчих цін за місяць (Держстат).
pub const CPI_MONTHLY: NormSeries<Percent> = NormSeries::percent(
    def(
        "payroll.cpi_monthly",
        "Індекс споживчих цін за місяць, % до попереднього місяця",
        KS,
        Some(1),
    )
    .group(Payroll),
);
/// Тривалість відпустки у зв'язку з вагітністю та пологами (ст. 17 Закону «Про відпустки»).
pub const MATERNITY_DAYS_NORMAL: Norm<Days> = Norm::days(
    def(
        "payroll.maternity_days_normal",
        "Тривалість відпустки у зв'язку з вагітністю та пологами, днів",
        KI,
        None,
    )
    .group(Payroll),
);
/// Те саме за ускладнених пологів.
pub const MATERNITY_DAYS_COMPLICATED: Norm<Days> = Norm::days(
    def(
        "payroll.maternity_days_complicated",
        "Тривалість відпустки у зв'язку з вагітністю та пологами (ускладнені пологи), днів",
        KI,
        None,
    )
    .group(Payroll),
);
/// Те саме для постраждалих від ЧАЕС.
pub const MATERNITY_DAYS_CHORNOBYL: Norm<Days> = Norm::days(
    def(
        "payroll.maternity_days_chornobyl",
        "Тривалість відпустки у зв'язку з вагітністю та пологами (постраждалі від ЧАЕС), днів",
        KI,
        None,
    )
    .group(Payroll),
);
/// Мінімальний розмір аліментів, частка прожиткового мінімуму дитини (ч. 2 ст. 182 СК).
pub const ALIMONY_MIN_SHARE_OF_PM: Norm<Share> = Norm::share(
    def(
        "payroll.alimony_min_share_of_pm",
        "Мінімальний розмір аліментів, частка прожиткового мінімуму дитини",
        KD,
        None,
    )
    .group(Payroll),
);
/// Граничний розмір утримань із заробітної плати (ст. 128 КЗпП).
pub const DEDUCTION_LIMIT_GENERAL: Norm<Share> = Norm::share(
    def(
        "payroll.deduction_limit_general",
        "Граничний розмір утримань із заробітної плати (загальний)",
        KD,
        None,
    )
    .group(Payroll),
);
/// Граничний розмір утримань за кількома виконавчими документами (ст. 70 Закону № 1404-VIII).
pub const DEDUCTION_LIMIT_WRITS_TOTAL: Norm<Share> = Norm::share(
    def(
        "payroll.deduction_limit_writs_total",
        "Граничний розмір утримань за кількома виконавчими документами",
        KD,
        None,
    )
    .group(Payroll),
);
/// Граничний розмір утримань за аліментами (ст. 70 Закону № 1404-VIII).
pub const DEDUCTION_LIMIT_ALIMONY: Norm<Share> = Norm::share(
    def(
        "payroll.deduction_limit_alimony",
        "Граничний розмір утримань за аліментами",
        KD,
        None,
    )
    .group(Payroll),
);
/// Граничний розмір утримань за документом про відшкодування шкоди здоров'ю (ст. 70 Закону
/// № 1404-VIII).
pub const DEDUCTION_LIMIT_DAMAGE: Norm<Share> = Norm::share(
    def(
        "payroll.deduction_limit_damage",
        "Граничний розмір утримань за документом про відшкодування шкоди здоров'ю",
        KD,
        None,
    )
    .group(Payroll),
);
/// The program's message about the Дія Сіті regime for dates before 01.01.2022, when its norms are
/// not in force.
pub const DIIA_BEFORE_2022: &str = "Правовий режим Дія Сіті діє з 01.01.2022 (Закон № 1946-IX); статус резидента раніше цієї дати неможливий";
// Дія Сіті: the resident's rates and thresholds that the payroll reads; the rates of the tax on
// withdrawn capital belong to the month closing.
/// Дія Сіті: the ПДФО rate for a resident's specialist (ПКУ п. 167.2, пп. 170.14¹.2). Before
/// 01.01.2022 it is «не діє»: the Дія Сіті legal regime does not exist yet (Закон № 1946-IX,
/// [`DIIA_BEFORE_2022`]).
pub const DIIA_PDFO_RATE: Norm<Percent, NotInForce> = Norm::rate(
    def(
        "payroll.diia_pdfo_rate",
        "Дія Сіті: ставка ПДФО для спеціаліста резидента",
        KD,
        None,
    )
    .group(DiiaCity),
)
.or_not_in_force();
/// Дія Сіті: the annual limit of a specialist's income at the 5 % rate, in euros. Before 01.01.2022
/// it is «не діє» (Закон № 1946-IX, п. 170.14¹ ПКУ).
pub const DIIA_PDFO_LIMIT_EUR: Norm<CurAmount, NotInForce> = Norm::eur(
    def(
        "payroll.diia_pdfo_limit_eur",
        "Дія Сіті: річний ліміт доходу спеціаліста за ставкою 5 %, євро",
        KD,
        Some(2),
    )
    .group(DiiaCity),
)
.or_not_in_force();
/// Дія Сіті: the minimum average monthly pay of specialists, in euros. Before 01.01.2022 it is «не
/// діє»: there are no Дія Сіті residents yet.
pub const DIIA_MIN_AVG_PAY_EUR: Norm<CurAmount, NotInForce> = Norm::eur(
    def(
        "payroll.diia_min_avg_pay_eur",
        "Дія Сіті: мінімальна середньомісячна винагорода спеціалістів, євро",
        KD,
        Some(2),
    )
    .group(DiiaCity),
)
.or_not_in_force();
/// Дія Сіті: the minimum number of specialists. Before 01.01.2022 it is «не діє»: there are no Дія
/// Сіті residents yet.
pub const DIIA_MIN_SPECIALISTS: Norm<u32, NotInForce> = Norm::count(
    def(
        "payroll.diia_min_specialists",
        "Дія Сіті: мінімальна кількість спеціалістів",
        KI,
        None,
    )
    .group(DiiaCity),
)
.or_not_in_force();
/// Дія Сіті: the minimum share of qualified income in total income. Before 01.01.2022 it is «не
/// діє»: there are no Дія Сіті residents yet.
pub const DIIA_MIN_QUALIFIED_SHARE: Norm<Share, NotInForce> = Norm::share(
    def(
        "payroll.diia_min_qualified_share",
        "Дія Сіті: мінімальна частка кваліфікованого доходу в загальному доході",
        KD,
        None,
    )
    .group(DiiaCity),
)
.or_not_in_force();

/// Indexation of the wages of a Дія Сіті resident's employees (`payroll.diia_indexation`). The
/// variants of the norm are the values of [`DiiaIndexation`] (a [`NormChoice`], read with an
/// exhaustive `match`).
impl NormVariants for DiiaIndexation {
    const VARIANTS: &'static [NormVariant] = &[
        NormVariant {
            code: "EXCEPT_STARTUP",
            label: "не нараховується, крім резидента за ч. 3 ст. 5 Закону № 1667-IX",
        },
        NormVariant {
            code: "ALL",
            label: "як у звичайного роботодавця",
        },
        NormVariant {
            code: "NONE",
            label: "не нараховується жодному резиденту",
        },
    ];

    fn of_code(code: &str) -> Option<Self> {
        match code {
            "EXCEPT_STARTUP" => Some(DiiaIndexation::ExceptStartup),
            "ALL" => Some(DiiaIndexation::All),
            "NONE" => Some(DiiaIndexation::None),
            _ => None,
        }
    }
}

// TEMPORARY, варіант (а): a change of the method changes only the value
/// Дія Сіті: indexation of the wages of a resident's employees (Закон № 1282-XII ч. 7 ст. 2; Закон
/// № 1667-IX п. 2 ч. 1, ч. 3 ст. 5). Before 01.01.2022 it is «не діє»: there are no Дія Сіті
/// residents yet.
pub const DIIA_INDEXATION: NormChoice<DiiaIndexation, NotInForce> = NormChoice::new(
    def(
        "payroll.diia_indexation",
        "Дія Сіті: індексація зарплати працівників резидента (ч. 7 ст. 2 Закону № 1282-XII)",
        KC,
        None,
    )
    .group(DiiaCity),
)
.or_not_in_force();

// ---- the parameters of the module itself ----

/// The average number of calendar days in a month (Порядок № 1266, п. 4, 5), used for the caps on
/// the averages of sick pay and the maternity benefit (30,44).
pub const AVG_MONTH_DAYS: Norm<Exact> = Norm::number(
    def(
        "payroll.avg_month_days",
        "Середньомісячна кількість календарних днів (Порядок № 1266)",
        KD,
        Some(2),
    )
    .group(Payroll),
);
/// Лікарняні: перші дні хвороби за рахунок роботодавця (Закон № 1105-XIV, ч. 2 ст. 15).
pub const SICK_EMPLOYER_DAYS: Norm<Days> = Norm::days(
    def(
        "payroll.sick_employer_days",
        "Лікарняні: перші дні хвороби за рахунок роботодавця",
        KI,
        None,
    )
    .group(Payroll),
);
/// Нещасний випадок на виробництві, професійне захворювання: перші дні непрацездатності за рахунок
/// роботодавця (Закон № 1105-XIV, абз. 3 ч. 3 ст. 36, since 04.04.2025; the Fund paid every day
/// before it).
pub const SICK_ACCIDENT_EMPLOYER_DAYS: Norm<Days> = Norm::days(
    def(
        "payroll.sick_accident_employer_days",
        "Нещасний випадок на виробництві: перші дні за рахунок роботодавця",
        KI,
        None,
    )
    .group(Payroll),
);
/// Care of a sick child under 14: the benefit is paid «не більш як за 14 календарних днів» (Закон
/// № 1105-XIV, абз. 1 ч. 3 ст. 15; for inpatient treatment together with the child, for the whole
/// time, абз. 2).
pub const SICK_CHILD_CARE_DAYS: Norm<Days> = Norm::days(
    def(
        "payroll.sick_child_care_days",
        "Лікарняні: догляд за хворою дитиною до 14 років — найбільше календарних днів допомоги",
        KI,
        None,
    )
    .group(Payroll),
);
/// Догляд за хворим членом сім'ї: «не більш як за три календарні дні» (Закон № 1105-XIV, ч. 4
/// ст. 15).
pub const SICK_FAMILY_CARE_DAYS: Norm<Days> = Norm::days(
    def(
        "payroll.sick_family_care_days",
        "Лікарняні: догляд за хворим членом сім'ї — найбільше календарних днів допомоги",
        KI,
        None,
    )
    .group(Payroll),
);
/// Догляд за хворим членом сім'ї у виняткових випадках (тяжкість хвороби, побутові обставини):
/// «не більш як за сім календарних днів» (Закон № 1105-XIV, ч. 4 ст. 15).
pub const SICK_FAMILY_CARE_EXCEPTIONAL_DAYS: Norm<Days> = Norm::days(
    def(
        "payroll.sick_family_care_exceptional_days",
        "Лікарняні: догляд за хворим членом сім'ї у винятковому випадку — найбільше календарних днів допомоги",
        KI,
        None,
    )
    .group(Payroll),
);
/// Seasonal and temporary work: the temporary disability benefit is paid «не більш як за 75
/// календарних днів протягом календарного року» (абз. 4 ч. 2 ст. 22 Закону № 1105-XIV у ред. до
/// 31.12.2022). From 01.01.2023 there is no such limit, so the norm is not in force.
pub const SICK_SEASONAL_YEAR_DAYS: Norm<Days, NotInForce> = Norm::days(
    def(
        "payroll.sick_seasonal_year_days",
        "Лікарняні: сезонні й тимчасові роботи — найбільше календарних днів допомоги за рік",
        KI,
        None,
    )
    .group(Payroll),
)
.or_not_in_force();
/// `1` means that the daily average for the sick pay of an insured person with less than 6 months
/// of insurance tenure in the last 12 months is capped at the minimum wage / 30,44.
pub const SICK_SHORT_TENURE_CAP: Norm<bool> = Norm::flag(
    def(
        "payroll.sick_short_tenure_cap",
        "Лікарняні: межа допомоги за страхового стажу до 6 місяців",
        KI,
        None,
    )
    .group(Payroll),
);
/// `1` means the military levy base of non-cash income (an additional benefit) is grossed up by the
/// natural coefficient of п. 164.5 ПКУ, like the PDFO base; `0` means the levy is charged on the
/// benefit itself (the position of ДПС, ЗІР категорія 126.05). Before 03.08.2014 it is «не діє»:
/// there is no military levy yet (Закон № 1621-VII).
pub const MILITARY_LEVY_NATURAL: Norm<bool, NotInForce> = Norm::flag(
    def(
        "payroll.military_levy_natural",
        "Військовий збір з негрошового доходу — з бази, збільшеної на натуральний коефіцієнт п. 164.5 ПКУ",
        KI,
        None,
    )
    .group(Payroll),
)
.or_not_in_force();

// ---- the norms that were numbers in the code (their codes are in the namespace of the
// module) ----

/// The minimum night work premium, % of the hourly rate (ст. 108 КЗпП): the default of the policy
/// option `nightPercent` and its lower limit.
pub const NIGHT_PAY_MIN_PERCENT: Norm<Percent> = Norm::percent(
    def(
        "payroll.night_pay_min_percent",
        "Доплата за роботу в нічний час — не менше, % годинної ставки",
        KD,
        None,
    )
    .group(Payroll),
);
/// Overtime pay as a multiple of the hourly rate (ч. 1 ст. 106 КЗпП).
pub const OVERTIME_PAY_MULT: Norm<Multiple> = Norm::multiple(
    def(
        "payroll.overtime_pay_mult",
        "Оплата надурочної роботи, кратність годинної ставки",
        KD,
        None,
    )
    .group(Payroll),
);
/// Cash pay for work on a day off or a holiday, as a multiple of the hourly rate (ст. 72, п. 1 ч. 1
/// ст. 107 КЗпП).
pub const REST_DAY_PAY_MULT: Norm<Multiple> = Norm::multiple(
    def(
        "payroll.rest_day_pay_mult",
        "Оплата роботи у вихідний або святковий день грошима, кратність годинної ставки",
        KD,
        None,
    )
    .group(Payroll),
);
/// The maximum overtime hours over two consecutive days (ч. 1 ст. 65 КЗпП). The limit is inclusive:
/// exceeding it raises a warning.
pub const OVERTIME_TWO_DAYS_MAX_HOURS: Norm<Hours> = Norm::hours(
    def(
        "payroll.overtime_two_days_max_hours",
        "Надурочна робота — не більше годин протягом двох днів підряд",
        KI,
        None,
    )
    .group(Payroll),
);
/// The maximum overtime hours per year (ч. 1 ст. 65 КЗпП).
pub const OVERTIME_YEAR_MAX_HOURS: Norm<Hours> = Norm::hours(
    def(
        "payroll.overtime_year_max_hours",
        "Надурочна робота — не більше годин на рік",
        KI,
        None,
    )
    .group(Payroll),
);
/// The limits of ч. 1 ст. 65 КЗпП do not apply while martial law is in force (ч. 6 ст. 6 Закону
/// № 2136-IX). This holds on a date when both this switch and `martial_law` are in force.
pub const OVERTIME_LIMITS_SUSPENDED: NormSwitch = NormSwitch::new(
    def(
        "payroll.overtime_limits_suspended",
        "Межі надурочних годин (ч. 1 ст. 65 КЗпП) не застосовуються під час воєнного стану",
        KI,
        None,
    )
    .group(Payroll),
);
/// A share of the earnings written as a fraction, the row type of [`IDLE_PAY_MIN_SHARE`]:
/// `[{"numerator": 2, "denominator": 3}]` is two thirds, as the law words it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Fraction {
    pub numerator: u32,
    pub denominator: u32,
}

impl NormRow for Fraction {
    const COLUMNS: &'static [NormColumn] = &[
        NormColumn {
            name: "numerator",
            label: "Чисельник",
            unit: NormUnit::Count,
        },
        NormColumn {
            name: "denominator",
            label: "Знаменник",
            unit: NormUnit::Count,
        },
    ];
}

/// The minimum share of the tariff rate (salary) paid for idle time not caused by the employee
/// (ч. 1 ст. 113 КЗпП: «не нижче від двох третин»): one row with the fraction from the law.
pub const IDLE_PAY_MIN_SHARE: NormList<Fraction> = NormList::new(
    def(
        "payroll.idle_pay_min_share",
        "Оплата часу простою не з вини працівника — не менше частки тарифної ставки (окладу), дріб",
        KL,
        None,
    )
    .group(Payroll),
);
/// The wage payment deadline: no later than this many days after the end of the period the wages
/// are for (ч. 1 ст. 115 КЗпП). Before the law that set it there was no such deadline.
pub const SALARY_TERM_DAYS: Norm<Days, NotInForce> = Norm::days(
    def(
        "payroll.salary_term_days",
        "Виплата зарплати — не пізніше днів після закінчення періоду, за який її виплачують",
        KI,
        None,
    )
    .group(Payroll),
)
.or_not_in_force();
/// ПДФО on income paid in cash from the cash desk is due within this many operating (working) days
/// from the day after the payment (пп. 168.1.4 ПКУ).
pub const PDFO_CASH_PAYMENT_DAYS: Norm<Days> = Norm::days(
    def(
        "payroll.pdfo_cash_payment_days",
        "ПДФО з виплати готівкою з каси — сплатити протягом операційних днів",
        KI,
        None,
    )
    .group(Payroll),
);
/// The increased social tax benefit (пп. 169.1.3 ПКУ, 150 %) as a multiple of the benefit of
/// пп. 169.1.1.
pub const PSP_SHARE_RAISED: Norm<Multiple> = Norm::multiple(
    def(
        "payroll.psp_share_raised",
        "Податкова соціальна пільга підвищена (пп. 169.1.3 ПКУ), кратність пільги",
        KD,
        None,
    )
    .group(Payroll),
);
/// The largest social tax benefit (пп. 169.1.4 ПКУ, 200 %) as a multiple of the benefit of
/// пп. 169.1.1.
pub const PSP_SHARE_MAX: Norm<Multiple> = Norm::multiple(
    def(
        "payroll.psp_share_max",
        "Податкова соціальна пільга найбільша (пп. 169.1.4 ПКУ), кратність пільги",
        KD,
        None,
    )
    .group(Payroll),
);
/// The age, in years, from which the subsistence minimum for a child aged 6–18 applies (ч. 2 ст. 1
/// Закону № 966-XIV: «дітей віком до 6 років; дітей віком від 6 до 18 років»).
pub const SUBSISTENCE_CHILD_AGE_SPLIT: Norm<u32> = Norm::count(
    def(
        "payroll.subsistence_child_age_split",
        "Прожитковий мінімум для дітей від 6 до 18 років — з віку, років",
        KI,
        None,
    )
    .group(Payroll),
);
/// Середня заробітна плата за Порядком № 100: the calculation period, in calendar months before the
/// month of the event (п. 2 абз. 4), and the divisor of the average monthly number of working days
/// (п. 8 абз. 4).
pub const AVG_BASE_MONTHS: Norm<u32> = Norm::count(
    def(
        "payroll.avg_base_months",
        "Середня заробітна плата (Порядок № 100) — розрахунковий період, календарних місяців",
        KI,
        None,
    )
    .group(Payroll),
);
/// The cap on the maternity benefit with less than 6 months of insurance tenure, as a multiple of
/// the minimum wage (п. 2 ч. 4 ст. 12 Закону № 1105-XIV; ч. 4 ст. 19 before 2023; абз. 3 п. 29
/// Порядку № 1266). Before 01.01.2015 the law had no such limit.
pub const MATERNITY_SHORT_TENURE_MW_MULT: Norm<Multiple, NotInForce> = Norm::multiple(
    def(
        "payroll.maternity_short_tenure_mw_mult",
        "Допомога у зв'язку з вагітністю та пологами за страхового стажу до 6 місяців — не більше, кратність мінімальної зарплати",
        KD,
        None,
    )
    .group(Payroll),
)
.or_not_in_force();
/// Indexation: the increment for a month whose cumulative CPI exceeded the threshold applies this
/// many months later, and for month `m` the last published CPI is that of `m − this` (ч. 4 ст. 4
/// Закону № 1282-XII: «з першого числа місяця, що настає за місяцем, у якому опубліковано індекс»;
/// п. 1-1 Порядку № 1078: the CPI is published in the month after the reported one).
pub const INDEXATION_LAG_MONTHS: Norm<u32> = Norm::count(
    def(
        "payroll.indexation_lag_months",
        "Індексація — приріст нараховується через місяців після місяця ІСЦ, що перевищив поріг",
        KI,
        None,
    )
    .group(Payroll),
);
/// Indexation of wages is suspended by a State Budget law (2023: п. 3 Прикінцевих положень Закону
/// № 2710-IX): no indexation is accrued for a month in which the suspension is in force.
pub const INDEXATION_SUSPENDED: NormSwitch = NormSwitch::new(
    def(
        "payroll.indexation_suspended",
        "Індексацію зарплати зупинено законом про Державний бюджет",
        KI,
        None,
    )
    .group(Payroll),
);
/// The ESV of each month of a forced absence is not less than the minimum contribution
/// (абз. 2 ч. 2 ст. 7 Закону № 2464-VI у ред. Закону № 4697-IX, з 26.01.2026).
pub const ESV_MIN_EACH_MONTH_FORCED_ABSENCE: NormSwitch = NormSwitch::new(
    def(
        "payroll.esv_min_each_month_forced_absence",
        "ЄСВ за кожен місяць вимушеного прогулу — не менше мінімального страхового внеску",
        KI,
        None,
    )
    .group(Payroll),
);
/// The largest share of earnings for alimony under a court order (ч. 5 ст. 183 СК). The deduction
/// order warns above it; the limit of the field is `payroll.deduction_limit_alimony`.
pub const ALIMONY_COURT_ORDER_MAX_SHARE: Norm<Share, NotInForce> = Norm::share(
    def(
        "payroll.alimony_court_order_max_share",
        "Аліменти за судовим наказом — найбільша частка заробітку",
        KD,
        None,
    )
    .group(Payroll),
)
.or_not_in_force();
/// The program's message for a sick leave before 01.01.2015, when [`SICK_PAY_SCALE`] is not in
/// force (a limitation of the program).
pub const SICK_PAY_BEFORE_2015: &str = "Лікарняні за страховими випадками до 01.01.2015 програма не рахує: діяла шкала 60 / 80 / 100 відсотків (ст. 37 Закону № 2240-III) і розрахунок середньої зарплати за робочими днями (п. 14 Порядку № 1266)";
/// A row of [`SICK_PAY_SCALE`]: the percent option on the card and the document
/// ([`crate::payroll::model::catalogs::accrual_kind::SickPercent`]), the insurance tenure it starts
/// from and the percent of the average earnings.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SickPayBand {
    pub code: String,
    pub tenure_from_years: u32,
    pub percent: kernel::PayPercent,
}

impl NormRow for SickPayBand {
    const COLUMNS: &'static [NormColumn] = &[
        NormColumn {
            name: "code",
            label: "Вибір у картці й документі",
            unit: NormUnit::Code,
        },
        NormColumn {
            name: "tenureFromYears",
            label: "Страховий стаж — від, років",
            unit: NormUnit::Count,
        },
        NormColumn {
            name: "percent",
            label: "Відсоток середньої заробітної плати",
            unit: NormUnit::Percent,
        },
    ];
}

/// Temporary disability benefit: the percent of the average wage by insurance tenure (ч. 1 ст. 17
/// Закону № 1105-XIV; ч. 1 ст. 24 before 2023). Before 01.01.2015 it is «не діє»: the 60 / 80 / 100
/// % scale with an average over working days is a different form of the norm
/// ([`SICK_PAY_BEFORE_2015`]).
pub const SICK_PAY_SCALE: NormList<SickPayBand, NotInForce> = NormList::new(
    def(
        "payroll.sick_pay_scale",
        "Допомога по тимчасовій непрацездатності — відсоток середньої зарплати за страховим стажем",
        KL,
        None,
    )
    .group(Payroll),
)
.or_not_in_force();

/// Returns the code of [`SICK_PAY_SCALE`] and its bands in force on `on`. Before 01.01.2015 it
/// returns the business error [`SICK_PAY_BEFORE_2015`]: the scale then was 60 / 80 / 100 % with
/// another average, which is not computed. The payroll and the employee card read the scale only
/// through this function.
pub fn sick_pay_bands_on(
    ctx: &dyn engine::BoundedReads,
    on: NaiveDate,
) -> Result<(&'static str, Vec<SickPayBand>)> {
    let bands = SICK_PAY_SCALE
        .on(ctx, on)?
        .ok_or_else(|| Error::business(SICK_PAY_BEFORE_2015))?;
    Ok((SICK_PAY_SCALE.code(), bands))
}

/// Дія Сіті: a resident's transition period under ч. 3 ст. 5 Закону № 1667-IX, this many calendar
/// years after the year the status is acquired. The regime did not exist before its law.
pub const DIIA_STARTUP_TRANSITION_YEARS: Norm<u32, NotInForce> = Norm::count(
    def(
        "payroll.diia_startup_transition_years",
        "Дія Сіті: перехідний період резидента за ч. 3 ст. 5 Закону № 1667-IX — календарних років після року набуття статусу",
        KI,
        None,
    )
    .group(DiiaCity),
)
.or_not_in_force();
/// Дія Сіті: the annual paid break of a gig specialist, working days, unless the gig contract
/// gives more (ч. 4 ст. 21 Закону № 1667-IX).
pub const GIG_BREAK_DAYS: Norm<u32, NotInForce> = Norm::day_count(
    def(
        "payroll.gig_break_days",
        "Дія Сіті: щорічна оплачувана перерва гіг-спеціаліста, робочих днів",
        KI,
        None,
    )
    .group(DiiaCity),
)
.or_not_in_force();
/// Дія Сіті: the months of continuous work the right of a gig specialist to the annual break comes
/// after, unless the contract sets a shorter term (ч. 5 ст. 21 Закону № 1667-IX).
pub const GIG_BREAK_AFTER_MONTHS: Norm<u32, NotInForce> = Norm::months(
    def(
        "payroll.gig_break_after_months",
        "Дія Сіті: право гіг-спеціаліста на щорічну перерву — після місяців безперервної роботи",
        KI,
        None,
    )
    .group(DiiaCity),
)
.or_not_in_force();
/// Дія Сіті: the term of the annual report on compliance, `ММ-ДД` of the year after the reported
/// one (ч. 3 ст. 13 Закону № 1667-IX).
pub const DIIA_ANNUAL_REPORT_DEADLINE: Norm<String, NotInForce> = Norm::code_value(
    def(
        "payroll.diia_annual_report_deadline",
        "Дія Сіті: звіт про відповідність за рік — не пізніше, ММ-ДД наступного року",
        KC,
        None,
    )
    .group(DiiaCity),
)
.or_not_in_force();
/// Дія Сіті: a resident that is also a Дефенс Сіті resident gets no preferential ПДФО and ЄСВ rates
/// (пп. 170.14¹.2 ПКУ, ч. 14¹ ст. 8 Закону № 2464-VI у ред. Закону № 4577-IX).
pub const DIIA_DEFENCE_CITY_EXCLUSION: NormSwitch = NormSwitch::new(
    def(
        "payroll.diia_defence_city_exclusion",
        "Дія Сіті: резидент зі статусом Дефенс Сіті не має пільг ПДФО і ЄСВ",
        KI,
        None,
    )
    .group(DiiaCity),
);

// Numbers from the law that the `law-literals` rule did not catch.
/// The average wage for vacations (Порядок № 100, п. 2 абз. 1): the calculation period, in calendar
/// months of work before the month the vacation is granted. Read on the first day of the vacation.
pub const AVG_VACATION_BASE_MONTHS: Norm<u32> = Norm::months(
    def(
        "payroll.avg_vacation_base_months",
        "Середня заробітна плата для відпусток (Порядок № 100) — розрахунковий період, календарних місяців",
        KI,
        None,
    )
    .group(Payroll),
);
/// Порядок № 1266: the calculation period of the average wage for benefits, in calendar months
/// (п. 4; п. 25 from 04.07.2015). Read on the day of the insured event.
pub const AVG1266_BASE_MONTHS: Norm<u32> = Norm::months(
    def(
        "payroll.avg1266_base_months",
        "Середня заробітна плата для допомог (Порядок № 1266) — розрахунковий період, календарних місяців",
        KI,
        None,
    )
    .group(Payroll),
);
/// The age, in years, up to which the minimum alimony (ч. 2 ст. 182 СКУ) applies to a child (age of
/// majority: ст. 6, ст. 180 СКУ).
pub const ALIMONY_CHILD_AGE: Norm<u32> = Norm::count(
    def(
        "payroll.alimony_child_age",
        "Аліменти: мінімальний розмір — на дитину до досягнення цього віку, років (ст. 6, 180, ч. 2 ст. 182 СКУ)",
        KI,
        None,
    )
    .group(Payroll),
);
/// Дія Сіті: the initial compliance report is due by the last day of this many calendar months
/// after the month the status is acquired (ч. 2 ст. 13 Закону № 1667-IX). Before the law it is «не
/// діє».
pub const DIIA_INITIAL_REPORT_DEADLINE_MONTHS: Norm<u32, NotInForce> = Norm::months(
    def(
        "payroll.diia_initial_report_deadline_months",
        "Дія Сіті: початковий звіт про відповідність — не пізніше останнього дня стількох місяців після місяця набуття статусу",
        KI,
        None,
    )
    .group(DiiaCity),
)
.or_not_in_force();
/// Дія Сіті: the initial compliance report covers this many full calendar months after the month
/// the status is acquired (п. 1 ч. 2 ст. 13 Закону № 1667-IX). Before the law it is «не діє».
pub const DIIA_INITIAL_REPORT_PERIOD_MONTHS: Norm<u32, NotInForce> = Norm::months(
    def(
        "payroll.diia_initial_report_period_months",
        "Дія Сіті: початковий звіт про відповідність — за стільки повних місяців після місяця набуття статусу",
        KI,
        None,
    )
    .group(DiiaCity),
)
.or_not_in_force();

// Rules for filing the Держстат forms and for reporting.
/// № 1-ПВ (місячна і квартальна) is due no later than this day of the month after the reporting
/// period (the form itself, наказ Держстату). Read on the last day of the period. For reports
/// before January 2023 it is «не діє»: the program has no editions of the form for earlier years
/// (`stat::editions` rejects them).
pub const STAT_1PV_DUE_DAY: Norm<u32, NotInForce> = Norm::whole(
    def(
        "payroll.stat_1pv_due_day",
        "№ 1-ПВ — не пізніше цього числа місяця, наступного за звітним періодом (бланк форми, наказ Держстату)",
        KI,
        None,
    )
    .group(Payroll),
)
.or_not_in_force();
/// № 3-борг is due no later than this day of the month after the reporting one (the form itself,
/// наказ Держстату). Read on the last day of the period. For reports before January 2023 it is «не
/// діє»: the program has no editions of the form for earlier years (`stat::editions` rejects them).
pub const STAT_3BORG_DUE_DAY: Norm<u32, NotInForce> = Norm::whole(
    def(
        "payroll.stat_3borg_due_day",
        "№ 3-борг — не пізніше цього числа місяця, наступного за звітним (бланк форми, наказ Держстату)",
        KI,
        None,
    )
    .group(Payroll),
)
.or_not_in_force();

/// A row of the Держстат calendar: the core's type, so that the reports and the journal share one
/// deadline rule for Держстат forms (`engine::calendar::stat_form_due`).
pub use engine::calendar::StatCalendarRow;

/// The Держстат calendar for filing the forms of state statistical observations in a year: the
/// filing date of the labour forms by month of filing (one version per filing year; a year without
/// a version is «не діє», and then the day set on the form applies, shifted if it is a day off).
/// Read on the first day of the month of filing.
pub const STAT_DEADLINE_CALENDAR: NormList<StatCalendarRow, NotInForce> = NormList::new(
    def(
        "payroll.stat_deadline_calendar",
        "Календар подання форм праці Держстату: дата подання за місяцем подання",
        KL,
        None,
    )
    .group(Payroll),
)
.or_not_in_force();

/// Д1 графа 24 «Ознака нового робочого місця»: this many months, counting the month of hiring into
/// the new workplace (Порядок № 4 gives no number; it comes from a ПФУ clarification). Read on the
/// day of the hire. Before 21.08.2014 it is «не діє»: there is no new workplace flag yet (лист ПФУ
/// від 21.08.2014 № 21841/05-10).
pub const NEW_WORKPLACE_MARK_MONTHS: Norm<u32, NotInForce> = Norm::months(
    def(
        "payroll.new_workplace_mark_months",
        "Д1 графа 24 «Ознака нового робочого місця» — місяців, рахуючи місяць прийняття",
        KI,
        None,
    )
    .group(Payroll),
)
.or_not_in_force();

/// Which month of the Порядок № 1266 base period is excluded entirely (п. 3 абз. 2): the values of
/// [`AVG1266_WHOLE_MONTH_EXCLUSION`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WholeMonthExclusion {
    /// A month not worked for good reasons «з першого до останнього числа календарного місяця»,
    /// that is, all its calendar days (the wording of постанова № 837).
    CalendarMonth,
    /// A month all working days of which were not worked for good reasons (постанова № 533; the
    /// redaction of № 837 as the Pension Fund reads it).
    AllWorkingDays,
}

impl engine::norms::keys::NormVariants for WholeMonthExclusion {
    const VARIANTS: &'static [NormVariant] = &[
        NormVariant {
            code: "CALENDAR_MONTH",
            label: "місяць, усі календарні дні якого не відпрацьовано з поважних причин",
        },
        NormVariant {
            code: "ALL_WORKING_DAYS",
            label: "місяць, усі робочі дні якого не відпрацьовано з поважних причин",
        },
    ];

    fn of_code(code: &str) -> Option<Self> {
        match code {
            "CALENDAR_MONTH" => Some(WholeMonthExclusion::CalendarMonth),
            "ALL_WORKING_DAYS" => Some(WholeMonthExclusion::AllWorkingDays),
            _ => None,
        }
    }
}

/// Порядок № 1266, п. 3 абз. 2: a month of the base period not worked for good reasons is excluded
/// from it together with the amounts accrued for it. Read on the day of the insured event. Before
/// постанова № 837 (18.07.2025) there was no such paragraph, so the norm is not in force and only
/// the days are excluded.
pub const AVG1266_WHOLE_MONTH_EXCLUSION: engine::norms::NormChoice<WholeMonthExclusion> =
    engine::norms::NormChoice::new(
        def(
            "payroll.avg1266_whole_month_exclusion",
            "Лікарняні й декретні: місяць розрахункового періоду, що виключається повністю (Порядок № 1266, п. 3 абз. 2)",
            KC,
            None,
        )
        .group(Payroll)
        .not_in_force_without_version(),
    );

/// How the benefit of a calendar month is limited (ч. 3 ст. 17, ч. 2 ст. 19 Закону № 1105-XIV):
/// the values of [`BENEFIT_MONTH_CAP`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BenefitMonthCap {
    /// The benefit for a calendar month does not exceed the maximum ESV base (the literal reading
    /// of «у розрахунку на місяць»).
    MonthCap,
    /// Only the daily cap of п. 4 Порядку № 1266 (the maximum base / 30,44) × the days.
    DailyOnly,
}

impl engine::norms::keys::NormVariants for BenefitMonthCap {
    const VARIANTS: &'static [NormVariant] = &[
        NormVariant {
            code: "MONTH_CAP",
            label: "сума за календарний місяць — не більше максимальної бази ЄСВ",
        },
        NormVariant {
            code: "DAILY_ONLY",
            label: "лише денна межа (максимальна база / 30,44) × дні",
        },
    ];

    fn of_code(code: &str) -> Option<Self> {
        match code {
            "MONTH_CAP" => Some(BenefitMonthCap::MonthCap),
            "DAILY_ONLY" => Some(BenefitMonthCap::DailyOnly),
            _ => None,
        }
    }
}

/// Temporary disability and maternity benefits, counted per month, do not exceed the maximum ESV
/// base (ч. 3 ст. 17, ч. 2 ст. 19 Закону № 1105-XIV). Read on the day of the insured event; the
/// base is that of the last month of the base period.
pub const BENEFIT_MONTH_CAP: engine::norms::NormChoice<BenefitMonthCap> =
    engine::norms::NormChoice::new(
        def(
            "payroll.benefit_month_cap",
            "Лікарняні й декретні: обмеження суми допомоги за календарний місяць максимальною базою ЄСВ",
            KC,
            None,
        )
        .group(Payroll)
        .not_in_force_without_version(),
    );

/// Who gets the benefit for self-isolation or observation regardless of insurance tenure, and at
/// what rate (ч. 2 ст. 24 Закону № 1105-XIV, ч. 2 ст. 17 from 01.01.2023): the values of
/// [`SICK_ISOLATION_RULE`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IsolationRule {
    /// COVID-19: everyone gets the reduced percent (Закон № 533-IX).
    CovidAll,
    /// COVID-19: medical workers get the full percent (Закон № 587-IX).
    CovidMedics,
    /// COVID-19: medical workers and rehabilitation specialists get the full percent (Закон
    /// № 2620-IX).
    CovidMedicsRehab,
    /// Paid only for the period of a quarantine set by the Cabinet of Ministers; medical workers
    /// and rehabilitation specialists get the full percent (Закон № 3302-IX).
    QuarantineOnly,
}

impl engine::norms::keys::NormVariants for IsolationRule {
    const VARIANTS: &'static [NormVariant] = &[
        NormVariant {
            code: "COVID_ALL",
            label: "COVID-19: усім — зменшений відсоток незалежно від стажу",
        },
        NormVariant {
            code: "COVID_MEDICS",
            label: "COVID-19: медичним працівникам — повний відсоток",
        },
        NormVariant {
            code: "COVID_MEDICS_REHAB",
            label: "COVID-19: медичним працівникам і фахівцям з реабілітації — повний відсоток",
        },
        NormVariant {
            code: "QUARANTINE_ONLY",
            label: "лише на період карантину, встановленого Кабінетом Міністрів України",
        },
    ];

    fn of_code(code: &str) -> Option<Self> {
        match code {
            "COVID_ALL" => Some(IsolationRule::CovidAll),
            "COVID_MEDICS" => Some(IsolationRule::CovidMedics),
            "COVID_MEDICS_REHAB" => Some(IsolationRule::CovidMedicsRehab),
            "QUARANTINE_ONLY" => Some(IsolationRule::QuarantineOnly),
            _ => None,
        }
    }
}

/// Temporary disability benefit during self-isolation or observation, regardless of insurance
/// tenure (ч. 2 ст. 24 Закону № 1105-XIV, ч. 2 ст. 17 from 01.01.2023). Read on the first day of
/// the incapacity. Before Закон № 533-IX (18.03.2020) the norm is not in force, and the percent
/// follows the tenure.
pub const SICK_ISOLATION_RULE: engine::norms::NormChoice<IsolationRule> =
    engine::norms::NormChoice::new(
        def(
            "payroll.sick_isolation_rule",
            "Лікарняні: самоізоляція, обсервація — допомога незалежно від страхового стажу (коло осіб і умова карантину)",
            KC,
            None,
        )
        .group(Payroll)
        .not_in_force_without_version(),
    );
/// Self-isolation or observation: the percent of the average wage regardless of tenure. Before
/// 18.03.2020 it is «не діє»: self-isolation is paid on the insurance tenure scale (Закон
/// № 533-IX).
pub const SICK_ISOLATION_PERCENT: Norm<Percent, NotInForce> = Norm::percent(
    def(
        "payroll.sick_isolation_percent",
        "Лікарняні: самоізоляція, обсервація — відсоток середньої заробітної плати незалежно від стажу",
        KD,
        None,
    )
    .group(Payroll),
)
.or_not_in_force();
/// Self-isolation or observation of medical workers (from 2023 also rehabilitation specialists):
/// the percent of the average wage regardless of tenure. Before 19.05.2020 it is «не діє»: there is
/// no exception for medical workers (Закон № 587-IX).
pub const SICK_ISOLATION_FULL_PERCENT: Norm<Percent, NotInForce> = Norm::percent(
    def(
        "payroll.sick_isolation_full_percent",
        "Лікарняні: самоізоляція, обсервація медичних працівників і фахівців з реабілітації — відсоток середньої заробітної плати",
        KD,
        None,
    )
    .group(Payroll),
)
.or_not_in_force();
/// A quarantine set by the Cabinet of Ministers of Ukraine (Закон «Про захист населення від
/// інфекційних хвороб», ст. 29): from 01.10.2023 it is the condition for the reduced self-isolation
/// benefit (ч. 2 ст. 17 Закону № 1105-XIV у ред. Закону № 3302-IX).
pub const KMU_QUARANTINE: NormSwitch = NormSwitch::new(
    def(
        "payroll.kmu_quarantine",
        "Карантин, установлений Кабінетом Міністрів України, на всій території України",
        KI,
        None,
    )
    .group(Payroll),
);

/// The maternity benefit for an adoptive parent (guardian) is paid until the end of a number of
/// calendar days counted from the child's birth (ч. 2 ст. 18 Закону № 1105-XIV; п. 5.11 Інструкції
/// № 455): for one child.
pub const MATERNITY_DAYS_ADOPTION: Norm<Days> = Norm::days(
    def(
        "payroll.maternity_days_adoption",
        "Допомога усиновлювачу дитини — до закінчення календарних днів від дня народження (одна дитина)",
        KI,
        None,
    )
    .group(Payroll),
);
/// Те саме за одночасного усиновлення (опіки) двох і більше дітей.
pub const MATERNITY_DAYS_ADOPTION_MULTIPLE: Norm<Days> = Norm::days(
    def(
        "payroll.maternity_days_adoption_multiple",
        "Допомога усиновлювачу двох і більше дітей — до закінчення календарних днів від дня народження",
        KI,
        None,
    )
    .group(Payroll),
);
/// The adoptive parent gets the benefit if the child is adopted (or placed under guardianship)
/// within this many months of birth (ч. 2 ст. 18 Закону № 1105-XIV).
pub const MATERNITY_ADOPTION_WINDOW_MONTHS: Norm<u32> = Norm::count(
    def(
        "payroll.maternity_adoption_window_months",
        "Допомога усиновлювачу — усиновлення (опіка) протягом місяців з дня народження дитини",
        KI,
        None,
    )
    .group(Payroll),
);

/// The maximum ESV base for the monetary allowance of servicemen, police officers and rank-and-file
/// and command personnel, as a multiple of the minimum wage (the State Budget laws: for 2025,
/// ст. 39 у ред. Закону № 4561-IX, from 01.08.2025; for 2026, ст. 32). Without a version the
/// general `esv_max_base_mult` applies.
pub const ESV_MAX_BASE_MULT_MILITARY: Norm<Multiple, NotInForce> = Norm::multiple(
    def(
        "payroll.esv_max_base_mult_military",
        "Максимальна база ЄСВ для грошового забезпечення та інших виплат військовослужбовцям, поліцейським, особам рядового і начальницького складу, мінімальних зарплат",
        KD,
        None,
    )
    .group(Payroll),
)
.or_not_in_force();

/// The employer's order that an employee cover damage is due no later than this many calendar days
/// after the damage is discovered (ч. 2 ст. 136 КЗпП: «не пізніше двох тижнів з дня виявлення
/// заподіяної працівником шкоди»). Not set before its first version.
pub const DAMAGE_ORDER_TERM_DAYS: Norm<Days> = Norm::days(
    def(
        "payroll.damage_order_term_days",
        "Розпорядження про покриття шкоди — не пізніше календарних днів з дня її виявлення",
        KI,
        None,
    )
    .group(Payroll),
);
/// The order to cover damage is enforced no earlier than this many calendar days after the employee
/// is notified (ч. 2 ст. 136 КЗпП: «не раніше семи днів з дня повідомлення про це працівникові»).
/// Not set before its first version.
pub const DAMAGE_NOTICE_DAYS: Norm<Days> = Norm::days(
    def(
        "payroll.damage_notice_days",
        "Утримання шкоди за розпорядженням — не раніше календарних днів з дня повідомлення працівника",
        KI,
        None,
    )
    .group(Payroll),
);

/// Compensation for the loss of part of one's income because of late payment is paid when the delay
/// is at least this many calendar months (ст. 2 Закону № 2050-III: «у разі затримки на один і
/// більше календарних місяців виплати доходів»; п. 2 Порядку № 159). The law is in force from
/// 01.01.2001 (ст. 8); before that the norm is not set.
pub const DELAY_COMPENSATION_MIN_MONTHS: Norm<u32> = Norm::count(
    def(
        "payroll.delay_compensation_min_months",
        "Компенсація за затримку виплати зарплати — затримка від календарних місяців",
        KI,
        None,
    )
    .group(Payroll),
);

/// Descriptions of the payroll norms (`m.norms`): those the core declared before, in the core's
/// order, and the module's own parameters.
pub const DEFS: &[engine::norms::NormDef] = &[
    MIN_WAGE_HOURLY.def(),
    SUBSISTENCE_MIN_CHILD_0_6.def(),
    SUBSISTENCE_MIN_CHILD_6_18.def(),
    PSP_AMOUNT.def(),
    PSP_INCOME_LIMIT.def(),
    ESV_RATE_DISABLED.def(),
    INDEXATION_THRESHOLD.def(),
    INDEXATION_RESET_MONTH.def(),
    CPI_MONTHLY.def(),
    MATERNITY_DAYS_NORMAL.def(),
    MATERNITY_DAYS_COMPLICATED.def(),
    MATERNITY_DAYS_CHORNOBYL.def(),
    ALIMONY_MIN_SHARE_OF_PM.def(),
    DEDUCTION_LIMIT_GENERAL.def(),
    DEDUCTION_LIMIT_WRITS_TOTAL.def(),
    DEDUCTION_LIMIT_ALIMONY.def(),
    DEDUCTION_LIMIT_DAMAGE.def(),
    DIIA_PDFO_RATE.def(),
    DIIA_PDFO_LIMIT_EUR.def(),
    DIIA_MIN_AVG_PAY_EUR.def(),
    DIIA_MIN_SPECIALISTS.def(),
    DIIA_MIN_QUALIFIED_SHARE.def(),
    DIIA_INDEXATION.def(),
    AVG_MONTH_DAYS.def(),
    SICK_EMPLOYER_DAYS.def(),
    SICK_ACCIDENT_EMPLOYER_DAYS.def(),
    SICK_CHILD_CARE_DAYS.def(),
    SICK_FAMILY_CARE_DAYS.def(),
    SICK_FAMILY_CARE_EXCEPTIONAL_DAYS.def(),
    SICK_SEASONAL_YEAR_DAYS.def(),
    SICK_SHORT_TENURE_CAP.def(),
    MILITARY_LEVY_NATURAL.def(),
    NIGHT_PAY_MIN_PERCENT.def(),
    OVERTIME_PAY_MULT.def(),
    REST_DAY_PAY_MULT.def(),
    OVERTIME_TWO_DAYS_MAX_HOURS.def(),
    OVERTIME_YEAR_MAX_HOURS.def(),
    OVERTIME_LIMITS_SUSPENDED.def(),
    IDLE_PAY_MIN_SHARE.def(),
    SALARY_TERM_DAYS.def(),
    PDFO_CASH_PAYMENT_DAYS.def(),
    PSP_SHARE_RAISED.def(),
    PSP_SHARE_MAX.def(),
    SUBSISTENCE_CHILD_AGE_SPLIT.def(),
    AVG_BASE_MONTHS.def(),
    MATERNITY_SHORT_TENURE_MW_MULT.def(),
    INDEXATION_LAG_MONTHS.def(),
    INDEXATION_SUSPENDED.def(),
    ESV_MIN_EACH_MONTH_FORCED_ABSENCE.def(),
    ALIMONY_COURT_ORDER_MAX_SHARE.def(),
    SICK_PAY_SCALE.def(),
    DIIA_STARTUP_TRANSITION_YEARS.def(),
    GIG_BREAK_DAYS.def(),
    GIG_BREAK_AFTER_MONTHS.def(),
    DIIA_ANNUAL_REPORT_DEADLINE.def(),
    DIIA_DEFENCE_CITY_EXCLUSION.def(),
    AVG1266_WHOLE_MONTH_EXCLUSION.def(),
    BENEFIT_MONTH_CAP.def(),
    SICK_ISOLATION_RULE.def(),
    SICK_ISOLATION_PERCENT.def(),
    SICK_ISOLATION_FULL_PERCENT.def(),
    KMU_QUARANTINE.def(),
    MATERNITY_DAYS_ADOPTION.def(),
    MATERNITY_DAYS_ADOPTION_MULTIPLE.def(),
    MATERNITY_ADOPTION_WINDOW_MONTHS.def(),
    ESV_MAX_BASE_MULT_MILITARY.def(),
    DAMAGE_ORDER_TERM_DAYS.def(),
    DAMAGE_NOTICE_DAYS.def(),
    DELAY_COMPENSATION_MIN_MONTHS.def(),
    AVG1266_BASE_MONTHS.def(),
    AVG_VACATION_BASE_MONTHS.def(),
    ALIMONY_CHILD_AGE.def(),
    DIIA_INITIAL_REPORT_DEADLINE_MONTHS.def(),
    DIIA_INITIAL_REPORT_PERIOD_MONTHS.def(),
    STAT_1PV_DUE_DAY.def(),
    STAT_3BORG_DUE_DAY.def(),
    STAT_DEADLINE_CALENDAR.def(),
    NEW_WORKPLACE_MARK_MONTHS.def(),
];

/// Returns the value of `key` on `date` with its operand source for a trace: the code, the start of
/// the version and the text of its basis (`Source::norm`, as the payroll traces name it). `None` if
/// the norm has no version on the date.
pub fn sourced<T, A>(
    ctx: &dyn engine::BoundedReads,
    key: Norm<T, A>,
    date: NaiveDate,
) -> Result<Option<(T, Source)>> {
    Ok(key
        .version(ctx, date)?
        .map(|(value, v)| (value, Source::norm(key.code(), v.valid_from, v.legal_ref))))
}

/// Returns the value of `key` on `date` with its version; if there is no version on the date,
/// returns the key's error («Норму «…» на … не задано»).
pub fn version_on<T>(
    ctx: &dyn engine::BoundedReads,
    key: Norm<T>,
    date: NaiveDate,
) -> Result<(T, engine::NormVersion)> {
    match key.version(ctx, date)? {
        Some(read) => Ok(read),
        None => Err(match key.on(ctx, date) {
            Err(e) => e,
            Ok(_) => Error::internal(format!(
                "норма «{}» на {date}: версія є, але її не прочитано",
                key.code()
            )),
        }),
    }
}

/// Returns the value of `key` on `date` with the operand source of a trace ([`sourced`]); if there
/// is no version on the date, returns the key's error («Норму «…» на … не задано»).
pub fn sourced_on<T>(
    ctx: &dyn engine::BoundedReads,
    key: Norm<T>,
    date: NaiveDate,
) -> Result<(T, Source)> {
    match sourced(ctx, key, date)? {
        Some(read) => Ok(read),
        None => Ok((
            key.on(ctx, date)?,
            Source::norm(key.code(), date, String::new()),
        )),
    }
}

/// The operand source of `key` on `date` for a trace ([`sourced`]); [`Source::Input`] if it cannot
/// be read (the number itself comes from the same reading in the calculation, which reports its own
/// errors).
pub fn source<T, A>(ctx: &dyn engine::BoundedReads, key: Norm<T, A>, date: NaiveDate) -> Source {
    match sourced(ctx, key, date) {
        Ok(Some((_, src))) => src,
        Ok(None) | Err(_) => Source::Input,
    }
}
