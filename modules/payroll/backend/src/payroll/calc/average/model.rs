//! The daily average and what it is computed from ([`Average`], [`AverageParts`]): the one function
//! that gives its number and its trace ([`Average::daily_t`]), and the table of the base-period
//! months and of the bonuses counted in part. [`super::AverageInputs`] reads them from the inputs.

use crate::hr::WorkRate;
use chrono::NaiveDate;
use engine::norms::Multiple;
use engine::prelude::*;
use kernel::FractionalDays;
use kernel::trace::{Calc, Reason, Source, Trace, TraceTable, Unit, Val, Value};
use kernel::{Days, Exact, Percent, WorkingDays};

use crate::hr::AbsenceKind;
use crate::payroll::domain::rules;
use crate::payroll::domain::rules::average::avg_reasons as r;
use crate::payroll::domain::rules::average::benefit_params;
use crate::payroll::explain::average as rule;
use crate::payroll::rules::notices::PayrollNotice;
use engine::notice::Notice;

/// Method of an average.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    /// Порядок №100, 12 months (vacations).
    O100,
    /// Порядок №100, 2 months (other cases).
    O100Other,
    /// Порядок №1266.
    O1266,
}

impl Order {
    pub fn label(self) -> &'static str {
        match self {
            Order::O100 => "Порядок № 100",
            Order::O100Other => "Порядок № 100, 2 місяці",
            Order::O1266 => "Порядок № 1266",
        }
    }

    /// The calculation rule of the daily average of this method.
    pub fn rule(self) -> &'static str {
        match self {
            Order::O100 => rule::AVERAGE_100,
            Order::O100Other => rule::AVERAGE_100_OTHER,
            Order::O1266 => rule::AVERAGE_1266,
        }
    }

    /// The method of the daily average for a calculation rule code.
    pub fn of_rule(code: &str) -> Option<Order> {
        [Order::O100, Order::O100Other, Order::O1266]
            .into_iter()
            .find(|o| o.rule() == code)
    }

    pub(crate) fn excludes(self, k: AbsenceKind) -> bool {
        match self {
            Order::O100 => k.excluded_from_100(),
            Order::O100Other => false,
            Order::O1266 => k.excluded_from_1266(),
        }
    }
}

/// The days that the earnings of an average are divided by: the calendar days of the base period
/// (Порядок № 100 for a vacation, п. 7: the calendar days without holidays; Порядок № 1266, п. 5)
/// or the working days of the two months (Порядок № 100 in the other cases, п. 8). The method of
/// the average says which ([`AverageDays::of`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AverageDays {
    Calendar(Days),
    Working(WorkingDays),
}

impl AverageDays {
    /// `n` days in the unit of the method `order`.
    pub fn of(order: Order, n: u32) -> Self {
        let n = i64::from(n);
        match order {
            Order::O100 | Order::O1266 => AverageDays::Calendar(Days::new(n)),
            Order::O100Other => AverageDays::Working(WorkingDays::new(n)),
        }
    }

    /// The number of days.
    pub fn count(self) -> u32 {
        let n = match self {
            AverageDays::Calendar(d) => d.get(),
            AverageDays::Working(d) => d.get(),
        };
        // saturate: a count of days, non-negative by construction, fits the type
        u32::try_from(n).unwrap_or(0)
    }

    /// The same unit with `n` days (the business trip leaves out the months not accrued yet).
    pub fn with_count(self, n: u32) -> Self {
        let n = i64::from(n);
        match self {
            AverageDays::Calendar(_) => AverageDays::Calendar(Days::new(n)),
            AverageDays::Working(_) => AverageDays::Working(WorkingDays::new(n)),
        }
    }
}

/// The number, as the print forms show it.
impl std::fmt::Display for AverageDays {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.count())
    }
}

/// Result of an average calculation with everything needed to explain it.
#[derive(Debug, Clone, PartialEq)]
pub struct Average {
    pub order: Order,
    /// Base period actually used (`None` when calculated from the salary).
    pub from: Option<NaiveDate>,
    pub to: NaiveDate,
    pub earnings: Amount,
    pub days: AverageDays,
    /// The daily average to the kopeck, as the documents and the print forms show it.
    pub daily: Amount,
    /// The unrounded daily average the payment is computed from (Порядок № 1266, Порядок № 100);
    /// `None` if not settled yet, and then the payment takes [`Self::daily`].
    pub exact: Option<Exact>,
    /// Calculated from the salary because there were no earnings in the base period.
    pub by_salary: bool,
    /// The Order 1266 cap was applied (value before the cap).
    pub capped_from: Option<Amount>,
    /// Explanation of the applied cap («максимальна база ЄСВ за грудень 2025 року / 30,44»).
    pub cap_reason: String,
    /// What the daily average is computed from ([`Average::daily_t`]).
    pub parts: AverageParts,
    /// The benefit cap of a specialist of a Дія Сіті resident ([`CapKind::DiiaEsvPaid`]), applied
    /// by the payment, not by the daily average (for sick pay, to the days of the Pension Fund
    /// only).
    pub diia_cap: Option<Cap>,
}

/// What a daily average is computed from. It is read once, so that the function that gives the
/// number ([`Average::daily_t`]) builds its trace without I/O.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AverageParts {
    /// The months of the base period (the table `months`); empty for an average from the salary.
    pub months: Vec<AverageMonth>,
    /// The bonuses for a period counted in part (Порядок № 100, п. 3 абз. 3; the table
    /// `bonuses`).
    pub bonuses: Vec<BonusShare>,
    /// The average is computed from the salary (no earnings in the base period).
    pub salary: Option<SalaryBase>,
    /// The cap (or the floor) of the daily average of Порядок № 1266 that was applied.
    pub cap: Option<Cap>,
    /// Порядок № 100, 2 months: the employee did not work in the two months before the event, so
    /// the previous two months of work are taken (п. 2 абз. 4–5).
    pub earlier: bool,
    /// Порядок № 100, 2 months: the working days of the two calendar months of the base by the
    /// production calendar (for the average monthly earnings, п. 8 абз. 3–4).
    pub norm: Option<NormDays>,
    /// The months of the base period worked but not accrued yet. They are left out of the earnings
    /// and the days, so the average is preliminary: the business trip
    /// ([`AverageInputs::order_100_other_trip`]) and Порядок № 100, 12 months.
    pub unaccrued: Vec<Period>,
    /// Months of the base period before the start of accounting in which the employee worked and
    /// whose earnings are not in the program (no accruals, no initial data). They are unknown, not
    /// zero: the average is understated until «Початкові дані для середнього заробітку» are entered
    /// (noted in the trace; the caller learns it from [`AverageResult`]).
    pub unknown: Vec<Period>,
    /// First day of accounting in this database (with [`AverageParts::unknown`]).
    pub history_from: Option<NaiveDate>,
    /// The base period the average was computed from, `from..=last` (its fingerprint is
    /// [`super::AverageInputs::base_print`]); `None` if [`super::AverageInputs`] did not compute
    /// it.
    pub base: Option<(NaiveDate, NaiveDate)>,
}

/// The months of a base period whose earnings the program does not know:
/// unknown is not zero.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Missing {
    /// Worked before the start of accounting, neither accruals nor initial data: the earnings
    /// were accrued in the previous program.
    pub unknown: Vec<Period>,
    /// The first day of accounting (with [`Missing::unknown`]).
    pub history_from: Option<NaiveDate>,
    /// Worked on or after the start of accounting, the payroll of the month not posted yet: the
    /// average is preliminary.
    pub not_accrued: Vec<Period>,
}

impl Missing {
    /// Warning about the months whose earnings are not in the program ([`Missing::unknown`]);
    /// `None` if there are none.
    pub fn unknown_warning(&self) -> Option<String> {
        if self.unknown.is_empty() {
            return None;
        }
        Some(crate::payroll::explain::average::missing_text(
            &months_span(&self.unknown),
            self.history_from,
        ))
    }

    /// Warning that an average is preliminary: months of the base period were worked but not
    /// accrued yet ([`Missing::not_accrued`]; Порядок № 100, п. 7 абз. 1). The final average is the
    /// one of the document saved again after their payroll (saving fills the sums, posting alone
    /// keeps them). `None` if every worked month of the base period is accrued.
    pub fn not_accrued_warning(&self) -> Option<String> {
        if self.not_accrued.is_empty() {
            return None;
        }
        Some(format!(
            "Зарплату за {} ще не нараховано — середньоденна попередня; після нарахування запишіть документ повторно — запис перерахує суму",
            months_span(&self.not_accrued)
        ))
    }
}

/// An average and whether its base period is fully known. Every calculation of an average returns
/// it, and the caller decides what an incomplete one means: a document pays a preliminary sum and
/// warns ([`AverageResult::preliminary`]), the inventory of the vacation reserve estimates from the
/// months it has, and a sick leave is not posted. The average alone does not tell its gaps: there
/// is no field beside the value to forget.
#[must_use = "an average whose base period has unknown or unaccrued months must be handled"]
#[derive(Debug, Clone, PartialEq)]
pub enum AverageResult {
    /// Every month of the base period is known.
    Complete(Average),
    /// Some months are unknown or not accrued yet; `partial` is computed from what is known.
    Incomplete { partial: Average, missing: Missing },
}

impl AverageResult {
    /// The result of `avg` with the months not accrued yet `not_accrued` (besides those taken out
    /// of the average, [`AverageParts::unaccrued`]).
    pub(crate) fn of(avg: Average, not_accrued: Vec<Period>) -> Self {
        let mut missing = Missing {
            unknown: avg.parts.unknown.clone(),
            history_from: avg.parts.history_from,
            not_accrued: avg.parts.unaccrued.clone(),
        };
        for m in not_accrued {
            if !missing.not_accrued.contains(&m) {
                missing.not_accrued.push(m);
            }
        }
        missing.not_accrued.sort();
        if missing.unknown.is_empty() && missing.not_accrued.is_empty() {
            AverageResult::Complete(avg)
        } else {
            AverageResult::Incomplete {
                partial: avg,
                missing,
            }
        }
    }

    /// The computed average, complete or preliminary (its base is in [`AverageParts::base`]).
    pub fn average(&self) -> &Average {
        match self {
            AverageResult::Complete(a) | AverageResult::Incomplete { partial: a, .. } => a,
        }
    }

    /// The average a document computes its payment with: complete, or preliminary from what is
    /// known. The document warns about the gaps itself ([`Missing::unknown_warning`],
    /// [`Missing::not_accrued_warning`], [`AverageResult::gap_warnings`]).
    pub fn preliminary(self) -> Average {
        match self {
            AverageResult::Complete(a) | AverageResult::Incomplete { partial: a, .. } => a,
        }
    }

    /// Warnings about the gaps of the average on the field `field` of a document. Months before the
    /// start of accounting without earnings in the program: the average is understated until
    /// «Початкові дані для середнього заробітку» are entered. Months worked but not accrued yet:
    /// the average is preliminary until their payroll.
    pub fn gap_warnings(&self, field: &str) -> Vec<FieldError> {
        let Some(missing) = self.missing() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if let Some(w) = missing.unknown_warning() {
            let mut chars = w.chars();
            let text = match chars.next() {
                Some(c) => c.to_uppercase().chain(chars).collect(),
                None => w,
            };
            out.push(
                Notice::on(
                    PayrollNotice::AverageMonthsUnknown,
                    FieldError::new(field, text),
                )
                .into_field_error(),
            );
        }
        if let Some(w) = missing.not_accrued_warning() {
            out.push(
                Notice::on(
                    PayrollNotice::AverageMonthNotAccrued,
                    FieldError::new(field, w),
                )
                .into_field_error(),
            );
        }
        out
    }

    /// The months the average lacks; `None` if it is complete.
    pub fn missing(&self) -> Option<&Missing> {
        match self {
            AverageResult::Complete(_) => None,
            AverageResult::Incomplete { missing, .. } => Some(missing),
        }
    }
}

/// Порядок № 100, the average of the other cases: the working days of the calendar months of the
/// base by the production calendar (`days`, from `from` to `to`) and the number of months, the
/// divisor of п. 8 абз. 4 (the norm `payroll.avg_base_months`), with its source.
#[derive(Debug, Clone, PartialEq)]
pub struct NormDays {
    pub days: u32,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub months: u32,
    pub months_src: Source,
}

/// An average from the salary (no earnings in the base period): Порядок № 100, п. 4, п. 8
/// абз. 2; Порядок № 1266, п. 28, п. 5.
#[derive(Debug, Clone, PartialEq)]
pub struct SalaryBase {
    pub salary: Amount,
    pub salary_src: Source,
    pub rate: WorkRate,
    pub rate_src: Source,
    /// The minimum wage taken instead of a lower salary (Порядок № 100, п. 4).
    pub min_wage: Option<(Amount, Source)>,
    /// Порядок № 100: the number of salary months (12 or 2) and the days they are divided by (the
    /// calendar days of the year without holidays, or the working days of two months), with the
    /// calendar interval; Порядок № 1266: the average month length (30,44).
    pub divisor: SalaryDivisor,
}

/// What the salary of an average is divided by.
#[derive(Debug, Clone, PartialEq)]
pub enum SalaryDivisor {
    /// `salary × rate × months / days` (Порядок № 100): the calendar days of the year without
    /// holidays (п. 4) or the working days of two months (п. 8).
    Days {
        months: u32,
        days: AverageDays,
        from: NaiveDate,
        to: NaiveDate,
    },
    /// `round2(salary × rate) / 30,44` (Порядок № 1266, п. 28, п. 5) with the source of 30,44.
    AvgMonth(Decimal, Source),
}

/// The kind of cap on the Порядок № 1266 daily average.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapKind {
    /// The maximum ESV base of the last month of the base period / 30,44 (п. 4).
    MaxBase,
    /// An insurance tenure under 6 months: the minimum wage of the month of the event / 30,44
    /// (п. 1 ч. 4 ст. 12 Закону № 1105-XIV; Порядок № 1266, п. 29 абз. 2).
    ShortTenure,
    /// The maternity benefit, a tenure under 6 months: 2 minimum wages / 30,44 (п. 2 ч. 4
    /// ст. 12; п. 29 абз. 3).
    ShortTenureMaternity,
    /// The maternity benefit: not less than the minimum wage / 30,44 (ч. 2 ст. 19).
    FloorMinWage,
    /// A specialist of a Дія Сіті resident: the benefit of a month is not above the salary the ESV
    /// was paid from in the last month of the base period / 30,44 × the days (ст. 17 ч. 3, ст. 19
    /// ч. 1 Закону № 1105-XIV; Порядок № 1266, п. 2 абз. 4). The sick pay applies it only to the
    /// days at the expense of the Pension Fund (not to the first 5 days), through
    /// [`Average::diia_cap`] and [`Average::diia_capped_t`]; the maternity benefit applies it to
    /// its daily average.
    DiiaEsvPaid,
}

impl CapKind {
    /// The trace reason code.
    pub fn reason(self) -> &'static str {
        match self {
            CapKind::MaxBase => r::AVG_CAP_MAX_BASE,
            CapKind::ShortTenure => r::AVG_CAP_SHORT_TENURE,
            CapKind::ShortTenureMaternity => r::AVG_CAP_SHORT_TENURE_MATERNITY,
            CapKind::FloorMinWage => r::AVG_FLOOR_MIN_WAGE,
            CapKind::DiiaEsvPaid => r::SICK_DIIA_CAP,
        }
    }

    /// The cap kind of a reason code.
    pub fn of_reason(code: &str) -> Option<CapKind> {
        [
            CapKind::MaxBase,
            CapKind::ShortTenure,
            CapKind::ShortTenureMaternity,
            CapKind::FloorMinWage,
            CapKind::DiiaEsvPaid,
        ]
        .into_iter()
        .find(|k| k.reason() == code)
    }
}

/// A cap on the Порядок № 1266 daily average: `monthly / 30,44`, where `monthly` is the maximum ESV
/// base (`round2(minWage × maxBaseMult)`), the minimum wage or two minimum wages.
#[derive(Debug, Clone, PartialEq)]
pub struct Cap {
    pub kind: CapKind,
    /// The month whose parameters apply (the last month of the base period, or the month of the
    /// event).
    pub month: Period,
    pub min_wage: Amount,
    pub min_wage_src: Source,
    /// The multiplier of the maximum ESV base ([`CapKind::MaxBase`]).
    pub mult: Option<(Decimal, Source)>,
    pub avg_days: FractionalDays,
    /// Where `avg_days` was read: the parameter `payroll.avg_month_days`.
    pub avg_days_src: Source,
    /// The daily average before the cap, to the kopeck.
    pub before: Amount,
}

/// The cap of the benefit of a calendar month ([`super::benefit_month_cap`]): the maximum ESV
/// base `round2(minWage × maxBaseMult)` of the last month of the base period.
#[derive(Debug, Clone, PartialEq)]
pub struct MonthCap {
    pub month: Period,
    pub min_wage: Amount,
    pub min_wage_src: Source,
    pub mult: Multiple,
    pub mult_src: Source,
}

/// A limit's reason with the value before the limit (`{before}`).
fn limit_reason(code: &'static str, before: Amount) -> Reason {
    Reason::new(code).param("before", before)
}

/// Adds the month of the limit's parameters to the reason (`{month}`).
fn with_month(reason: Reason, month: Value) -> Reason {
    reason.param("month", month)
}

/// The reason of the calendar-month benefit cap ([`r::BENEFIT_MONTH_CAP`]).
fn month_cap_reason(month: Period, before: Amount) -> Reason {
    with_month(
        limit_reason(r::BENEFIT_MONTH_CAP, before),
        Value::text(month.label_ua()),
    )
}

impl MonthCap {
    /// The cap with its trace (`minWage × maxBaseMult`, rounded to the kopeck).
    pub fn value_t(&self, c: &mut Calc) -> Val {
        let mw = c.amount("minWage", self.min_wage, || self.min_wage_src.clone());
        let m = c.coef("maxBaseMult", self.mult.exact().decimal(), || {
            self.mult_src.clone()
        });
        rules::esv_max_base_t(c, &mw, &m)
    }

    /// The cap.
    pub fn amount(&self) -> Amount {
        self.value_t(&mut Calc::off()).amount()
    }

    /// Keeps `v`, the benefit of a whole calendar month, not above the cap, with the reason when it
    /// is limited.
    pub fn apply_t(&self, c: &mut Calc, v: &Val) -> Val {
        let cap = self.value_t(c);
        if v.decimal() <= cap.decimal() {
            return v.clone();
        }
        let capped = c.min(v, &cap);
        let (month, before) = (self.month, v.amount());
        c.because(capped, move || month_cap_reason(month, before))
    }
}

impl MonthCap {
    /// Caps `v`, the sick pay of the Pension Fund days of a whole calendar month, when the
    /// employer's days of the same month are paid `employer`. Together they are not above the cap,
    /// and the Pension Fund days take the rest (ч. 3 ст. 17 Закону № 1105-XIV: «сума допомоги … в
    /// розрахунку на місяць»; the employer's first days come first, абз. 2 ч. 2 ст. 15).
    pub fn apply_rest_t(&self, c: &mut Calc, v: &Val, employer: Amount) -> Val {
        let cap = self.value_t(c);
        if v.decimal() + employer.decimal() <= cap.decimal() {
            return v.clone();
        }
        let e = c.amount("employerPart", employer, Source::Input);
        let left = c.sub(&cap, &e);
        let capped = c.min(v, &left);
        let (month, before) = (self.month, v.amount() + employer);
        c.because(capped, move || month_cap_reason(month, before))
    }
}

impl Cap {
    /// The cap: `monthly / avgMonthDays` (unrounded).
    pub fn value_t(&self, c: &mut Calc) -> Val {
        if self.kind == CapKind::DiiaEsvPaid {
            // Takes the salary the ESV was paid from in the last month of the base period.
            let m = c.amount("esvPaidLastMonth", self.min_wage, || {
                self.min_wage_src.clone()
            });
            let days = avg_month_days_t(c, self.avg_days.decimal(), &self.avg_days_src);
            return rules::sick_daily_cap_exact_t(c, &m, &days);
        }
        let mw = c.amount("minWage", self.min_wage, || self.min_wage_src.clone());
        let monthly = match (self.kind, &self.mult) {
            (CapKind::MaxBase, Some((mult, src))) => {
                let m = c.coef("maxBaseMult", *mult, || src.clone());
                rules::esv_max_base_t(c, &mw, &m)
            }
            (CapKind::ShortTenureMaternity, Some((mult, src))) => {
                let k = c.coef("minWageMult", *mult, || src.clone());
                let both = c.mul(&mw, &k);
                c.money(&both)
            }
            _ => mw,
        };
        let days = avg_month_days_t(c, self.avg_days.decimal(), &self.avg_days_src);
        rules::sick_daily_cap_exact_t(c, &monthly, &days)
    }

    pub fn value(&self) -> Decimal {
        self.value_t(&mut Calc::off()).decimal()
    }

    /// `v` capped (a floor raises it) with the reason.
    fn apply_t(&self, c: &mut Calc, v: &Val) -> Val {
        let cap = self.value_t(c);
        let capped = match self.kind {
            CapKind::FloorMinWage => c.max(v, &cap),
            CapKind::MaxBase
            | CapKind::ShortTenure
            | CapKind::ShortTenureMaternity
            | CapKind::DiiaEsvPaid => c.min(v, &cap),
        };
        let kind = self.kind;
        let (month, avg_days, before) = (self.month, self.avg_days, self.before);
        c.because(capped, move || {
            let reason = limit_reason(kind.reason(), before)
                .param("avgMonthDays", Value::coef(avg_days.decimal()));
            if kind == CapKind::FloorMinWage {
                reason
            } else {
                with_month(reason, Value::from(month))
            }
        })
    }
}

/// The average month length used by the caps (30,44, Порядок № 1266, п. 4, 5): the parameter
/// `payroll.avg_month_days` in force on the date of the event
/// ([`crate::payroll::model::rates::avg_month_days_src`]; `CONSTANT`, the number from the Порядок,
/// in a database without the parameter).
fn avg_month_days_t(c: &mut Calc, v: Decimal, src: &Source) -> Val {
    c.operand("avgMonthDays", v, Unit::Coef, src.clone())
}

impl SalaryBase {
    /// The salary of the average, not below the minimum wage (Порядок № 100, п. 4):
    /// `max(salary, minWage)` appears only when the salary was raised.
    fn salary_t(&self, c: &mut Calc) -> Val {
        let s = c.amount("salary", self.salary, || self.salary_src.clone());
        match &self.min_wage {
            Some((mw, src)) => {
                let m = c.amount("minWage", *mw, || src.clone());
                let raised = c.max(&s, &m);
                let (salary, mw) = (self.salary, *mw);
                c.because(raised, move || {
                    Reason::new(r::AVG_SALARY_BELOW_MIN_WAGE)
                        .param("salary", salary)
                        .param("minWage", mw)
                })
            }
            None => s,
        }
    }

    fn rate_t(&self, c: &mut Calc) -> Val {
        c.coef("rate", self.rate.value(), || self.rate_src.clone())
    }

    /// The daily average of the salary.
    fn daily_t(&self, c: &mut Calc) -> Val {
        let salary = self.salary_t(c);
        let rate = self.rate_t(c);
        let v = match &self.divisor {
            SalaryDivisor::Days {
                months,
                days,
                from,
                to,
            } => {
                let m = c.operand(
                    "months",
                    Decimal::from(*months),
                    Unit::Count,
                    Source::Constant,
                );
                let (from, to) = (*from, *to);
                let d = c.days("salaryDays", i64::from(days.count()), move || {
                    Source::calendar(from, to)
                });
                // Unrounded, as the daily average of the earnings.
                rules::daily_from_salary_t(c, &salary, &rate, &m, &d)
            }
            SalaryDivisor::AvgMonth(avg_days, src) => {
                let monthly = c.mul(&salary, &rate);
                let monthly = c.money(&monthly);
                let days = avg_month_days_t(c, *avg_days, src);
                rules::sick_daily_cap_exact_t(c, &monthly, &days)
            }
        };
        c.because(v, r::AVG_BY_SALARY)
    }

    /// The monthly salary (`round2(salary × rate)`): the average monthly earnings without
    /// earnings (Порядок № 100, п. 8).
    fn monthly_t(&self, c: &mut Calc) -> Val {
        let salary = self.salary_t(c);
        let rate = self.rate_t(c);
        let monthly = c.mul(&salary, &rate);
        let monthly = c.money(&monthly);
        c.because(monthly, r::AVG_BY_SALARY)
    }
}

/// A bonus for a period counted in part in the earnings of the base months (Порядок № 100, п. 3
/// абз. 3): `amount / whole × part`, by the worked working days or by the months (policy
/// `annualBonusAvgMethod`).
#[derive(Debug, Clone, PartialEq)]
pub struct BonusShare {
    pub amount: Amount,
    /// The period the bonus is for.
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// The month the bonus is accrued for.
    pub accrued: Period,
    /// Counted by the months, not by the worked working days.
    pub by_months: bool,
    /// The worked working days (months) of the period of the bonus.
    pub whole: u32,
    /// Those in the base period.
    pub part: u32,
    /// The first and the last month of the base period the bonus is spread over.
    pub span: (Period, Period),
    /// The part counted.
    pub counted: Amount,
}

impl Average {
    /// The daily average a payment is computed from: unrounded.
    pub fn daily_exact(&self) -> Decimal {
        // saturate: an average without the exact daily value uses the rounded one (both are set by the same calculation)
        (self.exact.unwrap_or(Exact::new(self.daily.decimal()))).decimal()
    }

    /// A payment `v` for `days` within the cap of a specialist of a Дія Сіті resident
    /// ([`CapKind::DiiaEsvPaid`]): `min(v, round2(esvPaidLastMonth / avgMonthDays × days))` with
    /// the reason, only when the cap is below `v` (ст. 17 ч. 3 Закону № 1105-XIV, Порядок № 1266,
    /// п. 2 абз. 4).
    ///
    /// `days` are the days of the Pension Fund by which the cap multiplies the daily share, not the
    /// employer's first days (the cap of ст. 17 ч. 3 Закону № 1105-XIV limits the benefit, which
    /// the fund pays from the 6th day, ст. 15 ч. 2). When the cap applies, a warning tells the
    /// accountant where the Pension Fund may count otherwise, but only when the amount would
    /// differ: [`r::SICK_DIIA_CAP_SHARE_ROUNDED`], the share rounded to the kopeck (the letter of
    /// the Pension Fund № 2800-030401-8/52666) × `days`.
    pub fn diia_capped_t(&self, c: &mut Calc, v: Val, days: &Val) -> Val {
        let Some(cap) = &self.diia_cap else {
            return v;
        };
        // `round2(share × n)` without a trace: the cap and the amounts of the warnings
        fn limit_of(share: &Val, n: Decimal) -> Amount {
            let mut off = Calc::off();
            let n = off.operand("days", n, Unit::Days, Source::Input);
            let l = off.mul(share, &n);
            off.money(&l).amount()
        }
        let mut off = Calc::off();
        let share = cap.value_t(&mut off);
        let limit = limit_of(&share, days.decimal());
        if limit.decimal() >= v.decimal() {
            return v;
        }
        let before = v.amount();
        let share_rounded = off.money(&share);
        let limit_rounded = limit_of(&share_rounded, days.decimal());
        let share_rounded = share_rounded.amount();

        let daily = cap.value_t(c);
        let lim = c.mul(&daily, days);
        let lim = c.money(&lim);
        let capped = c.min(&v, &lim);
        let (month, avg_days, esv_paid) = (cap.month, cap.avg_days, cap.min_wage);
        let pfu_days = Value::of(Unit::Days, days.decimal());
        // The reason names the days of the Pension Fund the share is multiplied by.
        let cap_days = pfu_days.clone();
        let capped = c.because(capped, move || {
            Reason::new(r::SICK_DIIA_CAP)
                .param("month", month)
                .param("avgMonthDays", Value::coef(avg_days.decimal()))
                .param("pfuDays", cap_days)
                .param("before", before)
        });
        // The letter of the Pension Fund of 07.08.2025 № 2800-030401-8/52666: the share rounded to
        // the kopeck before the multiplication; the program rounds once.
        let by_fund = if limit_rounded < before {
            limit_rounded
        } else {
            before
        };
        if by_fund != limit {
            let diff = Amount::new((by_fund.decimal() - limit.decimal()).abs());
            c.note(move || {
                Reason::new(r::SICK_DIIA_CAP_SHARE_ROUNDED)
                    .param("share", share_rounded)
                    .param("pfuDays", pfu_days)
                    .param("limitRounded", limit_rounded)
                    .param("esvPaid", esv_paid)
                    .param("avgMonthDays", Value::coef(avg_days.decimal()))
                    .param("limit", limit)
                    .param("diff", diff)
            });
        }
        capped
    }

    /// The payment for `days` at `percent` %: `daily × days × percent / 100`, rounded once
    /// ([`Self::daily_exact`]).
    pub fn pay(&self, days: i64, percent: Decimal) -> Amount {
        rules::average_pay_exact(self.daily_exact(), days, percent)
    }

    /// The code of the calculation rule of this daily average.
    pub fn rule(&self) -> &'static str {
        self.order.rule()
    }

    /// The unrounded daily average with its trace (Порядок № 1266, Порядок № 100): the earnings of
    /// the table `months` over its days (or the salary), the cap, the reasons. The numbers of the
    /// average are this value ([`Self::settle`]).
    pub fn daily_t(&self, c: &mut Calc) -> Val {
        let p = &self.parts;
        let mut v = match &p.salary {
            Some(s) => s.daily_t(c),
            None => self.by_earnings_t(c),
        };
        if let Some(cap) = &p.cap {
            v = cap.apply_t(c, &v);
        }
        if !p.bonuses.is_empty() {
            c.table(|| bonuses_table(&p.bonuses));
            c.note(r::AVG_BONUS_SHARES);
        }
        for code in excluded_codes(&p.months) {
            c.note(code);
        }
        if p.months.iter().any(|m| m.esv_paid.is_some()) {
            c.note(r::AVG_DIIA_ESV_PAID);
        }
        if p.earlier
            && let (Some(from), to) = (self.from, self.to)
        {
            c.note(|| {
                Reason::new(r::AVG_EARLIER_MONTHS)
                    .param("from", from)
                    .param("to", to)
            });
        }
        if !p.unaccrued.is_empty() {
            let months = months_span(&p.unaccrued);
            c.note(|| Reason::new(r::AVG_MONTH_NOT_ACCRUED).param("months", Value::text(months)));
        }
        if Amount::new(v.decimal()).decimal() != v.decimal() {
            // Only the final amount of money is rounded, not the intermediate figures: the payment
            // takes the unrounded daily average.
            let shown = Amount::new(v.decimal());
            let exact = crate::domain::text::fmt_exact(v.decimal());
            c.note(|| {
                Reason::new(r::AVG_NOT_ROUNDED)
                    .param("daily", shown)
                    .param("exact", Value::text(exact))
            });
        }
        if !p.unknown.is_empty() {
            let months = months_span(&p.unknown);
            let since = p.history_from;
            c.note(|| {
                let reason =
                    Reason::new(r::AVG_MISSING_MONTHS).param("months", Value::text(months));
                match since {
                    Some(d) => reason.param("since", d),
                    None => reason,
                }
            });
        }
        v
    }

    /// The earnings of the months divided by their days: `sum(months.counted) / sum(months.days)`,
    /// unrounded. The totals are the ones the calculation computed; if a column does not add up to
    /// its total, the trace gets an operand of the table and the reason `AVG_MONTHS_NOT_ADDITIVE`.
    fn by_earnings_t(&self, c: &mut Calc) -> Val {
        let p = &self.parts;
        let order = self.order;
        let t = c.table(|| months_table(order, &p.months));
        let (earnings, days) = (self.earnings, self.days.count());
        let e = match c.column_sum(&t, "counted", Value::money(earnings)) {
            Some(v) => v,
            None => {
                c.note(|| {
                    Reason::new(r::AVG_MONTHS_NOT_ADDITIVE)
                        .param("earnings", earnings)
                        .param("days", Value::days(i64::from(days)))
                });
                c.amount("earnings", earnings, || Source::table("months", "counted"))
            }
        };
        let d = match c.column_sum(&t, "days", Value::days(i64::from(days))) {
            Some(v) => v,
            None => {
                c.note(|| {
                    Reason::new(r::AVG_MONTHS_NOT_ADDITIVE)
                        .param("earnings", earnings)
                        .param("days", Value::days(i64::from(days)))
                });
                c.days("days", i64::from(days), || Source::table("months", "days"))
            }
        };
        rules::daily_average_exact_t(c, &e, &d)
    }

    /// The trace of the daily average a payment takes (its result is [`Self::daily_exact`]).
    pub fn trace(&self) -> Option<Trace> {
        let mut c = Calc::on();
        let v = self.daily_t(&mut c);
        c.finish(self.rule(), &v)
    }

    /// The trace of the daily average shown by a document (`avgDaily`): to the kopeck.
    pub fn shown_trace(&self) -> Option<Trace> {
        let mut c = Calc::on();
        let v = self.daily_t(&mut c);
        let v = c.money(&v);
        c.finish(self.rule(), &v)
    }

    /// The daily average as the nested calculation `average` of a payment.
    pub fn child_t(&self, c: &mut Calc) -> Val {
        let mut n = c.nested();
        let v = self.daily_t(&mut n);
        c.child("average", n.finish(self.rule(), &v), &v)
    }

    /// A payment by this average: `round2(average × days × percent / 100)`, the average being
    /// the nested calculation `average`, unrounded.
    pub fn pay_t(&self, c: &mut Calc, days: &Val, percent: &Val) -> Val {
        let a = self.child_t(c);
        rules::average_pay_t(c, &a, days, percent)
    }

    /// The average monthly earnings of Порядок № 100, п. 8 (severance pay):
    /// `average × normDays / 2` from the unrounded daily average. It is not rounded itself, being
    /// an intermediate figure (the severance pay is rounded). From the salary it is
    /// `round2(salary × rate)`. Only for the 2-month average.
    pub fn monthly_t(&self, c: &mut Calc) -> Val {
        if let Some(s) = &self.parts.salary {
            return s.monthly_t(c);
        }
        let daily = self.child_t(c);
        let Some(norm) = &self.parts.norm else {
            // Not the 2-month average: no average monthly earnings.
            return c.amount("noMonthly", Amount::ZERO, Source::Constant);
        };
        let (from, to) = (norm.from, norm.to);
        let n = c.days("normDays", i64::from(norm.days), move || {
            Source::calendar(from, to)
        });
        let m = c.count("months", i64::from(norm.months), norm.months_src.clone());
        rules::monthly_average_t(c, &daily, &n, &m)
    }

    /// The trace of the average monthly earnings shown by a dismissal (`avgMonthly`): to the
    /// kopeck.
    pub fn monthly_trace(&self) -> Option<Trace> {
        let mut c = Calc::on();
        let v = self.monthly_t(&mut c);
        let v = c.money(&v);
        c.finish(self.rule(), &v)
    }

    /// The average monthly earnings to the kopeck, as a dismissal shows it ([`Self::monthly_t`]).
    pub fn monthly(&self) -> Amount {
        Amount::new(self.monthly_t(&mut Calc::off()).decimal())
    }

    /// Sets the numbers from the parts: the daily average ([`Self::daily_t`]) and the cap.
    pub(crate) fn settle(mut self) -> Self {
        let v = self.daily_t(&mut Calc::off());
        self.exact = Some(Exact::new(v.decimal()));
        self.daily = Amount::new(v.decimal());
        match &self.parts.cap {
            Some(cap) => {
                self.capped_from = Some(cap.before);
                self.cap_reason = crate::payroll::explain::average::cap_label(
                    cap.kind,
                    cap.month,
                    cap.avg_days.decimal(),
                );
            }
            None => {
                self.capped_from = None;
                self.cap_reason = String::new();
            }
        }
        self
    }

    /// Applies a cap of Порядок № 1266 when the daily average is above it (or a floor when it is
    /// below).
    pub(crate) fn with_cap(self, mut cap: Cap) -> Self {
        let value = cap.value();
        let exact = self.daily_exact();
        let applies = match cap.kind {
            CapKind::FloorMinWage => exact < value,
            CapKind::MaxBase
            | CapKind::ShortTenure
            | CapKind::ShortTenureMaternity
            | CapKind::DiiaEsvPaid => exact > value,
        };
        if !applies {
            return self;
        }
        cap.before = self.daily;
        let mut avg = self;
        avg.parts.cap = Some(cap);
        avg.settle()
    }

    /// Ukrainian explanation for the row note: written from the trace
    /// ([`crate::payroll::explain::average::note`]).
    pub fn explain(&self) -> String {
        match self.trace() {
            Some(t) => crate::payroll::explain::average::note(&t),
            None => String::new(),
        }
    }
}

/// The warning for a benefit the Pension Fund finances (the sick pay at the expense of the Fund,
/// the maternity benefit), one rule for both. The program computes the sum from the unrounded daily
/// average and rounds it once (also the sick pay across months and the maternity benefit under a
/// limit «у розрахунку на місяць»), while the examples of the Pension Fund round the daily payment
/// to the kopeck first (its site, 19.02.2024: «50 відсотків від 220,27 грн. (110,14 грн)» × the
/// days; the letter of 07.08.2025 № 2800-030401-8/52666). When the two differ, the accountant is
/// told by how much, so that if the Fund finances a different sum it is corrected by the notice of
/// the Pension Fund (a position of the Fund is a warning, not the rule).
///
/// `daily_exact` is the unrounded daily average the sum is computed from (within its floor or cap);
/// `daily_shown` is the same to the kopeck, as the document shows it; `percent` is the percentage
/// of payment; `amount` is the program's sum for `days`. `None` if there are no days or the amounts
/// are equal. Not for a sum reduced by a cap of a calendar month or of a share of the days: that
/// cap has its own reason.
pub fn pfu_daily_rounded(
    daily_exact: Exact,
    daily_shown: Amount,
    percent: Percent,
    days: i64,
    amount: Amount,
) -> Option<Reason> {
    if days <= 0 {
        return None;
    }
    // The daily payment: the unrounded daily average × the percent.
    let daily = daily_exact * percent;
    // By the examples of the Pension Fund: the daily average to the kopeck × the percent, to the
    // kopeck, × the days.
    let daily_rounded = Amount::new((daily_shown.exact() * percent).decimal());
    let by_fund =
        rules::average::average_pay_exact(daily_rounded.decimal(), days, Percent::HUNDRED.value());
    if by_fund == amount {
        return None;
    }
    Some(
        Reason::new(r::BENEFIT_PFU_DAILY_ROUNDED)
            .param(benefit_params::DAYS, Value::count(days))
            .param(benefit_params::DAILY, Value::money_exact(daily.decimal()))
            .param(benefit_params::AMOUNT, amount)
            .param("dailyRounded", daily_rounded)
            .param("amountRounded", by_fund),
    )
}

/// Months as runs: «серпень 2025 – червень 2026», separate runs joined by «, ».
pub fn months_span(months: &[Period]) -> String {
    let mut runs: Vec<(Period, Period)> = Vec::new();
    for m in months {
        match runs.last_mut() {
            Some((_, last)) if last.next() == *m => *last = *m,
            _ => runs.push((*m, *m)),
        }
    }
    runs.iter()
        .map(|(a, b)| {
            if a == b {
                a.label_ua()
            } else {
                format!("{} – {}", a.label_ua(), b.label_ua())
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// One month of the base period of an average, for the printed calculations (vacation order,
/// dismissal order, sick leave) and the trace table `months`: the days and earnings that make up
/// [`Average::days`] and [`Average::earnings`].
#[derive(Debug, Clone, PartialEq)]
pub struct AverageMonth {
    pub period: Period,
    /// Part of the month inside the base period (the employment may start within it).
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub calendar_days: u32,
    /// Observed public holidays (Order 100 only; under martial law none).
    pub holidays: u32,
    /// Days without kept earnings (Order 100) or of sickness, maternity or leave without pay (Order
    /// 1266), from documents and initial data.
    pub excluded_days: u32,
    /// Days counted in the average (Порядок № 100, 2 months: the worked working days).
    pub days: u32,
    /// Earnings of the kinds included in the average.
    pub earnings: Amount,
    /// Counted earnings: for Order 1266 capped at the maximum ESV base of the month; for Order 100
    /// including the counted part of the annual and one-off bonuses.
    pub counted: Amount,
    /// Maximum ESV base of the month (Order 1266 only).
    pub max_base: Option<Amount>,
    /// For a specialist of a Дія Сіті resident in a month of the minimum contribution: the salary
    /// the ESV was paid from (Order 1266 only; ст. 17 ч. 1 п. 6 Закону № 1105-XIV). The counted
    /// earnings are not above it.
    pub esv_paid: Option<Amount>,
    /// Working days of the month by the production calendar (Порядок № 100, 2 months).
    pub norm_days: Option<u32>,
    /// Why days are excluded: the codes of the reasons ([`rules::average::avg_reasons`]).
    pub why: Vec<&'static str>,
}

/// The `months` table of the trace of an average.
fn months_table(order: Order, months: &[AverageMonth]) -> TraceTable {
    let mut t = TraceTable::new("months")
        .column("period", Unit::Period)
        .column("from", Unit::Date)
        .column("to", Unit::Date);
    t = match order {
        Order::O100Other => t.column("normDays", Unit::Days),
        Order::O100 => t
            .column("calendarDays", Unit::Days)
            .column("holidays", Unit::Days)
            .column("excludedDays", Unit::Days),
        Order::O1266 => t
            .column("calendarDays", Unit::Days)
            .column("excludedDays", Unit::Days),
    };
    t = t
        .column("excludedWhy", Unit::Text)
        .column("days", Unit::Days)
        .column("earnings", Unit::Money);
    if order == Order::O1266 {
        t = t.column("maxBase", Unit::Money);
    }
    // Only when a month has it, so the other averages keep their table.
    let esv_paid = months.iter().any(|m| m.esv_paid.is_some());
    if esv_paid {
        t = t.column("esvPaid", Unit::Money);
    }
    t = t.column("counted", Unit::Money);
    for m in months {
        let why = if m.why.is_empty() {
            kernel::trace::Cell::EMPTY
        } else {
            m.why.join(",").into()
        };
        let mut cells: Vec<kernel::trace::Cell> = vec![m.period.into(), m.from.into(), m.to.into()];
        match order {
            // saturate: in the trace cell of a month of Порядок № 100 for other cases, a month
            // without a norm of days shows 0
            Order::O100Other => cells.push(m.norm_days.unwrap_or(0).into()),
            Order::O100 => {
                cells.push(m.calendar_days.into());
                cells.push(m.holidays.into());
                cells.push(m.excluded_days.into());
            }
            Order::O1266 => {
                cells.push(m.calendar_days.into());
                cells.push(m.excluded_days.into());
            }
        }
        cells.push(why);
        cells.push(m.days.into());
        cells.push(m.earnings.into());
        if order == Order::O1266 {
            cells.push(m.max_base.into());
        }
        if esv_paid {
            cells.push(m.esv_paid.into());
        }
        cells.push(m.counted.into());
        t.push_row(cells);
    }
    t
}

/// The table `bonuses` of the trace: the bonuses for a period counted in part.
fn bonuses_table(bonuses: &[BonusShare]) -> TraceTable {
    let mut t = TraceTable::new("bonuses")
        .column("amount", Unit::Money)
        .column("from", Unit::Date)
        .column("to", Unit::Date)
        .column("accrued", Unit::Period)
        .column("method", Unit::Text)
        .column("whole", Unit::Count)
        .column("part", Unit::Count)
        .column("spanFrom", Unit::Period)
        .column("spanTo", Unit::Period)
        .column("counted", Unit::Money);
    for b in bonuses {
        t.push_row([
            b.amount.into(),
            b.from.into(),
            b.to.into(),
            b.accrued.into(),
            if b.by_months { "MONTHS" } else { "WORKED_DAYS" }.into(),
            b.whole.into(),
            b.part.into(),
            b.span.0.into(),
            b.span.1.into(),
            b.counted.into(),
        ]);
    }
    t
}

/// The reason codes of the excluded days of the months, each once, ordered by the first month they
/// appear in.
fn excluded_codes(months: &[AverageMonth]) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for code in months.iter().flat_map(|m| m.why.iter().copied()) {
        // The months not accrued yet are one reason with their list.
        if code != r::AVG_MONTH_NOT_ACCRUED && !out.contains(&code) {
            out.push(code);
        }
    }
    out
}
