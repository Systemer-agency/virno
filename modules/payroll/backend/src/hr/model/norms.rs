//! Statutory norms for HR records: dated data, read as of the date they apply to. Their built-in
//! versions are in the area's data file (`norms/hr.yaml`); when the law changes, the user may add a
//! new value from a date (`norms.versions.set`). A read takes no fallback value: a norm that did
//! not exist before its law is declared «не діє» (`or_not_in_force`), and its reader handles the
//! case without the right. Any other norm with no version on the date is the error «Норму … не
//! задано».

pub const ANNUAL_LEAVE_DAYS: &str = "hr.annual_leave_days";
pub const ANNUAL_LEAVE_DAYS_MINOR: &str = "hr.annual_leave_days_minor";
pub const ANNUAL_LEAVE_DAYS_DISABLED_1_2: &str = "hr.annual_leave_days_disabled_1_2";
pub const ANNUAL_LEAVE_DAYS_DISABLED_3: &str = "hr.annual_leave_days_disabled_3";
pub const CHILDREN_LEAVE_DAYS: &str = "hr.children_leave_days";
pub const CHILDREN_LEAVE_MAX_TOTAL: &str = "hr.children_leave_max_total";
pub const IRREGULAR_LEAVE_MAX_DAYS: &str = "hr.irregular_leave_max_days";
pub const UNPAID_AGREEMENT_MAX_DAYS: &str = "hr.unpaid_agreement_max_days";
pub const UNPAID_LEAVE_MARTIAL_MAX_DAYS: &str = "hr.unpaid_leave_martial_max_days";
pub const MARTIAL_ANNUAL_CAP_DAYS: &str = "hr.martial_annual_cap_days";
/// The additional Chornobyl leave in calendar days (14 working days, Закон № 796-XII).
pub const CHORNOBYL_LEAVE_DAYS: &str = "hr.chornobyl_leave_days";
pub const UNPAID_COUNTED_DAYS: &str = "hr.vacation_unpaid_counted_days";
/// The additional leave of ст. 16-2 Закону «Про відпустки» (учасники бойових дій та ін.), calendar
/// days a year.
pub const VETERAN_LEAVE_DAYS: &str = "hr.veteran_leave_days";
/// Unpaid creative leave for creative activity (Умови № 45 п. 2 абз. 5): at most this many calendar
/// days in a calendar year. There is no value before 26.02.2022, which means no limit.
pub const CREATIVE_ACTIVITY_LEAVE_MAX_DAYS: &str = "hr.creative_activity_leave_max_days";
pub const PROBATION_MAX_MONTHS: &str = "hr.probation_max_months";
pub const PROBATION_MAX_MONTHS_UNION: &str = "hr.probation_max_months_union";
pub const PROBATION_MAX_MONTHS_WORKERS: &str = "hr.probation_max_months_workers";
pub const DISCIPLINARY_APPLY_MONTHS: &str = "hr.disciplinary_apply_months";
pub const DISCIPLINARY_MAX_MONTHS: &str = "hr.disciplinary_max_months";
pub const DISCIPLINARY_VALIDITY_MONTHS: &str = "hr.disciplinary_validity_months";
/// The age in the year of which a man is taken on the military registration of conscripts.
pub const MILITARY_AGE_FROM: &str = "hr.military_registration_age_from";
/// The age limit of the reserve (of its second class): a person who reaches it is removed from
/// military registration.
pub const MILITARY_AGE_LIMIT: &str = "hr.military_reserve_age_limit";

/// The typed keys of the HR parameters: the type of each value and the description that
/// `norms.list` shows and `norms.versions.set` checks (a whole number, a decimal or a code).
pub mod keys {
    use engine::norms::keys::{Norm, def};
    use engine::norms::{
        Multiple, NormChoice, NormColumn, NormKind, NormList, NormRow, NormSwitch, NormUnit,
        NormVariant, NormVariants, NotInForce,
    };
    use kernel::{Days, Hours, Percent};

    /// A number of calendar days.
    const fn days(code: &'static str, label: &'static str) -> Norm<Days> {
        Norm::days(def(code, label, NormKind::Integer, None))
    }

    /// A whole number of months or years (a term of the law, an age).
    const fn count(code: &'static str, label: &'static str) -> Norm<u32> {
        Norm::count(def(code, label, NormKind::Integer, None))
    }

    pub const ANNUAL_LEAVE_DAYS: Norm<Days> = days(
        super::ANNUAL_LEAVE_DAYS,
        "Щорічна основна відпустка, календарних днів",
    );
    pub const ANNUAL_LEAVE_DAYS_MINOR: Norm<Days> = days(
        super::ANNUAL_LEAVE_DAYS_MINOR,
        "Щорічна основна відпустка особам до 18 років, календарних днів",
    );
    pub const ANNUAL_LEAVE_DAYS_DISABLED_1_2: Norm<Days> = days(
        super::ANNUAL_LEAVE_DAYS_DISABLED_1_2,
        "Щорічна основна відпустка особам з інвалідністю I і II груп, календарних днів",
    );
    pub const ANNUAL_LEAVE_DAYS_DISABLED_3: Norm<Days> = days(
        super::ANNUAL_LEAVE_DAYS_DISABLED_3,
        "Щорічна основна відпустка особам з інвалідністю III групи, календарних днів",
    );
    pub const CHILDREN_LEAVE_DAYS: Norm<Days> = days(
        super::CHILDREN_LEAVE_DAYS,
        "Відпустка працівникам, які мають дітей, календарних днів",
    );
    /// No version before 01.03.2003: the law then set no limit when several grounds applied.
    pub const CHILDREN_LEAVE_MAX_TOTAL: Norm<Days, NotInForce> = days(
        super::CHILDREN_LEAVE_MAX_TOTAL,
        "Відпустка працівникам, які мають дітей, за кількох підстав — не більше, календарних днів",
    )
    .or_not_in_force();
    pub const IRREGULAR_LEAVE_MAX_DAYS: Norm<Days> = days(
        super::IRREGULAR_LEAVE_MAX_DAYS,
        "Відпустка за ненормований робочий день — до, календарних днів",
    );
    pub const UNPAID_AGREEMENT_MAX_DAYS: Norm<Days> = days(
        super::UNPAID_AGREEMENT_MAX_DAYS,
        "Відпустка без збереження зарплати за згодою сторін — не більше на рік, календарних днів",
    );
    /// No version before 19.07.2022 (ч. 4 ст. 12 Закону № 2136-IX): there is no right to this
    /// leave.
    pub const UNPAID_LEAVE_MARTIAL_MAX_DAYS: Norm<Days, NotInForce> = days(
        super::UNPAID_LEAVE_MARTIAL_MAX_DAYS,
        "Відпустка без збереження зарплати під час воєнного стану (ч. 4 ст. 12 Закону № 2136-IX), календарних днів",
    )
    .or_not_in_force();
    /// No version before 24.03.2022 (Закон № 2136-IX): annual vacation is not limited.
    pub const MARTIAL_ANNUAL_CAP_DAYS: Norm<Days, NotInForce> = days(
        super::MARTIAL_ANNUAL_CAP_DAYS,
        "Обмеження щорічної основної відпустки під час воєнного стану, календарних днів",
    )
    .or_not_in_force();
    pub const CHORNOBYL_LEAVE_DAYS: Norm<Days> = days(
        super::CHORNOBYL_LEAVE_DAYS,
        "Додаткова відпустка постраждалим від Чорнобильської катастрофи, календарних днів",
    );
    /// No version before 06.06.2015 (Закон № 426-VIII): there is no right to this leave.
    pub const VETERAN_LEAVE_DAYS: Norm<Days, NotInForce> = days(
        super::VETERAN_LEAVE_DAYS,
        "Додаткова відпустка учасникам бойових дій та іншим категоріям (ст. 16-2 Закону «Про відпустки»), календарних днів на рік",
    )
    .or_not_in_force();
    /// No version before 26.02.2022: there is no limit per calendar year.
    pub const CREATIVE_ACTIVITY_LEAVE_MAX_DAYS: Norm<Days, NotInForce> = days(
        super::CREATIVE_ACTIVITY_LEAVE_MAX_DAYS,
        "Творча відпустка для провадження творчої діяльності — не більше протягом календарного року, календарних днів",
    )
    .or_not_in_force();
    pub const UNPAID_COUNTED_DAYS: Norm<Days> = days(
        super::UNPAID_COUNTED_DAYS,
        "Відпустка без збереження зарплати, що зараховується до стажу для щорічної відпустки, календарних днів",
    );
    pub const PROBATION_MAX_MONTHS: Norm<u32> = count(
        super::PROBATION_MAX_MONTHS,
        "Випробування — не більше, місяців",
    );
    pub const PROBATION_MAX_MONTHS_UNION: Norm<u32> = count(
        super::PROBATION_MAX_MONTHS_UNION,
        "Випробування за погодженням з профспілкою — не більше, місяців",
    );
    pub const PROBATION_MAX_MONTHS_WORKERS: Norm<u32> = count(
        super::PROBATION_MAX_MONTHS_WORKERS,
        "Випробування для робітників — не більше, місяців",
    );
    pub const DISCIPLINARY_APPLY_MONTHS: Norm<u32> = count(
        super::DISCIPLINARY_APPLY_MONTHS,
        "Дисциплінарне стягнення — не пізніше з дня виявлення проступку, місяців",
    );
    pub const DISCIPLINARY_MAX_MONTHS: Norm<u32> = count(
        super::DISCIPLINARY_MAX_MONTHS,
        "Дисциплінарне стягнення — не пізніше з дня вчинення проступку, місяців",
    );
    pub const DISCIPLINARY_VALIDITY_MONTHS: Norm<u32> = count(
        super::DISCIPLINARY_VALIDITY_MONTHS,
        "Строк дії дисциплінарного стягнення, місяців",
    );
    pub const MILITARY_AGE_FROM: Norm<u32> = count(
        super::MILITARY_AGE_FROM,
        "Вік, у рік досягнення якого беруть на військовий облік призовників, років",
    );
    /// Before 01.04.2014 it is «не діє»: the age limit depended on the rank (ст. 28 Закону
    /// № 2232-XII у ред. до 01.04.2014), so a single number cannot describe the norm
    /// ([`MILITARY_AGE_LIMIT_BEFORE_2014`]).
    pub const MILITARY_AGE_LIMIT: Norm<u32, NotInForce> = count(
        super::MILITARY_AGE_LIMIT,
        "Граничний вік перебування в запасі, років",
    )
    .or_not_in_force();
    /// What the program says about the reserve age limit before 01.04.2014, when
    /// [`MILITARY_AGE_LIMIT`] is not in force.
    pub const MILITARY_AGE_LIMIT_BEFORE_2014: &str = "До 01.04.2014 граничний вік перебування в запасі залежав від військового звання (ст. 28 Закону «Про військовий обов'язок і військову службу»: від 40 до 65 років). Програма його не визначає: позначте зняття з військового обліку за віком вручну.";

    /// Reservation: the employee's minimum salary, as a multiple of МЗП (абз. 3 п. 8 Порядку № 76).
    /// No version before 01.12.2024: there is no salary threshold.
    pub const RESERVATION_SALARY_MULT: Norm<Multiple, NotInForce> = Norm::multiple(def(
        "hr.reservation_salary_mult",
        "Бронювання: мінімальна зарплата працівника, кількість МЗП",
        engine::norms::NUMBER,
        None,
    ))
    .or_not_in_force();
    /// Reservation: the average salary at the enterprise, as a multiple of МЗП (абз. 3 пп. 6 п. 2
    /// Критеріїв). No version before 23.11.2024: there is no average salary criterion.
    pub const RESERVATION_AVG_SALARY_MULT: Norm<Multiple, NotInForce> = Norm::multiple(def(
        "hr.reservation_avg_salary_mult",
        "Бронювання: середня зарплата підприємства, кількість МЗП",
        engine::norms::NUMBER,
        None,
    ))
    .or_not_in_force();
    /// Deadline for notifying the ТЦК of a hire or a dismissal (Порядок № 1487, п. 34 абз. 5;
    /// before 05.01.2023, Порядок № 921).
    pub const TCK_NOTICE_DAYS: Norm<Days> = days(
        "hr.tck_notice_days",
        "Строк повідомлення ТЦК про прийняття або звільнення, днів",
    );
    /// The maximum age of the е-ВОД at hiring (Порядок № 1487 зі змінами постанови № 812). No
    /// version before 27.06.2026: there is no requirement on the age of the document.
    pub const VOD_MAX_AGE_HOURS: Norm<Hours, NotInForce> = Norm::hours(def(
        "hr.vod_max_age_hours",
        "Максимальна давність е-ВОД під час працевлаштування, годин",
        NormKind::Integer,
        None,
    ))
    .or_not_in_force();

    /// Deadline for reconciling military registration data with the ТЦК, as `ММ-ДД` (п. 46 Порядку
    /// № 1487 у ред. постанови № 812). No version before 27.06.2026: there is no fixed date within
    /// the year.
    pub const RECONCILIATION_DEADLINE: Norm<String, NotInForce> = Norm::code_value(def(
        "hr.military_reconciliation_deadline",
        "Строк звіряння даних військового обліку з ТЦК, ММ-ДД (п. 46 Порядку № 1487)",
        NormKind::Code,
        None,
    ))
    .or_not_in_force();

    /// A whole number of hours (a norm of the working time).
    const fn hours(code: &'static str, label: &'static str) -> Norm<Hours> {
        Norm::hours(def(code, label, NormKind::Integer, None))
    }

    // ---- the working time (КЗпП, Закон № 2136-IX) -------------------------------------------

    /// Maximum normal working time, in hours per week (ч. 1 ст. 50 КЗпП).
    pub const WEEK_HOURS_NORMAL: Norm<Hours> = hours(
        "hr.week_hours_normal",
        "Нормальна тривалість робочого часу — не більше, годин на тиждень (ч. 1 ст. 50 КЗпП)",
    );
    /// Under martial law the normal working time may be increased to this many hours per week (ч. 1
    /// ст. 6 Закону № 2136-IX). No version before 24.03.2022: there is no increase.
    /// [`MARTIAL_WEEK_HOURS_SCOPE`] says who may work that long; the condition «діє воєнний стан»
    /// is the norm `martial_law`.
    pub const MARTIAL_WEEK_HOURS_MAX: Norm<Hours, NotInForce> = hours(
        "hr.martial_week_hours_max",
        "Робочий час під час воєнного стану — не більше, годин на тиждень (ч. 1 ст. 6 Закону № 2136-IX)",
    )
    .or_not_in_force();
    /// Maximum daily working hours in a six-day week with a 40-hour norm (ч. 2 ст. 52 КЗпП).
    pub const SIX_DAY_WEEK_DAY_HOURS_MAX: Norm<Hours> = hours(
        "hr.six_day_week_day_hours_max",
        "Шестиденний робочий тиждень (40 годин): тривалість щоденної роботи — не більше, годин (ч. 2 ст. 52 КЗпП)",
    );
    /// The beginning of the night time, the hour of the day (ч. 3 ст. 54 КЗпП: «з 10 години
    /// вечора»).
    pub const NIGHT_FROM_HOUR: Norm<u32> = count(
        "hr.night_from_hour",
        "Нічний час — з години доби (ч. 3 ст. 54 КЗпП)",
    );
    /// The end of the night time, the hour of the day (ч. 3 ст. 54 КЗпП: «до 6 години ранку»).
    pub const NIGHT_TO_HOUR: Norm<u32> = count(
        "hr.night_to_hour",
        "Нічний час — до години доби (ч. 3 ст. 54 КЗпП)",
    );
    /// The rest between shifts must be at least this many times the length of the previous shift
    /// (ч. 1 ст. 59 КЗпП).
    pub const REST_BETWEEN_SHIFTS_MULT: Norm<Multiple> = Norm::multiple(def(
        "hr.rest_between_shifts_mult",
        "Перерва між змінами — не менше, кратність тривалості попередньої зміни (ч. 1 ст. 59 КЗпП)",
        engine::norms::NUMBER,
        None,
    ));

    /// Who may work up to [`MARTIAL_WEEK_HOURS_MAX`] under martial law (ч. 1 ст. 6 Закону
    /// № 2136-IX).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum MartialWeekHoursScope {
        /// All the workers (the first redaction, from 24.03.2022).
        All,
        /// Only workers at critical infrastructure objects (ред. Закону № 2352-IX, from
        /// 19.07.2022).
        CriticalInfrastructure,
    }

    impl NormVariants for MartialWeekHoursScope {
        const VARIANTS: &'static [NormVariant] = &[
            NormVariant {
                code: "ALL",
                label: "усі працівники",
            },
            NormVariant {
                code: "CRITICAL_INFRASTRUCTURE",
                label: "працівники об'єктів критичної інфраструктури",
            },
        ];

        fn of_code(code: &str) -> Option<Self> {
            match code {
                "ALL" => Some(MartialWeekHoursScope::All),
                "CRITICAL_INFRASTRUCTURE" => Some(MartialWeekHoursScope::CriticalInfrastructure),
                _ => None,
            }
        }
    }

    /// The group of workers whose working time may be increased under martial law. Before
    /// 24.03.2022 it is «не діє»: nobody has increased working time (Закон № 2136-IX).
    pub const MARTIAL_WEEK_HOURS_SCOPE: NormChoice<MartialWeekHoursScope, NotInForce> =
        NormChoice::new(def(
            "hr.martial_week_hours_scope",
            "Робочий час до 60 годин під час воєнного стану — коло працівників (ч. 1 ст. 6 Закону № 2136-IX)",
            NormKind::Code,
            None,
        ))
        .or_not_in_force();

    // ---- vacations (Закон «Про відпустки») ---------------------------------------------------

    /// Minimum length of one of the parts of annual leave, in calendar days (ч. 1 ст. 12).
    pub const VACATION_MAIN_PART_MIN_DAYS: Norm<Days> = days(
        "hr.vacation_main_part_min_days",
        "Основна безперервна частина щорічної відпустки — не менше, календарних днів (ч. 1 ст. 12 Закону «Про відпустки»)",
    );
    /// Annual leave for the first working year comes after this many months of continuous work
    /// (ч. 5 ст. 10).
    pub const VACATION_FIRST_YEAR_MONTHS: Norm<u32> = count(
        "hr.vacation_first_year_months",
        "Щорічна відпустка за перший робочий рік — після місяців безперервної роботи (ч. 5 ст. 10 Закону «Про відпустки»)",
    );
    /// The start date of a scheduled leave is announced at least this many days in advance (ч. 11
    /// ст. 10): the lowest value of the policy option.
    pub const VACATION_NOTICE_MIN_DAYS: Norm<Days> = days(
        "hr.vacation_notice_min_days",
        "Повідомлення про початок відпустки за графіком — не пізніше ніж за, днів (ст. 10 Закону «Про відпустки»)",
    );
    /// The age below which the annual basic leave is 31 calendar days, in years (ч. 8 ст. 6).
    pub const ANNUAL_LEAVE_MINOR_AGE: Norm<u32> = count(
        "hr.annual_leave_minor_age",
        "Щорічна відпустка 31 день — особам віком до, років (ч. 8 ст. 6 Закону «Про відпустки»)",
    );
    /// Leave for employees with children: the children must be under this age, in years (ч. 1
    /// ст. 19).
    pub const CHILDREN_LEAVE_CHILD_AGE: Norm<u32> = count(
        "hr.children_leave_child_age",
        "Відпустка працівникам, які мають дітей: вік дітей — до, років (ч. 1 ст. 19 Закону «Про відпустки»)",
    );
    /// A child is a person under this age, in years (ст. 1 Закону «Про охорону дитинства»), since
    /// the «дитина з інвалідністю» of ст. 184 КЗпП and of ч. 1 ст. 19 Закону «Про відпустки» names
    /// no age.
    pub const CHILD_AGE: Norm<u32> = count(
        "hr.child_age",
        "Дитина (дитина з інвалідністю) — особа віком до, років (ст. 1 Закону «Про охорону дитинства»)",
    );
    /// Maximum annual additional leave for work in harmful and hard conditions, in calendar days
    /// (ст. 7).
    pub const HAZARD_LEAVE_MAX_DAYS: Norm<Days> = days(
        "hr.hazard_leave_max_days",
        "Щорічна додаткова відпустка за роботу із шкідливими і важкими умовами праці — до, календарних днів (ст. 7 Закону «Про відпустки»)",
    );
    /// Maximum annual additional leave for the special nature of the work, in calendar days (п. 1
    /// ч. 1 ст. 8).
    pub const SPECIAL_LEAVE_MAX_DAYS: Norm<Days> = days(
        "hr.special_leave_max_days",
        "Щорічна додаткова відпустка за особливий характер праці — до, календарних днів (п. 1 ч. 1 ст. 8 Закону «Про відпустки»)",
    );

    /// Who has the additional leave of ст. 19 Закону «Про відпустки».
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum ChildrenLeaveScope {
        /// A woman (a father only if he raises the children without the mother): the wording of the
        /// law before 09.05.2021.
        Mother,
        /// One of the parents (Закон № 1401-IX, from 09.05.2021).
        EitherParent,
    }

    impl NormVariants for ChildrenLeaveScope {
        const VARIANTS: &'static [NormVariant] = &[
            NormVariant {
                code: "MOTHER",
                label: "жінка (батько — якщо виховує дітей без матері)",
            },
            NormVariant {
                code: "EITHER_PARENT",
                label: "один з батьків",
            },
        ];

        fn of_code(code: &str) -> Option<Self> {
            match code {
                "MOTHER" => Some(ChildrenLeaveScope::Mother),
                "EITHER_PARENT" => Some(ChildrenLeaveScope::EitherParent),
                _ => None,
            }
        }
    }

    /// Who may take the leave of ст. 19 Закону «Про відпустки».
    pub const CHILDREN_LEAVE_SCOPE: NormChoice<ChildrenLeaveScope> = NormChoice::new(def(
        "hr.children_leave_scope",
        "Відпустка працівникам, які мають дітей, — коло осіб (ч. 1 ст. 19 Закону «Про відпустки»)",
        NormKind::Code,
        None,
    ));

    // ---- hire, transfer, dismissal (КЗпП) ----------------------------------------------------

    /// Вік, з якого можна прийняти на роботу учня для легкої роботи за згодою батьків, років
    /// (ч. 3 ст. 188 КЗпП): the lowest age of a hire.
    pub const HIRE_MIN_AGE_STUDENT: Norm<u32> = count(
        "hr.hire_min_age_student",
        "Прийняття на роботу учнів для легкої роботи — з віку, років (ч. 3 ст. 188 КЗпП)",
    );
    /// Випробування не встановлюється для осіб, які не досягли, років (ч. 3 ст. 26 КЗпП).
    pub const PROBATION_MINOR_AGE: Norm<u32> = count(
        "hr.probation_minor_age",
        "Випробування не встановлюється для осіб віком до, років (ч. 3 ст. 26 КЗпП)",
    );
    /// No probation is set for a fixed-term labour contract of up to this many months inclusive
    /// (ч. 3 ст. 26 КЗпП). No version before 12.06.2016: there is no such ground.
    pub const PROBATION_FIXED_TERM_MAX_MONTHS: Norm<u32, NotInForce> = count(
        "hr.probation_fixed_term_max_months",
        "Випробування не встановлюється за строковим договором строком до, місяців (ч. 3 ст. 26 КЗпП)",
    )
    .or_not_in_force();
    /// Maximum term of a temporary transfer without the employee's consent, in months (ч. 2 ст. 33
    /// КЗпП).
    pub const TEMP_TRANSFER_NO_CONSENT_MAX_MONTHS: Norm<u32> = count(
        "hr.temp_transfer_no_consent_max_months",
        "Тимчасове переведення без згоди працівника — на строк до, місяців (ч. 2 ст. 33 КЗпП)",
    );
    /// Under martial law the term limit on a temporary transfer without consent does not apply
    /// (ч. 1 ст. 3 Закону № 2136-IX); the condition «діє воєнний стан» is the norm `martial_law`.
    pub const TEMP_TRANSFER_LIMIT_SUSPENDED: NormSwitch = NormSwitch::new(def(
        "hr.temp_transfer_limit_suspended",
        "Межа строку тимчасового переведення без згоди не застосовується під час воєнного стану (ч. 1 ст. 3 Закону № 2136-IX)",
        NormKind::Integer,
        None,
    ));
    /// Under martial law work is not shortened on the day before a public holiday (ч. 6 ст. 6
    /// Закону № 2136-IX: «не застосовуються норми статті 53»); the condition «діє воєнний стан» is
    /// the norm `martial_law` (the production calendar).
    pub const PRE_HOLIDAY_SHORTENING_SUSPENDED: NormSwitch = NormSwitch::new(def(
        "hr.pre_holiday_shortening_suspended",
        "Скорочення роботи напередодні святкового дня (ст. 53 КЗпП) не застосовується під час воєнного стану (ч. 6 ст. 6 Закону № 2136-IX)",
        NormKind::Integer,
        None,
    ));
    /// A change of the essential conditions of work is announced at least this many months in
    /// advance (ч. 3 ст. 32 КЗпП).
    pub const ESSENTIAL_CONDITIONS_NOTICE_MONTHS: Norm<u32> = count(
        "hr.essential_conditions_notice_months",
        "Повідомлення про зміну істотних умов праці — не пізніше ніж за, місяців (ч. 3 ст. 32 КЗпП)",
    );
    /// How the employee is notified of a change of the essential conditions of work (ч. 3 ст. 32
    /// КЗпП) and of a change of pay for the worse (ст. 103 КЗпП).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum WorkingConditionsNotice {
        /// Not later than two months before (ч. 3 ст. 32, ст. 103 КЗпП).
        TwoMonths,
        /// Not applied (ч. 2 ст. 3 Закону № 2136-IX, the first redaction, 24.03–18.07.2022).
        NotRequired,
        /// Not later than the introduction (ч. 2 ст. 3 Закону № 2136-IX у ред. № 2352-IX).
        BeforeIntroduction,
    }
    impl NormVariants for WorkingConditionsNotice {
        const VARIANTS: &'static [NormVariant] = &[
            NormVariant {
                code: "TWO_MONTHS",
                label: "не пізніше ніж за два місяці",
            },
            NormVariant {
                code: "NOT_REQUIRED",
                label: "не застосовується",
            },
            NormVariant {
                code: "BEFORE_INTRODUCTION",
                label: "не пізніш як до запровадження",
            },
        ];
        fn of_code(code: &str) -> Option<Self> {
            match code {
                "TWO_MONTHS" => Some(WorkingConditionsNotice::TwoMonths),
                "NOT_REQUIRED" => Some(WorkingConditionsNotice::NotRequired),
                "BEFORE_INTRODUCTION" => Some(WorkingConditionsNotice::BeforeIntroduction),
                _ => None,
            }
        }
    }
    /// Notice to the employee of a change of the essential conditions of work and of worse terms of
    /// pay (ч. 3 ст. 32, ст. 103 КЗпП; ч. 2 ст. 3 Закону № 2136-IX). The versions that come from
    /// that Law apply while martial law lasts, which is the norm `martial_law`
    /// ([`working_conditions_notice`]).
    pub const WORKING_CONDITIONS_NOTICE: NormChoice<WorkingConditionsNotice> = NormChoice::new(
        def(
            "hr.working_conditions_notice",
            "Повідомлення про зміну істотних умов праці й погіршення умов оплати праці (ч. 3 ст. 32, ст. 103 КЗпП; ч. 2 ст. 3 Закону № 2136-IX)",
            NormKind::Code,
            None,
        ),
    );
    /// Гарантія ч. 3 ст. 184 КЗпП: жінки, які мають дітей віком до, років.
    pub const GUARANTEE_CHILD_AGE: Norm<u32> = count(
        "hr.guarantee_child_age",
        "Гарантії жінкам, які мають дітей віком до, років (ч. 3 ст. 184, ст. 176 КЗпП)",
    );
    /// The guarantee of ч. 3 ст. 184 КЗпП for single mothers (and, by ст. 186-1, fathers) who have
    /// a child under this age, in years.
    pub const GUARANTEE_SINGLE_PARENT_CHILD_AGE: Norm<u32> = count(
        "hr.guarantee_single_parent_child_age",
        "Гарантії одиноким матерям (батькам) при наявності дитини віком до, років (ч. 3 ст. 184, ст. 186-1 КЗпП)",
    );

    // ---- military registration, reservation, the Pension Fund --------------------------------

    /// Changes in registration data are reported to the ТЦК monthly before this day of the month
    /// (абз. 14 п. 34 Порядку № 1487; the last day to report is the day before it). No version
    /// before 05.01.2023: there is no monthly notice.
    pub const TCK_MONTHLY_NOTICE_DAY_BEFORE: Norm<u32, NotInForce> = count(
        "hr.tck_monthly_notice_day_before",
        "Повідомлення до ТЦК про зміну облікових даних — щомісяця до числа (абз. 14 п. 34 Порядку № 1487)",
    )
    .or_not_in_force();
    /// Reservation quota: at most this percentage of the employees liable for military service
    /// (абз. 1 п. 8 Порядку № 76). No version before 31.01.2023: there is no quota.
    pub const RESERVATION_QUOTA_PERCENT: Norm<Percent, NotInForce> = Norm::percent(def(
        "hr.reservation_quota_percent",
        "Бронювання: квота — не більше, відсотків військовозобов'язаних працівників (п. 8 Порядку № 76)",
        engine::norms::NUMBER,
        None,
    ))
    .or_not_in_force();

    /// The period of the average salary of the enterprise in the reservation criterion.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum ReservationAvgSalaryPeriod {
        /// The last calendar quarter (ред. постанови № 1332).
        Quarter,
        /// The last calendar month (постанова № 233, from 05.03.2025).
        Month,
    }

    impl NormVariants for ReservationAvgSalaryPeriod {
        const VARIANTS: &'static [NormVariant] = &[
            NormVariant {
                code: "QUARTER",
                label: "останній календарний квартал",
            },
            NormVariant {
                code: "MONTH",
                label: "останній календарний місяць",
            },
        ];

        fn of_code(code: &str) -> Option<Self> {
            match code {
                "QUARTER" => Some(ReservationAvgSalaryPeriod::Quarter),
                "MONTH" => Some(ReservationAvgSalaryPeriod::Month),
                _ => None,
            }
        }
    }

    /// Reservation: the period over which the enterprise's average salary is taken (абз. 3 пп. 6
    /// п. 2 Критеріїв). Before 23.11.2024 it is «не діє»: there is no average salary criterion
    /// (постанова КМУ № 1332).
    pub const RESERVATION_AVG_SALARY_PERIOD: NormChoice<ReservationAvgSalaryPeriod, NotInForce> =
        NormChoice::new(def(
            "hr.reservation_avg_salary_period",
            "Бронювання: період середньої зарплати підприємства (абз. 3 пп. 6 п. 2 Критеріїв, постанова КМУ № 76)",
            NormKind::Code,
            None,
        ))
        .or_not_in_force();
    /// Заява-розрахунок is filed with the ПФУ at most this many working days after the date of the
    /// decision (п. 4 Порядку № 28-1). No version before 07.11.2025: Порядок № 28-1 is not in
    /// force. The terms of the Fund's earlier orders are not entered (unverified), and the report
    /// shows no deadline.
    pub const PFU_CLAIM_WORKING_DAYS: Norm<u32, NotInForce> = count(
        "hr.pfu_claim_working_days",
        "Заява-розрахунок до ПФУ — не пізніше, робочих днів з дати рішення (п. 4 Порядку № 28-1)",
    )
    .or_not_in_force();
    /// The notice that the ПФУ benefit was paid is due at most this many calendar days after the
    /// funds are credited (п. 11 Порядку № 28-1). No version before 07.11.2025, as for
    /// [`PFU_CLAIM_WORKING_DAYS`].
    pub const PFU_NOTICE_DAYS: Norm<Days, NotInForce> = days(
        "hr.pfu_notice_days",
        "Повідомлення про виплату допомоги коштом ПФУ — не пізніше, календарних днів з дати зарахування коштів (п. 11 Порядку № 28-1)",
    )
    .or_not_in_force();
    // ---- the working time, the vacations, the reservation ------------------------------------
    /// Minors are people under this age, in years (ст. 187 КЗпП).
    pub const MINOR_AGE: Norm<u32> = count(
        "hr.minor_age",
        "Неповнолітні — особи, що не досягли, років (ст. 187 КЗпП)",
    );
    // ---- the numbers of the law the rule `law-literals` did not see ----------------------------
    /// Maximum working hours on the day before days off in a six-day week (ч. 2 ст. 53 КЗпП).
    pub const SIX_DAY_WEEK_PRE_REST_DAY_HOURS_MAX: Norm<Hours> = hours(
        "hr.six_day_week_pre_rest_day_hours_max",
        "Шестиденний робочий тиждень: напередодні вихідного дня — не більше, годин (ч. 2 ст. 53 КЗпП)",
    );
    /// Maximum total length of the annual basic and additional leaves, in calendar days (ч. 3
    /// ст. 10 Закону «Про відпустки»).
    pub const ANNUAL_LEAVE_TOTAL_MAX_DAYS: Norm<Days> = days(
        "hr.annual_leave_total_max_days",
        "Загальна тривалість щорічних основної та додаткових відпусток — не більше, календарних днів (ч. 3 ст. 10 Закону «Про відпустки»)",
    );
    /// Те саме для працівників, зайнятих на підземних гірничих роботах (ч. 3 ст. 10 Закону «Про
    /// відпустки»).
    pub const ANNUAL_LEAVE_TOTAL_MAX_DAYS_UNDERGROUND: Norm<Days> = days(
        "hr.annual_leave_total_max_days_underground",
        "Загальна тривалість щорічних відпусток зайнятих на підземних гірничих роботах — не більше, календарних днів (ч. 3 ст. 10 Закону «Про відпустки»)",
    );
    /// Minimum uninterrupted weekly rest, in hours (ст. 70 КЗпП).
    pub const WEEKLY_REST_MIN_HOURS: Norm<Hours> = hours(
        "hr.weekly_rest_min_hours",
        "Щотижневий безперервний відпочинок — не менше, годин (ст. 70 КЗпП)",
    );
    /// Under martial law the weekly rest may be cut to this many hours (ч. 5 ст. 6 Закону
    /// № 2136-IX). No version before 24.03.2022: there is no cut. The condition «діє воєнний стан»
    /// is the norm `martial_law`.
    pub const WEEKLY_REST_MIN_HOURS_MARTIAL: Norm<Hours, NotInForce> = hours(
        "hr.weekly_rest_min_hours_martial",
        "Щотижневий безперервний відпочинок під час воєнного стану — не менше, годин (ч. 5 ст. 6 Закону № 2136-IX)",
    )
    .or_not_in_force();
    /// The shortened weekly rest applies to minors too (ч. 8 ст. 6 Закону № 2136-IX: from
    /// 19.07.2022 it does not).
    pub const WEEKLY_REST_MARTIAL_MINORS: NormSwitch = NormSwitch::new(def(
        "hr.weekly_rest_martial_minors",
        "Скорочений щотижневий відпочинок під час воєнного стану — і для неповнолітніх (ч. 8 ст. 6 Закону № 2136-IX)",
        NormKind::Integer,
        None,
    ));
    /// The departure and return point of a remote employee is stated in the business trip order
    /// (ч. 3 ст. 121 КЗпП).
    pub const TRIP_REMOTE_DEPARTURE_POINT: NormSwitch = NormSwitch::new(def(
        "hr.trip_remote_departure_point",
        "Пункт відправлення й повернення працівника, який працює дистанційно, — у наказі про відрядження (ч. 3 ст. 121 КЗпП)",
        NormKind::Integer,
        None,
    ));
    /// Reservation: maximum term of the deferment of an employee of a critically important
    /// institution, in months (Порядок бронювання № 76). No version before 31.01.2023: there is no
    /// limit.
    pub const RESERVATION_MAX_MONTHS: Norm<u32, NotInForce> = count(
        "hr.reservation_max_months",
        "Бронювання: строк відстрочки працівника критично важливої установи — не більше, місяців (Порядок бронювання № 76)",
    )
    .or_not_in_force();
    /// The limit on the deferment at an enterprise critically important for the needs of the Armed
    /// Forces.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum ReservationTermArmedForces {
        /// The months of [`RESERVATION_MAX_MONTHS`] (the redaction of 27.01.2023).
        Months,
        /// The term of the contract to supply the Armed Forces (постанова № 650).
        Contract,
    }
    impl NormVariants for ReservationTermArmedForces {
        const VARIANTS: &'static [NormVariant] = &[
            NormVariant {
                code: "MONTHS",
                label: "кількість місяців, як для критично важливої установи",
            },
            NormVariant {
                code: "CONTRACT",
                label: "строк контракту на поставку для потреб ЗСУ",
            },
        ];
        fn of_code(code: &str) -> Option<Self> {
            match code {
                "MONTHS" => Some(ReservationTermArmedForces::Months),
                "CONTRACT" => Some(ReservationTermArmedForces::Contract),
                _ => None,
            }
        }
    }
    /// Reservation: the limit on the deferment term at an enterprise critically important for the
    /// needs of the ЗСУ (Порядок бронювання № 76). Before 31.01.2023 it is «не діє»: another order
    /// was in force (постанова КМУ № 194), and the program does not check a term limit.
    pub const RESERVATION_TERM_ARMED_FORCES: NormChoice<ReservationTermArmedForces, NotInForce> =
        NormChoice::new(def(
            "hr.reservation_term_armed_forces",
            "Бронювання: межа строку відстрочки підприємства, критично важливого для потреб ЗСУ (Порядок бронювання № 76)",
            NormKind::Code,
            None,
        ))
        .or_not_in_force();
    /// The exception of a row of [`RESERVATION_MULT_EXCEPTIONS`]: where the enterprise is.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
    #[serde(rename_all = "SCREAMING_SNAKE_CASE")]
    pub enum ReservationException {
        /// A territory of possible or active hostilities, or temporarily occupied (the list of
        /// Мінреінтеграції): the flag «Територія бойових дій або тимчасово окупована» of the
        /// criticality decision.
        CombatTerritory,
    }
    /// The criterion of a row of [`RESERVATION_MULT_EXCEPTIONS`].
    #[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
    #[serde(rename_all = "SCREAMING_SNAKE_CASE")]
    pub enum ReservationCriterion {
        /// The salary of the reserved employee (абз. 3, 4 п. 8 Порядку № 76).
        Salary,
        /// The average salary of the enterprise (пп. 6 п. 2 Критеріїв).
        AvgSalary,
    }
    /// A row of [`RESERVATION_MULT_EXCEPTIONS`]: the multiple of the minimum wage of a criterion
    /// for an exception.
    #[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    pub struct ReservationMultException {
        pub exception: ReservationException,
        pub criterion: ReservationCriterion,
        pub mult: kernel::Exact,
    }
    impl NormRow for ReservationMultException {
        const COLUMNS: &'static [NormColumn] = &[
            NormColumn {
                name: "exception",
                label: "Виняток: COMBAT_TERRITORY — території можливих або активних бойових дій, тимчасово окуповані",
                unit: NormUnit::Code,
            },
            NormColumn {
                name: "criterion",
                label: "Критерій: SALARY — зарплата заброньованого, AVG_SALARY — середня зарплата підприємства",
                unit: NormUnit::Code,
            },
            NormColumn {
                name: "mult",
                label: "Кількість мінімальних заробітних плат",
                unit: NormUnit::Multiple,
            },
        ];
    }
    /// Reservation: exceptions to the multiple of the minimum wage (абз. 4 п. 8 Порядку бронювання
    /// № 76, пп. 6 п. 2 Критеріїв у ред. постанови № 692). A version is the whole list of the
    /// exceptions on a date; an empty list means none, so the general multiples apply
    /// ([`RESERVATION_SALARY_MULT`], [`RESERVATION_AVG_SALARY_MULT`]). Before 31.01.2023 it is «не
    /// діє»: an empty list (Порядок бронювання № 76).
    pub const RESERVATION_MULT_EXCEPTIONS: NormList<ReservationMultException, NotInForce> =
        NormList::new(def(
            "hr.reservation_mult_exceptions",
            "Бронювання: винятки з кратності мінімальної заробітної плати (абз. 4 п. 8 Порядку № 76, пп. 6 п. 2 Критеріїв)",
            NormKind::List,
            None,
        ))
        .or_not_in_force();
    /// The multiple that the exception sets for the criterion on `date`; `None` if the general one
    /// applies.
    pub fn reservation_mult_exception(
        ctx: &(impl engine::BoundedReads + ?Sized),
        date: chrono::NaiveDate,
        exception: ReservationException,
        criterion: ReservationCriterion,
    ) -> engine::prelude::Result<Option<kernel::Exact>> {
        // Before 31.01.2023 the norm is not in force: no exceptions, as an empty list.
        Ok(RESERVATION_MULT_EXCEPTIONS
            .on(ctx, date)?
            .into_iter()
            .flatten()
            .find(|r| r.exception == exception && r.criterion == criterion)
            .map(|r| r.mult))
    }
    /// Reservation: the term of the deferment counted from the day the labour contract is
    /// concluded, in calendar days (абз. 10 п. 3 Порядку бронювання № 76 у ред. постанови № 1608;
    /// абз. 2 п. 4 ч. 1 ст. 25 Закону «Про мобілізаційну підготовку та мобілізацію» у ред. Закону
    /// № 4630-IX). No version before 09.12.2025: the term has no such ground.
    pub const RESERVATION_NEW_HIRE_DAYS: Norm<Days, NotInForce> = days(
        "hr.reservation_new_hire_days",
        "Бронювання: строк відстрочки з дня укладення трудового договору (абз. 2 п. 4 ч. 1 ст. 25 Закону про мобілізацію), календарних днів",
    )
    .or_not_in_force();
    /// The kind of enterprise in a row of [`RESERVATION_SALARY_EXEMPTIONS`] (абз. 3 п. 8 Порядку
    /// бронювання № 76; пп. 6 п. 2 Критеріїв). Except for `DiiaCity`, the codes are the values of
    /// the field «Виняток» of the criticality decision (`critical_decision::SalaryExemption`); a
    /// Дія Сіті resident is known from the organization's tax regime.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
    #[serde(rename_all = "SCREAMING_SNAKE_CASE")]
    pub enum ReservationExemption {
        StateOwned,
        DiiaCity,
        Religious,
        Humanitarian,
        GasDistribution,
        EnergyDamaged,
        OilRefining,
        PecSecurity,
        LifeSupportCi,
        EnergySupplyState,
    }
    /// A row of [`RESERVATION_SALARY_EXEMPTIONS`]: an enterprise of this kind is exempt from a
    /// criterion, either the salary threshold of the reserved employees (`SALARY`, абз. 3 п. 8
    /// Порядку) or the enterprise's average salary in multiples of the minimum wage (`AVG_SALARY`,
    /// пп. 6 п. 2 Критеріїв: the criterion of such an enterprise is the average salary in the
    /// region for IV quarter 2021, which the program does not check).
    #[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    pub struct ReservationExemptionRow {
        pub exemption: ReservationExemption,
        pub criterion: ReservationCriterion,
    }
    impl NormRow for ReservationExemptionRow {
        const COLUMNS: &'static [NormColumn] = &[
            NormColumn {
                name: "exemption",
                label: "Вид підприємства: STATE_OWNED — державне, комунальне, товариство з часткою держави понад 50 %; DIIA_CITY — резидент Дія Сіті; RELIGIOUS — релігійна організація; HUMANITARIAN — верифікована гуманітарна організація; GAS_DISTRIBUTION — оператор газорозподільної системи; ENERGY_DAMAGED — виробник енергії, оператор системи розподілу, вугільне підприємство з пошкодженими потужностями; OIL_REFINING — нафтопереробне з часткою держави понад 25 %; PEC_SECURITY — охорона об'єктів ПЕК; LIFE_SUPPORT_CI — обслуговує об'єкти критичної інфраструктури сектору життєзабезпечення; ENERGY_SUPPLY_STATE — енергозабезпечення з часткою держави не менше 90 %",
                unit: NormUnit::Code,
            },
            NormColumn {
                name: "criterion",
                label: "Критерій: SALARY — зарплата заброньованого (поріг не застосовується), AVG_SALARY — середня зарплата підприємства (інший критерій: середня в регіоні за IV квартал 2021 р.)",
                unit: NormUnit::Code,
            },
        ];
    }
    /// Reservation: enterprises that the salary threshold (абз. 3 п. 8 Порядку бронювання № 76) or
    /// the average salary criterion in multiples of МЗП (пп. 6 п. 2 Критеріїв) does not apply to. A
    /// version is the whole list on a date. Before 31.01.2023 it is «не діє»: an empty list
    /// (Порядок бронювання № 76).
    pub const RESERVATION_SALARY_EXEMPTIONS: NormList<ReservationExemptionRow, NotInForce> =
        NormList::new(def(
            "hr.reservation_salary_exemptions",
            "Бронювання: винятки з порогу зарплати заброньованих і з критерію середньої зарплати (абз. 3 п. 8 Порядку № 76, пп. 6 п. 2 Критеріїв)",
            NormKind::List,
            None,
        ))
        .or_not_in_force();
    /// Whether an enterprise of this kind is exempt from the criterion on `date`.
    pub fn reservation_exempt(
        ctx: &(impl engine::BoundedReads + ?Sized),
        date: chrono::NaiveDate,
        exemption: ReservationExemption,
        criterion: ReservationCriterion,
    ) -> engine::prelude::Result<bool> {
        // Before 31.01.2023 the norm is not in force: no exemptions, as an empty list.
        Ok(RESERVATION_SALARY_EXEMPTIONS
            .on(ctx, date)?
            .into_iter()
            .flatten()
            .any(|r| r.exemption == exemption && r.criterion == criterion))
    }
    /// Maximum leave on the birth of a child, in calendar days (ч. 1 ст. 19-1 Закону «Про
    /// відпустки»). No version before 09.05.2021: there is no such vacation.
    pub const BIRTH_LEAVE_DAYS: Norm<Days, NotInForce> = days(
        "hr.birth_leave_days",
        "Відпустка при народженні дитини — до, календарних днів (ст. 19-1 Закону «Про відпустки»)",
    )
    .or_not_in_force();
    /// The leave on the birth of a child is granted no later than this many months after the birth
    /// (ч. 1 ст. 19-1). Before 09.05.2021 it is «не діє»: there is no such kind of leave (Закон
    /// № 1401-IX).
    pub const BIRTH_LEAVE_GRANT_MONTHS: Norm<u32, NotInForce> = count(
        "hr.birth_leave_grant_months",
        "Відпустка при народженні дитини — почати не пізніше, місяців з дня народження (ст. 19-1 Закону «Про відпустки»)",
    )
    .or_not_in_force();
    /// The leave on the birth of a child is taken no later than this day counted from the birth
    /// (п. 4 Порядку № 693). No version before 10.07.2021: there is no such limit.
    pub const BIRTH_LEAVE_LAST_DAY: Norm<u32, NotInForce> = count(
        "hr.birth_leave_last_day",
        "Відпустка при народженні дитини — використати не пізніше дня з дня народження (п. 4 Порядку № 693)",
    )
    .or_not_in_force();
    /// Leave on the adoption of a child, in calendar days (ч. 1 ст. 18-1 Закону «Про відпустки»).
    /// No version before 01.01.2009 (Закон № 573-VI): there is no such vacation.
    pub const ADOPTION_LEAVE_DAYS: Norm<Days, NotInForce> = days(
        "hr.adoption_leave_days",
        "Відпустка у зв'язку з усиновленням дитини, календарних днів (ст. 18-1 Закону «Про відпустки»)",
    )
    .or_not_in_force();
    /// Відпустка у зв'язку з усиновленням двох і більше дітей, календарних днів (ч. 1 ст. 18-1).
    pub const ADOPTION_LEAVE_DAYS_MULTIPLE: Norm<Days> = days(
        "hr.adoption_leave_days_multiple",
        "Відпустка у зв'язку з усиновленням двох і більше дітей, календарних днів (ст. 18-1 Закону «Про відпустки»)",
    );
    /// The application for adoption leave is filed within this many months from the day the court
    /// decision takes legal effect (ч. 2 ст. 18-1).
    pub const ADOPTION_LEAVE_CLAIM_MONTHS: Norm<u32> = count(
        "hr.adoption_leave_claim_months",
        "Відпустка у зв'язку з усиновленням — заява не пізніше, місяців з дня набрання законної сили рішенням суду (ст. 18-1 Закону «Про відпустки»)",
    );
    /// Adoption leave is only for a child older than this many years (ч. 1 ст. 18-1 before Закон
    /// № 2728-VIII: «старше трьох років»); 0 means no age limit.
    pub const ADOPTION_LEAVE_CHILD_MIN_AGE: Norm<u32> = count(
        "hr.adoption_leave_child_min_age",
        "Відпустка у зв'язку з усиновленням — лише для дитини, старшої за стільки років (нуль — без обмеження віку; ст. 18-1 Закону «Про відпустки»)",
    );
    /// Компенсація невикористаної відпустки призваним на військову службу без звільнення (ч. 2
    /// ст. 24 Закону «Про відпустки»), on the date of the application.
    pub const CONSCRIPTION_VACATION_COMPENSATION: NormSwitch = NormSwitch::new(def(
        "hr.conscription_vacation_compensation",
        "Компенсація невикористаної відпустки призваним на військову службу без звільнення (ч. 2 ст. 24 Закону «Про відпустки»)",
        NormKind::Integer,
        None,
    ));
    /// Replacing part of an annual leave with compensation: the annual and additional leave granted
    /// must be at least this many calendar days long (ч. 5 ст. 24 Закону «Про відпустки»).
    pub const VACATION_REPLACEMENT_MIN_DAYS: Norm<Days> = days(
        "hr.vacation_replacement_min_days",
        "Заміна частини щорічної відпустки компенсацією: надана тривалість щорічної та додаткових відпусток — не менше, календарних днів (ч. 5 ст. 24 Закону «Про відпустки»)",
    );
    /// Compensation for days whose right was acquired up to a date comes from the payments of that
    /// date's calendar year (абз. 2 п. 2 Порядку № 100: «до 31 грудня 2023 р.» — «у 2023 році»),
    /// judged on the date of the payment. The value is the last day of the rights, `РРРР-ММ-ДД`. No
    /// version before 12.09.2023: there is no such rule ([`compensation_base_last_day`]).
    pub const COMPENSATION_BASE_2023: Norm<String, NotInForce> = Norm::code_value(def(
        "payroll.compensation_base_2023",
        "Компенсація днів відпустки, право на які набуто до дати, — з виплат її календарного року (абз. 2 п. 2 Порядку № 100): остання дата, РРРР-ММ-ДД",
        NormKind::Code,
        None,
    ))
    .or_not_in_force();
    /// The last day of the rights compensated from the payments of its year, on `date` (the norm
    /// [`COMPENSATION_BASE_2023`]); `None` if the rule is not in force.
    pub fn compensation_base_last_day(
        ctx: &(impl engine::BoundedReads + ?Sized),
        date: chrono::NaiveDate,
    ) -> engine::prelude::Result<Option<chrono::NaiveDate>> {
        match COMPENSATION_BASE_2023.on(ctx, date)? {
            Some(text) => chrono::NaiveDate::parse_from_str(&text, "%Y-%m-%d")
                .map(Some)
                .map_err(|e| {
                    engine::prelude::Error::internal(format!(
                        "норма «{}»: дата «{text}» не читається ({e})",
                        COMPENSATION_BASE_2023.code()
                    ))
                }),
            None => Ok(None),
        }
    }
    /// Probation under martial law is allowed for any category of employees (ч. 2 ст. 2 Закону
    /// № 2136-IX): the restrictions of ст. 26 КЗпП are off. The condition «діє воєнний стан» is the
    /// norm `martial_law`.
    pub const PROBATION_ANY_CATEGORY: NormSwitch = NormSwitch::new(def(
        "hr.probation_any_category",
        "Випробування під час воєнного стану — для будь-якої категорії працівників (ч. 2 ст. 2 Закону № 2136-IX)",
        NormKind::Integer,
        None,
    ));
    /// Social tax benefit for children: it lasts until the end of the year in which the child turns
    /// this many years old (пп. 169.1.2, 169.3.3 ПКУ). No version before 01.01.2011: there is no
    /// benefit under the ПКУ.
    pub const PSP_CHILD_AGE: Norm<u32, NotInForce> = count(
        "payroll.psp_child_age",
        "Податкова соціальна пільга на дітей — до кінця року, в якому дитина досягає, років (пп. 169.1.2, 169.3.3 ПКУ)",
    )
    .or_not_in_force();

    /// The descriptions of the norms of the HR records (`m.norms`).
    pub const DEFS: &[engine::norms::NormDef] = &engine::norms::in_group(
        engine::norms::NormGroup::Payroll,
        [
            ANNUAL_LEAVE_DAYS.def(),
            ANNUAL_LEAVE_DAYS_MINOR.def(),
            ANNUAL_LEAVE_DAYS_DISABLED_1_2.def(),
            ANNUAL_LEAVE_DAYS_DISABLED_3.def(),
            CHILDREN_LEAVE_DAYS.def(),
            CHILDREN_LEAVE_MAX_TOTAL.def(),
            IRREGULAR_LEAVE_MAX_DAYS.def(),
            UNPAID_AGREEMENT_MAX_DAYS.def(),
            UNPAID_LEAVE_MARTIAL_MAX_DAYS.def(),
            MARTIAL_ANNUAL_CAP_DAYS.def(),
            CHORNOBYL_LEAVE_DAYS.def(),
            VETERAN_LEAVE_DAYS.def(),
            CREATIVE_ACTIVITY_LEAVE_MAX_DAYS.def(),
            UNPAID_COUNTED_DAYS.def(),
            PROBATION_MAX_MONTHS.def(),
            PROBATION_MAX_MONTHS_UNION.def(),
            PROBATION_MAX_MONTHS_WORKERS.def(),
            DISCIPLINARY_APPLY_MONTHS.def(),
            DISCIPLINARY_MAX_MONTHS.def(),
            DISCIPLINARY_VALIDITY_MONTHS.def(),
            MILITARY_AGE_FROM.def(),
            MILITARY_AGE_LIMIT.def(),
            RECONCILIATION_DEADLINE.def(),
            RESERVATION_SALARY_MULT.def(),
            RESERVATION_AVG_SALARY_MULT.def(),
            TCK_NOTICE_DAYS.def(),
            VOD_MAX_AGE_HOURS.def(),
            WEEK_HOURS_NORMAL.def(),
            MARTIAL_WEEK_HOURS_MAX.def(),
            MARTIAL_WEEK_HOURS_SCOPE.def(),
            SIX_DAY_WEEK_DAY_HOURS_MAX.def(),
            NIGHT_FROM_HOUR.def(),
            NIGHT_TO_HOUR.def(),
            REST_BETWEEN_SHIFTS_MULT.def(),
            VACATION_MAIN_PART_MIN_DAYS.def(),
            VACATION_FIRST_YEAR_MONTHS.def(),
            VACATION_NOTICE_MIN_DAYS.def(),
            ANNUAL_LEAVE_MINOR_AGE.def(),
            CHILDREN_LEAVE_CHILD_AGE.def(),
            CHILDREN_LEAVE_SCOPE.def(),
            CHILD_AGE.def(),
            HAZARD_LEAVE_MAX_DAYS.def(),
            SPECIAL_LEAVE_MAX_DAYS.def(),
            HIRE_MIN_AGE_STUDENT.def(),
            PROBATION_MINOR_AGE.def(),
            PROBATION_FIXED_TERM_MAX_MONTHS.def(),
            TEMP_TRANSFER_NO_CONSENT_MAX_MONTHS.def(),
            TEMP_TRANSFER_LIMIT_SUSPENDED.def(),
            PRE_HOLIDAY_SHORTENING_SUSPENDED.def(),
            ESSENTIAL_CONDITIONS_NOTICE_MONTHS.def(),
            WORKING_CONDITIONS_NOTICE.def(),
            GUARANTEE_CHILD_AGE.def(),
            GUARANTEE_SINGLE_PARENT_CHILD_AGE.def(),
            TCK_MONTHLY_NOTICE_DAY_BEFORE.def(),
            RESERVATION_QUOTA_PERCENT.def(),
            RESERVATION_AVG_SALARY_PERIOD.def(),
            PFU_CLAIM_WORKING_DAYS.def(),
            PFU_NOTICE_DAYS.def(),
            PSP_CHILD_AGE.def(),
            MINOR_AGE.def(),
            WEEKLY_REST_MIN_HOURS.def(),
            WEEKLY_REST_MIN_HOURS_MARTIAL.def(),
            WEEKLY_REST_MARTIAL_MINORS.def(),
            TRIP_REMOTE_DEPARTURE_POINT.def(),
            RESERVATION_MAX_MONTHS.def(),
            RESERVATION_TERM_ARMED_FORCES.def(),
            RESERVATION_MULT_EXCEPTIONS.def(),
            RESERVATION_NEW_HIRE_DAYS.def(),
            RESERVATION_SALARY_EXEMPTIONS.def(),
            BIRTH_LEAVE_DAYS.def(),
            BIRTH_LEAVE_GRANT_MONTHS.def(),
            BIRTH_LEAVE_LAST_DAY.def(),
            ADOPTION_LEAVE_DAYS.def(),
            ADOPTION_LEAVE_DAYS_MULTIPLE.def(),
            ADOPTION_LEAVE_CLAIM_MONTHS.def(),
            ADOPTION_LEAVE_CHILD_MIN_AGE.def(),
            CONSCRIPTION_VACATION_COMPENSATION.def(),
            VACATION_REPLACEMENT_MIN_DAYS.def(),
            COMPENSATION_BASE_2023.def(),
            PROBATION_ANY_CATEGORY.def(),
            ANNUAL_LEAVE_TOTAL_MAX_DAYS.def(),
            ANNUAL_LEAVE_TOTAL_MAX_DAYS_UNDERGROUND.def(),
            SIX_DAY_WEEK_PRE_REST_DAY_HOURS_MAX.def(),
        ],
    );

    /// How the notice of [`WORKING_CONDITIONS_NOTICE`] is given on `date`: the versions of Закон
    /// № 2136-IX apply while martial law lasts (the production calendar, the norm `martial_law`);
    /// outside it, two months.
    pub fn working_conditions_notice(
        ctx: &(impl engine::BoundedReads + ?Sized),
        cal: &crate::hr::Calendar,
        date: chrono::NaiveDate,
    ) -> engine::prelude::Result<WorkingConditionsNotice> {
        let v = WORKING_CONDITIONS_NOTICE.on(ctx, date)?;
        Ok(if cal.is_martial(date) {
            v
        } else {
            WorkingConditionsNotice::TwoMonths
        })
    }
}
