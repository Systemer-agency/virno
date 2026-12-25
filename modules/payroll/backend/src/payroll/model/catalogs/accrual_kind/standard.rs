//! The standard accrual kinds, seeded into every database (by the seeder `payroll.catalogs` and by
//! the kind upgrades of existing databases), with their attributes for the taxes, the averages and
//! the tax calculation.

use engine::people::position::PositionData;
use engine::prelude::*;
use engine::typed::{Account, Body};

use crate::hr::{POSITION, SEEDED_POSITIONS};
use crate::payroll::model::catalogs::accrual_kind::{
    ACCRUAL_KIND, AccrualKindData, BonusPeriod, EsvRow, LaborAccount, Method, WageFund,
    WageFundRow, kind_codes,
};

/// A standard accrual kind.
#[expect(
    clippy::struct_excessive_bools,
    reason = "the seed of a standard accrual kind mirrors the yes/no attributes of its card (`AccrualKindData`), written by name"
)]
pub struct KindSeed {
    pub code: &'static str,
    pub name: &'static str,
    pub method: Method,
    pub credit: engine::acc::AnyAccount,
    /// `None` if the kind has no debit account of its own: the employee's expense account is used
    /// and the key stays blank.
    pub debit: Option<engine::acc::AnyAccount>,
    pub pdfo: bool,
    pub military_levy: bool,
    pub esv: bool,
    pub avg100: bool,
    pub avg1266: bool,
    pub min_wage_compare: bool,
    pub indexation_base: bool,
    pub avg100_other: bool,
    pub alimony_base: bool,
    pub psp_income: bool,
    pub income_code: &'static str,
    pub zo: &'static str,
    pub zo_disabled: &'static str,
    pub accrual_type: &'static str,
    pub bonus_period: Option<BonusPeriod>,
    pub esv_row: EsvRow,
    pub tax_only: bool,
    pub natural: bool,
    pub annual_exempt: bool,
    /// Дія Сіті preferential income ([`super::AccrualKind::diia_preferential`]).
    pub diia: bool,
    /// Component of the wage fund ([`super::WageFund`], `wageFund`; Інструкція № 5).
    pub wage_fund: WageFund,
    /// The «у тому числі» row of section III of № 1-ПВ (квартальна) (`wageFundRow`); `None` if
    /// there is none.
    pub wage_fund_row: Option<WageFundRow>,
    /// Pay for time not worked (`unworkedTime`, ряд. 5090).
    pub unworked: bool,
    /// The sub-account of 81 (`class8Account`): every standard kind names its own.
    pub class8: LaborAccount,
}

/// A wage-type kind: all taxes, both averages, compared with the minimum wage, indexed.
const WAGE: KindSeed = KindSeed {
    code: "",
    name: "",
    method: Method::Manual,
    credit: engine::acc::WAGES.any(),
    debit: None,
    pdfo: true,
    military_levy: true,
    esv: true,
    avg100: true,
    avg1266: true,
    min_wage_compare: true,
    indexation_base: true,
    avg100_other: true,
    alimony_base: true,
    psp_income: true,
    income_code: "101",
    zo: "",
    zo_disabled: "",
    accrual_type: "",
    bonus_period: None,
    esv_row: EsvRow::Wages,
    tax_only: false,
    natural: false,
    annual_exempt: false,
    // The accepted option (а): the wage fund (Інструкція № 5: основна, додаткова зарплата,
    // заохочувальні й компенсаційні виплати, відпускні) is taxed at 5 % with the minimum ESV.
    diia: true,
    // Інструкція № 5 п. 2.1.1: «Винагороди за виконану роботу … посадовими окладами»
    wage_fund: WageFund::Basic,
    wage_fund_row: None,
    unworked: false,
    // Інструкція № 291, субрахунок 811 «Виплати за окладами й тарифами»
    class8: LaborAccount::Salaries,
};

/// Standard accrual kinds. Flags follow the norms in the comments; vacation pay and sick pay are
/// in the Order 100 average, indexation is compared with the minimum wage, bonuses are spread by
/// period, the per diem above the norm has income code 118.
pub const STANDARD_KINDS: &[KindSeed] = &[
    KindSeed {
        code: kind_codes::SALARY,
        // 811: оклад (Інструкція № 291)
        class8: LaborAccount::Salaries,
        name: "Оплата за окладом",
        method: Method::Salary,
        ..WAGE
    },
    // Порядок № 100, п. 3: the pay for a previous vacation counts as earnings. Vacation pay for
    // future months goes to Д1 with КТН 10.
    KindSeed {
        code: kind_codes::VACATION,
        // 814 «Оплата відпусток»
        class8: LaborAccount::Vacations,
        // Інструкція № 5 п. 2.2.12 абз. 1 (pay for time not worked); for 1-ПВ, by the vacation days
        // of the month (п. 1.6.1).
        wage_fund: WageFund::Additional,
        unworked: true,
        name: "Щорічна відпустка",
        method: Method::Vacation,
        min_wage_compare: false,
        indexation_base: false,
        avg100_other: false,
        accrual_type: "10",
        ..WAGE
    },
    // Порядок № 100, п. 3: sick pay is part of the vacation average but not of the Order 1266
    // average. Д1 category 29 (36 for a person with a disability); section I row 1.3 / 1.4.
    KindSeed {
        code: kind_codes::SICK_EMPLOYER,
        // 815 «Оплата іншого невідпрацьованого часу»: перші 5 днів непрацездатності коштом роботодавця (unverified)
        class8: LaborAccount::OtherUnworkedTime,
        // The accepted option (а): sick pay is not a wage (пп. 170.14¹.2 «а» ПКУ names «заробітна
        // плата», and допомога з тимчасової непрацездатності is outside the wage fund), so it takes
        // 18 % and the ordinary ESV.
        diia: false,
        // Інструкція № 5 п. 3.3: not part of the fund; in 3-борг, ряд. 2040.
        wage_fund: WageFund::Outside,
        name: "Оплата перших 5 днів тимчасової непрацездатності (за рахунок роботодавця)",
        method: Method::SickEmployer,
        credit: engine::acc::OTHER_EMPLOYEE_PAYMENTS.any(),
        avg1266: false,
        min_wage_compare: false,
        indexation_base: false,
        avg100_other: false,
        zo: "29",
        zo_disabled: "36",
        esv_row: EsvRow::SickEmployer,
        ..WAGE
    },
    KindSeed {
        code: kind_codes::SICK_PFU,
        // Дт 378: не витрата підприємства, субрахунок не діє
        class8: LaborAccount::OtherUnworkedTime,
        // The accepted option (а): sick pay is not a wage (пп. 170.14¹.2 «а» ПКУ names «заробітна
        // плата», and допомога з тимчасової непрацездатності is outside the wage fund), so it takes
        // 18 % and the ordinary ESV.
        diia: false,
        // Інструкція № 5 п. 3.2 (temporary disability benefit): not part of the fund.
        wage_fund: WageFund::Outside,
        name: "Допомога по тимчасовій непрацездатності (за рахунок ПФУ)",
        method: Method::SickPfu,
        credit: engine::acc::OTHER_EMPLOYEE_PAYMENTS.any(),
        debit: Some(engine::acc::STATE_FUNDS_RECEIVABLE.any()),
        avg1266: false,
        min_wage_compare: false,
        indexation_base: false,
        avg100_other: false,
        zo: "29",
        zo_disabled: "36",
        esv_row: EsvRow::SickPfu,
        ..WAGE
    },
    KindSeed {
        code: kind_codes::BONUS,
        // 812 «Премії та заохочення»
        class8: LaborAccount::Bonuses,
        // Інструкція № 5 п. 2.2.2 (systematic bonuses): ряд. 5050.
        wage_fund: WageFund::Additional,
        wage_fund_row: Some(WageFundRow::SystematicBonuses),
        name: "Премія місячна",
        bonus_period: Some(BonusPeriod::Month),
        ..WAGE
    },
    KindSeed {
        code: kind_codes::BONUS_QUARTER,
        // 812 «Премії та заохочення»
        class8: LaborAccount::Bonuses,
        // Інструкція № 5 п. 2.2.2: ряд. 5050.
        wage_fund: WageFund::Additional,
        wage_fund_row: Some(WageFundRow::SystematicBonuses),
        name: "Премія квартальна",
        bonus_period: Some(BonusPeriod::Quarter),
        indexation_base: false,
        ..WAGE
    },
    KindSeed {
        code: kind_codes::BONUS_YEAR,
        // 812 «Премії та заохочення»
        class8: LaborAccount::Bonuses,
        // Інструкція № 5 п. 2.3.2 («винагороди за підсумками роботи за рік»)
        wage_fund: WageFund::Incentive,
        name: "Премія річна",
        bonus_period: Some(BonusPeriod::Year),
        indexation_base: false,
        ..WAGE
    },
    // ст. 3¹ Закону № 108/95: not compared with the minimum wage; п. 4 Порядку № 100: not in
    // the averages
    KindSeed {
        code: kind_codes::BONUS_HOLIDAY,
        // 812 «Премії та заохочення»
        class8: LaborAccount::Bonuses,
        // Інструкція № 5 п. 2.3.2 («одноразові заохочення … до ювілейних та пам'ятних дат»)
        wage_fund: WageFund::Incentive,
        name: "Премія до святкових і ювілейних дат",
        bonus_period: Some(BonusPeriod::OneOff),
        avg100: false,
        avg100_other: false,
        min_wage_compare: false,
        indexation_base: false,
        ..WAGE
    },
    // ст. 3¹ does not exclude the indexation from the comparison with the minimum wage
    KindSeed {
        code: kind_codes::INDEXATION,
        // 811: доплата до заробітної плати (Інструкція № 5 п. 2.2.7; unverified)
        class8: LaborAccount::Salaries,
        // Інструкція № 5 п. 2.2.7: ряд. 5051.
        wage_fund: WageFund::Additional,
        wage_fund_row: Some(WageFundRow::Indexation),
        name: "Індексація заробітної плати",
        method: Method::Indexation,
        indexation_base: false,
        ..WAGE
    },
    KindSeed {
        code: kind_codes::MIN_WAGE_TOPUP,
        // 811: доплата до окладу (Інструкція № 5 п. 2.2.1)
        class8: LaborAccount::Salaries,
        // Інструкція № 5 п. 2.2.1 (the last paragraph: «доплату до розміру мінімальної заробітної
        // плати»): ряд. 5040.
        wage_fund: WageFund::Additional,
        wage_fund_row: Some(WageFundRow::Supplements),
        name: "Доплата до мінімальної заробітної плати",
        method: Method::Topup,
        min_wage_compare: false,
        indexation_base: false,
        ..WAGE
    },
    KindSeed {
        code: kind_codes::RECALC,
        // 811: перерахунок оплати за окладом
        class8: LaborAccount::Salaries,
        // Інструкція № 5 п. 1.6.2: in the month of the accrual. The component is п. 2.1.1 by
        // default, because the row has no base kind.
        name: "Перерахунок минулих періодів",
        method: Method::Retro,
        min_wage_compare: false,
        indexation_base: false,
        accrual_type: "1",
        ..WAGE
    },
    // Перелік № 146, п. 12 пп. 2: «Утримання аліментів не провадиться з … компенсації працівникові
    // за невикористану відпустку, крім випадків, коли особа при звільненні одержує компенсацію за
    // відпустку, не використану протягом кількох років». The dismissal row flag
    // (`AccrualRow::alimony_base`) covers the exception.
    KindSeed {
        code: kind_codes::VACATION_COMPENSATION,
        // 814 «Оплата відпусток»: грошова компенсація невикористаної відпустки (Інструкція № 5 п. 2.2.12)
        class8: LaborAccount::Vacations,
        // Інструкція № 5 п. 2.2.12 абз. 1 («суми грошових компенсацій у разі невикористання»)
        wage_fund: WageFund::Additional,
        unworked: true,
        name: "Компенсація невикористаної відпустки",
        method: Method::Compensation,
        avg100: false,
        avg1266: false,
        min_wage_compare: false,
        indexation_base: false,
        avg100_other: false,
        alimony_base: false,
        ..WAGE
    },
    // The same flags as the salary, except the minimum wage comparison and the indexation. The
    // offset only cancels the first-half salary, which the month-end payroll accrues again for the
    // whole month, so it does not reduce the month's indexed income (п. 4 Порядку № 1078;
    // `calc::indexation` leaves it out regardless of the flag).
    KindSeed {
        code: kind_codes::ADVANCE_OFFSET,
        // 811: знімає оклад першої половини місяця, проведений на 811
        class8: LaborAccount::Salaries,
        name: "Зараховано нарахування за першу половину місяця",
        method: Method::AdvanceOffset,
        min_wage_compare: false,
        indexation_base: false,
        ..WAGE
    },
    // ст. 106 КЗпП (double rate); ст. 3¹ Закону № 108/95: not compared with the minimum wage
    KindSeed {
        code: kind_codes::OVERTIME,
        // 811: доплата за тарифом (ст. 106 КЗпП)
        class8: LaborAccount::Salaries,
        // Інструкція № 5 п. 2.2.4 (pay for overtime work): ряд. 5030, not 5040.
        wage_fund: WageFund::Additional,
        name: "Надурочна робота",
        method: Method::Overtime,
        min_wage_compare: false,
        indexation_base: false,
        ..WAGE
    },
    // ст. 61, ч. 3 ст. 106 КЗпП: with the summarized accounting the hours above the norm of the
    // accounting period are overtime, paid in the last month of the period
    KindSeed {
        code: kind_codes::OVERTIME_SUMMARIZED,
        // 811: доплата за тарифом
        class8: LaborAccount::Salaries,
        // Інструкція № 5 п. 2.2.4
        wage_fund: WageFund::Additional,
        name: "Надурочна робота при підсумованому обліку",
        method: Method::Overtime,
        min_wage_compare: false,
        indexation_base: false,
        ..WAGE
    },
    // ст. 108 КЗпП; ст. 3¹: not compared
    KindSeed {
        code: kind_codes::NIGHT,
        // 811: доплата (Інструкція № 5 п. 2.2.1)
        class8: LaborAccount::Salaries,
        // Інструкція № 5 п. 2.2.1 («роботу в нічний час»): ряд. 5040.
        wage_fund: WageFund::Additional,
        wage_fund_row: Some(WageFundRow::Supplements),
        name: "Доплата за роботу в нічний час",
        method: Method::Night,
        min_wage_compare: false,
        ..WAGE
    },
    // The extra pay a collective agreement sets for the evening hours; ст. 3¹ names the work «у
    // нічний та надурочний час» only, the evening is not there: compared with the minimum wage.
    KindSeed {
        code: kind_codes::EVENING,
        // 811: доплата (Інструкція № 5 п. 2.2.1)
        class8: LaborAccount::Salaries,
        // Інструкція № 5 п. 2.2.1 (доплати до тарифних ставок) — ряд. 5040
        wage_fund: WageFund::Additional,
        wage_fund_row: Some(WageFundRow::Supplements),
        name: "Доплата за роботу у вечірній час",
        method: Method::Evening,
        ..WAGE
    },
    // ст. 97 КЗпП; the own kinds of the enterprise («Надбавка за класність») take the same method
    KindSeed {
        code: kind_codes::ALLOWANCE,
        // 811: доплати й надбавки (Інструкція № 5 п. 2.2.1)
        class8: LaborAccount::Salaries,
        // Інструкція № 5 п. 2.2.1 — ряд. 5040
        wage_fund: WageFund::Additional,
        wage_fund_row: Some(WageFundRow::Supplements),
        name: "Доплата (надбавка) за наказом",
        method: Method::Allowance,
        ..WAGE
    },
    // ст. 72 КЗпП
    KindSeed {
        code: kind_codes::WEEKEND,
        // 811: оплата роботи (ст. 72 КЗпП)
        class8: LaborAccount::Salaries,
        // Інструкція № 5 п. 2.2.4 за аналогією (unverified)
        wage_fund: WageFund::Additional,
        name: "Робота у вихідний день",
        method: Method::Weekend,
        indexation_base: false,
        ..WAGE
    },
    // ст. 113 КЗпП ч. 1: idle time not caused by the employee is paid at not less than 2/3 of the
    // salary. It is a wage (additional wage fund, Інструкція № 5 п. 2.2.12, last paragraph): all
    // taxes apply, it enters both averages (Порядок № 100 п. 3; Порядок № 1266, since ЄСВ is
    // charged) and it is indexed. It is not compared with the minimum wage, because the minimum
    // wage is the pay for the worked norm (ст. 3¹ Закону № 108/95); the salary for the worked days
    // is compared separately (unverified).
    KindSeed {
        code: kind_codes::IDLE,
        // 815 «Оплата іншого невідпрацьованого часу»: простій (п. 2.2.12 Інструкції № 5)
        class8: LaborAccount::OtherUnworkedTime,
        // Інструкція № 5 п. 2.2.12, останній абзац: «оплата простоїв не з вини працівника»
        wage_fund: WageFund::Additional,
        unworked: true,
        name: "Оплата часу простою (ст. 113 КЗпП)",
        method: Method::Idle,
        min_wage_compare: false,
        ..WAGE
    },
    // ст. 121 КЗпП: the average earnings are kept for the time of a business trip
    KindSeed {
        code: kind_codes::BUSINESS_TRIP_AVG,
        // 811: pay for the time of a business trip counts as worked time (Інструкція № 5 п. 2.1.6;
        // unverified).
        class8: LaborAccount::Salaries,
        // Інструкція № 5 п. 2.1.6: «Оплата праці за час перебування у відрядженні» belongs to the
        // basic wages.
        name: "Оплата часу відрядження за середнім заробітком",
        method: Method::AverageOther,
        min_wage_compare: false,
        indexation_base: false,
        ..WAGE
    },
    // ч. 5 ст. 121 КЗпП: «оплата праці за виконану роботу здійснюється відповідно до умов,
    // визначених трудовим або колективним договором, і розмір такої оплати праці не може бути
    // нижчим середнього заробітку». This covers the days of a trip paid at the salary of those days
    // when it is higher than the average. It uses the same row of the average path
    // (`AVERAGE_OTHER`) and the same flags as `business_trip_avg`. It is a separate kind because
    // these days count as worked time in the indexation share (Порядок № 1078 п. 2 абз. 4, п. 4
    // абз. 6), and the accountant sees contract pay under its own name.
    KindSeed {
        code: kind_codes::BUSINESS_TRIP_CONTRACT,
        // 811: оплата праці за час відрядження (Інструкція № 5 п. 2.1.6)
        class8: LaborAccount::Salaries,
        // Інструкція № 5 п. 2.1.6: «Оплата праці за час перебування у відрядженні» belongs to the
        // basic wages.
        name: "Оплата праці за час відрядження (за умовами договору)",
        method: Method::AverageOther,
        min_wage_compare: false,
        indexation_base: false,
        ..WAGE
    },
    KindSeed {
        code: kind_codes::AVERAGE_OTHER,
        // 815: невідпрацьований час (державні обов'язки, медогляд, донорство)
        class8: LaborAccount::OtherUnworkedTime,
        // Інструкція № 5 п. 2.2.12: державні обов'язки, медогляд, донорство, навчання
        wage_fund: WageFund::Additional,
        unworked: true,
        name: "Оплата за середнім заробітком (інші випадки)",
        method: Method::AverageOther,
        min_wage_compare: false,
        indexation_base: false,
        ..WAGE
    },
    // ч. 3 ст. 119 КЗпП, as worded from 01.04.2014 until Закон № 2352-IX (18.07.2022): for a person
    // called up for military service «зберігаються місце роботи, посада і середній заробіток»
    // (Порядок № 100, п. 1 пп. «ї», п. 2, 8: two months). The flags are those of `average_other`:
    // the additional wage fund (Інструкція № 5 п. 2.2.12, unworked time), ПДФО, ВЗ, ЄСВ.
    KindSeed {
        code: kind_codes::MILITARY_AVERAGE,
        // 815: невідпрацьований час
        class8: LaborAccount::OtherUnworkedTime,
        wage_fund: WageFund::Additional,
        unworked: true,
        name: "Середній заробіток мобілізованим (ч. 3 ст. 119 КЗпП)",
        method: Method::AverageOther,
        min_wage_compare: false,
        indexation_base: false,
        ..WAGE
    },
    // Non-targeted material aid to an individual employee (for family circumstances, medical
    // treatment and so on). ПКУ пп. 170.7.3: it is exempt from ПДФО and the military levy (п. 16-1
    // підрозд. 10 розд. XX ПКУ) within the income limit of пп. 169.4.1, counted in total for the
    // year; the excess is taxed (in 4ДФ the exempt part has income code 169, the excess 127). It is
    // not part of the wage fund (Інструкція зі статистики заробітної плати № 5, п. 3.31), so ЄСВ is
    // not charged (Закон № 2464-VI ст. 7; Перелік № 1170) and it does not enter the average
    // earnings (Порядок № 100, п. 4). The ПСП does not apply, because it is not wages (ПКУ
    // п. 169.1); it is not part of the alimony base (Перелік № 146, unverified). Systematic aid to
    // all or most employees (for health improvement before a vacation) is one of the other
    // incentive and compensation payments of the wage fund (Інструкція № 5 пп. 2.3.3), that is,
    // wages (ПКУ пп. 14.1.48, 164.2.1): the user creates a kind for it with ПДФО, ВЗ and ЄСВ on the
    // whole amount, income code 101 and no annual limit flag, because пп. 170.7.3 does not apply to
    // it (ЗІР 103.15 № 43888). Дт 949 Кт 663 (Інструкція № 291: інші витрати операційної
    // діяльності).
    KindSeed {
        code: kind_codes::MATERIAL_AID,
        // 816 «Інші витрати на оплату праці»: material aid under НП(С)БО 16 п. 23 (unverified).
        class8: LaborAccount::OtherLabor,
        // Outside the wage fund (Інструкція № 5), so it is not Дія Сіті preferential income.
        diia: false,
        // Інструкція № 5 п. 3.31 (one-off aid to individual employees): not part of the fund.
        wage_fund: WageFund::Outside,
        name: "Матеріальна допомога нецільова",
        method: Method::Manual,
        credit: engine::acc::OTHER_EMPLOYEE_PAYMENTS.any(),
        debit: Some(engine::acc::OTHER_OPERATING_EXPENSE_ITEMS.any()),
        esv: false,
        avg100: false,
        avg1266: false,
        min_wage_compare: false,
        indexation_base: false,
        avg100_other: false,
        alimony_base: false,
        psp_income: false,
        income_code: "127",
        annual_exempt: true,
        ..WAGE
    },
    // ст. 44 КЗпП; Перелік № 1170, розд. I п. 1: no ESV (the item is unverified); settled on 663.
    KindSeed {
        code: kind_codes::SEVERANCE,
        // 816 «Інші витрати на оплату праці» (unverified)
        class8: LaborAccount::OtherLabor,
        // Outside the wage fund (Інструкція № 5), so it is not Дія Сіті preferential income.
        diia: false,
        // Інструкція № 5 п. 3.8: not part of the fund.
        wage_fund: WageFund::Outside,
        name: "Вихідна допомога",
        method: Method::Severance,
        credit: engine::acc::OTHER_EMPLOYEE_PAYMENTS.any(),
        // Перелік № 146, п. 12 пп. 1: аліменти не утримуються з вихідної допомоги
        alimony_base: false,
        esv: false,
        avg100: false,
        avg1266: false,
        min_wage_compare: false,
        indexation_base: false,
        avg100_other: false,
        ..WAGE
    },
    // ПКУ пп. 165.1.1: not taxable. Закон № 2464-VI ст. 7: ESV 22 %. Д1 category 42 (43 for a
    // person with a disability), 4ДФ income code 128. Paid at the expense of the PFU (Dt 378 Ct
    // 663).
    KindSeed {
        code: kind_codes::MATERNITY,
        // Дт 378: не витрата підприємства, субрахунок не діє
        class8: LaborAccount::OtherLabor,
        // Outside the wage fund (Інструкція № 5), so it is not Дія Сіті preferential income.
        diia: false,
        // Інструкція № 5 п. 3.2 («допомога по вагітності та пологах»): not part of the fund.
        wage_fund: WageFund::Outside,
        name: "Допомога по вагітності та пологах",
        method: Method::Maternity,
        credit: engine::acc::OTHER_EMPLOYEE_PAYMENTS.any(),
        debit: Some(engine::acc::STATE_FUNDS_RECEIVABLE.any()),
        pdfo: false,
        military_levy: false,
        avg100: false,
        avg1266: false,
        min_wage_compare: false,
        indexation_base: false,
        avg100_other: false,
        alimony_base: false,
        psp_income: false,
        income_code: "128",
        zo: "42",
        zo_disabled: "43",
        esv_row: EsvRow::Maternity,
        ..WAGE
    },
    // п. 1 ч. 1 ст. 7 Закону № 2464-VI: ESV is charged on the fee. No PSP (абз. 2 пп. 169.2.3 ПКУ:
    // it does not apply to income other than wages). 4ДФ income code 102; Д1 category 26
    // (unverified).
    KindSeed {
        code: kind_codes::GPH_FEE,
        // 811: Інструкція № 5 п. 2.1.8, the basic wage fund of non-staff workers (unverified).
        class8: LaborAccount::Salaries,
        // A civil-law contractor is not a specialist of a resident (ПКУ пп. 14.1.283).
        diia: false,
        // Інструкція № 5 п. 2.1.8 (civil-law contracts, ЦПХ: the basic wage fund of non-staff
        // workers), п. 1.5 абз. 2.
        name: "Винагорода за цивільно-правовим договором",
        method: Method::Gph,
        credit: engine::acc::OTHER_EMPLOYEE_PAYMENTS.any(),
        avg100: false,
        avg1266: true,
        min_wage_compare: false,
        indexation_base: false,
        avg100_other: false,
        psp_income: false,
        income_code: "102",
        zo: "26",
        zo_disabled: "26",
        esv_row: EsvRow::CivilContract,
        ..WAGE
    },
    // The fee under a gig contract of a Дія Сіті resident: ПДФО 5 % (пп. 170.14¹.1–170.14¹.2 ПКУ),
    // ESV at the minimum contribution (ч. 14¹ ст. 8 Закону № 2464-VI), no PSP. 4ДФ income code 102
    // (дод. 2 до Порядку № 4 у ред. № 243: a gig contract is a civil-law contract, пп. 164.2.2
    // ПКУ). Д1 category 83, or 82 with a disability (дод. 1 у ред. № 243: «фізичні особи, які
    // виконують роботи (надають послуги) за гіг-контрактами»), рядок 1.2 of section I.
    KindSeed {
        code: kind_codes::GIG_FEE,
        // 811: Інструкція № 5 п. 2.1.8 (unverified)
        class8: LaborAccount::Salaries,
        // Інструкція № 5 п. 2.1.8, п. 1.5 абз. 2: a gig contract is a civil-law contract (ст. 1
        // ч. 1 п. 1 Закону № 1667-IX), not entrepreneurial activity (ст. 17 ч. 7), so it falls
        // under non-staff workers (the norm says so directly).
        name: "Винагорода за гіг-контрактом (Дія Сіті)",
        method: Method::Gph,
        credit: engine::acc::OTHER_EMPLOYEE_PAYMENTS.any(),
        avg100: false,
        avg1266: true,
        min_wage_compare: false,
        indexation_base: false,
        avg100_other: false,
        psp_income: false,
        income_code: "102",
        zo: GIG_ZO,
        zo_disabled: GIG_ZO_DISABLED,
        esv_row: EsvRow::CivilContract,
        ..WAGE
    },
    // The pay for the annual break of a gig specialist the contract sets apart from the fee (ст. 21
    // ч. 4–7 Закону № 1667-IX): not a fee for the works, so ПДФО 18 % (п. 167.1 ПКУ; ЗІР 103.03
    // № 44206), the military levy 5 %, no ЄСВ (ЗІР 201.04.01 № 43717), 4ДФ — the feature 102 of the
    // fee («інших виплат за цивільно-правовим договором»). Not in the earnings of Порядок № 1266
    // (п. 3: the pay with ЄСВ); the wage fund and the class 8 account — as of the fee (unverified).
    KindSeed {
        code: kind_codes::GIG_BREAK,
        class8: LaborAccount::Salaries,
        diia: false,
        name: "Оплата щорічної перерви гіг-спеціаліста",
        method: Method::Gph,
        credit: engine::acc::OTHER_EMPLOYEE_PAYMENTS.any(),
        esv: false,
        avg100: false,
        avg1266: false,
        min_wage_compare: false,
        indexation_base: false,
        avg100_other: false,
        psp_income: false,
        income_code: "102",
        esv_row: EsvRow::CivilContract,
        ..WAGE
    },
    // Закон № 2050-III, ст. 2–4; Порядок № 159, п. 4: accrued by the payroll of the month in which
    // the debt is paid (ст. 4: «у тому ж місяці, у якому здійснюється виплата заборгованості»).
    // Інструкція № 5 пп. 2.2.8 («Суми компенсації працівникам втрати частини заробітної плати у
    // зв'язку з порушенням термінів її виплати») puts it in the additional wages, 1-ПВ ряд. 5052.
    // So it is a wage: ПДФО 18 % and ВЗ (ПКУ пп. 14.1.48: «основна та додаткова заробітна плата»,
    // unverified), ЄСВ (ч. 1 ст. 7 Закону № 2464-VI), 4ДФ 101, and it enters the average of Порядок
    // № 1266 (п. 3: earnings with ЄСВ). It is not part of the averages of Порядок № 100 (п. 4
    // excludes one-off payments, unverified), not indexed, and not compared with the minimum wage
    // of the month it is accrued in, because it is a loss of wages of an earlier month
    // (unverified). The expense account is the employee's (П(С)БО 16 п. 31, an element of wage
    // costs; some use 949, unverified).
    KindSeed {
        code: kind_codes::DELAY_COMPENSATION,
        // 813 «Компенсаційні виплати»: компенсація втрати частини заробітної плати (Закон № 2050-III)
        class8: LaborAccount::Compensations,
        wage_fund: WageFund::Additional,
        wage_fund_row: Some(WageFundRow::LateCompensation),
        name: "Компенсація втрати частини заробітної плати через порушення строків її виплати",
        method: Method::DelayCompensation,
        avg100: false,
        avg100_other: false,
        min_wage_compare: false,
        indexation_base: false,
        ..WAGE
    },
    // The average earnings for a forced absence (ст. 235 КЗпП, by a decision of a court or an
    // authority). ЄСВ is charged for each month of the absence, in equal parts over the calendar
    // months of the period and not less than the minimum insurance contribution (абз. 2 ч. 2 ст. 7
    // Закону № 2464-VI у ред. Закону № 4697-IX, from 26.01.2026); Д1 has rows for the months of the
    // absence with КТН 1 (Порядок № 4, перелік КТН, код 1). ПДФО 18 % and ВЗ are charged in the
    // month of the accrual, 4ДФ 101 (ПКУ пп. 164.2.1, 14.1.48). Дт 949 Кт 661: payments for time
    // not worked (Інструкція № 291, рахунок 94; can be changed). Wage fund: additional wages, time
    // not worked (Інструкція № 5 п. 2.2.12, unverified). Vacation average: yes, in the month it is
    // accrued for (Порядок № 100 п. 3 абз. 4: «вимушеного прогулу»). 2-month average: no (п. 4: «не
    // враховуються виплати за час, протягом якого зберігається середній заробіток … вимушеного
    // прогулу»). Порядок № 1266: yes (п. 3, wages with ЄСВ). Indexation: no (п. 3 Порядку № 1078:
    // payments from the average wage). Comparison with the minimum wage of the month of the
    // accrual: no (ст. 3-1 Закону № 108/95-ВР: pay for the worked norm). Alimony base: yes
    // (unverified, Перелік № 146).
    KindSeed {
        code: kind_codes::FORCED_ABSENCE,
        // 815: оплата невідпрацьованого часу вимушеного прогулу
        class8: LaborAccount::OtherUnworkedTime,
        wage_fund: WageFund::Additional,
        unworked: true,
        name: "Середній заробіток за час вимушеного прогулу",
        method: Method::ForcedAbsence,
        debit: Some(engine::acc::OTHER_OPERATING_EXPENSE_ITEMS.any()),
        avg100_other: false,
        min_wage_compare: false,
        indexation_base: false,
        ..WAGE
    },
    // The difference in earnings for the time of lower-paid work (ст. 114, 170 КЗпП). ЄСВ goes by
    // the months it is accrued for (абз. 2 ч. 2 ст. 7 Закону № 2464-VI: «зазначений порядок»), and
    // the minimum follows the general rule of ч. 5 ст. 8, with the difference counted in. Д1: КТН 1
    // (the accepted method, unverified). Wage fund: basic wages (Інструкція № 5 п. 2.1.4: «Оплата
    // при переведенні працівника на нижчеоплачувану роботу»). Both averages and Порядок № 1266:
    // yes; indexation: no (unverified). Comparison with the minimum wage: yes, because ч. 2 ст. 3-1
    // Закону «Про оплату праці» is an exhaustive list of what is not counted, and the difference is
    // not on it. A difference for a past month reduces that month's top-up to the minimum wage
    // through a recalculation (`calc::pending_compared`, a provisional decision, unverified).
    KindSeed {
        code: kind_codes::LOWER_PAID_DIFFERENCE,
        // 811: Інструкція № 5 п. 2.1.4 (оплата при переведенні)
        class8: LaborAccount::Salaries,
        name: "Різниця в заробітку за час виконання нижчеоплачуваної роботи",
        method: Method::LowerPaidDifference,
        min_wage_compare: true,
        indexation_base: false,
        ..WAGE
    },
];

/// Д1 category of a gig specialist (Порядок № 4, дод. 1 у ред. наказу № 243, код 83) and of a
/// gig specialist with a disability (код 82).
pub const GIG_ZO: &str = "83";

pub const GIG_ZO_DISABLED: &str = "82";

/// The name of the per diem above the norm: funds overspent on a business trip (ПКУ пп. 164.2.11),
/// not an additional benefit (пп. 164.2.17, income code 126).
pub const PER_DIEM_NAME: &str = "Добові понад норму (надміру витрачені кошти)";

/// Per diem above the norm (ПКУ пп. 164.2.11, 170.9.1), already received with the travel advance.
/// It is taxed with the coefficient of п. 164.5 ПКУ, under its second sentence: «У такому самому
/// порядку визначаються об'єкт оподаткування і база оподаткування для коштів, надміру витрачених
/// платником податку на відрядження або під звіт та не повернутих у встановлені законодавством
/// строки» (unverified: the coefficient is not limited to non-cash income here). No ESV; 4ДФ income
/// code 118.
pub const PER_DIEM_SEED: KindSeed = KindSeed {
    code: kind_codes::PER_DIEM_EXCESS,
    // лише для оподаткування: проводки немає
    class8: LaborAccount::OtherLabor,
    diia: false,
    // Інструкція № 5 п. 3.15 («добові (у повному обсязі)»): not part of the fund.
    wage_fund: WageFund::Outside,
    name: PER_DIEM_NAME,
    method: Method::Benefit,
    esv: false,
    avg100: false,
    avg1266: false,
    min_wage_compare: false,
    indexation_base: false,
    avg100_other: false,
    alimony_base: false,
    psp_income: false,
    income_code: "118",
    tax_only: true,
    natural: true,
    ..WAGE
};

/// Builds the catalog data of a standard kind. Every boolean flag of the tax and average attributes
/// is written, `false` included, and the optional attributes only when set: this is the JSON every
/// database was seeded with (keys in this order).
pub fn kind_data(k: &KindSeed) -> Value {
    let f = AccrualKindData::F;
    let mut data = Body::new()
        .set(f.method, k.method)
        .set(f.credit_account, k.credit.account())
        // A kind without its own debit account keeps a blank key, and the employee's expense
        // account is used.
        .set(
            f.debit_account,
            match k.debit {
                Some(debit) => debit.account(),
                None => Account::NONE,
            },
        )
        .set(f.pdfo, k.pdfo)
        .set(f.military_levy, k.military_levy)
        .set(f.esv, k.esv)
        .set(f.avg100, k.avg100)
        .set(f.avg1266, k.avg1266)
        .set(f.min_wage_compare, k.min_wage_compare)
        .set(f.income_code, k.income_code.to_string())
        .set(f.indexation_base, k.indexation_base)
        .set(f.avg100_other, k.avg100_other)
        .set(f.alimony_base, k.alimony_base)
        .set(f.psp_income, k.psp_income)
        .set(f.esv_row, k.esv_row);
    for (field, v) in [
        (f.zo_category, k.zo),
        (f.zo_category_disabled, k.zo_disabled),
        (f.accrual_type, k.accrual_type),
    ] {
        if !v.is_empty() {
            data = data.set(field, v.to_string());
        }
    }
    let data = data
        .opt(f.bonus_period, k.bonus_period)
        .opt(f.tax_only, k.tax_only.then_some(true))
        .opt(f.natural_coefficient, k.natural.then_some(true))
        .opt(f.diia_preferential, k.diia.then_some(true))
        .opt(f.annual_exempt_limit, k.annual_exempt.then_some(true))
        .set(f.wage_fund, k.wage_fund)
        .set(f.class8_account, k.class8)
        .opt(f.wage_fund_row, k.wage_fund_row)
        .opt(f.unworked_time, k.unworked.then_some(true));
    data.into()
}

/// The predefined items that [`seed`] creates (`ModuleBuilder::predefined`). The accrual kinds are
/// found by their codes (the calculation, the reports), and so are the seeded positions (the
/// signatures, the demo databases), so their codes stay fixed.
pub fn predefined() -> Vec<(&'static str, &'static str)> {
    let mut out: Vec<(&'static str, &'static str)> = STANDARD_KINDS
        .iter()
        .chain([&PER_DIEM_SEED])
        .map(|k| (ACCRUAL_KIND, k.code))
        .collect();
    out.extend(SEEDED_POSITIONS.iter().map(|(code, ..)| (POSITION, *code)));
    out
}

/// The kinds added to [`STANDARD_KINDS`] after the first release: databases seeded before get them
/// from the seeder `payroll.accrual_kinds_allowance_evening_gig_break` ([`seed_kinds`]).
pub const ADDED_KINDS: [&str; 3] = [
    kind_codes::ALLOWANCE,
    kind_codes::EVENING,
    kind_codes::GIG_BREAK,
];

/// Creates the standard accrual kinds the database does not have. The seeder
/// `payroll.accrual_kinds_allowance_evening_gig_break` runs it on the databases that were seeded
/// before [`ADDED_KINDS`] existed: the calculation finds a kind by its code.
pub fn seed_kinds(ctx: &mut WriteCtx<'_>) -> Result<()> {
    for k in STANDARD_KINDS.iter().chain([&PER_DIEM_SEED]) {
        engine::seeding::ensure_catalog_item(ctx, ACCRUAL_KIND, k.code, k.name, kind_data(k))?;
    }
    Ok(())
}

/// Seeder: standard accrual kinds and positions.
pub fn seed(ctx: &mut WriteCtx<'_>) -> Result<()> {
    seed_kinds(ctx)?;
    for (code, name, classifier) in SEEDED_POSITIONS {
        let data = Body::new().set(PositionData::F.classifier_code, classifier.to_string());
        engine::seeding::ensure_catalog_item(ctx, POSITION, code, name, data.into())?;
    }
    Ok(())
}
