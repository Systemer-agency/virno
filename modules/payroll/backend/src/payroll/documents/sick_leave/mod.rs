//! Document `payroll.sick_leave` «Тимчасова непрацездатність» (листок непрацездатності). It has no
//! movements: the monthly payroll of the month in which it is closed accrues the sick pay, both the
//! employer's days and the days at the expense of the Pension Fund (Дт 378 Кт 663). Its form shows
//! the average earnings, the amounts to be accrued and the sum of the заява-розрахунок to the Fund.

pub mod print {
    pub mod sick_leave_calc;
}

mod checks;
pub(crate) mod full_pay;
mod pay;
use checks::*;
pub(crate) use checks::{
    cause_label, check_tenure, short_tenure_warning, sick_case_of, unaccrued_base_error,
    under_a_month_text,
};
use pay::{SickPay, diia_min_wage_warning, sum_t};

use chrono::{Days, NaiveDate};
use engine::document::Phase;
use engine::explain::Subject;
use engine::meta::derived::Derived;
use engine::prelude::*;
use kernel::trace::{Calc, Reason, Source, Unit, Val, Value};

use crate::domain::average_stamp::{self, CalcWarnings};
use crate::hr::offered_sick_percent;
use crate::hr::{Preview, average_gap_warning, check_absence, load_employee_opt, preview_inputs};
use crate::hr::{Timeline, doc_types};
use crate::hr::{calendar_days, split_by_month};
use crate::payroll::calc::average::{Average, AverageInputs, AverageResult};
use crate::payroll::calc::sick::month_part_t;
use crate::payroll::domain::rules;
use crate::payroll::domain::rules::average::avg_reasons as r;
use crate::payroll::domain::rules::average::benefit_params as bp;
use crate::payroll::explain::average as rule;
use crate::payroll::model::catalogs::accrual_kind::SickPercent;
use crate::payroll::model::rates;
use crate::payroll::registers::payroll_accruals::history_bound;
use crate::payroll::rules::notices::PayrollDocNotice as N;
use crate::payroll::rules::notices::PayrollNotice;
use engine::kinds::Employee;
use engine::notice::Notice;
use engine::typed::{
    AnyDocRef, DocDraft, DocFields, DocInvariants, DocTotals, FieldEnum, FieldId, Ref, TypedRow,
};
use kernel::Days as DayCount;
use kernel::Percent;

engine::document_kind!(
    /// «Тимчасова непрацездатність».
    pub SickLeave = crate::hr::doc_types::SICK_LEAVE
);

/// «Тимчасова непрацездатність» (листок непрацездатності).
pub struct SickLeaveType;

engine::typed_document!(SickLeave => header = SickLeaveHeader, totals = SickLeaveTotals);

/// The cause of a temporary disability: who pays the first days (ст. 15, 22 Закону № 1105-XIV).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SickCause {
    #[value(code = "ILLNESS", label = "Загальне захворювання")]
    Illness,
    #[value(code = "INJURY", label = "Травма, не пов'язана з виробництвом")]
    Injury,
    #[value(code = "CARE", label = "Догляд за хворим членом сім'ї")]
    Care,
    #[value(code = "CHILD_CARE", label = "Догляд за хворою дитиною до 14 років")]
    ChildCare,
    /// ЕЛН code 4 (Порядок № 28-1, дод. 1, примітка 3): care of a child under 3, or of a child with
    /// a disability under 18, when the mother or another person who looks after the child is ill.
    /// The Fund pays from the first day (this is not п. 1 or 7 ч. 1 ст. 15 Закону № 1105-XIV).
    #[value(
        code = "CHILD_UNDER3_CARE",
        label = "Догляд за дитиною до 3 років (з інвалідністю — до 18) у разі хвороби матері"
    )]
    ChildUnder3Care,
    /// П. 7 ч. 1 ст. 15 Закону № 1105-XIV: the employer pays the first 5 days.
    #[value(
        code = "QUARANTINE",
        label = "Самоізоляція, обсервація під час карантину"
    )]
    Quarantine,
    /// Карантин (протиепідемічні заходи): Фонд з першого дня (перевірити пункт ч. 1 ст. 15).
    #[value(code = "EPIDEMIC", label = "Карантин (протиепідемічні заходи)")]
    Epidemic,
    #[value(code = "OCCUPATIONAL", label = "Професійне захворювання")]
    Occupational,
    #[value(code = "WORK_ACCIDENT", label = "Нещасний випадок на виробництві")]
    WorkAccident,
}

impl SickCause {
    /// The cause for a stored code. An empty code means an illness (the default of the document).
    /// `None` for a code that is not in the list (the typed check of the document rejects such a
    /// code).
    pub fn of_code(code: &str) -> Option<Self> {
        if code.is_empty() {
            Some(Self::Illness)
        } else {
            <Self as FieldEnum>::parse(code)
        }
    }

    /// Whether the incapacity is an insured case of the accident insurance: an accident at work or
    /// an occupational disease. The benefit is 100 % of the average regardless of the tenure, and
    /// the employer of the accident pays its first days (абз. 3 ч. 3 ст. 36 Закону № 1105-XIV).
    pub fn is_work_injury(self) -> bool {
        matches!(self, Self::Occupational | Self::WorkAccident)
    }

    /// Whether the employer pays the first five days of the incapacity. Закон № 1105-XIV, ч. 2 ст. 15:
    /// «Оплата перших п'яти днів тимчасової непрацездатності у випадках, зазначених у пунктах 1 і 7
    /// частини першої цієї статті, здійснюється за рахунок коштів роботодавця», where п. 1 is
    /// «захворювання або травма, не пов'язана з нещасним випадком на виробництві» and п. 7 is
    /// «самоізоляція, обсервація під час карантину». The Fund pays from the first day for care of a
    /// sick child (ч. 3 ст. 15) or of a sick family member and «карантин (протиепідемічні заходи)»;
    /// an accident at work and an occupational disease have their own days
    /// ([`Self::is_work_injury`]).
    pub fn employer_pays_first_days(self) -> bool {
        match self {
            Self::Illness | Self::Injury | Self::Quarantine => true,
            Self::Care
            | Self::ChildCare
            | Self::ChildUnder3Care
            | Self::Epidemic
            | Self::Occupational
            | Self::WorkAccident => false,
        }
    }

    /// The cause code in the Електронний реєстр листків непрацездатності (Порядок № 28-1, дод. 1,
    /// примітки 3, 5, 8): 1 is «захворювання або травма, не пов'язані з нещасним випадком на
    /// виробництві».
    pub fn eln_code(self) -> &'static str {
        match self {
            Self::Illness | Self::Injury => "1",
            Self::ChildCare => "3",
            Self::ChildUnder3Care => "4",
            Self::Care => "5",
            Self::Epidemic => "6",
            Self::Quarantine => "7",
            Self::WorkAccident => "11",
            Self::Occupational => "12",
        }
    }
}

/// The profession of an insured person on self-isolation or observation (ч. 2 ст. 24, since
/// 01.01.2023 ч. 2 ст. 17 Закону № 1105-XIV). It gives the full benefit regardless of the tenure to
/// a medical worker since 19.05.2020 and to a rehabilitation specialist since 01.01.2023 (the norm
/// `payroll.sick_isolation_rule`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IsolationProfession {
    #[value(code = "MEDICAL", label = "Медичний працівник")]
    Medical,
    #[value(code = "REHABILITATION", label = "Фахівець з реабілітації")]
    Rehabilitation,
}

/// The benefit of a self-isolation, observation regardless of the insurance tenure on the first
/// day of the incapacity ([`isolation_pay`]).
#[derive(Debug, Clone, PartialEq)]
pub enum IsolationPay {
    /// Not a self-isolation, the rule is not in force, or a specialist of a Дія Сіті resident: the
    /// percent of an ordinary sick leave.
    Tenure,
    /// The percentage from the norm, with its source. `warning` is set when no quarantine of the
    /// Cabinet of Ministers is in force on that day (the text of the law in force does not require
    /// one).
    Percent {
        percent: kernel::Percent,
        source: Source,
        warning: Option<String>,
    },
    /// The rule in force requires a quarantine of the Cabinet of Ministers, but there is none: the
    /// percentage by tenure applies, with a warning.
    NoQuarantine { warning: String },
}

/// The benefit for self-isolation or observation (cause `QUARANTINE`) on `start`, the first day of
/// the incapacity: ч. 2 ст. 24 Закону № 1105-XIV as amended by Закон № 533-IX (since 18.03.2020,
/// 50 % for everyone) and Закон № 587-IX (since 19.05.2020, 100 % for medical workers); since
/// 01.01.2023, ч. 2 ст. 17 as amended by Закон № 2620-IX (also for rehabilitation specialists);
/// since 01.10.2023, as amended by Закон № 3302-IX («на період дії карантину, встановленого
/// Кабінетом Міністрів України»). The rule, the percentages and the quarantine are dated norms
/// (`payroll.sick_isolation_rule`, `payroll.sick_isolation_percent`,
/// `payroll.sick_isolation_full_percent`, `payroll.kmu_quarantine`). A specialist of a Дія Сіті
/// resident is paid as for any other cause, that is, the salary the contributions were paid from
/// (the end of the same ч. 2, Закон № 1667-IX), with or without a quarantine.
pub fn isolation_pay(
    ctx: &dyn engine::BoundedReads,
    emp: Option<&crate::hr::Employee>,
    start: NaiveDate,
    cause: &str,
    profession: Option<IsolationProfession>,
) -> Result<IsolationPay> {
    use crate::payroll::model::norms::{
        IsolationRule, KMU_QUARANTINE, SICK_ISOLATION_FULL_PERCENT, SICK_ISOLATION_PERCENT,
        SICK_ISOLATION_RULE,
    };
    if cause != SickCause::Quarantine.code() {
        return Ok(IsolationPay::Tenure);
    }
    if let Some(emp) = emp
        && full_pay::is_resident_specialist(ctx, emp, start)?
    {
        return Ok(IsolationPay::Tenure);
    }
    let Some((rule, rule_v)) = SICK_ISOLATION_RULE.version(ctx, start)? else {
        return Ok(IsolationPay::Tenure);
    };
    let quarantine = KMU_QUARANTINE.in_force(ctx, start)?;
    let full = match rule {
        IsolationRule::CovidAll => false,
        IsolationRule::CovidMedics => profession == Some(IsolationProfession::Medical),
        IsolationRule::CovidMedicsRehab | IsolationRule::QuarantineOnly => profession.is_some(),
    };
    let key = if full {
        SICK_ISOLATION_FULL_PERCENT
    } else {
        SICK_ISOLATION_PERCENT
    };
    // Before 18.03.2020 (Закон № 533-IX; for medics, before 19.05.2020, Закон № 587-IX) the
    // percentage is not in force, so self-isolation is paid by the scale of the insurance tenure.
    let Some((percent, source)) = crate::payroll::model::norms::sourced(ctx, key, start)? else {
        return Ok(IsolationPay::Tenure);
    };
    let pct = percent.value().normalize().to_string().replace('.', ",");
    let day = kernel::format_date_ua(start);
    match (rule, quarantine) {
        (_, true) => Ok(IsolationPay::Percent {
            percent,
            source,
            warning: None,
        }),
        (IsolationRule::QuarantineOnly, false) => Ok(IsolationPay::NoQuarantine {
            warning: format!(
                "З {} допомога за самоізоляцію, обсервацію в розмірі {pct} % середньої заробітної плати незалежно від стажу виплачується лише на період карантину, встановленого Кабінетом Міністрів України (ч. 2 ст. 17 Закону № 1105-XIV у ред. {}); на {day} карантину немає — відсоток за страховим стажем. Перевірте причину в ЕЛН",
                kernel::format_date_ua(rule_v.valid_from),
                rule_v.act,
            ),
        }),
        (
            IsolationRule::CovidAll | IsolationRule::CovidMedics | IsolationRule::CovidMedicsRehab,
            false,
        ) => {
            let ended = KMU_QUARANTINE
                .versions(ctx)?
                .into_iter()
                .filter_map(|v| v.valid_to)
                .filter(|to| *to < start)
                .max();
            let lead = match ended {
                Some(to) => format!(
                    "Карантин COVID-19 відмінено з 24:00 {}",
                    kernel::format_date_ua(to)
                ),
                None => {
                    format!("Карантину, встановленого Кабінетом Міністрів України, на {day} немає")
                }
            };
            Ok(IsolationPay::Percent {
                percent,
                source,
                warning: Some(format!(
                    "{lead}. Допомогу за самоізоляцію, обсервацію розраховано в розмірі {pct} % середньої заробітної плати незалежно від стажу (ч. 2 ст. 17 Закону № 1105-XIV у ред. {}, без умови карантину); перевірте причину в ЕЛН",
                    rule_v.act
                )),
            })
        }
    }
}

/// Causes of temporary disability. A maternity leave is a separate document
/// (`payroll.maternity_leave`).
pub const SICK_CAUSES: &[(&str, &str)] = SickCause::OPTIONS;

/// The header of «Тимчасова непрацездатність».
#[derive(DocFields, Debug, Clone, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent yes/no fields of the header of a sick leave (checkboxes of the form and of the claim to the Pension Fund), read by name"
)]
pub struct SickLeaveHeader {
    #[field(party(role = EMPLOYEE),
        label = "Працівник",
        choice(crate::hr::works_on(
            Self::F.start_date.name(),
            "на дату початку непрацездатності"
        ))
    )]
    pub employee: Ref<Employee>,
    #[field(label = "Номер листка непрацездатності (ЕЛН)")]
    pub certificate: Option<String>,
    /// For the register of ЕЛН (`hr.sick_register`). Entered by hand; the sums do not depend on it
    /// (ст. 23, 26 Закону № 1105-XIV).
    #[field(label = "ЕЛН сформовано")]
    pub eln_formed_on: Option<NaiveDate>,
    /// Порядок № 28-1, дод. 1, розд. I, графа 9: «первинний (1), продовження (2)».
    #[field(
        label = "Продовження листка непрацездатності",
        default_value(json!(false)),
        hint = "Графа 9 заяви-розрахунку до ПФУ: первинний листок — 1, продовження — 2"
    )]
    pub continuation: bool,
    #[field(
        label = "Причина непрацездатності",
        default_value(json!(SickCause::Illness.code()))
    )]
    pub cause: Option<SickCause>,
    #[field(label = "Дата початку", derived(crate::documents::follow::DOCUMENT_DATE_RULE, &["date"]))]
    pub start_date: NaiveDate,
    #[field(label = "Дата закінчення", key)]
    pub end_date: NaiveDate,
    #[field(
        label = "Відсоток оплати за стажем",
        hint = "Типово — з картки працівника; коли там порожньо — за страховим стажем, унесеним у картку фізичної особи. Незалежно від стажу 100 % — працівникам резидента Дія Сіті й пільговим категоріям (п. 5, 6 ч. 1 ст. 17 Закону № 1105-XIV)",
        derived(
            "payroll.sickPercent",
            &["employee", "cause", "childChernobyl", "isolationProfession", "startDate"]
        )
    )]
    pub percent: Option<SickPercent>,
    /// The full benefit of a self-isolation regardless of the tenure ([`isolation_pay`]).
    #[field(
        label = "Самоізоляція: медичний працівник або фахівець з реабілітації",
        hint = "Лише для причини «Самоізоляція, обсервація»: медичним працівникам (з 19.05.2020) і фахівцям з реабілітації (з 01.01.2023) — 100 % середньої незалежно від стажу, решті — 50 % (ч. 2 ст. 17 Закону № 1105-XIV)"
    )]
    pub isolation_profession: Option<IsolationProfession>,
    /// Абз. 2 ч. 3 ст. 15 Закону № 1105-XIV: care of a sick child under 14 in an in-patient
    /// hospital is paid for the whole stay, not for at most 14 days
    /// ([`rates::sick_benefit_days_limit`]).
    #[field(
        label = "Дитина на стаціонарному лікуванні",
        default_value(json!(false)),
        hint = "Лише для причини «Догляд за хворою дитиною до 14 років»: особа перебуває в стаціонарі разом з дитиною — допомога за весь час (абз. 2 ч. 3 ст. 15 Закону № 1105-XIV). Без позначки — не більш як за 14 календарних днів"
    )]
    pub child_inpatient: bool,
    /// П. 2 ч. 1 ст. 30 Закону № 796-XII: care of a sick child under 14 affected by the Chornobyl
    /// catastrophe is paid at 100 % regardless of the tenure «за весь період хвороби».
    #[field(
        label = "Дитина, постраждала внаслідок Чорнобильської катастрофи",
        default_value(json!(false)),
        hint = "Лише для причини «Догляд за хворою дитиною до 14 років»: допомога — 100 % середньої незалежно від страхового стажу за весь період хвороби, без межі 14 календарних днів (п. 2 ч. 1 ст. 30 Закону № 796-XII)"
    )]
    pub child_chernobyl: bool,
    /// Ч. 4 ст. 15 Закону № 1105-XIV: in an exceptional case, care of a sick family member is paid
    /// for at most 7 days, not 3.
    #[field(
        label = "Винятковий випадок догляду (до 7 днів)",
        default_value(json!(false)),
        hint = "Лише для причини «Догляд за хворим членом сім'ї»: з урахуванням тяжкості хвороби члена сім'ї та побутових обставин допомога — не більш як за 7 календарних днів, інакше — за 3 (ч. 4 ст. 15 Закону № 1105-XIV)"
    )]
    pub care_exceptional: bool,
    /// Ч. 4 ст. 12, ч. 2 ст. 14 Закону № 1105-XIV: the tenure is taken from the register of
    /// insured persons, never from the months kept in this program.
    #[field(
        label = "Страховий стаж менше 6 місяців за останні 12 місяців",
        default_value(json!(false)),
        hint = "Позначте лише за даними реєстру застрахованих осіб (ПФУ): програма страховий стаж не визначає. Середньоденна тоді обмежується мінімальною зарплатою / 30,44 (ч. 4 ст. 12 Закону № 1105-XIV)"
    )]
    pub short_tenure: bool,
    /// Порядок № 28-1, дод. 1, розд. I, графи 21, 22: «Страховий стаж (у повних місяцях):
    /// загальний; за останні 12 місяців», taken from the register of insured persons.
    #[field(
        label = "Страховий стаж, повних місяців",
        hint = "Загальний страховий стаж за реєстром застрахованих осіб (ПФУ): графа 21 заяви-розрахунку"
    )]
    pub tenure_months: Option<i64>,
    #[field(
        label = "Стаж за останні 12 місяців, повних місяців",
        hint = "За реєстром застрахованих осіб: графа 22 заяви-розрахунку; менше 6 — позначте «Страховий стаж менше 6 місяців»"
    )]
    pub tenure_months12: Option<i64>,
    #[field(
        label = "Календарних днів",
        read_only,
        computed,
        hint = "Рахується з дат початку й закінчення, обидва дні включно"
    )]
    pub total_days: Option<DayCount>,
    #[field(
        label = "Днів за рахунок роботодавця",
        read_only,
        computed,
        hint = "Визначається за причиною непрацездатності: перші дні, які оплачує роботодавець (абз. 2 ч. 2 ст. 15 Закону № 1105-XIV)"
    )]
    pub employer_days: Option<DayCount>,
    #[field(
        label = "Днів за рахунок ПФУ",
        read_only,
        computed,
        hint = "Рахується: календарні дні мінус дні за рахунок роботодавця"
    )]
    pub pfu_days: Option<DayCount>,
    #[field(
        label = "Днів без оплати",
        read_only,
        computed,
        hint = "Дні догляду понад межу закону: за хворою дитиною — понад 14 календарних днів (без стаціонару), за хворим членом сім'ї — понад 3 (у винятковому випадку — 7); допомогу за них не нараховують (ч. 3, 4 ст. 15 Закону № 1105-XIV)"
    )]
    pub benefit_unpaid_days: Option<DayCount>,
    /// How much the monthly cap (ч. 3 ст. 17 Закону № 1105-XIV) cut from the Pension Fund benefit
    /// only because the employer's first days count towards it. Feeds the warning of
    /// [`month_cap_employer_warning`].
    #[field(
        label = "Допомогу ПФУ зменшено через дні роботодавця",
        hidden,
        read_only,
        computed
    )]
    pub month_cap_employer_cut: Option<Amount>,
    /// Until 31.12.2022: the benefit for seasonal or temporary work is cut by the limit of 75 days
    /// a year (абз. 4 ч. 2 ст. 22 Закону № 1105-XIV). Feeds the warning of
    /// [`care_days_limit_warning`].
    #[field(
        label = "Допомогу обмежено річною межею сезонних і тимчасових робіт",
        hidden,
        read_only,
        computed
    )]
    pub seasonal_year_limit: Option<bool>,
    #[field(
        label = "Середньоденна заробітна плата",
        read_only,
        hint = "Рахується із заробітку за 12 місяців перед місяцем непрацездатності (Порядок № 1266)"
    )]
    pub avg_daily: Option<Amount>,
    #[field(
        label = "Сума за рахунок роботодавця",
        read_only,
        hint = "Рахується: середньоденна × дні за рахунок роботодавця × відсоток оплати за стажем"
    )]
    pub employer_amount: Option<Amount>,
    #[field(
        label = "Сума за рахунок ПФУ",
        read_only,
        hint = "Рахується: середньоденна × дні за рахунок ПФУ × відсоток оплати за стажем"
    )]
    pub pfu_amount: Option<Amount>,
    #[field(
        label = "Розрахунок",
        ctor = text,
        read_only,
        computed,
        hint = "Заповнюється під час розрахунку документа: формули, середній заробіток і розрахунковий період"
    )]
    pub calculation: Option<String>,
    /// Порядок фінансування страхувальників (постанова правління ПФУ від 19.08.2025 № 28-1,
    /// z1476-25). Under п. 4 the заява-розрахунок is due «не пізніше 5 робочих днів з дати
    /// прийняття рішення страхувальником про призначення страхової виплати»; under п. 11 the notice
    /// of the payment is due «не пізніше 30 календарних днів з дати зарахування страхових коштів на
    /// окремий рахунок».
    #[field(
        label = "Дата рішення про призначення допомоги",
        hint = "Рішення комісії із соцстрахування (уповноваженого). Заява-розрахунок до ПФУ — не пізніше 5 робочих днів після нього (п. 4 Порядку № 28-1)"
    )]
    pub commission_date: Option<NaiveDate>,
    #[field(label = "Заяву-розрахунок подано до ПФУ")]
    pub claim_date: Option<NaiveDate>,
    #[field(label = "Номер (квитанція) заяви-розрахунку")]
    pub claim_ref: Option<String>,
    #[field(
        label = "Кошти ПФУ зараховано на окремий рахунок",
        hint = "Повідомлення про виплату — не пізніше 30 календарних днів після зарахування (п. 11 Порядку № 28-1)"
    )]
    pub funds_date: Option<NaiveDate>,
    #[field(label = "Повідомлення про виплату подано")]
    pub payment_notice_date: Option<NaiveDate>,
    /// Stamp of the fill calculation: fingerprints of the base it read, and its warnings
    /// ([`crate::domain::average_stamp`]). Not a field of the form.
    #[field(no_meta)]
    pub average_stamp: Option<String>,
}

/// The totals: the sick pay of both payers.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct SickLeaveTotals {
    #[field(no_meta, default)]
    pub total: Amount,
}

fn employer_days_after_dismissal_warning(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    start: NaiveDate,
) -> Result<Option<Notice>> {
    let cause = cause_code(doc)?;
    let end = doc.header.read(SickLeaveHeader::F.end_date);
    let (Some(emp), Ok(Some(end))) = (load_employee_opt(ctx, doc)?, end) else {
        return Ok(None);
    };
    if !paid_after_dismissal(&cause) || end < start {
        return Ok(None);
    }
    // The employer's days that the leave calculation gave (for a continuation, only those its case
    // had left).
    let employer = day_count(doc, SickLeaveHeader::F.employer_days)?;
    if employer == 0 {
        return Ok(None);
    }
    let employer_to = kernel::dates::add_days(start, employer - 1).min(end);
    let tl = Timeline::load(ctx, &doc.org, &emp)?;
    if !tl.is_employed_on(start) || tl.employed_throughout(start, employer_to) {
        return Ok(None);
    }
    Ok(Some(Notice::on(
        N::SickEmployerDaysAfterDismissal,
        FieldError::new(
            SickLeaveHeader::F.employer_days.name(),
            "Частина перших днів коштом роботодавця припадає на час після звільнення: програма оплачує їх роботодавцем, бо право на допомогу виникло в період роботи (ч. 1 ст. 12 Закону № 1105-XIV); Порядок № 440 цього випадку не врегульовує (норму ще звіряємо)",
        ),
    )))
}

/// The causes of ч. 2 ст. 15 Закону № 1105-XIV whose benefit is paid «за весь період до відновлення
/// працездатності … незалежно від звільнення»: п. 1 (an illness or an injury not related to an
/// accident at work) and п. 7 (self-isolation, observation) of ч. 1 ст. 15. The right arises from
/// an insured event during employment, the day of dismissal included (ст. 12 ч. 1 абз. 2), and the
/// employer of the main place of work assigns and pays the benefit at the expense of the Pension
/// Fund (ст. 22 ч. 1, 3; ст. 26).
pub const PAID_AFTER_DISMISSAL: &[&str] = &["ILLNESS", "INJURY", "QUARANTINE"];

/// Whether a sick leave with this cause is still paid after dismissal ([`PAID_AFTER_DISMISSAL`]).
pub fn paid_after_dismissal(cause: &str) -> bool {
    PAID_AFTER_DISMISSAL.contains(&cause)
}

impl SickLeaveType {
    /// The fill calculation, with the warnings about the sum at the expense of the Pension Fund
    /// (the reasons with tone «warning» in its explanation:
    /// [`crate::payroll::calc::average::pfu_daily_rounded`], [`diia_min_wage_warning`]) and with
    /// what the calculation stamp keeps of its average ([`Based`]).
    fn preview_warned(
        ctx: &dyn engine::BoundedReads,
        doc: &mut Document,
    ) -> Result<Option<(Preview, Vec<Reason>, Based)>> {
        let f = SickLeaveHeader::F;
        let (Ok(Some(start)), Ok(Some(end))) =
            (doc.header.read(f.start_date), doc.header.read(f.end_date))
        else {
            return Ok(None);
        };
        if end < start {
            return Ok(None);
        }
        let Some(emp) = load_employee_opt(ctx, doc)? else {
            return Ok(None);
        };
        let cause = cause_code(doc)?;
        let profession = doc.header.read(f.isolation_profession)?;
        // Self-isolation is paid at the percentage set by law regardless of the tenure (ч. 2 ст. 17
        // Закону № 1105-XIV), so the percentage by tenure is not asked for.
        let isolation = match isolation_pay(ctx, Some(&emp), start, &cause, profession)? {
            IsolationPay::Percent {
                percent, source, ..
            } => Some((percent.value(), source)),
            IsolationPay::Tenure | IsolationPay::NoQuarantine { .. } => None,
        };
        // The percentage by tenure is derived ([`derive_percent`]). The cases of [`full_by_cause`]
        // get 100 % regardless of the tenure, which also overrides a percentage chosen by hand
        // before the cause or the flag was set.
        if isolation.is_none()
            && full_by_cause(doc)?
            && engine::meta::derived::is_manual(&doc.header, f.percent.name())
            && doc.header.read(f.percent)? != Some(SickPercent::Full)
        {
            let full = engine::typed::FieldValue::write_value(&SickPercent::Full);
            engine::meta::derived::set_manual_value(&mut doc.header, f.percent.name(), full);
        }
        let percent = match (&isolation, doc.header.read(f.percent)?) {
            (Some((p, _)), _) => Some(*p),
            (None, Some(p)) => Some(p.pay_percent(ctx, start)?.value()),
            (None, None) if full_pay::full_pay(ctx, &emp, start)? => {
                Some(SickPercent::Full.pay_percent(ctx, start)?.value())
            }
            (None, None) => None,
        };
        let short_tenure = doc.header.read(f.short_tenure)?.is_some_and(|b| b);
        // A continuation belongs to the case of its primary leave: it uses the base period of the
        // case (Порядок № 1266, п. 25) and the employer's first days of the case minus those the
        // leaves before it had (абз. 2 ч. 2 ст. 15 Закону № 1105-XIV). Under ч. 3, 4 ст. 15 Закону
        // № 1105-XIV care is paid for at most the days set by law, and a continuation gets the rest
        // of them. Until 2023, seasonal or temporary work had the limit of 75 days a year
        // (`calc::sick::sick_terms`).
        let terms =
            crate::payroll::calc::sick::sick_terms_of(ctx, doc, &emp, ((start, end), &cause))?;
        let case = terms.case;
        // Reads the history once: whether the employee had been employed for less than a calendar
        // month before the insured case, and the average of the base period of the case with the
        // gaps in its base. These give the warnings of the document and its refusal to post. The
        // same pass takes the fingerprint of the base (the calculation stamp).
        let date = doc.date;
        let (hired, result, based) = preview_inputs(ctx, doc, &emp, |i| {
            let result = i.order_1266(ctx, case.start, short_tenure)?;
            let hired = i.under_a_month(case.start);
            let based = Based {
                prints: i.base_print(result.average())?.into_iter().collect(),
                warnings: base_warnings(ctx, &result, hired, case.start, date)?,
                refusal: refusal(ctx, &result, hired, date)?,
            };
            Ok((hired, result, based))
        })?;
        // With less than a calendar month of employment (п. 27) no benefit is assigned: the sums
        // are zero, the absence is kept (the days are not paid as salary), and the warning says
        // where to enter the sum determined outside the program.
        if let Some(hired) = hired {
            doc.header.write(f.avg_daily, Amount::ZERO);
            doc.header.write(f.employer_amount, Amount::ZERO);
            doc.header.write(f.pfu_amount, Amount::ZERO);
            doc.totals.write(SickLeaveTotals::F.total, Amount::ZERO);
            return Ok(Some((
                Preview {
                    daily: Amount::ZERO,
                    note: under_a_month_text(ctx, hired, case.start, doc.date, false)?,
                },
                Vec::new(),
                based,
            )));
        }
        let avg = result.preliminary();
        let employer_days = terms.employer_days;
        let total = i64::from(calendar_days(start, end));
        let paid_to = terms.paid_to;
        // If no day is paid, the paid period is empty: it ends before the start.
        let (paid, paid_to) = match paid_to {
            Some(t) => (i64::from(calendar_days(start, t)), t),
            None => (0, start - Days::new(1)),
        };
        let employer = paid.min(employer_days);
        let pfu = paid - employer;
        // No percent — no sums: the days and the average are known ([`percent_missing`] refuses the
        // posting); any percent of no earnings is nothing.
        let percent = match percent {
            Some(p) => p,
            None if avg.daily.is_zero() => kernel::Percent::ZERO.value(),
            None => {
                let h = &mut doc.header;
                h.write(f.total_days, DayCount::new(total));
                h.write(f.employer_days, DayCount::new(employer));
                h.write(f.pfu_days, DayCount::new(pfu));
                h.write(f.benefit_unpaid_days, DayCount::new(total - paid));
                h.write(f.seasonal_year_limit, terms.year_limited);
                doc.totals.write(SickLeaveTotals::F.total, Amount::ZERO);
                let ex = ctx.explain();
                if ex.is_on() {
                    ex.put(|| Subject::field(f.avg_daily.name()), avg.shown_trace());
                }
                return Ok(Some((
                    Preview {
                        daily: avg.daily,
                        note: avg.explain(),
                    },
                    Vec::new(),
                    based,
                )));
            }
        };
        let employer_to = kernel::dates::add_days(start, employer.max(1) - 1);
        // Computes the amounts with their traces (rule `payroll.sick_pay`). Each month part is
        // `average × days × percent / 100`, rounded once; a part without days pays nothing and is
        // left out.
        let ex = ctx.explain();
        let percent_src = match &isolation {
            Some((_, src)) => Some(src.clone()),
            None if !doc.header.blank_at(f.percent) => {
                Some(Source::field(SickLeaveHeader::F.percent.name()))
            }
            None => None,
        };
        let (mut ce, mut cp) = (ex.calc(), ex.calc());
        // Splits the paid days of each payer by month. A part without days pays nothing and is left
        // out; nobody pays the days after `paid_to`.
        let (mut employer_months, mut pfu_months) = (Vec::new(), Vec::new());
        for (period, f, t) in split_by_month(start, paid_to) {
            let part_employer = if employer > 0 && f <= employer_to {
                i64::from(calendar_days(f, t.min(employer_to)))
            } else {
                0
            };
            if part_employer > 0 {
                employer_months.push((period, f, t.min(employer_to)));
            }
            if i64::from(calendar_days(f, t)) > part_employer {
                let from = if part_employer > 0 {
                    employer_to + Days::new(1)
                } else {
                    f
                };
                pfu_months.push((period, from, t));
            }
        }
        // Under ч. 3 ст. 17 Закону № 1105-XIV the benefit «в розрахунку на місяць» does not exceed
        // the maximum ESV base.
        let month_cap = crate::payroll::calc::average::benefit_month_cap(ctx, start)?;
        let pay = SickPay {
            percent: Percent::new(percent),
            percent_src: percent_src.as_ref(),
            month_cap: month_cap.as_ref(),
            paid: (start, paid_to),
        };
        let employer_parts = pay.employer_parts_t(&mut ce, &avg, &employer_months);
        let employer_by_month: Vec<(Period, Amount)> = employer_months
            .iter()
            .zip(&employer_parts)
            .map(|((p, _, _), v)| (*p, v.amount()))
            .collect();
        let fund = pay.pfu_parts_t(&mut cp, &avg, &pfu_months, &employer_by_month);
        let (pfu_parts, pfu_capped) = (fund.parts, fund.capped);
        // The part of the Pension Fund benefit that the monthly cap cut only because the employer's
        // days count towards it.
        let mut cc = ex.calc();
        let cut_parts: Vec<Val> = fund
            .employer_cut
            .iter()
            .map(|(within, after)| {
                let w = cc.amount("fundWithinCap", *within, Source::Input);
                let a = cc.amount("fundAfterCap", *after, Source::Input);
                cc.sub(&w, &a)
            })
            .collect();
        let employer_cut: Amount = fund.employer_cut.iter().map(|(w, a)| *w - *a).sum();
        let label = cause_label(&cause);
        let employer_v = sum_t(&mut ce, &employer_parts);
        let employer_v = if employer > 0 {
            ce.because(employer_v, || {
                Reason::new(r::SICK_EMPLOYER_DAYS)
                    .param("days", Value::days(employer))
                    .param("cause", Value::text(label))
            })
        } else {
            ce.note(|| Reason::new(r::SICK_FUND_FROM_FIRST_DAY).param("cause", Value::text(label)));
            employer_v
        };
        let pfu_v = sum_t(&mut cp, &pfu_parts);
        if employer > 0 {
            cp.note(|| Reason::new(r::SICK_FUND_DAYS).param("days", Value::days(pfu)));
        } else {
            cp.note(|| Reason::new(r::SICK_FUND_FROM_FIRST_DAY).param("cause", Value::text(label)));
        }
        if paid < total {
            cp.note(|| {
                crate::payroll::calc::sick::care_days_limit_reason(paid, label, total - paid)
            });
        }
        // Records the explanations of «Днів без оплати» and of the cut by the monthly cap.
        if paid < total {
            let mut cd = ex.calc();
            let all = cd.days("leaveDays", total, || Source::calendar(start, end));
            let paid_v = cd.days("paidDays", paid, || Source::calendar(start, paid_to));
            let unpaid = cd.sub(&all, &paid_v);
            let unpaid = cd.because(unpaid, || {
                crate::payroll::calc::sick::care_days_limit_reason(paid, label, total - paid)
            });
            ex.put(
                || Subject::field(f.benefit_unpaid_days.name()),
                cd.finish(rule::SICK_PAY, &unpaid),
            );
        }
        if !cut_parts.is_empty() {
            let cut_v = sum_t(&mut cc, &cut_parts);
            ex.put(
                || Subject::field(f.month_cap_employer_cut.name()),
                cc.finish(rule::SICK_PAY, &cut_v),
            );
        }
        let employer_amount = employer_v.amount();
        let pfu_amount = pfu_v.amount();
        // Collects the warnings about the sum of the заява-розрахунок. They appear in the
        // explanation of `pfuAmount`, the warnings of the document, the print form and «Дані для
        // заяви-розрахунку до ПФУ».
        let mut warnings = Vec::new();
        if !pfu_capped {
            // Not for a part that a cap reduced: the cap has its own warning
            // (`SICK_DIIA_CAP_SHARE_ROUNDED`).
            warnings.extend(crate::payroll::calc::average::pfu_daily_rounded(
                kernel::Exact::new(avg.daily_exact()),
                avg.daily,
                kernel::Percent::new(percent),
                pfu,
                pfu_amount,
            ));
        }
        if let Some(w) = diia_min_wage_warning(
            &avg,
            pfu_amount,
            || {
                preview_inputs(ctx, doc, &emp, |i| {
                    i.order_1266_diia_accrued(ctx, case.start, short_tenure)
                        .map(AverageResult::preliminary)
                })
            },
            |c, alt| {
                pay.pfu_parts_t(c, alt, &pfu_months, &employer_by_month)
                    .parts
            },
        )? {
            warnings.push(w);
        }
        for w in &warnings {
            let w = w.clone();
            cp.note(move || w);
        }
        let h = &mut doc.header;
        h.write(f.total_days, DayCount::new(total));
        h.write(f.employer_days, DayCount::new(employer));
        h.write(f.pfu_days, DayCount::new(pfu));
        h.write(f.benefit_unpaid_days, DayCount::new(total - paid));
        h.write(f.seasonal_year_limit, terms.year_limited);
        if employer_cut.is_positive() {
            h.write(f.month_cap_employer_cut, employer_cut);
        } else {
            h.unset(f.month_cap_employer_cut);
        }
        h.write(f.employer_amount, employer_amount);
        h.write(f.pfu_amount, pfu_amount);
        doc.totals
            .write(SickLeaveTotals::F.total, employer_amount + pfu_amount);
        ex.put(
            || Subject::field(f.employer_amount.name()),
            ce.finish(rule::SICK_PAY, &employer_v),
        );
        ex.put(
            || Subject::field(f.pfu_amount.name()),
            cp.finish(rule::SICK_PAY, &pfu_v),
        );
        if ex.is_on() {
            ex.put(|| Subject::field(f.avg_daily.name()), avg.shown_trace());
        }
        Ok(Some((
            Preview {
                daily: avg.daily,
                note: avg.explain(),
            },
            warnings,
            based,
        )))
    }
}

/// The fill of the form ([`DocumentType::fill`]) and the computation the check of a document paid
/// by an average repeats (`average_check`, `payroll.average_up_to_date`): one body over the
/// bounded reads.
pub(crate) fn compute(ctx: &dyn engine::BoundedReads, doc: &mut Document) -> Result<()> {
    let f = SickLeaveHeader::F;
    let h = &mut doc.header;
    h.unset(f.total_days);
    h.unset(f.employer_days);
    h.unset(f.pfu_days);
    h.unset(f.benefit_unpaid_days);
    h.unset(f.seasonal_year_limit);
    h.unset(f.month_cap_employer_cut);
    h.unset(f.avg_daily);
    h.unset(f.employer_amount);
    h.unset(f.pfu_amount);
    h.unset(f.calculation);
    match SickLeaveType::preview_warned(ctx, doc)? {
        Some((p, warnings, based)) => {
            doc.header.write(f.avg_daily, p.daily);
            doc.header.write(f.calculation, p.note);
            // The last write: the stamp is of the document filled.
            average_stamp::put(
                doc,
                based.prints,
                CalcWarnings {
                    base: based.warnings,
                    sums: pfu_notices(ctx, &warnings)?
                        .into_iter()
                        .map(Notice::into_field_error)
                        .collect(),
                    refusal: based.refusal,
                },
            )?;
        }
        None => average_stamp::clear(doc),
    }
    Ok(())
}

/// What the calculation stamp keeps of the average of a sick leave: the fingerprint of its base and
/// the warnings about its gaps ([`base_warnings`]).
struct Based {
    prints: Vec<serde_json::Value>,
    warnings: Vec<FieldError>,
    refusal: Option<FieldError>,
}

/// Why the sick leave is not posted: a month of its base is worked but not accrued yet. With less
/// than a calendar month of employment it is posted, without the benefit.
fn refusal(
    ctx: &dyn engine::BoundedReads,
    result: &AverageResult,
    hired: Option<NaiveDate>,
    date: NaiveDate,
) -> Result<Option<FieldError>> {
    if hired.is_some() {
        return Ok(None);
    }
    Ok(unaccrued_base_error(ctx, date, result, false)?
        .map(|text| FieldError::new(SickLeaveHeader::F.avg_daily.name(), text)))
}

/// The warnings on `avgDaily` about the base period of the average of a sick leave: its gaps and
/// employment of less than a calendar month. The open document and the stamp of its fill report the
/// same ones.
fn base_warnings(
    ctx: &dyn engine::BoundedReads,
    result: &AverageResult,
    hired: Option<NaiveDate>,
    start: NaiveDate,
    date: NaiveDate,
) -> Result<Vec<FieldError>> {
    let field = SickLeaveHeader::F.avg_daily.name();
    let mut w = result.gap_warnings(field);
    if let Some(hired) = hired {
        w.push(
            Notice::on(
                PayrollNotice::EmployedUnderAMonth,
                FieldError::new(field, under_a_month_text(ctx, hired, start, date, false)?),
            )
            .into_field_error(),
        );
    }
    Ok(w)
}

/// The warnings on `pfuAmount` about the sum at the expense of the Pension Fund, as the explanation
/// gives them: the catalogue notices for their reasons.
fn pfu_notices(ctx: &dyn engine::BoundedReads, warnings: &[Reason]) -> Result<Vec<Notice>> {
    let rule = ctx.app().calc_rule(rule::SICK_PAY);
    warnings
        .iter()
        .map(|w| {
            Ok(Notice::on(
                PayrollNotice::of_benefit_reason(w.code())?,
                FieldError::new(
                    SickLeaveHeader::F.pfu_amount.name(),
                    engine::explain::text::reason_text(w, rule),
                ),
            ))
        })
        .collect()
}

impl DocumentType for SickLeaveType {
    fn meta(&self) -> DocumentTypeMeta {
        let f = SickLeaveHeader::F;
        DocumentTypeMeta::of(
            doc_types::SICK_LEAVE,
            "Тимчасова непрацездатність",
            "Тимчасова непрацездатність",
        )
        .total_labels(&[engine::meta::total_labels::TOTAL])
        .number_prefix("ЛН-")
        .printable()
        .header_of::<SickLeaveHeader>()
        // Field groups. The employee and the cause are the sick leave itself and stay outside them;
        // the claim to ПФУ is filed after the payment, so its group comes last.
        .facet(
            "Підстава",
            &[
                f.certificate.name(),
                f.eln_formed_on.name(),
                f.continuation.name(),
                f.isolation_profession.name(),
                f.child_inpatient.name(),
                f.child_chernobyl.name(),
                f.care_exceptional.name(),
            ],
        )
        .facet(
            "Строки",
            &[
                f.start_date.name(),
                f.end_date.name(),
                f.total_days.name(),
                f.employer_days.name(),
                f.pfu_days.name(),
                f.benefit_unpaid_days.name(),
            ],
        )
        .facet(
            "Сума",
            &[
                f.percent.name(),
                f.tenure_months.name(),
                f.tenure_months12.name(),
                f.short_tenure.name(),
                f.avg_daily.name(),
                f.employer_amount.name(),
                f.pfu_amount.name(),
                f.calculation.name(),
            ],
        )
        .facet(
            "Заява до ПФУ",
            &[
                f.commission_date.name(),
                f.claim_date.name(),
                f.claim_ref.name(),
                f.funds_date.name(),
                f.payment_notice_date.name(),
            ],
        )
    }

    fn new_draft(
        &self,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        _b: Option<&Document>,
    ) -> Result<()> {
        doc.header.write(SickLeaveHeader::F.start_date, doc.date);
        Ok(())
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        compute(ctx, doc)
    }

    /// Warnings about the leave itself (bounded reads); [`Self::check_books`] checks the average
    /// and the other documents.
    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        let f = SickLeaveHeader::F;
        let Some(start) = doc.header.read(f.start_date)? else {
            return Ok(());
        };
        out.notices(short_tenure_warning(doc)?);
        out.notices(employer_days_after_dismissal_warning(ctx, doc, start)?);
        out.notices(care_days_limit_warning(ctx, doc, start)?);
        out.notices(month_cap_employer_warning(doc)?);
        let profession = doc.header.read(f.isolation_profession)?;
        let emp = load_employee_opt(ctx, doc)?;
        out.notices(tenure_percent_notice(ctx, doc, emp.as_ref(), start)?);
        match isolation_pay(ctx, emp.as_ref(), start, &cause_code(doc)?, profession)? {
            IsolationPay::Percent {
                warning: Some(w), ..
            } => {
                out.notice(Notice::on(
                    N::SickIsolationWithoutQuarantine,
                    FieldError::new(f.cause.name(), w),
                ));
            }
            IsolationPay::NoQuarantine { warning: w } => {
                out.notice(Notice::on(
                    N::SickIsolationTenurePercent,
                    FieldError::new(f.cause.name(), w),
                ));
            }
            IsolationPay::Percent { warning: None, .. } | IsolationPay::Tenure => {}
        }
        Ok(())
    }

    /// The average reads the accruals of the base period (other documents), so these checks belong
    /// to posting, not to the form. Before the write: the leave is not posted until the base period
    /// is accrued; with less than a calendar month of employment it is posted without the benefit
    /// (the absence is kept) rather than rejected. After the write, for a user's posting: the gaps
    /// of the base, the sum at the expense of the Pension Fund and «Розрахунок застарів». While the
    /// stamp of the fill stands, it gives these without reading the base again ([`average_stamp`]).
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase != Phase::Commit {
            return Ok(());
        }
        let f = SickLeaveHeader::F;
        let Some(start) = doc.header.read(f.start_date)? else {
            return Ok(());
        };
        let short_tenure = doc.header.read(f.short_tenure)?.is_some_and(|b| b);
        let stamped = average_stamp::stamped(doc, |p| stamp_stands(ctx, doc, p))?;
        if !out.shows_warnings() {
            let refused = match stamped {
                Some(w) => w.refusal,
                None => {
                    let Some(emp) = load_employee_opt(ctx, doc)? else {
                        return Ok(());
                    };
                    // The base period of the case (for a continuation, that of its primary leave).
                    let case = sick_case_of(ctx, doc, &emp.id, start, &cause_code(doc)?)?.start;
                    let (result, hired) = preview_inputs(ctx, doc, &emp, |i| {
                        Ok((
                            i.order_1266(ctx, case, short_tenure)?,
                            i.under_a_month(case),
                        ))
                    })?;
                    refusal(ctx, &result, hired, doc.date)?
                }
            };
            if let Some(e) = refused {
                out.error(e);
            }
            return Ok(());
        }
        // While the stamp of the fill stands, its warnings are shown as catalogue notices.
        match stamped.and_then(|w| PayrollNotice::of_messages(&[w.base, w.sums].concat())) {
            Some(notices) => {
                out.notices(notices);
            }
            None => {
                // The base period of the case (for a continuation, that of its primary leave).
                let case = match load_employee_opt(ctx, doc)? {
                    Some(emp) => sick_case_of(ctx, doc, &emp.id, start, &cause_code(doc)?)?.start,
                    None => start,
                };
                out.notices(crate::payroll::PayrollNotice::kept(average_gap_warning(
                    ctx,
                    doc,
                    f.avg_daily.name(),
                    |i| {
                        let result = i.order_1266(ctx, case, short_tenure)?;
                        base_warnings(ctx, &result, i.under_a_month(case), case, doc.date)
                    },
                )?)?);
                out.notices(pfu_warnings(ctx, doc)?);
            }
        }
        Ok(())
    }

    /// No movements: the monthly payroll of the month in which the leave is closed accrues the sick
    /// pay, with Дт 92… Кт 663 for the employer's days and Дт 378 Кт 663 for the rest, at the
    /// expense of the Pension Fund (ч. 1 і 3 ст. 22, ст. 26 Закону № 1105-XIV). `pfuAmount` is also
    /// the sum of the заява-розрахунок to the Fund.
    fn post(&self, _ctx: &PostingCtx<'_>, _doc: &Document) -> Result<MovementSet> {
        Ok(MovementSet::new())
    }
}

/// The cases paid 100 % regardless of the tenure by the cause itself: an accident at work and an
/// occupational disease (абз. 3 ч. 3 ст. 36 Закону № 1105-XIV) and the care of a child affected by
/// the Chornobyl catastrophe (п. 2 ч. 1 ст. 30 Закону № 796-XII).
fn full_by_cause(doc: &Document) -> Result<bool> {
    let cause = cause_code(doc)?;
    Ok(
        SickCause::of_code(&cause).is_some_and(SickCause::is_work_injury)
            || (cause == SickCause::ChildCare.code()
                && mark(doc, SickLeaveHeader::F.child_chernobyl)?),
    )
}

/// The code of the rule that derives «Відсоток оплати за стажем» ([`derive_percent`]).
pub(crate) const PERCENT_RULE: &str = "payroll.sickPercent";

/// What the document says when no percent of the sick pay has a ground.
pub(crate) const PERCENT_NEEDED: &str =
    "Вкажіть відсоток оплати за страховим стажем (ст. 17 Закону № 1105-XIV)";

/// Whether the sick leave lacks the percent of the tenure its sums need: a self-isolation has the
/// percent of the law ([`isolation_pay`]); the calculation without earnings (or with less than a
/// month of employment) gives nothing at any percent.
fn percent_missing(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<bool> {
    let f = SickLeaveHeader::F;
    let h = &doc.header;
    if h.read(f.percent)?.is_some() || h.read(f.avg_daily)?.is_some_and(Amount::is_zero) {
        return Ok(false);
    }
    let Some(start) = h.read(f.start_date)? else {
        return Ok(false);
    };
    let emp = load_employee_opt(ctx, doc)?;
    if let Some(emp) = &emp
        && full_pay::full_pay(ctx, emp, start)?
    {
        return Ok(false);
    }
    let profession = h.read(f.isolation_profession)?;
    let pay = isolation_pay(ctx, emp.as_ref(), start, &cause_code(doc)?, profession)?;
    Ok(!matches!(pay, IsolationPay::Percent { .. }))
}

/// The notice of a percent below the full pay with a blank card: it is of the tenure entered, and
/// the categories of п. 5 ч. 1 ст. 17 Закону № 1105-XIV the base does not keep are paid in full.
fn tenure_percent_notice(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    emp: Option<&crate::hr::Employee>,
    start: NaiveDate,
) -> Result<Option<Notice>> {
    let f = SickLeaveHeader::F.percent;
    let (Some(emp), Some(percent)) = (emp, doc.header.read(f)?) else {
        return Ok(None);
    };
    if emp.sick_percent.is_some()
        || percent == SickPercent::Full
        || full_pay::full_pay(ctx, emp, start)?
    {
        return Ok(None);
    }
    Ok(Some(Notice::on(
        N::SickPercentByTenure,
        f.error(format!(
            "{} % — за страховим стажем. Звірте стаж із реєстром застрахованих осіб. Пільговим категоріям (ветерани війни, члени сімей загиблих, постраждалі від Чорнобильської катастрофи 1–3 категорій, донори з правом на пільгу та ін.) належить 100 % незалежно від стажу (п. 5 ч. 1 ст. 17 Закону № 1105-XIV)",
            percent.code(),
        )),
    )))
}

/// Derives «Відсоток оплати за стажем». The first case that applies decides:
///
/// * a self-isolation that the law pays regardless of the tenure (ч. 2 ст. 17 Закону № 1105-XIV):
///   none, because the percentage by tenure is not asked for;
/// * a cause paid in full regardless of the tenure ([`full_by_cause`]): 100 %;
/// * an employee whose category the database knows ([`full_pay::full_pay`]: a specialist of a Дія
///   Сіті resident, a veteran, the Chornobyl catastrophe): 100 %, whatever the employee card says;
/// * the percentage from the employee card (a code of the same list);
/// * if that is blank, the percentage for the tenure entered in the person card
///   ([`offered_sick_percent`]), or nothing when the tenure is not known.
///
/// The percentage from the card is an offer: the tenure is that of the first day of the incapacity
/// (ч. 1 ст. 17), so a saved leave keeps the percentage it took even when the card changes.
pub(crate) fn derive_percent(
    ctx: &engine::ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Derived> {
    let f = SickLeaveHeader::F;
    let (Some(org), Some(date)) = (scope.org, scope.date) else {
        return Ok(Derived::Undecided);
    };
    let mut view = Document::new(scope.form, org, date);
    if let Some(id) = scope.id {
        view.id = id;
    }
    view.header = scope.header.clone();
    let reads: &dyn engine::BoundedReads = ctx;
    // saturate(input): a blank or malformed date in a draft derives nothing; the field check
    // reports it
    let start = view.header.read(f.start_date).ok().flatten();
    let emp = load_employee_opt(reads, &view)?;
    if let Some(start) = start {
        // saturate(input): a malformed profession of a draft is none; the check of the field reports it
        let profession = view.header.read(f.isolation_profession).ok().flatten();
        if let IsolationPay::Percent { .. } =
            isolation_pay(reads, emp.as_ref(), start, &cause_code(&view)?, profession)?
        {
            return Ok(Derived::Value(serde_json::Value::Null));
        }
    }
    let value = |p: SickPercent| engine::typed::FieldValue::write_value(&p);
    if full_by_cause(&view)? {
        return Ok(Derived::Value(value(SickPercent::Full)));
    }
    let Some(emp) = emp else {
        return Ok(Derived::Undecided);
    };
    if let Some(start) = start
        && full_pay::full_pay(reads, &emp, start)?
    {
        return Ok(Derived::Offer(value(SickPercent::Full)));
    }
    let percent = match (emp.sick_percent, start) {
        (Some(p), _) => Some(p.value().normalize().to_string()),
        (None, Some(start)) => offered_sick_percent(ctx, &emp, start)?.map(|p| p.to_string()),
        (None, None) => None,
    };
    Ok(match percent.and_then(|p| SickPercent::parse(&p)) {
        Some(p) => Derived::Offer(value(p)),
        None => Derived::Undecided,
    })
}

/// The invariants of the sick leave (`engine::typed::DocInvariants`): the absence checked against
/// the employment and the other absences, the insurance tenure, and the days after dismissal. The
/// shared checks (`check_absence` and [`check_tenure`]; the maternity leave has the same tenure
/// fields) read the document itself, with the start and end dates strictly.
impl DocInvariants for SickLeave {
    type Reading = DocDraft<SickLeave>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        check_absence(ctx, &doc.doc, errors, false)?;
        check_tenure(&doc.doc, errors)?;
        let f = SickLeaveHeader::F;
        if percent_missing(ctx, &doc.doc)? {
            errors.push(f.percent.error(PERCENT_NEEDED));
        }
        if let (Some(emp), Some(end)) = (load_employee_opt(ctx, &doc.doc)?, doc.header.end_date) {
            let tl = Timeline::load(ctx, &doc.doc.org, &emp)?;
            // A sick leave that began during employment and continues after dismissal is paid in
            // full for an illness, an injury or a self-isolation (ч. 2 ст. 15 Закону № 1105-XIV:
            // «незалежно від звільнення»). For other causes the law gives no such right, so the
            // days after dismissal are not paid.
            if let Some(start) = doc.header.start_date
                && tl.is_employed_on(start)
                && !tl.employed_throughout(start, end)
                && !paid_after_dismissal(&cause_code(&doc.doc)?)
            {
                errors.push(f.end_date.error(
                    "Лікарняний триває після звільнення, а дні після звільнення оплачуються лише при хворобі, травмі, самоізоляції чи обсервації (ч. 2 ст. 15 Закону № 1105-XIV, «незалежно від звільнення» — лише для п. 1 і 7 ч. 1 ст. 15). Вкажіть датою закінчення день звільнення",
                ));
            }
        }
        Ok(())
    }
}

/// Registers the document type and its print forms.
pub fn register(m: &mut ModuleBuilder<'_>) {
    // Registers the rule that derives the percentage by tenure.
    m.derive_rule(PERCENT_RULE, std::sync::Arc::new(derive_percent));
    m.document(SickLeaveType)
        .print(print::sick_leave_calc::SickLeaveCalc)
        .typed::<SickLeave>()
        .invariants()
        // Legally posted without records (a source document of the payroll calculation: the accrual
        // writes its records): `engine.posted_has_movements`.
        .legal_path("engine.posted_has_movements");
    m.contribute::<engine::access::Grants>(SICK_LEAVE_TO_PAYROLL_ACCOUNTANT);
}

/// «Тимчасова непрацездатність» is in «Кадри», but the payroll accountant enters it, as in BAS: by
/// design, the role «Бухгалтер із зарплати» (`payroll_work` + `hr_view`) creates, posts and prints
/// it.
const SICK_LEAVE_TO_PAYROLL_ACCOUNTANT: engine::access::Grant = engine::access::Grant::into_role(
    engine::access::roles::PAYROLL_ACCOUNTANT,
    &[engine::access::Part::doc::<SickLeave>(
        engine::access::Level::Work,
    )],
);

/// Whether the fingerprints in the document's stamp still match the current data of its employee
/// ([`AverageInputs::stands`]; [`history_bound`] sets the history the document reads). A
/// continuation never uses its stamp, because its insured case (the base period, the employer's
/// days) comes from its primary leave, another document that the digest of this one does not cover.
fn stamp_stands(
    ctx: &dyn PostingReads,
    doc: &Document,
    prints: &[serde_json::Value],
) -> Result<bool> {
    if mark(doc, SickLeaveHeader::F.continuation)? {
        return Ok(false);
    }
    match doc.header.read(SickLeaveHeader::F.employee)? {
        Some(e) => AverageInputs::stands(
            ctx,
            &doc.org,
            e,
            history_bound(doc),
            Some(AnyDocRef(doc.id)),
            prints,
        ),
        None => Ok(false),
    }
}
