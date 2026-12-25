//! Catalog `payroll.accrual_kind` «Види нарахувань»: the attributes of an accrual kind for the taxes, the
//! averages and the tax calculation, its calculation method and the typed views [`AccrualKind`],
//! [`Kinds`]; the seeded standard kinds are [`standard`].

pub mod standard;

use std::collections::HashMap;

use chrono::NaiveDate;

use crate::payroll::documents::payroll_accrual::model::AccrualLine;
use crate::payroll::registers::payroll_settlements::SettlementAccount;
use engine::acc;
use engine::notice::Notice;

use crate::payroll::rules::notices::PayrollCardNotice as C;
use engine::catalog::Phase;
use engine::prelude::*;

use crate::payroll::model::income_feature::IncomeFeature;
use engine::typed::{
    Account, CardDraft, CatalogFields, CatalogInvariants, FieldEnum, FieldSet, Ref, TypedRow,
};
use kernel::PayPercent;

use crate::hr::digits;

pub const ACCRUAL_KIND: &str = "payroll.accrual_kind";

engine::catalog_kind!(
    /// «Вид нарахування» (the marker of the catalog: `Ref<AccrualKindItem>`; [`AccrualKind`] is
    /// the read view of an item).
    pub AccrualKindItem = ACCRUAL_KIND
);

/// Codes of the seeded accrual kinds used by the calculation.
pub mod kind_codes {
    pub const SALARY: &str = "salary";
    pub const VACATION: &str = "vacation";
    pub const SICK_EMPLOYER: &str = "sick_employer";
    pub const SICK_PFU: &str = "sick_pfu";
    pub const BONUS: &str = "bonus";
    pub const INDEXATION: &str = "indexation";
    pub const MIN_WAGE_TOPUP: &str = "min_wage_topup";
    pub const RECALC: &str = "recalc";
    pub const VACATION_COMPENSATION: &str = "vacation_compensation";
    pub const PER_DIEM_EXCESS: &str = "per_diem_excess";
    pub const ADVANCE_OFFSET: &str = "advance_offset";
    pub const MATERNITY: &str = "maternity";
    pub const MATERIAL_AID: &str = "material_aid";
    pub const GPH_FEE: &str = "gph_fee";
    pub const OVERTIME: &str = "overtime";
    /// Overtime of the summarized accounting of working time (ст. 61, ч. 3 ст. 106 КЗпП).
    pub const OVERTIME_SUMMARIZED: &str = "overtime_summarized";
    pub const NIGHT: &str = "night";
    pub const EVENING: &str = "evening";
    pub const ALLOWANCE: &str = "allowance";
    pub const WEEKEND: &str = "weekend";
    pub const BONUS_QUARTER: &str = "bonus_quarter";
    pub const BONUS_YEAR: &str = "bonus_year";
    pub const BONUS_HOLIDAY: &str = "bonus_holiday";
    pub const BUSINESS_TRIP_AVG: &str = "business_trip_avg";
    /// Business trip days paid under the terms of the employment contract (the salary of those days
    /// is higher than the average, ч. 5 ст. 121 КЗпП): pay for the work done, worked time.
    pub const BUSINESS_TRIP_CONTRACT: &str = "business_trip_contract";
    pub const AVERAGE_OTHER: &str = "average_other";
    /// The average earnings kept for the military service after a call-up (ч. 3 ст. 119 КЗпП
    /// before Закон № 2352-IX: until 18.07.2022), accrued by months like a business trip.
    pub const MILITARY_AVERAGE: &str = "military_average";
    pub const SEVERANCE: &str = "severance";
    /// Pay of idle time not caused by the employee (ст. 113 КЗпП).
    pub const IDLE: &str = "idle_time";
    /// Fee under a gig contract of a Дія Сіті resident (accrued by the act `payroll.gph_act`).
    pub const GIG_FEE: &str = "gig_fee";
    /// The pay for the annual break of a gig specialist the contract sets apart from the fee
    /// (ст. 21 Закону № 1667-IX; accrued by the act `payroll.gph_act`).
    pub const GIG_BREAK: &str = "gig_break";
    /// Compensation for the loss of part of the wages due to delayed payment (Закон № 2050-III,
    /// Порядок № 159).
    pub const DELAY_COMPENSATION: &str = "delay_compensation";
    /// The average for the forced absence (ст. 235 КЗпП).
    pub const FORCED_ABSENCE: &str = "forced_absence";
    /// The difference in the earnings for a lower-paid work (ст. 114 КЗпП).
    pub const LOWER_PAID_DIFFERENCE: &str = "lower_paid_difference";
}

/// The period a bonus is accrued for (`bonusPeriod`): how it is spread in the
/// averages.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BonusPeriod {
    #[value(code = "MONTH", label = "Місячна")]
    Month,
    #[value(code = "QUARTER", label = "Квартальна")]
    Quarter,
    #[value(code = "HALF_YEAR", label = "Піврічна")]
    HalfYear,
    #[value(code = "YEAR", label = "Річна")]
    Year,
    #[value(code = "ONE_OFF", label = "Одноразова")]
    OneOff,
}

impl BonusPeriod {
    /// The months that a bonus of the period covers if its own period is not entered: a one-off
    /// bonus covers its month.
    pub fn months(self) -> i32 {
        match self {
            BonusPeriod::Month | BonusPeriod::OneOff => 1,
            // not-a-norm: technical: 3 months in a quarter
            BonusPeriod::Quarter => 3,
            BonusPeriod::HalfYear => 6,
            BonusPeriod::Year => 12,
        }
    }
}

/// Periods a bonus is accrued for ([`BonusPeriod`]).
pub const BONUS_PERIODS: &[(&str, &str)] = BonusPeriod::OPTIONS;

/// The row of section I of J0500111 that an income subject to ESV goes to (наказ № 4 у ред. № 243).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EsvRow {
    #[value(code = "1.1", label = "1.1 Заробітна плата")]
    Wages,
    #[value(code = "1.2", label = "1.2 Винагорода за ЦПД")]
    CivilContract,
    #[value(code = "1.3", label = "1.3 Перші 5 днів тимчасової непрацездатності")]
    SickEmployer,
    #[value(
        code = "1.4",
        label = "1.4 Допомога по тимчасовій непрацездатності за рахунок ПФУ"
    )]
    SickPfu,
    #[value(code = "1.5", label = "1.5 Допомога по вагітності та пологах")]
    Maternity,
}

/// Rows of section I of J0500111 ([`EsvRow`]).
pub const ESV_ROWS: &[(&str, &str)] = EsvRow::OPTIONS;

/// The percent of sick pay by the insurance tenure (Закон № 1105-XIV, ст. 17): a
/// part of the average earnings, never above it.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SickPercent {
    #[value(
        code = "100",
        label = "100 % (стаж понад 8 років та пільгові категорії)"
    )]
    Full,
    #[value(code = "70", label = "70 % (стаж від 5 до 8 років)")]
    Seventy,
    #[value(code = "60", label = "60 % (стаж від 3 до 5 років)")]
    Sixty,
    #[value(code = "50", label = "50 % (стаж до 3 років)")]
    Fifty,
}

impl SickPercent {
    /// The pay percentage on `date`: the row of this choice in the scale of the insurance tenure in
    /// force (ч. 1 ст. 17 Закону № 1105-XIV, before 2023 ч. 1 ст. 24; the norm
    /// `payroll.sick_pay_scale`). The choice names the band; the law sets the percentage.
    pub fn pay_percent(
        self,
        ctx: &dyn engine::BoundedReads,
        date: NaiveDate,
    ) -> Result<PayPercent> {
        let scale = crate::payroll::model::norms::SICK_PAY_SCALE;
        let code = self.code();
        // Before 01.01.2015 the scale was 60 / 80 / 100 % with another average: not computed.
        let (_, bands) = crate::payroll::model::norms::sick_pay_bands_on(ctx, date)?;
        let Some(band) = bands.into_iter().find(|b| b.code == code) else {
            return Err(Error::business(format!(
                "Норма «{}» на {} не має рядка для вибору «{code}»",
                scale.code(),
                kernel::format_date_ua(date)
            )));
        };
        Ok(band.percent)
    }
}

/// The sick pay percentage for a choice stored as its number (the employee card, an absence of a
/// sick leave). For a choice of [`SickPercent`], it is the percentage of its band in the scale in
/// force on `date` ([`SickPercent::pay_percent`]); any other number is taken as entered.
pub fn sick_pay_percent_of(
    ctx: &dyn engine::BoundedReads,
    chosen: kernel::Exact,
    date: NaiveDate,
) -> Result<kernel::Exact> {
    match SickPercent::parse(&chosen.decimal().normalize().to_string()) {
        Some(band) => Ok(kernel::Exact::new(band.pay_percent(ctx, date)?.value())),
        None => Ok(chosen),
    }
}

/// Percent options of sick pay by insurance tenure ([`SickPercent`]).
pub const SICK_PERCENTS: &[(&str, &str)] = SickPercent::OPTIONS;

/// The component of the wage fund (фонд оплати праці) that an accrual kind belongs to, under
/// Інструкція зі статистики заробітної плати, наказ Держкомстату від 13.01.2004 № 5 (z0114-04, ред.
/// від 24.02.2023): п. 1.3 (the fund consists of the basic and the additional wages and the other
/// incentive and compensation payments), розд. 2 (п. 2.1–2.3), розд. 3 (payments outside the fund).
/// A statistical attribute only: п. 1.1 says «Інструкція не застосовується для визначення складових
/// фонду оплати праці як бази … для нарахування внесків» (ESV follows Закон № 2464-VI). Read by the
/// forms of Держстат № 1-ПВ (ряд. 1020, 1030, 1070, 5010–5090, 7010–7040) and № 3-борг (ряд. 2010;
/// for the first five days of sick pay at the employer's expense, ряд. 2040).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum WageFund {
    /// Фонд основної заробітної плати (п. 2.1): salary, the civil-law and gig fees (п. 2.1.8).
    #[value(
        code = "BASIC",
        label = "Фонд основної заробітної плати (п. 2.1 Інструкції № 5)"
    )]
    Basic,
    /// Фонд додаткової заробітної плати (п. 2.2): extra pay, systematic bonuses, vacation pay.
    #[value(
        code = "ADDITIONAL",
        label = "Фонд додаткової заробітної плати (п. 2.2 Інструкції № 5)"
    )]
    Additional,
    /// Інші заохочувальні та компенсаційні виплати (п. 2.3): annual and one-off bonuses,
    /// systematic material aid, social benefits.
    #[value(
        code = "INCENTIVE",
        label = "Інші заохочувальні та компенсаційні виплати (п. 2.3 Інструкції № 5)"
    )]
    Incentive,
    /// Not in the wage fund (розд. 3): sick pay, maternity, one-off material aid, severance pay,
    /// per diem.
    #[value(
        code = "OUTSIDE",
        label = "Не належить до фонду оплати праці (розд. 3 Інструкції № 5)"
    )]
    Outside,
}

/// Values of `wageFund`.
pub const WAGE_FUNDS: &[(&str, &str)] = WageFund::OPTIONS;

/// The row of section III of № 1-ПВ (квартальна) «у тому числі» that an accrual kind also goes to,
/// besides its component (Роз'яснення до 1-ПВ (кв.) розд. IV п. 3–9; Інструкція № 5 п. 2.2.1,
/// 2.2.2, 2.2.7, 2.2.8, 2.3.3, 2.3.4). These are external codes of the form, kept as they are.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WageFundRow {
    #[value(
        code = "5040",
        label = "5040 — надбавки та доплати до тарифних ставок і окладів (п. 2.2.1)"
    )]
    Supplements,
    #[value(
        code = "5050",
        label = "5050 — премії та винагороди систематичного характеру (п. 2.2.2)"
    )]
    SystematicBonuses,
    #[value(code = "5051", label = "5051 — індексація заробітної плати (п. 2.2.7)")]
    Indexation,
    #[value(
        code = "5052",
        label = "5052 — компенсація втрати частини заробітку через порушення строків виплати (п. 2.2.8)"
    )]
    LateCompensation,
    #[value(
        code = "5070",
        label = "5070 — матеріальна допомога систематичного характеру (п. 2.3.3)"
    )]
    SystematicAid,
    #[value(
        code = "5080",
        label = "5080 — соціальні пільги індивідуального характеру (п. 2.3.4)"
    )]
    SocialBenefits,
}

/// Rows of section III of № 1-ПВ (квартальна) «у тому числі» ([`WageFundRow`]).
pub const WAGE_FUND_ROWS: &[(&str, &str)] = WageFundRow::OPTIONS;

impl WageFund {
    /// The payment is in the wage fund (п. 1.3 Інструкції № 5).
    pub fn in_fund(self) -> bool {
        self != WageFund::Outside
    }

    /// The `«у тому числі»` rows a component may have ([`WageFundRow`]).
    pub fn allows_row(self, row: WageFundRow) -> bool {
        match self {
            WageFund::Additional => matches!(
                row,
                WageFundRow::Supplements
                    | WageFundRow::SystematicBonuses
                    | WageFundRow::Indexation
                    | WageFundRow::LateCompensation
            ),
            WageFund::Incentive => {
                matches!(
                    row,
                    WageFundRow::SystematicAid | WageFundRow::SocialBenefits
                )
            }
            WageFund::Basic | WageFund::Outside => false,
        }
    }
}

/// The sub-account of 81 «Витрати на оплату праці» on which the expense of an accrual kind is
/// written under the «класи 8 і 9» scheme (a required attribute of the kind, with no default in the
/// type; the form proposes one by the method, [`LaborAccount::default_for`]). Інструкція № 291,
/// рахунок 81 «Витрати на оплату праці», has sub-accounts by the nature of the payment (names
/// verbatim, `engine/crates/engine/data/chart-291.yaml`); НП(С)БО 16 п. 23. The posting names it on
/// the entry ([`engine::costs::Class8Element`], `GlEntry::element`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LaborAccount {
    #[value(code = "811", label = "811 «Виплати за окладами й тарифами»")]
    Salaries,
    #[value(code = "812", label = "812 «Премії та заохочення»")]
    Bonuses,
    #[value(code = "813", label = "813 «Компенсаційні виплати»")]
    Compensations,
    #[value(code = "814", label = "814 «Оплата відпусток»")]
    Vacations,
    #[value(code = "815", label = "815 «Оплата іншого невідпрацьованого часу»")]
    OtherUnworkedTime,
    #[value(code = "816", label = "816 «Інші витрати на оплату праці»")]
    OtherLabor,
}

impl LaborAccount {
    /// The class 8 sub-account of the core the posting names.
    pub fn element(self) -> engine::costs::Class8Element {
        use engine::costs::Class8Element as E;
        match self {
            LaborAccount::Salaries => E::Salaries,
            LaborAccount::Bonuses => E::Bonuses,
            LaborAccount::Compensations => E::Compensations,
            LaborAccount::Vacations => E::Vacations,
            LaborAccount::OtherUnworkedTime => E::OtherUnworkedTime,
            LaborAccount::OtherLabor => E::OtherLabor,
        }
    }

    /// The sub-account that the form proposes for a kind of the method (the accountant may choose
    /// another): 811 for pay for work by salaries, tariffs and their supplements; 814 for vacation
    /// pay and the compensation of an unused vacation; 815 for pay for time not worked (the first
    /// days of a sickness at the employer's expense, idle time, the average kept by law); 813 for
    /// the compensation of the loss of wages for the delay; 816 for payments outside the wage fund
    /// (severance, maternity, the per diem above the norm). A kind entered by hand goes by its
    /// component of the wage fund: 812 for systematic bonuses (ряд. 5050) and incentive payments,
    /// 816 for payments outside the fund, otherwise 811 (unverified: субрахунок виплат поза фондом
    /// оплати праці).
    pub fn default_for(method: Method, fund: Option<WageFund>, row: Option<WageFundRow>) -> Self {
        match method {
            Method::Salary
            | Method::Topup
            | Method::Retro
            | Method::AdvanceOffset
            | Method::Indexation
            | Method::Overtime
            | Method::Night
            | Method::Evening
            | Method::Weekend
            | Method::Allowance
            | Method::Gph
            | Method::LowerPaidDifference => LaborAccount::Salaries,
            Method::Vacation | Method::Compensation => LaborAccount::Vacations,
            Method::SickEmployer
            | Method::SickPfu
            | Method::Idle
            | Method::AverageOther
            | Method::ForcedAbsence => LaborAccount::OtherUnworkedTime,
            Method::DelayCompensation => LaborAccount::Compensations,
            Method::Maternity | Method::Severance | Method::Benefit => LaborAccount::OtherLabor,
            Method::Manual => match (fund, row) {
                (_, Some(WageFundRow::SystematicBonuses)) | (Some(WageFund::Incentive), _) => {
                    LaborAccount::Bonuses
                }
                (Some(WageFund::Outside), _) => LaborAccount::OtherLabor,
                (Some(WageFund::Basic | WageFund::Additional) | None, _) => LaborAccount::Salaries,
            },
        }
    }
}

/// Values of `class8Account` ([`LaborAccount`]).
pub const LABOR_ACCOUNTS: &[(&str, &str)] = LaborAccount::OPTIONS;

/// Calculation method of an accrual kind.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Method {
    /// Salary by worked days.
    #[value(code = "SALARY", label = "Оклад за відпрацьованими днями")]
    Salary,
    /// Annual vacation by the Order 100 average.
    #[value(
        code = "VACATION",
        label = "Оплата відпустки (середній заробіток, Порядок № 100)"
    )]
    Vacation,
    /// Sick leave paid by the employer (first days), Order 1266 average.
    #[value(
        code = "SICK_EMPLOYER",
        label = "Оплата перших п'яти днів тимчасової непрацездатності (Порядок № 1266)"
    )]
    SickEmployer,
    /// Sick leave financed by the Pension Fund (from the 6th day), Order 1266 average.
    #[value(
        code = "SICK_PFU",
        label = "Допомога по тимчасовій непрацездатності за рахунок ПФУ (Порядок № 1266)"
    )]
    SickPfu,
    /// Compensation of unused vacation on dismissal, Order 100 average.
    #[value(
        code = "COMPENSATION",
        label = "Компенсація невикористаної відпустки (Порядок № 100)"
    )]
    Compensation,
    /// Minimum wage top-up.
    #[value(code = "TOPUP", label = "Доплата до мінімальної заробітної плати")]
    Topup,
    /// Retroactive recalculation of past periods.
    #[value(code = "RETRO", label = "Перерахунок минулих періодів")]
    Retro,
    /// Additional benefit from posted advance reports (per diem above the tax-free norm).
    #[value(
        code = "BENEFIT",
        label = "Добові понад норму з авансових звітів (надміру витрачені кошти на відрядження, пп. 164.2.11 ПКУ)"
    )]
    Benefit,
    /// Month-end offset of the salary accrued for the first half of the month (negative row of
    /// the monthly payroll: the month's salary is accrued in full there).
    #[value(
        code = "ADVANCE_OFFSET",
        label = "Зарахування нарахування за першу половину місяця"
    )]
    AdvanceOffset,
    /// Automatic indexation (Порядок № 1078).
    #[value(code = "INDEXATION", label = "Індексація (Порядок № 1078)")]
    Indexation,
    /// Maternity benefit (ст. 17 Закону «Про відпустки», Порядок № 1266), at the PFU expense.
    #[value(
        code = "MATERNITY",
        label = "Допомога по вагітності та пологах (Порядок № 1266)"
    )]
    Maternity,
    /// Civil-law contract fee (accrued by the act `payroll.gph_act`).
    #[value(code = "GPH", label = "Винагорода за цивільно-правовим договором")]
    Gph,
    /// Overtime work, double hourly rate (ст. 106 КЗпП).
    #[value(code = "OVERTIME", label = "Надурочна робота (ст. 106 КЗпП)")]
    Overtime,
    /// Night work extra pay (ст. 108 КЗпП).
    #[value(code = "NIGHT", label = "Робота в нічний час (ст. 108 КЗпП)")]
    Night,
    /// Evening hours of the timesheet by the percent of the accounting policy (ст. 97 КЗпП: the law
    /// sets no extra pay for them).
    #[value(
        code = "EVENING",
        label = "Робота у вечірній час (за обліковою політикою)"
    )]
    Evening,
    /// Work on a day off (ст. 72 КЗпП).
    #[value(code = "WEEKEND", label = "Робота у вихідний день (ст. 72 КЗпП)")]
    Weekend,
    /// Pay by the 2-month average (Порядок № 100, п. 2): business trips and other cases.
    #[value(
        code = "AVERAGE_OTHER",
        label = "Оплата за середнім за 2 місяці (Порядок № 100: відрядження тощо)"
    )]
    AverageOther,
    /// Severance pay (ст. 44 КЗпП) by the 2-month average monthly earnings.
    #[value(code = "SEVERANCE", label = "Вихідна допомога (ст. 44 КЗпП)")]
    Severance,
    /// Idle time not caused by the employee (code «П» of the timesheet): not less than 2/3 of
    /// the salary (ст. 113 КЗпП).
    #[value(code = "IDLE", label = "Оплата часу простою за табелем (ст. 113 КЗпП)")]
    Idle,
    /// A regular allowance or extra pay of an order (ст. 97 КЗпП), accrued for every month of its
    /// span ([`crate::payroll::calc::allowances`]).
    #[value(
        code = "ALLOWANCE",
        label = "Постійна доплата чи надбавка за наказом (ст. 97 КЗпП)"
    )]
    Allowance,
    /// Entered by the user (bonus, other).
    #[value(code = "MANUAL", label = "Вводиться вручну")]
    Manual,
    /// Compensation for the loss of part of the wages due to delayed payment (Закон № 2050-III,
    /// Порядок № 159): accrued in the month the debt is paid
    /// ([`crate::payroll::calc::delay_compensation`]).
    #[value(
        code = "DELAY_COMPENSATION",
        label = "Компенсація втрати частини заробітної плати через порушення строків її виплати (Закон № 2050-III)"
    )]
    DelayCompensation,
    /// The average earnings awarded by a court for forced absence (ст. 235 КЗпП), entered by the
    /// accountant for its period: split into equal parts by the calendar months of the period, each
    /// with the ESV of its month and not less than the minimum contribution (абз. 2 ч. 2 ст. 7
    /// Закону № 2464-VI у ред. Закону № 4697-IX — з 26.01.2026).
    #[value(
        code = "FORCED_ABSENCE",
        label = "Середній заробіток за час вимушеного прогулу (за періодом, частками за місяцями)"
    )]
    ForcedAbsence,
    /// The earnings difference for the time of lower-paid work (ст. 114, 170 КЗпП), entered for its
    /// period: split by the calendar months of the period, each with the ESV of its month (абз. 2
    /// ч. 2 ст. 7 Закону № 2464-VI).
    #[value(
        code = "LOWER_PAID_DIFFERENCE",
        label = "Різниця в заробітку за час виконання нижчеоплачуваної роботи (за періодом, частками за місяцями)"
    )]
    LowerPaidDifference,
}

impl Method {
    /// An accrual for a period of several months entered as one row and split into the
    /// equal parts of the calendar months of the period ([`crate::payroll::calc::by_months`]).
    pub fn split_by_months(self) -> bool {
        matches!(self, Method::ForcedAbsence | Method::LowerPaidDifference)
    }

    /// ESV on the accrual is charged by the months it is accrued for (абз. 1, 2 ч. 2 ст. 7 Закону
    /// № 2464-VI): the civil-law fee for work longer than a month, the average of a forced absence
    /// and the difference for lower-paid work go into Д1 rows of those months with КТН 1.
    pub fn esv_by_months(self) -> bool {
        matches!(
            self,
            Method::Gph | Method::ForcedAbsence | Method::LowerPaidDifference
        )
    }

    /// Pay for a period in which the earnings are kept by law: vacation pay, sick pay, the
    /// maternity benefit, pay by the average earnings (ПКУ пп. 169.4.1 абз. 3: «заробітна плата за
    /// період її збереження згідно із законодавством, у тому числі за час відпустки або перебування
    /// … на лікарняному»). For the income limit of the social tax benefit, such pay belongs to the
    /// months it is accrued for (its month of action); every other wage belongs to the month it is
    /// accrued in (абз. 1: «нарахованого … протягом звітного податкового місяця»).
    pub fn kept_earnings(self) -> bool {
        matches!(
            self,
            Method::Vacation
                | Method::SickEmployer
                | Method::SickPfu
                | Method::Maternity
                | Method::AverageOther
                | Method::ForcedAbsence
        )
    }
}

pub const METHODS: &[(&str, &str)] = Method::OPTIONS;

impl Method {
    /// Methods whose rows are produced by `payroll.calculate` (manual rows are kept).
    pub fn is_generated(self) -> bool {
        !matches!(self, Method::Manual)
    }

    /// Methods paid by an average daily earnings.
    pub fn is_average(self) -> bool {
        matches!(
            self,
            Method::Vacation
                | Method::SickEmployer
                | Method::SickPfu
                | Method::Compensation
                | Method::Maternity
                | Method::AverageOther
        )
    }

    /// Hours-based extra pay of the month (overtime, night, evening, day off).
    pub fn is_extra_work(self) -> bool {
        matches!(
            self,
            Method::Overtime | Method::Night | Method::Evening | Method::Weekend
        )
    }
}

/// How the individual receives the income of a kind; this decides 4ДФ графа 3 «Сума виплаченого
/// доходу».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Receipt {
    /// Paid through 661 / 663 by «Виплата зарплати» (or a bank payment): графа 3 follows the
    /// payments ([`crate::payroll::regforms::paid`]).
    Payroll,
    /// The person already holds the money when the income arises: money given on account and spent
    /// above the norm or not returned (ознака 118, пп. 164.2.11, п. 170.9). For such income, графа
    /// 3 = графа 3а in the month of the accrual, with the coefficient of п. 164.5 (the accepted
    /// method; ЗІР 103.25 № 44672 by analogy).
    OnApproval,
    /// Income in kind (an additional benefit given not in money): графа 3 = графа 3а with the
    /// coefficient of п. 164.5 in the month of the accrual (ЗІР 103.25 № 44672).
    InKind,
}

/// An accrual kind with its flags.
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the attributes of an accrual kind (which taxes, bases and averages it enters): independent yes/no fields of the stored card, read by name — not a state"
)]
pub struct AccrualKind {
    pub id: Id,
    pub code: String,
    pub name: String,
    pub method: Method,
    /// Overrides the debit account (e.g. 378 for the PFU part of sick leave); `None` means the
    /// employee's expense account.
    pub debit_account: Option<String>,
    /// Settlement account (661 or 663).
    pub credit_account: String,
    pub pdfo: bool,
    pub military_levy: bool,
    pub esv: bool,
    /// Included in the Order 100 average (vacations).
    pub avg100: bool,
    /// Included in the Order 1266 average (sick leave).
    pub avg1266: bool,
    /// Compared with the minimum wage.
    pub min_wage_compare: bool,
    /// Income for taxation only: already received by the employee, not payable through 661/663
    /// and without an accrual entry.
    pub tax_only: bool,
    /// The PDFO and military levy base is grossed up by the natural coefficient
    /// `100 / (100 − PDFO rate)` (ПКУ п. 164.5).
    pub natural: bool,
    /// The income feature of the tax report (ознака доходу, додаток 4ДФ; a value, not
    /// text).
    pub income_feature: IncomeFeature,
    /// Category of the insured person (код категорії ЗО, додаток Д1) for income of this kind; if
    /// `None`, it follows the employee (1, or 2 for a person with a disability).
    pub zo_category: Option<String>,
    /// Category for a person with a disability (e.g. 36 for sick pay).
    pub zo_category_disabled: Option<String>,
    /// Code of the accrual type (КТН, додаток Д1), e.g. 10 for vacation pay.
    pub accrual_type: Option<String>,
    /// Included in the income that is indexed (Порядок № 1078).
    pub indexation_base: bool,
    /// Included in the 2-month average of other cases (Порядок № 100, п. 2).
    pub avg100_other: bool,
    /// The period a bonus is accrued for; `None` if the kind is not a bonus.
    pub bonus_period: Option<BonusPeriod>,
    /// Included in the alimony base (Перелік № 146).
    pub alimony_base: bool,
    /// The social tax benefit applies to this income (wages, sick pay; ПКУ п. 169.1).
    pub psp_income: bool,
    /// Row of section I of J0500111 (`1.1`…`1.5`).
    pub esv_row: String,
    /// Exempt from PDFO and the military levy within the annual limit (нецільова матеріальна
    /// допомога, ПКУ пп. 170.7.3: a total for the tax year of no more than the income limit of
    /// пп. 169.4.1, `payroll.psp_income_limit`). The exempt part goes to 4ДФ under code 169.
    pub annual_exempt: bool,
    /// Income of a Дія Сіті resident's specialist that is taxed at the preferential rates (ПДФО 5
    /// %, the minimum ESV): wages from the wage fund (Інструкція № 5) and the gig fee (ПКУ
    /// пп. 170.14¹.1–170.14¹.2; ч. 14¹ ст. 8 Закону № 2464-VI). Sick pay, material aid and other
    /// payments outside the wage fund do not qualify (the accepted option (а)).
    pub diia_preferential: bool,
    /// Грошове забезпечення, грошові винагороди та інші виплати, нараховані військовослужбовцям,
    /// поліцейським та особам рядового і начальницького складу: for these, the maximum ESV base of
    /// the person's month follows the norm `payroll.esv_max_base_mult_military` when it is in force
    /// (the laws on the State Budget for 2025, from 01.08.2025, and for 2026 set 15 minimum wages
    /// instead of 20).
    pub military_pay: bool,
    /// Wage fund component (Інструкція № 5): [`WageFund`].
    pub wage_fund: WageFund,
    /// The sub-account of 81 for the expense: [`LaborAccount`].
    pub class8_account: LaborAccount,
    /// Row «у тому числі» of section III of № 1-ПВ (квартальна): [`WAGE_FUND_ROWS`].
    pub wage_fund_row: Option<String>,
    /// Pay for time not worked (ряд. 5090 of № 1-ПВ (квартальна); Інструкція № 5 п. 2.2.12,
    /// 2.3.1): vacation pay, compensation of an unused vacation, idle time, average pay.
    pub unworked_time: bool,
    /// Marked for deletion (kept so that old documents stay readable).
    pub deleted: bool,
}

impl AccrualKind {
    /// The reference to the kind, for the functions that take it by its catalog.
    pub fn reference(&self) -> Ref<AccrualKindItem> {
        Ref::new(self.id)
    }

    /// How income of this kind is received ([`Receipt`]). A «для оподаткування» kind is already
    /// received: the per diem above the norm when the expense report is approved, any other such
    /// kind as income in kind.
    pub fn receipt(&self) -> Receipt {
        match (self.tax_only, self.code.as_str()) {
            (false, _) => Receipt::Payroll,
            (true, kind_codes::PER_DIEM_EXCESS) => Receipt::OnApproval,
            (true, _) => Receipt::InKind,
        }
    }

    /// Category of the insured person for this income of an employee (додаток Д1, графа 08).
    pub fn zo_category_for(&self, disabled: bool) -> String {
        let own = if disabled {
            self.zo_category_disabled.as_ref()
        } else {
            self.zo_category.as_ref()
        };
        own.cloned()
            .unwrap_or_else(|| if disabled { "2" } else { "1" }.to_string())
    }

    pub fn from_item(item: &CatalogItem) -> Result<Self> {
        // As a draft: the error of an unknown method names the card and the stored code.
        let d = item.data_draft::<AccrualKindData>().strict()?;
        let Some(method) = d.method else {
            // The code as stored, in the text of the error.
            let method_code = item.data.text_at(AccrualKindData::F.method)?;
            return Err(Error::business(format!(
                "Вид нарахування «{}» має невідомий спосіб розрахунку «{method_code}»",
                item.name
            )));
        };
        // A required field with a default (`BASIC`): the save fills it on a new card and rejects a
        // card without it. So a card without the component is a defect and is not derived from the
        // method; no stored kind predates the field.
        let Some(wage_fund) = d.wage_fund else {
            return Err(Error::internal(format!(
                "вид нарахування «{}» без складової фонду оплати праці",
                item.name
            )));
        };
        // Required without a default in the type: the save fills the default of the method
        // ([`AccrualKindCatalog::fill`]), so a card without it is a defect.
        let Some(class8_account) = d.class8_account else {
            return Err(Error::internal(format!(
                "вид нарахування «{}» без субрахунку витрат на оплату праці",
                item.name
            )));
        };
        // The card is validated on save ([`IncomeFeature::parse`]), so a code that the parser would
        // reject is a defect and is not treated as wages. A blank code means wages.
        let income_feature = match d.income_code.as_deref() {
            None => IncomeFeature::WAGES,
            Some(code) => IncomeFeature::parse(code).ok_or_else(|| {
                Error::internal(format!(
                    "вид нарахування «{}»: ознака доходу «{code}» не з довідника",
                    item.name
                ))
            })?,
        };
        let flag = |v: Option<bool>| v.is_some_and(|b| b);
        let esv = flag(d.esv);
        let bonus_period = d.bonus_period;
        Ok(AccrualKind {
            id: item.id,
            code: item.code.clone(),
            name: item.name.clone(),
            method,
            debit_account: d.debit_account.map(|a| a.as_ref().to_string()),
            credit_account: d
                .credit_account
                .map_or_else(|| acc::WAGES.code().to_string(), |a| a.as_ref().to_string()),
            pdfo: flag(d.pdfo),
            military_levy: flag(d.military_levy),
            esv,
            avg100: flag(d.avg100),
            avg1266: flag(d.avg1266),
            min_wage_compare: flag(d.min_wage_compare),
            tax_only: flag(d.tax_only),
            natural: flag(d.natural_coefficient),
            income_feature,
            zo_category: d.zo_category,
            zo_category_disabled: d.zo_category_disabled,
            accrual_type: d.accrual_type,
            indexation_base: flag(d.indexation_base),
            avg100_other: flag(d.avg100_other),
            alimony_base: flag(d.alimony_base),
            // A card without the flag takes the field's default: the PSP applies, as for wages.
            psp_income: d.psp_income.is_none_or(|b| b),
            // saturate: the default choice of the field when it is not set (the default of its declaration)
            esv_row: d.esv_row.unwrap_or(EsvRow::Wages).code().to_string(),
            annual_exempt: flag(d.annual_exempt_limit),
            diia_preferential: flag(d.diia_preferential),
            military_pay: flag(d.military_pay),
            wage_fund,
            class8_account,
            wage_fund_row: d.wage_fund_row.map(|r| r.code().to_string()),
            unworked_time: flag(d.unworked_time),
            bonus_period,
            deleted: item.deletion_mark,
        })
    }
}

engine::typed_catalog!(AccrualKindItem => AccrualKindData);

/// The card of an accrual kind (`accrual_kind.data`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the stored card of an accrual kind: independent yes/no attributes of the taxes, bases and averages, each a checkbox of the form"
)]
pub struct AccrualKindData {
    #[field(key,
        label = "Спосіб розрахунку",
        default_value(json!(Method::Manual.code())),
        summary
    )]
    pub method: Method,
    #[field(
        label = "Рахунок розрахунків",
        default_value(json!(acc::WAGES.code())),
        hint = "661 — заробітна плата, 663 — інші виплати",
        choice(
            ChoiceParam::value("$leaf", json!(true))
                .message("Рахунок {value} має субрахунки — оберіть субрахунок")
        )
    )]
    pub credit_account: Account,
    /// Required, with no default in the type; the form proposes the one for the method.
    #[field(
        label = "Субрахунок витрат на оплату праці",
        hint = "Рахунок 81 за природою виплати (Інструкція № 291): 811 — оклади, тарифи, доплати; 812 — премії; 813 — компенсаційні виплати; 814 — оплата відпусток; 815 — інший невідпрацьований час (перші 5 днів непрацездатності, простій); 816 — інші. Для схеми «класи 8 і 9»; порожньо — за способом розрахунку"
    )]
    pub class8_account: LaborAccount,
    #[field(
        label = "Рахунок дебету",
        hint = "Порожньо — рахунок витрат працівника; 378 — за рахунок ПФУ",
        choice(
            ChoiceParam::value("$leaf", json!(true))
                .message("Рахунок {value} має субрахунки — оберіть субрахунок")
        )
    )]
    pub debit_account: Option<Account>,
    #[field(label = "Оподатковується ПДФО", default_value(json!(true)))]
    pub pdfo: bool,
    #[field(label = "Оподатковується військовим збором", default_value(json!(true)))]
    pub military_levy: bool,
    #[field(label = "Нараховується ЄСВ", default_value(json!(true)))]
    pub esv: bool,
    #[field(
        label = "Враховується в середньому для відпусток",
        default_value(json!(true))
    )]
    pub avg100: bool,
    #[field(
        label = "Враховується в середньому для допомоги по тимчасовій непрацездатності",
        default_value(json!(true))
    )]
    pub avg1266: bool,
    #[field(label = "Порівнюється з мінімальною зарплатою", default_value(json!(false)))]
    pub min_wage_compare: bool,
    #[field(
        label = "Лише для оподаткування (дохід уже отримано)",
        default_value(json!(false))
    )]
    pub tax_only: bool,
    #[field(label = "Натуральний коефіцієнт (ПКУ п. 164.5)", default_value(json!(false)))]
    pub natural_coefficient: bool,
    #[field(
        label = "Ознака доходу",
        default_value(json!(DEFAULT_INCOME_CODE)),
        semantic(FieldSemantic::Code),
        summary
    )]
    pub income_code: Option<String>,
    #[field(
        label = "Категорія застрахованої особи (Д1)",
        semantic(FieldSemantic::Code),
        hint = "Порожньо — за працівником: 1, особа з інвалідністю — 2; лікарняні — 29"
    )]
    pub zo_category: Option<String>,
    #[field(
        label = "Категорія ЗО для особи з інвалідністю (Д1)",
        hint = "Порожньо — 2; лікарняні — 36",
        semantic(FieldSemantic::Code)
    )]
    pub zo_category_disabled: Option<String>,
    #[field(
        label = "Код типу нарахувань (КТН, Д1)",
        semantic(FieldSemantic::Code),
        hint = "Наприклад, 10 — відпускні за місяцями, на які припадає відпустка"
    )]
    pub accrual_type: Option<String>,
    #[field(
        label = "Входить у дохід, що індексується",
        default_value(json!(false)),
        hint = "Порядок № 1078: оклад, доплати, регулярні премії"
    )]
    pub indexation_base: bool,
    #[field(
        label = "Враховується в середньому за 2 місяці (відрядження, вихідна допомога)",
        default_value(json!(false))
    )]
    pub avg100_other: bool,
    #[field(
        label = "Премія за період",
        hint = "Для премій: за скільки місяців нараховується — у середньому заробітку премія входить частками з місяця нарахування (п. 3 Порядку № 100)"
    )]
    pub bonus_period: Option<BonusPeriod>,
    #[field(label = "Входить у базу аліментів (Перелік № 146)", default_value(json!(false)))]
    pub alimony_base: bool,
    #[field(
        label = "До доходу застосовується ПСП",
        default_value(json!(true)),
        hint = "Заробітна плата й лікарняні — так; ЦПХ — ні"
    )]
    pub psp_income: bool,
    #[field(
        label = "Рядок розділу I податкового розрахунку",
        default_value(json!(EsvRow::Wages.code()))
    )]
    pub esv_row: Option<EsvRow>,
    #[field(
        label = "Не оподатковується в межах граничного розміру доходу за рік (нецільова благодійна допомога, у тому числі матеріальна)",
        default_value(json!(false)),
        hint = "ПКУ пп. 170.7.3: сукупно за рік не більше граничного доходу для ПСП (2026 — 4 660,00); у 4ДФ — ознака 169, перевищення — ознака виду"
    )]
    pub annual_exempt_limit: bool,
    #[field(
        label = "Дія Сіті: пільгове оподаткування (ПДФО 5 %, мінімальний ЄСВ)",
        default_value(json!(false)),
        hint = "Резидент Дія Сіті: заробітна плата фонду оплати праці (Інструкція № 5) і винагорода за гіг-контрактом — ПДФО 5 % (пп. 170.14¹.2 ПКУ), ЄСВ — мінімальний внесок (ч. 14¹ ст. 8 Закону № 2464-VI); лікарняні, матеріальна допомога — ні"
    )]
    pub diia_preferential: bool,
    #[field(
        label = "Грошове забезпечення, винагороди й інші виплати військовослужбовцям, поліцейським, особам рядового і начальницького складу",
        default_value(json!(false)),
        hint = "Максимальна база ЄСВ для таких виплат — за окремою нормою: з 01.08.2025 і на 2026 рік 15 мінімальних зарплат замість 20 (закони про Державний бюджет на 2025 рік, ст. 39, і на 2026 рік, ст. 32)"
    )]
    pub military_pay: bool,
    /// Інструкція зі статистики заробітної плати № 5: the forms 1-ПВ and 3-борг.
    #[field(
        label = "Складова фонду оплати праці",
        default_value(json!(WageFund::Basic.code())),
        hint = "Інструкція зі статистики заробітної плати № 5: основна (оклад, ЦПХ, гіг-контракт), додаткова (доплати, систематичні премії, відпускні), інші заохочувальні (річні й разові премії), поза фондом (лікарняні, разова матеріальна допомога, вихідна допомога). Для звітів 1-ПВ і 3-борг; на ЄСВ не впливає"
    )]
    pub wage_fund: WageFund,
    #[field(
        label = "Рядок «у тому числі» 1-ПВ (квартальна)",
        hint = "5040–5052 — для додаткової зарплати, 5070 і 5080 — для інших заохочувальних виплат"
    )]
    pub wage_fund_row: Option<WageFundRow>,
    #[field(
        label = "Оплата невідпрацьованого часу (1-ПВ, ряд. 5090)",
        default_value(json!(false)),
        hint = "Відпускні, компенсація відпустки, простій, оплата за середнім заробітком (п. 2.2.12 Інструкції № 5)"
    )]
    pub unworked_time: bool,
}

/// The 4ДФ income code for a kind that has none of its own (заробітна плата).
const DEFAULT_INCOME_CODE: &str = "101";

/// All accrual kinds (including deletion-marked ones, so old documents stay readable).
#[derive(Debug, Clone, Default)]
pub struct Kinds {
    by_id: HashMap<Id, AccrualKind>,
}

impl Kinds {
    pub fn load(ctx: &dyn engine::BoundedReads) -> Result<Self> {
        Self::of_items(&Self::items(ctx)?)
    }

    /// The cards of all accrual kinds, as [`Kinds::load`] reads them, including deleted kinds:
    /// stored documents still refer to them.
    pub fn items(ctx: &dyn engine::BoundedReads) -> Result<Vec<CatalogItem>> {
        crate::queries::page::catalog_whole(
            ctx,
            engine::CatalogFilter {
                catalog_type: ACCRUAL_KIND.into(),
                include_deleted: true,
                is_group: Some(false),
                ..Default::default()
            },
        )
    }

    /// Only the kinds listed in `ids`, each read by its id: a bounded read for the form, which
    /// needs the kinds of one document's rows. Deleted kinds are read too.
    pub fn of_ids<'a>(
        ctx: &dyn engine::BoundedReads,
        ids: impl IntoIterator<Item = &'a Id>,
    ) -> Result<Self> {
        let mut by_id = HashMap::new();
        for id in ids {
            if by_id.contains_key(id) {
                continue;
            }
            if let Some(item) = ctx.catalog_item_opt(id)? {
                by_id.insert(item.id, AccrualKind::from_item(&item)?);
            }
        }
        Ok(Kinds { by_id })
    }

    /// Builds the kinds from the cards `items` ([`Kinds::items`]).
    pub fn of_items(items: &[CatalogItem]) -> Result<Self> {
        let mut by_id = HashMap::new();
        for item in items {
            by_id.insert(item.id, AccrualKind::from_item(item)?);
        }
        Ok(Kinds { by_id })
    }

    /// The ids of the kinds that satisfy `keep`, in order (a key of a bounded read of the
    /// accruals: the kinds of one dimension).
    pub fn ids_where(&self, keep: impl Fn(&AccrualKind) -> bool) -> Vec<Id> {
        let mut out: Vec<Id> = self
            .by_id
            .iter()
            .filter(|(_, k)| keep(k))
            .map(|(id, _)| *id)
            .collect();
        out.sort();
        out
    }

    pub fn get(&self, id: &Id) -> Option<&AccrualKind> {
        self.by_id.get(id)
    }

    /// Kind by id; a business error when missing.
    pub fn require(&self, id: &Id) -> Result<&AccrualKind> {
        self.get(id)
            .ok_or_else(|| Error::business(format!("Вид нарахування {id} не знайдено")))
    }

    /// Seeded kind by code (a kind marked for deletion is not used for new accruals).
    pub fn by_code(&self, code: &str) -> Result<&AccrualKind> {
        let mut found: Vec<&AccrualKind> = self
            .by_id
            .values()
            .filter(|k| k.code == code && !k.deleted)
            .collect();
        found.sort_by_key(|k| k.id.to_string());
        found.into_iter().next().ok_or_else(|| {
            Error::business(format!(
                "У довіднику «Види нарахувань» немає елемента з кодом «{code}». Відновіть стандартні види нарахувань."
            ))
        })
    }

    /// Returns the kind in a row's `kind` field (of the accruals) if it is present and known; a
    /// damaged value is an error that names the field.
    pub fn of_row(&self, row: &Row) -> Result<Option<&AccrualKind>> {
        Ok(row
            .read(AccrualLine::F.kind)?
            .and_then(|r| self.get(&r.id())))
    }
}

/// 4ДФ income code of the tax-free part of нецільова матеріальна допомога (ПКУ пп. 170.7.3;
/// Довідник ознак доходів).
pub const EXEMPT_AID_CODE: IncomeFeature = IncomeFeature::EXEMPT_AID;

/// Catalog type `payroll.accrual_kind`.
pub struct AccrualKindCatalog;

impl CatalogType for AccrualKindCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        let f = <AccrualKindData as FieldSet>::F;
        CatalogTypeMeta::of(ACCRUAL_KIND, "Вид нарахування", "Види нарахувань")
            // `salary`, `vacation`…: codes of the program, not shown
            .internal_codes()
            .search_by(&["code", "name"])
            .data_of::<AccrualKindData>()
            // groups; the method is the kind itself
            .facet(
                "Облік",
                &[
                    f.credit_account.name(),
                    f.debit_account.name(),
                    f.class8_account.name(),
                ],
            )
            .facet(
                "Податки",
                &[
                    f.pdfo.name(),
                    f.military_levy.name(),
                    f.esv.name(),
                    f.tax_only.name(),
                    f.natural_coefficient.name(),
                    f.psp_income.name(),
                    f.annual_exempt_limit.name(),
                    f.diia_preferential.name(),
                ],
            )
            .facet(
                "Середній заробіток",
                &[
                    f.avg100.name(),
                    f.avg1266.name(),
                    f.avg100_other.name(),
                    f.bonus_period.name(),
                ],
            )
            .facet(
                "Бази розрахунку",
                &[
                    f.min_wage_compare.name(),
                    f.indexation_base.name(),
                    f.alimony_base.name(),
                ],
            )
            .facet(
                "Звітність",
                &[
                    f.income_code.name(),
                    f.zo_category.name(),
                    f.zo_category_disabled.name(),
                    f.accrual_type.name(),
                    f.esv_row.name(),
                    // Інструкція № 5: the forms of Держстат 1-ПВ and 3-борг
                    f.wage_fund.name(),
                    f.wage_fund_row.name(),
                    f.unworked_time.name(),
                ],
            )
    }

    /// Gives a card without a sub-account of 81 the default for its method
    /// ([`LaborAccount::default_for`]), both on save and in the form before it.
    fn fill(&self, _r: &dyn PostingReads, item: &mut CatalogItem) -> Result<()> {
        let f = <AccrualKindData as FieldSet>::F;
        if !item.data.blank_at(f.class8_account) {
            return Ok(());
        }
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let d = item.data_draft::<AccrualKindData>().value;
        let Some(method) = d.method else {
            return Ok(());
        };
        item.data.write(
            f.class8_account,
            LaborAccount::default_for(method, d.wage_fund, d.wage_fund_row),
        );
        Ok(())
    }

    fn check(
        &self,
        _r: &dyn engine::BoundedReads,
        item: &CatalogItem,
        phase: Phase,
        checks: &mut CardChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        let f = <AccrualKindData as FieldSet>::F;
        // saturate(input): `check` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let d = item.data_draft::<AccrualKindData>().value;
        let path = |field: &str| format!("data.{field}");
        let mut out = Vec::new();
        let standard = standard::STANDARD_KINDS
            .iter()
            .chain([&standard::PER_DIEM_SEED])
            .any(|k| k.code == item.code);
        let esv = d.esv.is_some_and(|b| b);
        match d.wage_fund {
            // No warning here: «Складова фонду оплати праці» is a required field of the card
            // (`AccrualKindData::wage_fund` is a `WageFund`, not optional). The save rejects a
            // blank one (1001 «Не заповнено поле»), and the form fills in the default «основна».
            None => {}
            // A kind of the user keeps the default «основна» unless the accountant chooses.
            Some(WageFund::Basic) if !standard && d.method == Some(Method::Manual) => {
                out.push(Notice::on(C::AccrualKindWageFundDefault, FieldError::new(
                    path(f.wage_fund.name()),
                    "Складова фонду оплати праці — «основна заробітна плата» (типове значення). Перевірте: премії й доплати — додаткова, річні й разові премії — інші заохочувальні, разова матеріальна допомога — поза фондом (Інструкція № 5)",
                )))
            }
            Some(fund) if fund.in_fund() && !esv => out.push(Notice::on(C::AccrualKindFundWithoutEsv, FieldError::new(
                path(f.wage_fund.name()),
                "З виду не нараховується ЄСВ, а він у фонді оплати праці: перевірте складову (разова матеріальна допомога, вихідна допомога — поза фондом, розд. 3 Інструкції № 5)",
            ))),
            // Every other component fits the kind.
            Some(WageFund::Basic | WageFund::Additional | WageFund::Incentive | WageFund::Outside) => {}
        }
        // The annual limit of ПКУ пп. 170.7.3 applies to non-targeted (one-off) aid to individual
        // employees outside the wage fund (Інструкція № 5 п. 3.31). Aid paid from the wage fund
        // (systematic aid to all or most employees, п. 2.3.3) is a wage (ПКУ пп. 14.1.48, 164.2.1):
        // ПДФО, ВЗ and ЄСВ apply to the whole amount, and the income code is 101.
        if d.annual_exempt_limit.is_some_and(|b| b)
            && (esv || d.wage_fund.is_some_and(WageFund::in_fund))
        {
            out.push(Notice::on(C::AccrualKindAnnualLimitInFund, FieldError::new(
                path(f.annual_exempt_limit.name()),
                "Виплата з фонду оплати праці — заробітна плата: ліміт пп. 170.7.3 ПКУ до неї не застосовується. Систематична допомога всім працівникам (п. 2.3.3 Інструкції № 5) оподатковується ПДФО і ВЗ з усієї суми (ознака 101), на всю суму нараховується ЄСВ; річний ліміт — лише для разової допомоги окремим працівникам поза фондом (п. 3.31)",
            )));
        }
        checks.notices(out);
        Ok(())
    }
}

/// The invariants of an accrual kind (`engine::typed::CatalogInvariants`): the settlement account
/// is 661 or 663, the debit account is a leaf, the report codes consist of digits, the wage fund
/// row matches its component, and unworked time is only for additional or incentive pay (Інструкція
/// № 5). The card is read as a draft, so a malformed value reads as blank.
impl CatalogInvariants for AccrualKindItem {
    type Reading = CardDraft<AccrualKindItem>;

    fn check(
        item: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let f = <AccrualKindData as FieldSet>::F;
        let d = &item.data;
        let path = |field: &str| format!("data.{field}");
        // saturate: text for the user: a missing value shows as empty text
        let credit = d.credit_account.as_ref().map_or("", |a| a.as_ref());
        if !credit.is_empty() && SettlementAccount::parse(credit).is_none() {
            errors.push(FieldError::new(
                path(f.credit_account.name()),
                "Рахунок розрахунків має бути 661 або 663",
            ));
        }
        if let Some(debit) = d.debit_account.as_ref().map(|a| a.as_ref())
            && !debit.is_empty()
        {
            let chart = ctx.chart()?;
            if !chart.is_leaf(debit) {
                errors.push(FieldError::new(
                    path(f.debit_account.name()),
                    format!("Рахунок «{debit}» не листовий: оберіть субрахунок"),
                ));
            }
        }
        if let Some(code) = &d.income_code
            && IncomeFeature::parse(code).is_none()
        {
            errors.push(FieldError::new(
                path(f.income_code.name()),
                "Ознака доходу — три цифри з довідника ознак доходів (101–199, 5xx), наприклад 101",
            ));
        }
        for (field, value, label) in [
            (
                f.zo_category.name(),
                &d.zo_category,
                "Категорія застрахованої особи",
            ),
            (
                f.zo_category_disabled.name(),
                &d.zo_category_disabled,
                "Категорія ЗО для особи з інвалідністю",
            ),
            (
                f.accrual_type.name(),
                &d.accrual_type,
                "Код типу нарахувань",
            ),
        ] {
            if let Some(v) = value
                && !digits(v)
            {
                errors.push(FieldError::new(
                    path(field),
                    format!("{label} складається з цифр"),
                ));
            }
        }
        if let (Some(fund), Some(row)) = (d.wage_fund, d.wage_fund_row)
            && !fund.allows_row(row)
        {
            errors.push(FieldError::new(
                path(f.wage_fund_row.name()),
                "Рядки 5040–5052 — лише для додаткової зарплати, 5070 і 5080 — лише для інших заохочувальних і компенсаційних виплат",
            ));
        }
        if d.unworked_time.is_some_and(|b| b)
            && !matches!(
                d.wage_fund,
                Some(WageFund::Additional | WageFund::Incentive)
            )
        {
            errors.push(FieldError::new(
                path(f.unworked_time.name()),
                "Оплата невідпрацьованого часу (ряд. 5090) — це додаткова зарплата або інші заохочувальні виплати (п. 2.2.12, 2.3.1 Інструкції № 5)",
            ));
        }
        Ok(())
    }
}

/// Registers the catalog.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.catalog(AccrualKindCatalog)
        .typed::<AccrualKindItem>()
        .invariants();
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn kind(zo: Option<&str>, zo_disabled: Option<&str>) -> AccrualKind {
        AccrualKind {
            id: Id::from_u128(1),
            code: "k".into(),
            name: "Вид".into(),
            method: Method::Manual,
            debit_account: None,
            credit_account: "661".into(),
            pdfo: true,
            military_levy: true,
            esv: true,
            avg100: true,
            avg1266: true,
            min_wage_compare: false,
            tax_only: false,
            natural: false,
            income_feature: IncomeFeature::WAGES,
            zo_category: zo.map(str::to_string),
            zo_category_disabled: zo_disabled.map(str::to_string),
            accrual_type: None,
            indexation_base: true,
            avg100_other: true,
            bonus_period: None,
            alimony_base: true,
            psp_income: true,
            esv_row: "1.1".into(),
            annual_exempt: false,
            diia_preferential: false,
            military_pay: false,
            wage_fund: WageFund::Basic,
            class8_account: LaborAccount::Salaries,
            wage_fund_row: None,
            unworked_time: false,
            deleted: false,
        }
    }

    #[test]
    fn insured_person_category_by_kind_and_disability() {
        // Wages: category 1, or 2 for a person with a disability.
        let wages = kind(None, None);
        assert_eq!(wages.zo_category_for(false), "1");
        assert_eq!(wages.zo_category_for(true), "2");
        // Sick pay: category 29, or 36 for a person with a disability.
        let sick = kind(Some("29"), Some("36"));
        assert_eq!(sick.zo_category_for(false), "29");
        assert_eq!(sick.zo_category_for(true), "36");
        // A category without its disabled variant falls back to 2.
        assert_eq!(kind(Some("29"), None).zo_category_for(true), "2");
        assert!(Method::AdvanceOffset.is_generated());
        assert_eq!(Method::parse("ADVANCE_OFFSET"), Some(Method::AdvanceOffset));
    }
}
