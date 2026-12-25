//! Average earnings.
//!
//! * **Порядок №100, 12 months** (vacations, compensation of unused vacation): earnings of the 12
//!   calendar months before the month of the event, of the kinds marked «враховується в середньому
//!   для відпусток» (п. 3: the pay of previous vacations and the sick pay are part of the
//!   earnings), divided by the calendar days of that period without observed holidays and without
//!   the time for which the earnings were not kept (п. 4: leave without pay, child care, maternity,
//!   suspension). For an employee who worked less than a year, the period starts on the 1st day of
//!   the month after the hire (п. 2), or with the month of the hire when hired on the 1st or on the
//!   first working day of the month (п. 2 абз. 3). Bonuses (п. 4): monthly and quarterly ones count
//!   in the month of accrual; annual and one-off ones in proportion to the worked days of their
//!   period that fall into the base period. Without earnings the average comes from the salary, not
//!   below the minimum wage (its part for part-time, п. 4):
//!   `salary × rate × 12 / days of the 12 months without holidays`.
//! * **Порядок №100, 2 months** (other cases: business trips, severance pay, п. 2 і п. 8): earnings
//!   of the 2 calendar months before the month of the event (kinds «враховується в середньому за 2
//!   місяці»), divided by the working days worked in those months; if the employee did not work in
//!   them, the previous two months of work are taken (п. 2 абз. 4). The average monthly earnings =
//!   daily × working days of the 2 months by the calendar / 2. Without earnings the average comes
//!   from the salary (not below the minimum wage):
//!   `salary × rate × 2 / working days of the two months before the month of the event` (п. 8
//!   абз. 2).
//! * **Порядок №1266** (sick leave, maternity): ESV-liable earnings of the 12 calendar months
//!   before the month of the event, each month limited by the maximum ESV base, divided by the
//!   calendar days of the period without days of sickness, maternity, child care and leave without
//!   pay; a month whose working days were all missed for these reasons is excluded entirely (п. 3
//!   абз. 2). In the first year of work the period is the full calendar months, from the 1st to the
//!   1st (п. 26): a month of the hire that did not start on the 1st is not in it. The daily average is capped by the maximum ESV base of the last month of the base
//!   period / 30,44 and, for an insurance tenure of less than 6 months in the last 12 months, by
//!   the minimum wage of the month of the event / 30,44 (п. 1 ч. 4 ст. 12 Закону № 1105-XIV, until
//!   31.12.2022 — ч. 4 ст. 19, in force from 01.01.2015; Порядок № 1266, п. 29 абз. 2, п. 5). The
//!   maternity benefit is capped by 2 minimum wages / 30,44 for such a tenure (п. 2 ч. 4 ст. 12,
//!   п. 29 абз. 3) and is not lower than the minimum wage / 30,44 (ч. 2 ст. 19). Without earnings
//!   or on the first day of work the average comes from the salary: `salary × rate / 30,44` (п. 28,
//!   п. 5). The daily average of Порядок № 1266 is an intermediate figure: the payment is
//!   `earnings / days × days paid × percent`, rounded once to the kopeck ([`Average::pay`]; Порядок
//!   № 1266 sets no rounding of the daily average, only the final amount of money is rounded). The
//!   document shows the daily average to the kopeck ([`Average::daily`]). The averages of Порядок
//!   № 100 keep the daily average rounded to the kopeck: the rule above applies to Порядок № 1266
//!   only.
//! * **Months before the start of accounting** (every method): the earnings of a base month in
//!   which the employee already worked, but which precedes the first day of accounting in this
//!   database (`accountingStartDate`, [`engine::closing::accounting_start`]) and has neither
//!   accruals nor the initial data «Початкові дані для середнього заробітку», are unknown, not
//!   zero: they were accrued in the previous program. The average is still calculated from what is
//!   known, but it names those months ([`Average::missing`]) and the documents warn: Порядок
//!   № 1266, п. 3, 25 and Порядок № 100, п. 2 take the earnings of all 12 (2) calendar months of
//!   employment, and п. 30 абз. 2 of Порядок № 1266 bases the payment on «даних про нараховану
//!   заробітну плату». The insurance tenure is not inferred from these months either: it comes from
//!   the register of insured persons (ч. 4 ст. 12, ч. 2 ст. 14 Закону № 1105-XIV), and the document
//!   has its own `shortTenure` flag.
//!
//! **The trace**: an [`Average`] keeps what its daily average is computed from ([`Average::parts`]:
//! the months of the base period, the bonuses counted in part, the salary, the cap) and computes
//! the number with [`Average::daily_t`]. The same function gives the number (with the builder off)
//! and the trace of the rule `payroll.average_100`, `payroll.average_100_other` or
//! `payroll.average_1266` with the table `months` (and `bonuses`). The note of a document
//! («Розрахунок», [`Average::explain`]) is written from that trace
//! ([`crate::payroll::explain::average::note`]).

use crate::hr::WorkRate;
use kernel::FractionalDays;
use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::prelude::*;
use engine::typed::{AnyDocRef, Ref};
use kernel::Days;
use kernel::OnDate;
use kernel::trace::Source;

use crate::domain::count::Tally;
use crate::hr::HR_REGISTER;
use crate::hr::{AbsenceKind, Absences, Timeline};
use crate::hr::{Calendar, calendar_days};
use crate::hr::{EMPLOYEE, Employee};
use crate::model::policy::AnnualBonusMethod;
use crate::payroll::domain::rules::average::avg_reasons as r;
use crate::payroll::model::catalogs::accrual_kind::{BonusPeriod, Kinds};
use crate::payroll::model::norms::{AVG1266_WHOLE_MONTH_EXCLUSION, WholeMonthExclusion};
use crate::payroll::model::rates;
use crate::payroll::registers::payroll_accruals::AccrualFact;
use diia::DiiaBase;

mod bases;
mod diia;
mod model;
mod months;
mod print;
#[cfg(test)]
mod tests;

pub use model::{
    Average, AverageDays, AverageMonth, AverageParts, AverageResult, BonusShare, Cap, CapKind,
    Missing, MonthCap, NormDays, Order, SalaryBase, SalaryDivisor, months_span, pfu_daily_rounded,
};
pub use months::{BasePrint, MonthEarnings, MonthPrint, PayrollMonths};

/// The reason code of the days of an absence excluded from an average.
fn exclusion_code(k: AbsenceKind) -> &'static str {
    match k {
        AbsenceKind::Sick => r::AVG_EXCLUDED_SICK,
        AbsenceKind::Maternity => r::AVG_EXCLUDED_MATERNITY,
        AbsenceKind::ChildCare => r::AVG_EXCLUDED_CHILD_CARE,
        AbsenceKind::UnpaidVacation | AbsenceKind::UnpaidMandatory => r::AVG_EXCLUDED_UNPAID,
        AbsenceKind::Suspension => r::AVG_EXCLUDED_SUSPENSION,
        AbsenceKind::Mobilization => r::AVG_EXCLUDED_MOBILIZATION,
        AbsenceKind::PaidVacation | AbsenceKind::AveragePaid | AbsenceKind::MilitaryAverage => {
            r::AVG_EXCLUDED_OTHER
        }
    }
}

const ABSENCE_KINDS: [AbsenceKind; 10] = [
    AbsenceKind::Sick,
    AbsenceKind::Maternity,
    AbsenceKind::ChildCare,
    AbsenceKind::UnpaidVacation,
    AbsenceKind::UnpaidMandatory,
    AbsenceKind::Suspension,
    AbsenceKind::Mobilization,
    AbsenceKind::PaidVacation,
    AbsenceKind::AveragePaid,
    AbsenceKind::MilitaryAverage,
];

/// A norm on a date, typed by its key, with its source. Without a version on the date it returns
/// the error «Норму «…» на … не задано».
fn norm_src<T>(
    ctx: &dyn engine::BoundedReads,
    key: engine::norms::Norm<T>,
    date: NaiveDate,
) -> Result<(T, Source)> {
    crate::payroll::model::norms::sourced(ctx, key, date)?.ok_or_else(|| {
        Error::business(format!(
            "Норму «{}» на {} не задано",
            key.code(),
            kernel::format_date_ua(date)
        ))
    })
}

/// The multiplier of the maximum ЄСВ base on a date, with its source. Before 01.01.2018 the base
/// was a multiple of the subsistence minimum, so such a date gives the error
/// [`engine::norms::keys::ESV_MAX_BASE_BEFORE_2018`].
fn max_base_mult_src(
    ctx: &dyn engine::BoundedReads,
    date: NaiveDate,
) -> Result<(engine::norms::Multiple, Source)> {
    crate::payroll::model::norms::sourced(ctx, engine::norms::keys::ESV_MAX_BASE_MULT, date)?
        .ok_or_else(|| Error::business(engine::norms::keys::ESV_MAX_BASE_BEFORE_2018))
}

/// The minimum wage on a date with its source (the value of [`rates::min_wage`]).
fn min_wage_src(ctx: &dyn engine::BoundedReads, date: NaiveDate) -> Result<(Amount, Source)> {
    norm_src(ctx, engine::norms::keys::MIN_WAGE, date)
}

/// The cap of the benefit of a calendar month for an insured event on `at` (ч. 3 ст. 17, ч. 2
/// ст. 19 Закону № 1105-XIV: «у розрахунку на місяць не повинна перевищувати розмір максимальної
/// величини бази нарахування єдиного внеску, з якої сплачено страхові внески»): the maximum base of
/// the last month of the base period, the same base from which the daily cap of п. 4 Порядку № 1266
/// is read (the base «з якої сплачено» is that of the base period, not of the month of the
/// benefit). `None` if the norm `payroll.benefit_month_cap` is not in force or says «лише денна
/// межа».
pub fn benefit_month_cap(
    ctx: &dyn engine::BoundedReads,
    at: NaiveDate,
) -> Result<Option<MonthCap>> {
    use crate::payroll::model::norms::{BENEFIT_MONTH_CAP, BenefitMonthCap};
    match BENEFIT_MONTH_CAP.version(ctx, at)?.map(|(v, _)| v) {
        None | Some(BenefitMonthCap::DailyOnly) => Ok(None),
        Some(BenefitMonthCap::MonthCap) => {
            let month = Period::of(at).prev();
            let (min_wage, min_wage_src) = min_wage_src(ctx, month.first_day())?;
            let (mult, mult_src) = max_base_mult_src(ctx, month.first_day())?;
            Ok(Some(MonthCap {
                month,
                min_wage,
                min_wage_src,
                mult,
                mult_src,
            }))
        }
    }
}

/// Inputs shared by both methods.
pub struct AverageInputs<'a> {
    pub cal: &'a Calendar,
    pub kinds: &'a Kinds,
    pub employee: &'a Employee,
    pub timeline: &'a Timeline,
    pub absences: &'a Absences,
    /// Accrual history of the employee (all recorders before the document) plus rows of the
    /// current document already calculated.
    pub facts: &'a [AccrualFact],
    /// How annual and one-off bonuses are spread (policy `annualBonusAvgMethod`).
    pub annual_bonus: AnnualBonusMethod,
    /// First day of accounting in this database ([`engine::closing::accounting_start`]): earlier
    /// months without data are missing, not zero ([`Average::missing`]).
    pub history_from: Option<NaiveDate>,
    /// Whether a date is a working day (a shift) in the employee's work schedule. When given, the
    /// worked days are the working days of that schedule ([`Self::worked_days`]; Порядок № 100,
    /// п. 8 абз. 1, pay by the average); `None` means the working days of the production calendar.
    /// On a five-day week both give the same days.
    pub schedule_day: Option<&'a dyn Fn(NaiveDate) -> bool>,
    /// The months whose monthly payroll («Нарахування зарплати») of the organization is posted
    /// within the history the average reads ([`PayrollMonths`]). A month counts as accrued when its
    /// payroll is posted or its earnings are the initial data, not when anything is accrued for it:
    /// the first half of the month, vacation pay or sick pay in it are part of its earnings, not
    /// all of them. `None` means not read (the payroll itself, whose base months precede the month
    /// it calculates), so any accrual of the month counts.
    pub payroll_months: Option<&'a PayrollMonths<'a>>,
}

/// What the program knows about the months of an employee's base periods: the employment, the
/// absences, the accrual history (initial data included) and the months whose payroll is posted.
/// The averages read the months through it ([`AverageInputs::month_earnings`]), and so does the
/// fingerprint of a base ([`BasePrint`]), so there is one rule for what a month is.
pub struct BaseView<'a> {
    pub employee: &'a Employee,
    pub timeline: &'a Timeline,
    pub absences: &'a Absences,
    pub facts: &'a [AccrualFact],
    /// The first day of accounting ([`AverageInputs::history_from`]).
    pub history_from: Option<NaiveDate>,
    /// The months whose monthly payroll is posted ([`AverageInputs::payroll_months`]).
    pub payroll_months: Option<&'a PayrollMonths<'a>>,
}

/// The data of a [`BaseView`] read now for an employee of `org`: what the fingerprint of the base
/// of a document is compared against (the stamp of its calculation,
/// `crate::payroll::documents::average_stamp`): the employee, his employment, the absences, the
/// accruals and initial data visible at the bound, the posted payrolls and the start of accounting.
/// It does not include the calendar, the kinds or the policy that an average also needs.
pub struct BaseData<'r> {
    employee: Employee,
    timeline: Timeline,
    absences: Absences,
    facts: Vec<AccrualFact>,
    history_from: Option<NaiveDate>,
    payroll_months: PayrollMonths<'r>,
}

impl<'r> BaseData<'r> {
    /// The data of `employee` of `org` visible at `bound`, without the document `exclude`; `None`
    /// if there is no such employee.
    pub fn load(
        ctx: &'r dyn PostingReads,
        org: &Id,
        employee: Ref<engine::kinds::Employee>,
        bound: MomentBound,
        exclude: Option<AnyDocRef>,
    ) -> Result<Option<BaseData<'r>>> {
        let employee = match ctx.catalog_item_opt(&employee.id())? {
            Some(item) if item.catalog_type == EMPLOYEE => Employee::from_item(&item)?,
            _ => return Ok(None),
        };
        Ok(Some(BaseData {
            timeline: Timeline::load(ctx, org, &employee)?,
            // Reads the absences, accruals and initial data of this one employee with bounded
            // reads.
            absences: Absences::load_of(ctx, org, &[employee.id], None)?,
            facts: crate::payroll::registers::payroll_accruals::employee_average_facts(
                ctx,
                org,
                employee.reference(),
                bound,
                exclude,
            )?,
            history_from: engine::closing::accounting_start(ctx, org)?,
            payroll_months: PayrollMonths::new(ctx, *org, bound),
            employee,
        }))
    }

    /// The failure of a read of the payroll months during a comparison ([`PayrollMonths::finish`]).
    pub fn finish(&self) -> Result<()> {
        self.payroll_months.finish()
    }

    pub fn view(&self) -> BaseView<'_> {
        BaseView {
            employee: &self.employee,
            timeline: &self.timeline,
            absences: &self.absences,
            facts: &self.facts,
            history_from: self.history_from,
            payroll_months: Some(&self.payroll_months),
        }
    }
}

/// What [`AverageInputs::take_out_unaccrued`] took out of an average.
#[derive(Default)]
struct TakenOut {
    months: Vec<Period>,
    days: u32,
    earnings: Amount,
}

struct Base {
    first: NaiveDate,
    last: NaiveDate,
    from: NaiveDate,
    months: Vec<Period>,
    /// Порядок № 1266, п. 3 абз. 2 on the day of the event ([`whole_month_rule`]); `None` if the
    /// paragraph is not in force (or for Порядок № 100), so only the days are excluded.
    whole: Option<WholeMonthExclusion>,
}

/// The number of months in the base period of Порядок № 1266 for an insured event on `at` (the norm
/// `payroll.avg1266_base_months`: 6 до 03.07.2015, 12 з 04.07.2015 — постанова № 439).
fn base_months_1266(ctx: &dyn engine::BoundedReads, at: NaiveDate) -> Result<i32> {
    let months = crate::payroll::model::norms::AVG1266_BASE_MONTHS.on(ctx, at)?;
    i32::try_from(months).map_err(|e| Error::internal(e.to_string()))
}

/// The number of months in the base period of Порядок № 100 for a vacation (or its compensation) on
/// `at` (the norm `payroll.avg_vacation_base_months`: 12 з 01.01.1995, п. 2 абз. 1 Порядку).
fn base_months_100(ctx: &dyn engine::BoundedReads, at: NaiveDate) -> Result<i32> {
    let months = crate::payroll::model::norms::AVG_VACATION_BASE_MONTHS.on(ctx, at)?;
    i32::try_from(months).map_err(|e| Error::internal(e.to_string()))
}

/// Порядок № 1266, п. 3 абз. 2 on the day of the insured event (the first day of incapacity or of
/// maternity leave; the average is computed once per event): which month of the base period is
/// excluded entirely. `None` before постанова № 837 (18.07.2025): only the days are excluded.
fn whole_month_rule(
    ctx: &dyn engine::BoundedReads,
    at: NaiveDate,
) -> Result<Option<WholeMonthExclusion>> {
    Ok(AVG1266_WHOLE_MONTH_EXCLUSION
        .version(ctx, at)?
        .map(|(rule, _)| rule))
}

/// Counted earnings of one month and the bonuses counted in part.
struct Counted {
    by_month: BTreeMap<Period, (Amount, Amount)>,
    bonuses: Vec<BonusShare>,
}

impl AverageInputs<'_> {
    fn base(&self, at: NaiveDate, months_back: i32, order: Order) -> Base {
        let event = Period::of(at);
        self.base_of(at, event.add_months(-months_back), event.prev(), order)
    }

    /// The base period of the months `first_month..=last_month` for an event on `at` (the start of
    /// the employment and the months before the hire are treated as in [`Self::base`]).
    fn base_of(
        &self,
        at: NaiveDate,
        first_month: Period,
        last_month: Period,
        order: Order,
    ) -> Base {
        let first = first_month.first_day();
        let last = last_month.last_day();
        // saturate: an employee with no start of employment in the period counts from its first day
        let start = self.timeline.employment_start(at).unwrap_or(first);
        let from = match order {
            // Порядок № 100, п. 2 абз. 3: the period starts on the 1st day of the month after the
            // hire, unless hired on the 1st or on the first working day of the month (ред. № 957:
            // «цей місяць враховується … як повний місяць»). With no full month yet, it takes the
            // time actually worked.
            Order::O100 | Order::O100Other if start > first => {
                let month_start = Period::of(start).first_day();
                let next = Period::of(start).next().first_day();
                let first_working_day = start == month_start
                    || start
                        .pred_opt()
                        .is_some_and(|prev| self.cal.working_days(month_start, prev) == 0);
                let candidate = if first_working_day { month_start } else { next };
                if candidate > last { start } else { candidate }
            }
            // Порядок № 1266, п. 26: in the first year of work the period is «фактично відпрацьовані
            // календарні місяці (з першого до першого числа)», so a month of the hire that did not
            // start on the 1st is outside it. The Порядок makes no exception for a hire on the
            // first working day of the month, unlike Порядок № 100. With no full month
            // yet, it is the time actually worked (п. 27).
            Order::O1266 if start > first => {
                let candidate = if start == Period::of(start).first_day() {
                    start
                } else {
                    Period::of(start).next().first_day()
                };
                if candidate > last { start } else { candidate }
            }
            // A hire before the base period takes this arm.
            Order::O100 | Order::O100Other | Order::O1266 => first.max(start),
        };
        let months = first_month
            .through(last_month)
            .filter(|p| p.last_day() >= from)
            .collect();
        Base {
            first,
            last,
            from,
            months,
            whole: None,
        }
    }

    /// Working days an employee worked in `from..=to`: the working days of the employment minus
    /// those of any absence. With [`Self::schedule_day`], the working days (shifts) of the
    /// employee's schedule without the days of his absences. Порядок № 100, п. 8 абз. 1 (ред.
    /// постанови № 1398 від 30.07.1999) divides the earnings «за фактично відпрацьовані протягом
    /// двох місяців робочі (календарні) дні на число відпрацьованих робочих днів (годин)»: these
    /// are the days the employee worked, not those of the organization's calendar (the norm
    /// mentions «графік підприємства» only in абз. 2 and 4).
    pub fn worked_days(&self, from: NaiveDate, to: NaiveDate) -> u32 {
        if let Some(working) = self.schedule_day {
            let id = self.employee.id;
            return self
                .timeline
                .clip(from, to)
                .into_iter()
                .map(|(a, b, _)| {
                    a.iter_days()
                        .take_while(|d| *d <= b)
                        .filter(|d| {
                            working(*d) && self.absences.days_of(&id, *d, *d, |_| true) == 0
                        })
                        .day_count()
                })
                .sum();
        }
        self.timeline
            .clip(from, to)
            .into_iter()
            .map(|(a, b, _)| {
                self.cal
                    .working_days(a, b)
                    .saturating_sub(self.absences.absent_working_days(
                        &self.employee.id,
                        a,
                        b,
                        self.cal,
                    ))
            })
            .sum()
    }

    /// Earnings of the base months as `(earnings, counted)` by month: `earnings` in the month they
    /// were accrued for, `counted` with the period bonuses spread over the months (Order 100 only,
    /// [`Self::bonus_shares`]).
    fn counted(&self, base: &Base, order: Order, include: impl Fn(&Id) -> bool) -> Counted {
        let mut out = Counted {
            by_month: BTreeMap::new(),
            bonuses: Vec::new(),
        };
        // Goes back the longest bonus period (a year) from the first month of the base, that month
        // included.
        let earliest = Period::of(base.from).add_months(1 - BonusPeriod::Year.months());
        for f in self.facts.iter().filter(|f| f.employee == self.employee.id) {
            if !include(&f.kind) {
                continue;
            }
            let period = self.kinds.get(&f.kind).and_then(|k| k.bonus_period);
            let in_base = base.months.contains(&f.action);
            match (order, period) {
                (Order::O100 | Order::O100Other, Some(p))
                    if f.action >= earliest && f.action <= Period::of(base.last) =>
                {
                    if in_base {
                        out.by_month
                            .entry(f.action)
                            .or_insert((Amount::ZERO, Amount::ZERO))
                            .0 += f.amount;
                    }
                    for (m, share) in self.bonus_shares(f, p, base, &mut out.bonuses) {
                        out.by_month
                            .entry(m)
                            .or_insert((Amount::ZERO, Amount::ZERO))
                            .1 += share;
                    }
                }
                _ if in_base => {
                    let e = out
                        .by_month
                        .entry(f.action)
                        .or_insert((Amount::ZERO, Amount::ZERO));
                    e.0 += f.amount;
                    e.1 += f.amount;
                }
                _ => {}
            }
        }
        out
    }

    /// Splits a period bonus across the base months (Порядок № 100, п. 3 абз. 3 у ред. постанови
    /// № 917 від 01.09.2021): «Премії (в тому числі за місяць) та інші заохочувальні виплати за
    /// підсумками роботи за певний період … враховуються в заробіток періоду, який відповідає
    /// кількості місяців, за які вони нараховані, починаючи з місяця, в якому вони нараховані. Для
    /// цього до заробітку відповідних місяців розрахункового періоду додається частина, яка
    /// визначається діленням суми премії … на кількість відпрацьованих робочих днів періоду, за
    /// який вони нараховані, та множенням на кількість відпрацьованих робочих днів відповідного
    /// місяця, що припадає на розрахунковий період … не більше фактично нарахованої суми». The
    /// bonus period is `bonusFrom..bonusTo`, otherwise the months of the kind (month 1, quarter 3,
    /// half-year 6, year 12; one-off 1) ending with the month of accrual. The policy
    /// `annualBonusAvgMethod = months` takes an equal part of the bonus for each such month instead
    /// of the worked days (an option of the accounting policy, unverified).
    fn bonus_shares(
        &self,
        f: &AccrualFact,
        kind_period: BonusPeriod,
        base: &Base,
        bonuses: &mut Vec<BonusShare>,
    ) -> Vec<(Period, Amount)> {
        let months_of_kind = kind_period.months();
        let (bf, bt) = match (f.bonus_from, f.bonus_to) {
            (Some(a), Some(b)) if a <= b => (a, b),
            _ => (
                f.action.add_months(-(months_of_kind - 1)).first_day(),
                f.action.last_day(),
            ),
        };
        // Counts the months of the bonus period, at least one.
        let n = (Period::of(bf).months_until(Period::of(bt)) + 1).max(1);
        let targets: Vec<(Period, NaiveDate, NaiveDate)> = (0..n)
            .map(|i| f.action.add_months(i))
            .filter(|m| base.months.contains(m))
            .map(|m| (m, m.first_day().max(base.from), m.last_day()))
            .filter(|(_, a, b)| a <= b)
            .collect();
        let whole_days = self.worked_days(bf, bt);
        let by_months = self.annual_bonus == AnnualBonusMethod::Months || whole_days == 0;
        // A whole bonus in its own (single) month needs no explanation.
        let plain = n == 1 && targets.len() == 1 && targets[0].0 == f.action;
        // The parts are rounded cumulatively: their sum is the bonus × the counted days (months) /
        // the days (months) of its period, rounded once, and never more than the bonus.
        let mut out = Vec::new();
        let mut part_total = 0u32;
        let mut taken = Amount::ZERO;
        for (m, a, b) in &targets {
            part_total += if by_months {
                1
            } else {
                self.worked_days(*a, *b)
            };
            let whole = if by_months {
                n.unsigned_abs()
            } else {
                whole_days
            };
            let upto =
                Amount::new(f.amount.decimal() * Decimal::from(part_total) / Decimal::from(whole))
                    .min_of(f.amount);
            let share = upto - taken;
            taken = upto;
            if !share.is_zero() {
                out.push((*m, share));
            }
        }
        if plain && out.first().is_some_and(|(_, x)| *x == f.amount) {
            return out;
        }
        let (Some(first), Some(last)) = (targets.first(), targets.last()) else {
            // The months of the bonus are outside the base period.
            return out;
        };
        bonuses.push(BonusShare {
            amount: f.amount,
            from: bf,
            to: bt,
            accrued: f.action,
            by_months,
            whole: if by_months {
                n.unsigned_abs()
            } else {
                whole_days
            },
            part: part_total,
            span: (first.0, last.0),
            counted: out.iter().map(|x| x.1).sum(),
        });
        out
    }

    fn initial_excluded(&self, pred: impl Fn(&Period) -> bool, order: Order) -> u32 {
        if order == Order::O100Other {
            return 0;
        }
        // Initial data: sick days count for Order 1266 only, days without kept earnings for both.
        let initial: Days = self
            .facts
            .iter()
            .filter(|f| f.employee == self.employee.id && pred(&f.action))
            .map(|f| match order {
                Order::O1266 => f.excluded_days + f.unpaid_days,
                Order::O100 | Order::O100Other => f.unpaid_days,
            })
            .sum();
        // saturating: more days than `u32` holds exclude the whole base anyway
        // saturate: a count of days, non-negative by construction, fits the type
        u32::try_from(initial.get().max(0)).unwrap_or(u32::MAX)
    }

    fn excluded(&self, base: &Base, order: Order) -> u32 {
        if order == Order::O1266 {
            return self
                .month_parts(base)
                .into_iter()
                .map(|(m, from, to)| self.excluded_in(m, from, to, order, base.whole))
                .sum();
        }
        let from_docs = self
            .absences
            .days_of(&self.employee.id, base.from, base.last, |k| {
                order.excludes(k)
            });
        from_docs + self.initial_excluded(|p| base.months.contains(p), order)
    }

    /// Salary and rate on a date with their sources: the terms of the personnel orders
    /// (`payroll.hr`), else the card of the employee.
    fn terms(&self, at: NaiveDate) -> (Amount, Source, Decimal, Source) {
        let reg = |field: &'static str| {
            Source::register(HR_REGISTER)
                .filter("employee", self.employee.id)
                .filter("field", field)
                .through(at)
        };
        match self
            .timeline
            .terms_on(at)
            .map(OnDate::into_value)
            .or_else(|| self.timeline.last_terms(at).map(OnDate::into_value))
        {
            Some(t) => (t.salary, reg("salary"), t.rate.value(), reg("workRate")),
            None => (
                self.employee.salary,
                Source::catalog(EMPLOYEE, self.employee.id, "salary"),
                self.employee.work_rate.value(),
                Source::catalog(EMPLOYEE, self.employee.id, "workRate"),
            ),
        }
    }

    /// Excluded days of one month part of the base period, and why; `whole` is the rule of п. 3
    /// абз. 2 Порядку № 1266 on the day of the event ([`Base::whole`]).
    fn excluded_why(
        &self,
        month: Period,
        from: NaiveDate,
        to: NaiveDate,
        order: Order,
        whole: Option<WholeMonthExclusion>,
    ) -> (u32, Vec<&'static str>) {
        // Порядок № 1266, п. 3 абз. 2 (з 18.07.2025, постанова № 837; з 01.05.2026 — № 533): a
        // month not worked for good reasons is excluded entirely: all its calendar days or all its
        // working days, depending on the redaction in force on the day of the event.
        if order == Order::O1266
            && from == month.first_day()
            && to == month.last_day()
            && let Some(rule) = whole
        {
            let whole_month = match rule {
                WholeMonthExclusion::CalendarMonth => {
                    self.absences
                        .days_of(&self.employee.id, from, to, |k| order.excludes(k))
                        == calendar_days(from, to)
                }
                WholeMonthExclusion::AllWorkingDays => {
                    let working = self.cal.working_days(from, to);
                    working > 0
                        && self.absences.working_days_of(
                            &self.employee.id,
                            from,
                            to,
                            self.cal,
                            |k| order.excludes(k),
                        ) == working
                }
            };
            if whole_month {
                return (calendar_days(from, to), vec![r::AVG_EXCLUDED_WHOLE_MONTH]);
            }
        }
        let from_docs = self
            .absences
            .days_of(&self.employee.id, from, to, |k| order.excludes(k));
        let initial = self.initial_excluded(|p| *p == month, order);
        let mut why = Vec::new();
        if from_docs > 0 {
            for k in ABSENCE_KINDS {
                let code = exclusion_code(k);
                if order.excludes(k)
                    && !why.contains(&code)
                    && self
                        .absences
                        .days_of(&self.employee.id, from, to, |x| x == k)
                        > 0
                {
                    why.push(code);
                }
            }
        }
        if initial > 0 {
            why.push(r::AVG_EXCLUDED_INITIAL_DATA);
        }
        (from_docs + initial, why)
    }

    /// Excluded days of one month part of the base period.
    fn excluded_in(
        &self,
        month: Period,
        from: NaiveDate,
        to: NaiveDate,
        order: Order,
        whole: Option<WholeMonthExclusion>,
    ) -> u32 {
        self.excluded_why(month, from, to, order, whole).0
    }

    fn month_parts(&self, base: &Base) -> Vec<(Period, NaiveDate, NaiveDate)> {
        base.months
            .iter()
            .map(|m| (*m, m.first_day().max(base.from), m.last_day()))
            .collect()
    }

    fn months_100_of(&self, base: &Base, earnings: &Counted) -> Vec<AverageMonth> {
        self.month_parts(base)
            .into_iter()
            .map(|(period, from, to)| {
                let calendar = calendar_days(from, to);
                let holidays = self.cal.observed_holidays(from, to);
                let (excluded, why) = self.excluded_why(period, from, to, Order::O100, None);
                let (e, c) = earnings
                    .by_month
                    .get(&period)
                    .copied()
                    // saturate: a month without accruals has a zero base and zero earnings
                    .unwrap_or((Amount::ZERO, Amount::ZERO));
                AverageMonth {
                    period,
                    from,
                    to,
                    calendar_days: calendar,
                    holidays,
                    excluded_days: excluded,
                    days: (calendar - holidays).saturating_sub(excluded),
                    earnings: e,
                    counted: c,
                    max_base: None,
                    esv_paid: None,
                    norm_days: None,
                    why,
                }
            })
            .collect()
    }

    /// Months of the Order 100 base period on `at` (see [`order_100`](Self::order_100)): their
    /// days and earnings add up to the average's days and earnings.
    pub fn months_100(&self, ctx: &dyn PostingReads, at: NaiveDate) -> Result<Vec<AverageMonth>> {
        let base = self.base(at, base_months_100(ctx, at)?, Order::O100);
        let kinds = self.kinds;
        let earnings = self.counted(&base, Order::O100, |k| {
            kinds.get(k).is_some_and(|k| k.avg100)
        });
        Ok(self.months_100_of(&base, &earnings))
    }

    fn months_1266_of(
        &self,
        ctx: &dyn engine::BoundedReads,
        base: &Base,
        earnings: &Counted,
        rule: DiiaBase,
    ) -> Result<Vec<AverageMonth>> {
        let mut out = Vec::new();
        for (period, from, to) in self.month_parts(base) {
            let calendar = calendar_days(from, to);
            let (excluded, why) = self.excluded_why(period, from, to, Order::O1266, base.whole);
            // п. 3 абз. 2: a month excluded from the base period is excluded together with what was
            // accrued for it, so its earnings are shown but not counted.
            let whole_month = why.contains(&r::AVG_EXCLUDED_WHOLE_MONTH);
            let e = earnings
                .by_month
                .get(&period)
                .map(|x| x.0)
                // saturate: a month without ESV paid has 0
                .unwrap_or(Amount::ZERO);
            // A month without earnings needs no maximum base: an old month may have no parameters,
            // and the earnings calculation never reads them.
            let max_base = if e.is_zero() {
                // saturate: a zero base never reads the maximum base, so a norm missing for an
                // early year is not an error here (see above)
                rates::max_base(ctx, period.first_day()).ok()
            } else {
                Some(rates::max_base(ctx, period.first_day())?)
            };
            // For a specialist of a Дія Сіті resident, takes the salary «з якої фактично сплачено
            // страхові внески» (the minimum wage even above the accrued salary).
            let esv_paid = self.diia_esv_paid(ctx, period, e, rule)?;
            // saturate: a month with no separate ESV-paid amount for a Дія Сіті specialist uses the
            // ESV of the base
            let paid = esv_paid.unwrap_or(e);
            out.push(AverageMonth {
                period,
                from,
                to,
                calendar_days: calendar,
                holidays: 0,
                excluded_days: excluded,
                days: calendar.saturating_sub(excluded),
                earnings: e,
                counted: if whole_month {
                    Amount::ZERO
                } else {
                    // saturate: with no maximum base read (a zero base), the paid amount stands
                    max_base.map_or(paid, |m| paid.min_of(m))
                },
                max_base,
                esv_paid,
                norm_days: None,
                why,
            });
        }
        Ok(out)
    }

    /// Months of the Order 1266 base period on `at` (see [`order_1266`](Self::order_1266)):
    /// earnings limited by the maximum ESV base of each month.
    pub fn months_1266(&self, ctx: &ReadCtx<'_>, at: NaiveDate) -> Result<Vec<AverageMonth>> {
        let mut base = self.base(at, base_months_1266(ctx, at)?, Order::O1266);
        base.whole = whole_month_rule(ctx, at)?;
        let kinds = self.kinds;
        let earnings = self.counted(&base, Order::O1266, |k| {
            kinds.get(k).is_some_and(|k| k.avg1266)
        });
        self.months_1266_of(ctx, &base, &earnings, DiiaBase::MinimumWage)
    }

    fn months_100_other_of(&self, base: &Base, earnings: &Counted) -> Vec<AverageMonth> {
        self.month_parts(base)
            .into_iter()
            .map(|(period, from, to)| {
                let (e, c) = earnings
                    .by_month
                    .get(&period)
                    .copied()
                    // saturate: a month without accruals has a zero base and zero earnings
                    .unwrap_or((Amount::ZERO, Amount::ZERO));
                AverageMonth {
                    period,
                    from,
                    to,
                    calendar_days: calendar_days(from, to),
                    holidays: 0,
                    excluded_days: 0,
                    days: self.worked_days(from, to),
                    earnings: e,
                    counted: c,
                    max_base: None,
                    esv_paid: None,
                    norm_days: Some(self.cal.month_norm(period)),
                    why: Vec::new(),
                }
            })
            .collect()
    }

    /// An average from its parts: the numbers by [`Average::daily_t`].
    fn average(
        &self,
        order: Order,
        from: Option<NaiveDate>,
        base: &Base,
        earnings: Amount,
        days: u32,
        mut parts: AverageParts,
    ) -> Average {
        parts.unknown = self.missing_months(base);
        parts.history_from = self.history_from;
        parts.base = Some((base.from, base.last));
        Average {
            order,
            from,
            to: base.last,
            earnings,
            days: AverageDays::of(order, days),
            daily: Amount::ZERO,
            exact: None,
            by_salary: parts.salary.is_some(),
            capped_from: None,
            cap_reason: String::new(),
            parts,
            diia_cap: None,
        }
        .settle()
    }

    /// Order 100 average on the first day of a vacation (or the dismissal date).
    pub fn order_100(
        &self,
        ctx: &dyn engine::BoundedReads,
        at: NaiveDate,
    ) -> Result<AverageResult> {
        let base = self.base(at, base_months_100(ctx, at)?, Order::O100);
        Ok(AverageResult::of(
            self.order_100_of(ctx, at, base)?,
            Vec::new(),
        ))
    }

    /// The average for compensating the vacation days earned by `last_day`, 31.12.2023 (Порядок
    /// № 100, абз. 2 п. 2, постанова КМУ № 957: «виходячи з виплат, нарахованих у 2023 році»). It
    /// takes the months of that year, up to the month before the payment if paid in 2023 (the
    /// letter of Мінекономіки of 01.02.2024: from 01.01.2023 to the first day of the month of the
    /// payment), with the same counted earnings, days and exclusions as [`Self::order_100`]. The
    /// caller decides when to apply it, by the norm `payroll.compensation_base_2023`.
    pub fn order_100_rights_before_2024(
        &self,
        ctx: &dyn engine::BoundedReads,
        at: NaiveDate,
        last_day: NaiveDate,
    ) -> Result<AverageResult> {
        let year_end = Period::of(last_day);
        let first = Period::new(year_end.year(), 1)?;
        let last = Period::of(at).prev().min(year_end);
        let base = self.base_of(at, first, last, Order::O100);
        Ok(AverageResult::of(
            self.order_100_of(ctx, at, base)?,
            Vec::new(),
        ))
    }

    /// The average of Порядок № 100 (п. 2, 4, 7) over the base period `base`.
    fn order_100_of(
        &self,
        ctx: &dyn engine::BoundedReads,
        at: NaiveDate,
        base: Base,
    ) -> Result<Average> {
        let kinds = self.kinds;
        let counted = self.counted(&base, Order::O100, |k| {
            kinds.get(k).is_some_and(|k| k.avg100)
        });
        let earnings: Amount = counted.by_month.values().map(|x| x.1).sum();
        let days = if base.from > base.last {
            0
        } else {
            self.cal
                .days_without_holidays(base.from, base.last)
                .saturating_sub(self.excluded(&base, Order::O100))
        };
        // п. 7 абз. 1: a month worked but not accrued yet is left out of the days as well as the
        // earnings, so the average is preliminary until its payroll (as for a business trip).
        let mut months = self.months_100_of(&base, &counted);
        let out = self.take_out_unaccrued(&mut months, base.from, base.last);
        let (earnings, days) = (earnings - out.earnings, days.saturating_sub(out.days));
        if earnings.is_positive() && days > 0 {
            let parts = AverageParts {
                months,
                bonuses: counted.bonuses,
                unaccrued: out.months,
                ..AverageParts::default()
            };
            return Ok(self.average(Order::O100, Some(base.from), &base, earnings, days, parts));
        }
        let unaccrued = out.months;
        let year_days = self.cal.days_without_holidays(base.first, base.last);
        let salary = self.salary_base(
            ctx,
            at,
            SalaryDivisor::Days {
                months: 12,
                days: AverageDays::Calendar(Days::new(i64::from(year_days))),
                from: base.first,
                to: base.last,
            },
        )?;
        // If no worked month is accrued yet, the average comes from the salary and is still
        // preliminary.
        let parts = AverageParts {
            salary: Some(salary),
            unaccrued,
            ..AverageParts::default()
        };
        Ok(self.average(Order::O100, None, &base, Amount::ZERO, year_days, parts))
    }

    /// Salary and rate for an average without earnings (Порядок № 100, п. 4: «Якщо розмір
    /// посадового окладу є меншим від … мінімальної заробітної плати, середня … розраховується
    /// з … мінімальної заробітної плати на час розрахунку; у разі … неповного робочого часу —
    /// пропорційно до умов укладеного трудового договору»). Hourly rates are kept as they are.
    fn salary_base(
        &self,
        ctx: &dyn engine::BoundedReads,
        at: NaiveDate,
        divisor: SalaryDivisor,
    ) -> Result<SalaryBase> {
        let (salary, salary_src, rate, rate_src) = self.terms(at);
        let mut min_wage = None;
        // Takes the pay system of the terms on the date; an hourly tariff is kept.
        if !self
            .timeline
            .dims_on(self.employee, at)
            .into_value()
            .pay_basis
            .is_hourly()
        {
            let (mw, src) = min_wage_src(ctx, at)?;
            if mw > salary {
                min_wage = Some((mw, src));
            }
        }
        Ok(SalaryBase {
            salary,
            salary_src,
            rate: WorkRate::new(rate),
            rate_src,
            min_wage,
            divisor,
        })
    }

    /// Order 100 average of the other cases (2 months before the month of `at`): the daily
    /// average over the worked working days, and the average monthly earnings for the
    /// severance pay (`daily × working days of the 2 months / 2`, [`Average::monthly`]).
    pub fn order_100_other(
        &self,
        ctx: &dyn engine::BoundedReads,
        at: NaiveDate,
    ) -> Result<(AverageResult, Amount)> {
        let (avg, monthly) = self.order_100_other_of(ctx, at)?;
        Ok((AverageResult::of(avg, Vec::new()), monthly))
    }

    /// [`Self::order_100_other`] before its gaps are reported.
    fn order_100_other_of(
        &self,
        ctx: &dyn engine::BoundedReads,
        at: NaiveDate,
    ) -> Result<(Average, Amount)> {
        let (months_n, months_src, months_back, base, earlier) = self.base_100_other(ctx, at)?;
        let kinds = self.kinds;
        let counted = self.counted(&base, Order::O100Other, |k| {
            kinds.get(k).is_some_and(|k| k.avg100_other)
        });
        let earnings: Amount = counted.by_month.values().map(|x| x.1).sum();
        let worked = self.worked_in(&base);
        let norm: u32 = Period::of(base.first)
            .through(Period::of(base.last))
            .map(|p| self.cal.month_norm(p))
            .sum();
        // п. 8 абз. 1: the earnings «за фактично відпрацьовані протягом двох місяців робочі дні»
        // over the number of those days. A month not accrued yet is left out of both (the business
        // trip, the severance of a dismissal, the pay by the average).
        let mut months = self.months_100_other_of(&base, &counted);
        let out = self.take_out_unaccrued(&mut months, base.from, base.last);
        let (earnings, worked) = (earnings - out.earnings, worked.saturating_sub(out.days));
        let unaccrued = out.months;
        if earnings.is_positive() && worked > 0 {
            let parts = AverageParts {
                months,
                bonuses: counted.bonuses,
                unaccrued,
                earlier,
                norm: Some(NormDays {
                    days: norm,
                    from: base.first,
                    to: base.last,
                    months: months_n,
                    months_src: months_src.clone(),
                }),
                ..AverageParts::default()
            };
            let avg = self.average(
                Order::O100Other,
                Some(base.from),
                &base,
                earnings,
                worked,
                parts,
            );
            let monthly = avg.monthly();
            return Ok((avg, monthly));
        }
        // п. 8 абз. 2: from the salary (not below the minimum wage, п. 4) × 2 months over the
        // working days of the two calendar months before the month of the event
        let two_from = Period::of(at).add_months(-months_back);
        let two_to = Period::of(at).prev();
        let two_months: u32 = two_from
            .through(two_to)
            .map(|p| self.cal.month_norm(p))
            .sum();
        let salary = self.salary_base(
            ctx,
            at,
            SalaryDivisor::Days {
                months: months_n,
                days: AverageDays::Working(kernel::WorkingDays::new(i64::from(two_months))),
                from: two_from.first_day(),
                to: two_to.last_day(),
            },
        )?;
        let parts = AverageParts {
            salary: Some(salary),
            earlier,
            unaccrued,
            ..AverageParts::default()
        };
        let avg = self.average(
            Order::O100Other,
            None,
            &base,
            Amount::ZERO,
            two_months,
            parts,
        );
        let monthly = avg.monthly();
        Ok((avg, monthly))
    }

    /// The 2-month average of a business trip ordered before the payroll of a base month:
    /// [`Self::order_100_other`], also returning the names of the base-period months not accrued
    /// yet. They are left out of its earnings and days, and the average is preliminary.
    pub fn order_100_other_trip(
        &self,
        ctx: &dyn engine::BoundedReads,
        at: NaiveDate,
    ) -> Result<(AverageResult, Vec<String>)> {
        let (avg, _) = self.order_100_other_of(ctx, at)?;
        let labels = avg.parts.unaccrued.iter().map(|m| m.label_ua()).collect();
        Ok((AverageResult::of(avg, Vec::new()), labels))
    }

    /// Takes the months of the base period `first..=last` not accrued yet out of the rows of the
    /// table `months` (sets their days and counted earnings to zero, with the reason
    /// [`r::AVG_MONTH_NOT_ACCRUED`]) and returns them with the earnings and days taken out. A month
    /// without days (wholly on leave without pay or child care) has nothing to wait for.
    fn take_out_unaccrued(
        &self,
        months: &mut [AverageMonth],
        first: NaiveDate,
        last: NaiveDate,
    ) -> TakenOut {
        let mut out = TakenOut::default();
        let unaccrued = self.unaccrued_months(first, last);
        for row in months
            .iter_mut()
            .filter(|m| m.days > 0 && unaccrued.contains(&m.period))
        {
            out.months.push(row.period);
            out.days += row.days;
            out.earnings += row.counted;
            row.days = 0;
            row.counted = Amount::ZERO;
            row.why.push(r::AVG_MONTH_NOT_ACCRUED);
        }
        out
    }

    /// Worked working days of the base period.
    fn worked_in(&self, base: &Base) -> u32 {
        if base.from > base.last {
            0
        } else {
            self.worked_days(base.from, base.last)
        }
    }

    fn base_1266(
        &self,
        ctx: &dyn engine::BoundedReads,
        at: NaiveDate,
        rule: DiiaBase,
    ) -> Result<(Base, Amount, u32, Vec<AverageMonth>)> {
        let mut base = self.base(at, base_months_1266(ctx, at)?, Order::O1266);
        base.whole = whole_month_rule(ctx, at)?;
        let kinds = self.kinds;
        let counted = self.counted(&base, Order::O1266, |k| {
            kinds.get(k).is_some_and(|k| k.avg1266)
        });
        let days = if base.from > base.last {
            0
        } else {
            calendar_days(base.from, base.last).saturating_sub(self.excluded(&base, Order::O1266))
        };
        let months = self.months_1266_of(ctx, &base, &counted, rule)?;
        // The earnings are the counted earnings of the months: within the maximum ESV base and, for
        // a specialist of a Дія Сіті resident, the salary the ESV was paid from.
        let earnings = months.iter().map(|m| m.counted).sum();
        Ok((base, earnings, days, months))
    }

    fn by_earnings_or_salary(
        &self,
        base: &Base,
        earnings: Amount,
        days: u32,
        months: Vec<AverageMonth>,
        at: NaiveDate,
        (avg_days, avg_days_src): &(Decimal, Source),
    ) -> Average {
        if earnings.is_positive() && days > 0 {
            // The payment is computed from the unrounded daily average.
            let parts = AverageParts {
                months,
                ..AverageParts::default()
            };
            self.average(Order::O1266, Some(base.from), base, earnings, days, parts)
        } else {
            // Порядок № 1266, п. 28 і п. 5: with no earnings or on the first day of work, the
            // average is the salary (its part for part-time) on the day of the event / 30,44.
            let (salary, salary_src, rate, rate_src) = self.terms(at);
            let parts = AverageParts {
                salary: Some(SalaryBase {
                    salary,
                    salary_src,
                    rate: WorkRate::new(rate),
                    rate_src,
                    min_wage: None,
                    divisor: SalaryDivisor::AvgMonth(*avg_days, avg_days_src.clone()),
                }),
                ..AverageParts::default()
            };
            self.average(
                Order::O1266,
                None,
                base,
                Amount::ZERO,
                Period::of(at).days(),
                parts,
            )
        }
    }

    /// The cap: the maximum ESV base of the last month of the base period / 30,44 (Порядок № 1266,
    /// п. 4).
    fn max_base_cap(
        &self,
        ctx: &dyn engine::BoundedReads,
        at: NaiveDate,
        (avg_days, avg_days_src): &(Decimal, Source),
    ) -> Result<Cap> {
        let cap_month = Period::of(at).prev();
        let (min_wage, min_wage_src) = min_wage_src(ctx, cap_month.first_day())?;
        let (mult, mult_src) = max_base_mult_src(ctx, cap_month.first_day())?;
        let mult = (mult.exact().decimal(), mult_src);
        Ok(Cap {
            kind: CapKind::MaxBase,
            month: cap_month,
            min_wage,
            min_wage_src,
            mult: Some(mult),
            avg_days: FractionalDays::new(*avg_days),
            avg_days_src: avg_days_src.clone(),
            before: Amount::ZERO,
        })
    }

    /// Order 1266 average on the first day of a sick leave; `short_tenure` means an insurance
    /// tenure of less than 6 months in the last 12 months.
    pub fn order_1266(
        &self,
        ctx: &dyn engine::BoundedReads,
        at: NaiveDate,
        short_tenure: bool,
    ) -> Result<AverageResult> {
        self.order_1266_by(ctx, at, short_tenure, DiiaBase::MinimumWage)
    }

    /// [`Self::order_1266`] for a specialist of a Дія Сіті resident, from the accrued salary, not
    /// above the minimum wage ([`DiiaBase::AccruedUpToMinimumWage`]): how the Pension Fund may
    /// count it from the report on the ESV. Used only for the warning of the sick leave.
    pub fn order_1266_diia_accrued(
        &self,
        ctx: &dyn engine::BoundedReads,
        at: NaiveDate,
        short_tenure: bool,
    ) -> Result<AverageResult> {
        self.order_1266_by(ctx, at, short_tenure, DiiaBase::AccruedUpToMinimumWage)
    }

    fn order_1266_by(
        &self,
        ctx: &dyn engine::BoundedReads,
        at: NaiveDate,
        short_tenure: bool,
        rule: DiiaBase,
    ) -> Result<AverageResult> {
        let (base, earnings, days, months) = self.base_1266(ctx, at, rule)?;
        // A month of the base period worked but not accrued yet is not a month without earnings:
        // the benefit waits for its payroll (the caller refuses to post).
        let not_accrued = self.not_accrued_1266(&base);
        let avg_days = rates::avg_month_days_src(ctx, at)?;
        // The caps are daily averages too, unrounded.
        let mut cap = self.max_base_cap(ctx, at, &avg_days)?;
        if short_tenure
            && rates::flag(ctx, crate::payroll::model::norms::SICK_SHORT_TENURE_CAP, at)?
        {
            // п. 1 ч. 4 ст. 12 Закону № 1105-XIV (до 31.12.2022 — ч. 4 ст. 19) says «мінімальної
            // заробітної плати, встановленої на час настання страхового випадку», and Порядок
            // № 1266, п. 29 абз. 2 says «у місяці настання»; the parameter is in force from
            // 01.01.2015.
            let (min_wage, min_wage_src) = min_wage_src(ctx, at)?;
            let by_min_wage = Cap {
                kind: CapKind::ShortTenure,
                month: Period::of(at),
                min_wage,
                min_wage_src,
                mult: None,
                avg_days: FractionalDays::new(avg_days.0),
                avg_days_src: avg_days.1.clone(),
                before: Amount::ZERO,
            };
            if by_min_wage.value() < cap.value() {
                cap = by_min_wage;
            }
        }
        let diia_cap = self.diia_benefit_cap(ctx, at, &months, &avg_days)?;
        let avg = self.by_earnings_or_salary(&base, earnings, days, months, at, &avg_days);
        let mut avg = avg.with_cap(cap);
        // Applied by the sick pay to the days of the Pension Fund.
        avg.diia_cap = diia_cap;
        Ok(AverageResult::of(avg, not_accrued))
    }

    /// Order 1266 average of the maternity benefit on its first day: not more than the maximum ESV
    /// base of the last base month / 30,44 and not less than the minimum wage / 30,44 (ч. 2 ст. 19
    /// Закону № 1105-XIV; Порядок № 1266, п. 4). With `short_tenure` (an insurance tenure of less
    /// than 6 months in the last 12 months) it is not more than 2 minimum wages / 30,44.
    pub fn order_1266_maternity(
        &self,
        ctx: &dyn engine::BoundedReads,
        at: NaiveDate,
        short_tenure: bool,
    ) -> Result<AverageResult> {
        // The minimum wage the contribution was paid from, as the sick pay.
        let (base, earnings, days, months) = self.base_1266(ctx, at, DiiaBase::MinimumWage)?;
        // A month worked and not accrued yet: as the sick leave.
        let not_accrued = self.not_accrued_1266(&base);
        let avg_days = rates::avg_month_days_src(ctx, at)?;
        let mut cap = self.max_base_cap(ctx, at, &avg_days)?;
        let (min_wage, min_wage_src) = min_wage_src(ctx, at)?;
        // Takes the limit of the law in force on the day of the event, with the version it was read
        // from.
        let short_tenure_mult = if short_tenure {
            crate::payroll::model::norms::MATERNITY_SHORT_TENURE_MW_MULT
                .version(ctx, at)?
                .map(|(m, v)| {
                    (
                        m.exact().decimal(),
                        Source::norm(
                            crate::payroll::model::norms::MATERNITY_SHORT_TENURE_MW_MULT.code(),
                            v.valid_from,
                            v.legal_ref,
                        ),
                    )
                })
        } else {
            None
        };
        if let Some(mult) = short_tenure_mult {
            // ч. 4 ст. 12 п. 2 Закону № 1105-XIV: «не більше за розмір допомоги, обчислений із
            // двократного розміру мінімальної заробітної плати, встановленої на час настання
            // страхового випадку»; Порядок № 1266, п. 29 абз. 3 adds «в розрахунку на місяць не
            // вище двократного розміру мінімальної заробітної плати … у місяці настання», and п. 5
            // divides by 30,44.
            let by_min_wage = Cap {
                kind: CapKind::ShortTenureMaternity,
                month: Period::of(at),
                min_wage,
                min_wage_src: min_wage_src.clone(),
                mult: Some(mult),
                avg_days: FractionalDays::new(avg_days.0),
                avg_days_src: avg_days.1.clone(),
                before: Amount::ZERO,
            };
            if by_min_wage.value() < cap.value() {
                cap = by_min_wage;
            }
        }
        let floor = Cap {
            kind: CapKind::FloorMinWage,
            month: Period::of(at),
            min_wage,
            min_wage_src,
            mult: None,
            avg_days: FractionalDays::new(avg_days.0),
            avg_days_src: avg_days.1.clone(),
            before: Amount::ZERO,
        };
        // For a specialist of a Дія Сіті resident the average is not above the salary the ESV was
        // paid from in the last month / 30,44 (Порядок № 1266 п. 2 абз. 4), but not below the floor
        // of ч. 2 ст. 19 Закону № 1105-XIV — the minimum wage «на час настання страхового випадку»,
        // for every insured person. When the minimum wage of the event (2027) exceeds that of the
        // last base month (2026), the cap of the resolution is below the floor of the law: the
        // floor wins — the law is above the resolution, and ст. 19 ч. 1 sets the base of a
        // resident, not a cap by the last month (unverified: check the practice of the Pension
        // Fund; scenario `payroll/diia-city-maternity-2027-floor-above-cap`).
        if let Some(diia) = self.diia_benefit_cap(ctx, at, &months, &avg_days)?
            && diia.value() < cap.value()
        {
            cap = diia;
        }
        let avg = self.by_earnings_or_salary(&base, earnings, days, months, at, &avg_days);
        let avg = if avg.daily_exact() > cap.value() && cap.value() >= floor.value() {
            avg.with_cap(cap)
        } else {
            avg.with_cap(floor)
        };
        Ok(AverageResult::of(avg, not_accrued))
    }
}
