//! Options of the HR section of the accounting policy, dated like the rest of the policy and kept
//! under their own key:
//!
//! ```json
//! {"hr": {"staffScheduleControl": "WARN", "tabNumberAuto": true, "martialAnnualCap": false, …}}
//! ```
//!
//! One typed structure, [`HrPolicy`], is both the metadata of the policy form and what the module
//! reads. Every key is optional; a missing key takes the default from its metadata
//! (`AccountingPolicy::section`). The section's reader checks its rules (paths `policy.hr.<key>`);
//! the module's `policy_check` checks the vacation notice against the norm of the date.

use chrono::NaiveDate;

use engine::app::{Policy, PolicyEntry};
use engine::kinds::Employee;
use engine::policy::PolicySection;
use engine::policy_checks::PolicyChecks;
use engine::prelude::*;
use engine::typed::{DocFields, FieldEnum, Ref};
use kernel::trace::{Calc, Source, Unit, Val};
use kernel::{Hours, Months};

/// Key of the section of the policy.
pub const POLICY_KEY: &str = HrPolicy::KEY;

/// The upper bound of [`HrPolicy::vacation_notice_days`]: not more than a year, the horizon of a
/// vacation schedule (the days of a leap year are a constant of the calendar, not a norm). The
/// lower bound is the norm `hr.vacation_notice_min_days` (ст. 10 Закону «Про відпустки»: not later
/// than two weeks), checked on the date of the policy ([`HrPolicy::for_org`]).
pub const VACATION_NOTICE_HORIZON: i64 = 366;

/// Control of the staffing table on hire and transfer.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum StaffControl {
    #[value(code = "OFF", label = "Не контролювати")]
    Off,
    #[value(code = "WARN", label = "Попереджати")]
    Warn,
    #[value(code = "ERROR", label = "Не проводити без вакансії")]
    Error,
}

/// How the days of annual vacation earned for an incomplete working year are rounded to a whole
/// day. The law gives no formula and no rounding (ст. 6 ч. 1, ст. 10 ч. 6, ст. 24 ч. 1 Закону «Про
/// відпустки»).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum VacationDaysRounding {
    /// Half up to the nearest whole day: 16,11 → 16, 16,50 → 17. This is the default (no automatic
    /// rounding up).
    #[value(code = "ARITHMETIC", label = "Арифметично")]
    Arithmetic,
    /// Up to the next whole day in favour of the employee: 16,11 → 17. It is a benefit beyond the
    /// law that the employer may set (ст. 9-1 КЗпП).
    #[value(code = "UP", label = "Угору")]
    Up,
}

/// The hourly rate from a salary at which the overtime of the summarized accounting is paid (the
/// accepted method). The law gives no formula. The letters of Мінпраці від 18.05.2007
/// № 380/13/84-07 and Мінсоцполітики від 04.03.2019 № 248/0/206-19 (positions, not norms) divide
/// the salary by the average monthly norm of the accounting period; an enterprise may set another
/// formula in its collective agreement (ч. 2 ст. 97 КЗпП). The overtime of the summarized
/// accounting is not tied to a month.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SummarizedRateMonth {
    /// The salary / (the norm of hours of the schedule's whole accounting period / its months),
    /// unrounded: 24 000 / (528 / 3) = 136,3636…. This also applies to an employee hired within the
    /// period.
    #[value(
        code = "PERIOD_AVERAGE",
        label = "Середньомісячна норма облікового періоду"
    )]
    PeriodAverage,
    /// The salary / the norm of hours of the last month of the period: a choice of the enterprise,
    /// with a warning.
    #[value(
        code = "LAST",
        label = "Норма останнього місяця (за колективним договором)"
    )]
    Last,
}

/// The norm of hours of a month by which the salary is divided to get the hourly rate for the
/// overtime of the summarized accounting, under the policy `hr.summarizedRateMonth` in force on the
/// last day of month `p`, the last month of the accounting period `months`. `PERIOD_AVERAGE`: the
/// average monthly norm of the whole period (also for an employee hired within it), unrounded.
/// `LAST`: the norm of month `p`. `month_hours` gives the norm of hours of the employee's schedule
/// in a month. This is the only reader of the option for «Зарплата», so that area names neither
/// [`HrPolicy`] nor [`SummarizedRateMonth`].
pub fn summarized_rate_norm_t(
    c: &mut Calc,
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    months: &[Period],
    p: Period,
    month_hours: impl Fn(Period) -> Result<Hours>,
) -> Result<Val> {
    let rate_month = HrPolicy::for_org(ctx, org, p.last_day())?.summarized_rate_month;
    Ok(match rate_month {
        SummarizedRateMonth::PeriodAverage => {
            let Some(first) = months.first().map(|m| m.first_day()) else {
                return Err(Error::internal(
                    "робота понад норму: обліковий період без місяців".to_string(),
                ));
            };
            let mut total = Hours::ZERO;
            let mut count = Months::ZERO;
            for m in months {
                total += month_hours(*m)?;
                count = count + Months::new(1);
            }
            let total = c.operand("periodNormHours", total.value(), Unit::Hours, || {
                Source::calendar(first, p.last_day())
            });
            let count = c.operand("periodMonths", count.exact().decimal(), Unit::Coef, || {
                Source::calendar(first, p.last_day())
            });
            // The accounting period has a month at least (`first` above).
            let avg = c.div(&total, &count).ok_or_else(|| {
                Error::internal("робота понад норму: обліковий період без місяців".to_string())
            })?;
            c.as_unit(avg, Unit::Hours)
        }
        SummarizedRateMonth::Last => {
            let mh = month_hours(p)?;
            c.operand("normHours", mh.value(), Unit::Hours, || {
                Source::calendar(p.first_day(), p.last_day())
            })
        }
    })
}

/// The warning of `policy.set` when the overtime of the summarized accounting is paid by the norm
/// of the last month.
pub const LAST_MONTH_RATE_WARNING: &str = "Годинна ставка надурочних за підсумованого обліку — за нормою останнього місяця облікового періоду. Мінпраці (лист від 18.05.2007 № 380/13/84-07) і Мінсоцполітики (лист від 04.03.2019 № 248/0/206-19) радять ділити оклад на середньомісячну норму годин облікового періоду; іншу формулу має встановлювати колективний договір";

/// The `hr` section of the accounting policy: every field is an option of the policy form and a
/// clause of section 10 of the order, which is its reference appendix ([`clauses`]). None of them
/// is an element of the accounting policy (Закон № 996-XIV ст. 1): the rules the employer adopts
/// and the controls of the program are settings of the organization.
#[derive(DocFields, PolicySection, Debug, Clone, PartialEq)]
#[policy(section = "hr", check = HrPolicy::problems)]
pub struct HrPolicy {
    /// A control of the program.
    #[field(
        label = "Контроль штатного розпису",
        default_value(json!(StaffControl::Warn.code()))
    )]
    #[option(org_setting, no_amounts)]
    pub staff_schedule_control: StaffControl,
    /// Empty tab numbers get the next 4-digit number of the organization: a setting of the
    /// program.
    #[field(label = "Табельні номери автоматично", default_value(json!(true)))]
    #[option(org_setting, no_amounts)]
    pub tab_number_auto: bool,
    /// ч. 1 ст. 12 Закону № 2136-IX as read after the Рішення КСУ № 3-р/2026 (the second sentence
    /// of абз. 2 is unconstitutional only for minors and persons with a disability): under martial
    /// law the annual main vacation for the current working year is limited to 24 calendar days,
    /// and the rest is deferred. Off by default, because the employer decides; the appendix prints
    /// this rule.
    #[field(
        label = "Щорічна відпустка до 24 днів (воєнний стан)",
        default_value(json!(false)),
        hint = "Ч. 1 ст. 12 Закону № 2136-IX"
    )]
    #[option(org_setting, no_amounts)]
    pub martial_annual_cap: bool,
    /// Days before the planned start of a vacation the employee is notified (ст. 10 Закону
    /// «Про відпустки»: not later than two weeks).
    #[field(
        label = "Повідомлення про відпустку, днів",
        default_value(json!(14)),
        range(1, VACATION_NOTICE_HORIZON),
        hint = "Не менше 14 (ст. 10 Закону «Про відпустки»)"
    )]
    #[option(org_setting)]
    pub vacation_notice_days: i64,
    /// Evening time (the collective agreement defines it, unverified): `HH:MM`.
    #[field(label = "Вечірній час з (ГГ:ХХ)", default_value(json!("18:00")))]
    #[option(org_setting)]
    pub evening_from: String,
    #[field(label = "Вечірній час до (ГГ:ХХ)", default_value(json!("22:00")))]
    #[option(org_setting)]
    pub evening_to: String,
    /// A calculation procedure (the average monthly norm of the period by default).
    #[field(
        label = "Ставка надурочних (підсумований облік)",
        default_value(json!(SummarizedRateMonth::PeriodAverage.code())),
        hint = "Оклад ділиться на середньомісячну норму годин облікового періоду (листи Мінпраці від 18.05.2007 № 380/13/84-07 і Мінсоцполітики від 04.03.2019 № 248/0/206-19); норму останнього місяця обирайте, лише якщо так встановлює колективний договір"
    )]
    #[option(org_setting, amounts)]
    pub summarized_rate_month: SummarizedRateMonth,
    /// The employee responsible for HR records (signs orders); if empty, the head. Appointed by a
    /// separate order.
    #[field(label = "Відповідальний за кадровий облік")]
    #[option(org_setting)]
    pub hr_officer: Option<Ref<Employee>>,
    /// The employee responsible for military registration; if empty, the head.
    #[field(label = "Відповідальний за військовий облік")]
    #[option(org_setting)]
    pub military_officer: Option<Ref<Employee>>,
    /// Rounding of the vacation days of an incomplete working year: a procedure of the
    /// calculation.
    #[field(
        label = "Округлення днів відпустки",
        default_value(json!(VacationDaysRounding::Arithmetic.code()))
    )]
    #[option(org_setting, amounts)]
    pub vacation_days_rounding: VacationDaysRounding,
}

impl HrPolicy {
    /// The day on which the employee is notified of a vacation that starts on `start`. The number
    /// of days is within the norm and [`VACATION_NOTICE_HORIZON`]: [`HrPolicy::for_org`] checks
    /// this on every read, so a stored policy out of the range is a read error rather than being
    /// clamped. The date arithmetic saturates.
    pub fn notify_by(&self, start: NaiveDate) -> NaiveDate {
        kernel::dates::add_days(start, self.vacation_notice_days.saturating_neg())
    }
}

fn hhmm(s: &str) -> bool {
    s.split_once(':').is_some_and(|(h, m)| {
        h.len() == 2
            && m.len() == 2
            && h.parse::<u32>().is_ok_and(|h| h < 24)
            && m.parse::<u32>().is_ok_and(|m| m < 60)
    })
}

impl HrPolicy {
    /// Reads the HR options of an accounting policy through the shared reader
    /// `AccountingPolicy::section`: the metadata defaults fill what is not set, then
    /// [`HrPolicy::problems`] checks them.
    pub fn from_policy(policy: &AccountingPolicy) -> Result<Self> {
        policy.section::<HrPolicy>()
    }

    pub fn for_org(ctx: &dyn engine::BoundedReads, org: &Id, date: NaiveDate) -> Result<Self> {
        let parsed = Self::from_policy(&ctx.policy(org, date)?)?;
        parsed.check_notice(ctx, date)?;
        Ok(parsed)
    }

    /// The notice of a vacation not shorter than the norm `hr.vacation_notice_min_days` on `date`
    /// (ст. 10 Закону «Про відпустки»: not later than two weeks).
    fn check_notice(&self, ctx: &dyn engine::BoundedReads, date: NaiveDate) -> Result<()> {
        let min = super::norms::keys::VACATION_NOTICE_MIN_DAYS
            .on(ctx, date)?
            .get();
        if self.vacation_notice_days < min {
            return Err(Error::Validation {
                messages: vec![FieldError::new(
                    format!(
                        "policy.{POLICY_KEY}.{}",
                        HrPolicy::F.vacation_notice_days.name()
                    ),
                    format!(
                        "Про час початку щорічної відпустки повідомляють не пізніше ніж за два тижні: не менше {min} днів (ст. 10 Закону «Про відпустки»)"
                    ),
                )],
            });
        }
        Ok(())
    }

    /// The rules of the section beyond the metadata of one option (paths inside the section).
    fn problems(&self) -> Vec<FieldError> {
        let f = HrPolicy::F;
        let mut errors = Vec::new();
        if self.vacation_notice_days > VACATION_NOTICE_HORIZON {
            errors.push(FieldError::new(
                f.vacation_notice_days.name(),
                "Повідомлення про відпустку — не раніше ніж за рік: не більше 366 днів",
            ));
        }
        for (k, v) in [
            (f.evening_from.name(), &self.evening_from),
            (f.evening_to.name(), &self.evening_to),
        ] {
            if !hhmm(v) {
                errors.push(FieldError::new(k, "Час у форматі ГГ:ХХ, наприклад 18:00"));
            }
        }
        errors
    }
}

/// Title of the section on the policy form.
pub const SECTION_LABEL: &str = "Кадри";

/// Section 10 of the order on the accounting policy is its reference appendix: the HR options are
/// not elements of the accounting policy (Закон № 996-XIV ст. 1 — principles, methods and
/// procedures of accounting and reporting). The appendix prints the rules the employer adopts: the
/// 24-day annual vacation under martial law (Закон № 2136-IX ст. 12 ч. 1), the notice of a vacation
/// (Закон «Про відпустки» ст. 10) and the evening time. The controls and settings of the program
/// (10.1, 10.2), the calculation procedure (10.7) and the responsible persons (10.8, 10.9,
/// appointed by separate orders) keep their numbers but are not printed. The title of the appendix
/// is [`SECTION_LABEL`], and the section title is also the `moduleLabel` of the policy form.
/// The note of the appendix.
pub const ORDER_NOTE: &str = "Додаток довідковий. Наведені кадрові умови встановлено колективним договором, правилами внутрішнього трудового розпорядку або рішенням роботодавця і застосовуються в кадровому обліку; елементами облікової політики вони не є.";

/// The clauses of section 10 of the order on the accounting policy, its reference appendix. The
/// clause numbers are permanent (the lock of the clause numbers), and a new option takes the next
/// one. The norms are checked against the primary sources.
pub fn clauses(_group: Option<&str>, o: FieldMeta) -> PolicyEntry {
    let f = HrPolicy::F;
    let name = o.name.clone();
    if name == f.staff_schedule_control.name() {
        o.clause(1).into()
    } else if name == f.tab_number_auto.name() {
        o.clause(2).into()
    } else if name == f.martial_annual_cap.name() {
        // «надання працівнику щорічної основної відпустки за рішенням роботодавця може бути
        // обмежено тривалістю 24 календарні дні» (abz. 1; redaction of 19.05.2026, the decision
        // of the Constitutional Court № 3-р/2026)
        o.clause(3)
            .printed_in_appendix()
            .norm_verified("Закон № 2136-IX", "ст. 12 ч. 1", 2026, 5, 19)
            .into()
    } else if name == f.vacation_notice_days.name() {
        // «письмово повідомити працівника про дату початку відпустки не пізніш як за два
        // тижні» (redaction of 12.10.2025)
        o.clause(4)
            .printed_in_appendix()
            .norm_verified("Закон «Про відпустки»", "ст. 10", 2025, 10, 12)
            .into()
    } else if name == f.evening_from.name() {
        o.clause(5).printed_in_appendix().into()
    } else if name == f.evening_to.name() {
        o.clause(6).printed_in_appendix().into()
    } else if name == f.summarized_rate_month.name() {
        o.clause(7).into()
    } else if name == f.hr_officer.name() {
        o.clause(8).into()
    } else if name == f.military_officer.name() {
        o.clause(9).into()
    } else {
        // `vacationDaysRounding` uses the accepted method: arithmetic rounding by default. The
        // employer may adopt rounding up, a benefit beyond the law (ст. 9-1 КЗпП). This is a
        // calculation procedure, numbered and not printed (like 10.7). The law gives 24 days «за
        // відпрацьований робочий рік» (ст. 6 ч. 1), «пропорційно до відпрацьованого часу» before
        // six months of work (ст. 10 ч. 6) and no rule of rounding (redaction of 12.10.2025).
        o.clause(10)
            .norm_verified(
                "Закон «Про відпустки»",
                "ст. 6 ч. 1, ст. 10 ч. 6",
                2025,
                10,
                12,
            )
            .into()
    }
}

/// Registers the section's options on the policy form and the notice check with `policy.set` (the
/// reader rejects the other errors of the section).
pub fn register(m: &mut ModuleBuilder<'_>) {
    // Section 10 of the order on the accounting policy is a reference appendix; without employees
    // it reads «не застосовується».
    m.policy(Policy::section(
        PolicyOrderSection::new(POLICY_KEY, 10, SECTION_LABEL)
            .applies(Visibility::flag(engine::ProfileFlag::HasEmployees))
            .appendix()
            .note(ORDER_NOTE),
    ));
    m.policy(Policy::typed::<HrPolicy>(clauses));
    m.contribute_arc::<PolicyChecks>(std::sync::Arc::new(|ctx, req, issues| {
        // The errors of the section are refused by its reader; no check of options not saved.
        let Ok(p) = HrPolicy::from_policy(req.policy) else {
            return Ok(());
        };
        // Using the norm of the last month is the enterprise's choice, so a notice says so
        // immediately.
        if p.summarized_rate_month == SummarizedRateMonth::Last {
            issues.notice(
                engine::notice::Notice::new(
                    crate::hr::rules::notices::HrCardNotice::SummarizedRateLastMonth,
                    LAST_MONTH_RATE_WARNING,
                )
                .at(format!(
                    "policy.{POLICY_KEY}.{}",
                    HrPolicy::F.summarized_rate_month.name()
                )),
            );
        }
        issues.absorb(p.check_notice(ctx, req.valid_from))
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::TypedRow;

    fn policy(v: Value) -> AccountingPolicy {
        let mut p = AccountingPolicy::default();
        p.merge_json(POLICY_KEY, v);
        p
    }

    /// A policy whose section has the options that `set` writes.
    fn written(set: impl FnOnce(&mut Row)) -> AccountingPolicy {
        let mut section = Row::new();
        set(&mut section);
        policy(Value::Object(section))
    }

    fn defaults() -> HrPolicy {
        HrPolicy::from_policy(&AccountingPolicy::default()).unwrap()
    }

    #[test]
    fn defaults_and_checks() {
        let p = defaults();
        assert_eq!(p.staff_schedule_control, StaffControl::Warn);
        assert!(p.tab_number_auto && !p.martial_annual_cap);
        assert_eq!(p.vacation_notice_days, 14);
        assert_eq!(
            (p.evening_from.as_str(), p.evening_to.as_str()),
            ("18:00", "22:00")
        );
        assert_eq!(p.summarized_rate_month, SummarizedRateMonth::PeriodAverage);
        assert_eq!(p.vacation_days_rounding, VacationDaysRounding::Arithmetic);
        assert_eq!((p.hr_officer, p.military_officer), (None, None));
        let f = HrPolicy::F;
        let p = HrPolicy::from_policy(&written(|s| {
            s.write(f.staff_schedule_control, StaffControl::Error)
        }))
        .unwrap();
        assert_eq!(p.staff_schedule_control, StaffControl::Error);
        let e = HrPolicy::from_policy(&written(|s| {
            s.write(f.vacation_notice_days, 7);
            s.write(f.evening_from, "25:00".to_string());
        }))
        .unwrap_err();
        let Error::Validation { messages } = e else {
            panic!("validation")
        };
        // The lowest notice is the norm `hr.vacation_notice_min_days` on the date of the policy
        // (`check_notice`).
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].field, "policy.hr.eveningFrom");
        // A value the type refuses (an unknown key is refused by `policy.set`).
        assert!(HrPolicy::from_policy(&policy(json!({"staffScheduleControl": "NOPE"}))).is_err());
        // A blank officer counts as not set (the form sends empty strings).
        let p = HrPolicy::from_policy(&policy(json!({"hrOfficer": ""}))).unwrap();
        assert_eq!(p.hr_officer, None);
    }

    /// An unbounded `vacationNoticeDays` would overflow the date arithmetic of the vacation
    /// schedule (a panic on every save). The check rejects it on write and on every read, and
    /// `notify_by` saturates at the ends of the date range.
    #[test]
    fn vacation_notice_days_are_bounded() {
        let days = HrPolicy::F.vacation_notice_days;
        let e = HrPolicy::from_policy(&written(|s| s.write(days, 100_000_000))).unwrap_err();
        let Error::Validation { messages } = e else {
            panic!("validation")
        };
        assert_eq!(messages.len(), 1);
        assert!(HrPolicy::from_policy(&written(|s| s.write(days, 366))).is_ok());
        let start = NaiveDate::from_ymd_opt(2026, 7, 1).unwrap();
        assert_eq!(
            defaults().notify_by(start),
            NaiveDate::from_ymd_opt(2026, 6, 17).unwrap()
        );
        let early = NaiveDate::MIN;
        assert_eq!(defaults().notify_by(early), NaiveDate::MIN);
    }
}
