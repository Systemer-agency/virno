//! Legal norms used by payroll, read on the date they apply to.
//!
//! Next to its number, every rate keeps where it was read: the parameter code, the date its value
//! is in force from and the reference to the law (`legal_ref`). This is the source of the operand
//! in a calculation trace (source `NORM`).

use crate::payroll::model::norms as payroll_norms;
use chrono::NaiveDate;
use engine::norms::{Multiple, Norm, NotInForce, keys as norms};
use engine::prelude::*;
use kernel::Percent;
use kernel::trace::{Calc, Source, Val};

use crate::payroll::documents::sick_leave::SickCause;
use crate::payroll::domain::rules;

/// Parameter: number of first sick days paid by the employer.
pub const SICK_EMPLOYER_DAYS_NORM: &str = payroll_norms::SICK_EMPLOYER_DAYS.code();
/// Parameter: the average number of calendar days in a month for the Order 1266 caps (30,44), the
/// operand `avgMonthDays` of the Порядок № 1266 averages (`CalcRule::reads_norm`).
pub const AVG_MONTH_DAYS_NORM: &str = payroll_norms::AVG_MONTH_DAYS.code();
/// Parameter: `1` means that the daily average for the sick pay of an insured person with less than
/// 6 months of insurance tenure in the last 12 months is capped at the minimum wage / 30,44.
pub const SICK_SHORT_TENURE_CAP_NORM: &str = payroll_norms::SICK_SHORT_TENURE_CAP.code();
/// Parameter: `1` means the military levy base of non-cash income is grossed up by the natural
/// coefficient of п. 164.5 ПКУ ([`payroll_norms::MILITARY_LEVY_NATURAL`]).
pub const MILITARY_LEVY_NATURAL_NORM: &str = payroll_norms::MILITARY_LEVY_NATURAL.code();

/// Where each rate of [`Rates`] was read (source `NORM` of a trace).
#[derive(Debug, Clone, PartialEq)]
pub struct RateSources {
    pub min_wage: Source,
    pub esv_max_base_mult: Source,
    pub esv_rate: Source,
    pub esv_rate_disabled: Source,
    pub pdfo_rate: Source,
    pub military_levy_rate: Source,
    pub psp_amount: Source,
    pub psp_limit: Source,
    /// `payroll.diia_pdfo_rate`, when [`Rates::diia_pdfo_rate`] is set.
    pub diia_pdfo_rate: Option<Source>,
}

/// Rates and limits in force on a date. The rates are [`Percent`] (the parameters store them as
/// fractions, 0,22), and the maximum ESV base multiplier is a [`Multiple`] of the minimum wage.
#[derive(Debug, Clone, PartialEq)]
pub struct Rates {
    pub min_wage: Amount,
    /// Multiplier of the maximum ESV base (`esv_max_base_mult`, 20 in 2025–2026).
    pub esv_max_base_mult: Multiple,
    pub max_base: Amount,
    pub esv_rate: Percent,
    pub esv_rate_disabled: Percent,
    pub pdfo_rate: Percent,
    pub military_levy_rate: Percent,
    pub psp_amount: Amount,
    pub psp_limit: Amount,
    /// The natural coefficient also applies to the military levy base.
    pub military_levy_natural: bool,
    /// The multiples of the social tax benefit of пп. 169.1.3, 169.1.4 ПКУ with their sources.
    pub psp_coefs: rules::PspCoefs,
    /// The PDFO rate for the preferential income of a Дія Сіті resident's specialist (5 %,
    /// `payroll.diia_pdfo_rate`), set when the organization applies it in the month
    /// ([`Rates::with_diia`]). `None` means the general rate applies to all income.
    pub diia_pdfo_rate: Option<Percent>,
    /// Where the rates were read.
    pub src: RateSources,
}

/// Reads a norm on a date as its type with its source: the date the value is in force from and the
/// reference to the law (the `NORM` operand of a trace). If there is no version on the date,
/// returns the key's error ([`payroll_norms::sourced_on`]).
fn norm<T>(ctx: &dyn engine::BoundedReads, key: Norm<T>, date: NaiveDate) -> Result<(T, Source)> {
    payroll_norms::sourced_on(ctx, key, date)
}

/// Reads on a date a norm that is not in force before some law, as its type with its source. `None`
/// means it is not in force, and the caller's branch decides what that date means.
fn norm_in_force<T>(
    ctx: &dyn engine::BoundedReads,
    key: Norm<T, NotInForce>,
    date: NaiveDate,
) -> Result<Option<(T, Source)>> {
    payroll_norms::sourced(ctx, key, date)
}

/// The refusal of the payroll before 01.01.2016 ([`norms::PAYROLL_BEFORE_2016`]).
fn payroll_before_2016() -> Error {
    Error::business(norms::PAYROLL_BEFORE_2016)
}

impl Rates {
    /// The rates in force on `date`. Payroll before 01.01.2016 is rejected: ЄСВ by the classes of
    /// professional risk, also withheld from the employee, and two ПДФО rates (ч. 5, 7 ст. 8 Закону
    /// № 2464-VI, п. 167.1 ПКУ before Закон № 909-VIII) are a different form of the norms that the
    /// program does not compute ([`norms::PAYROLL_BEFORE_2016`]). Before 01.01.2018 the maximum ЄСВ
    /// base was a multiple of the subsistence minimum ([`norms::ESV_MAX_BASE_BEFORE_2018`]).
    pub fn on(ctx: &dyn engine::BoundedReads, date: NaiveDate) -> Result<Self> {
        let (min_wage, min_wage_src) = norm(ctx, norms::MIN_WAGE, date)?;
        let (esv_rate, esv_src) =
            norm_in_force(ctx, norms::ESV_RATE, date)?.ok_or_else(payroll_before_2016)?;
        let (pdfo_rate, pdfo_src) =
            norm_in_force(ctx, norms::PDFO_RATE, date)?.ok_or_else(payroll_before_2016)?;
        let (mult, mult_src) = norm_in_force(ctx, norms::ESV_MAX_BASE_MULT, date)?
            .ok_or_else(|| Error::business(norms::ESV_MAX_BASE_BEFORE_2018))?;
        let (esv_rate_disabled, esv_disabled_src) =
            norm(ctx, payroll_norms::ESV_RATE_DISABLED, date)?;
        // The military levy exists from 03.08.2014 (п. 16¹ підрозд. 10 розд. XX ПКУ, Закон
        // № 1621-VII; before that the norm is not in force and there is no levy). Every such date
        // is before 01.01.2016, where payroll is already rejected above, so this branch is the same
        // rejection.
        let (military_levy_rate, ml_src) =
            norm_in_force(ctx, norms::MILITARY_LEVY_RATE, date)?.ok_or_else(payroll_before_2016)?;
        let (psp_amount, psp_src) = norm(ctx, payroll_norms::PSP_AMOUNT, date)?;
        let (psp_limit, limit_src) = norm(ctx, payroll_norms::PSP_INCOME_LIMIT, date)?;
        let (raised, raised_src) = norm(ctx, payroll_norms::PSP_SHARE_RAISED, date)?;
        let (max, max_src) = norm(ctx, payroll_norms::PSP_SHARE_MAX, date)?;
        Ok(Rates {
            min_wage,
            esv_max_base_mult: mult,
            max_base: rules::esv_max_base_of(min_wage, mult),
            esv_rate,
            esv_rate_disabled,
            pdfo_rate,
            military_levy_rate,
            psp_amount,
            psp_limit,
            military_levy_natural: levy_natural(ctx, date)?,
            psp_coefs: rules::PspCoefs {
                raised: raised.exact(),
                raised_src,
                max: max.exact(),
                max_src,
            },
            diia_pdfo_rate: None,
            src: RateSources {
                min_wage: min_wage_src,
                esv_max_base_mult: mult_src,
                esv_rate: esv_src,
                esv_rate_disabled: esv_disabled_src,
                pdfo_rate: pdfo_src,
                military_levy_rate: ml_src,
                psp_amount: psp_src,
                psp_limit: limit_src,
                diia_pdfo_rate: None,
            },
        })
    }

    /// Adds the Дія Сіті PDFO rate to the rates if the organization is a resident in month `p` and
    /// that month is later than the month it acquired the status (ПКУ пп. 170.14¹.2,
    /// [`crate::payroll::queries::diia::month_regime`]).
    pub fn with_diia(
        mut self,
        ctx: &dyn engine::BoundedReads,
        org: &Id,
        p: Period,
    ) -> Result<Self> {
        self.diia_pdfo_rate = crate::payroll::queries::diia::preferential_rate(ctx, org, p)?;
        if self.diia_pdfo_rate.is_some() {
            // The rate exists from 01.01.2022: `preferential_rate` refuses before.
            self.src.diia_pdfo_rate = Some(
                norm_in_force(ctx, payroll_norms::DIIA_PDFO_RATE, p.first_day())?
                    .ok_or_else(|| Error::business(payroll_norms::DIIA_BEFORE_2022))?
                    .1,
            );
        }
        Ok(self)
    }

    /// Rates for an individual's month whose ESV-able income includes грошове забезпечення
    /// ([`crate::payroll::model::catalogs::accrual_kind::AccrualKind::military_pay`]): the maximum
    /// ESV base multiplier is `payroll.esv_max_base_mult_military` if it is in force on the first
    /// day of month `p` (the State Budget laws for 2025 and 2026); otherwise the rates do not
    /// change.
    pub fn with_military_pay(mut self, ctx: &dyn engine::BoundedReads, p: Period) -> Result<Self> {
        if let Some((mult, v)) =
            payroll_norms::ESV_MAX_BASE_MULT_MILITARY.version(ctx, p.first_day())?
        {
            self.esv_max_base_mult = mult;
            self.max_base = rules::esv_max_base_of(self.min_wage, mult);
            self.src.esv_max_base_mult = Source::norm(
                payroll_norms::ESV_MAX_BASE_MULT_MILITARY.code(),
                v.valid_from,
                v.legal_ref,
            );
        }
        Ok(self)
    }

    /// Rates of month `p` of an organization: [`Rates::on`] on the first day plus
    /// [`Rates::with_diia`].
    pub fn of_month(ctx: &dyn engine::BoundedReads, org: &Id, p: Period) -> Result<Self> {
        Self::on(ctx, p.first_day())?.with_diia(ctx, org, p)
    }

    /// An employee's ESV rate (22 %; 8,41 % for a person with a disability).
    pub fn esv_percent_for(&self, disabled: bool) -> Percent {
        if disabled {
            self.esv_rate_disabled
        } else {
            self.esv_rate
        }
    }

    /// The Дія Сіті PDFO rate of an employee in the month: set when the organization applies the
    /// regime and the record is a specialist ([`crate::payroll::queries::diia::is_specialist`]).
    pub fn diia_percent_for(&self, emp: &crate::hr::Employee) -> Option<Percent> {
        self.diia_pdfo_rate
            .filter(|_| crate::payroll::queries::diia::is_specialist(emp))
    }

    // ---- the rates as operands of a trace (`code` is the role in the rule) ----

    /// The minimum wage.
    pub fn min_wage_t(&self, c: &mut Calc, code: &'static str) -> Val {
        c.amount(code, self.min_wage, || self.src.min_wage.clone())
    }

    /// The maximum ESV base: the minimum wage × the multiplier, rounded to the kopeck
    /// ([`rules::esv_max_base_t`]); the operands are `minWage` and `maxBaseMult`.
    pub fn max_base_t(&self, c: &mut Calc) -> Val {
        let min_wage = self.min_wage_t(c, "minWage");
        let mult = c.coef(
            "maxBaseMult",
            self.esv_max_base_mult.exact().decimal(),
            || self.src.esv_max_base_mult.clone(),
        );
        rules::esv_max_base_t(c, &min_wage, &mult)
    }

    /// The ESV rate of an employee (`esv_rate` or `payroll.esv_rate_disabled`).
    pub fn esv_rate_t(&self, c: &mut Calc, code: &'static str, disabled: bool) -> Val {
        let src = if disabled {
            &self.src.esv_rate_disabled
        } else {
            &self.src.esv_rate
        };
        c.rate(code, self.esv_percent_for(disabled).fraction(), || {
            src.clone()
        })
    }

    /// The PDFO rate.
    pub fn pdfo_rate_t(&self, c: &mut Calc, code: &'static str) -> Val {
        c.rate(code, self.pdfo_rate.fraction(), || {
            self.src.pdfo_rate.clone()
        })
    }

    /// The PDFO rate for the preferential income of a Дія Сіті specialist; `None` if it is not
    /// applied.
    pub fn diia_pdfo_rate_t(&self, c: &mut Calc, code: &'static str) -> Option<Val> {
        let rate = self.diia_pdfo_rate?;
        Some(self.diia_percent_t(c, code, rate))
    }

    /// The Дія Сіті PDFO rate `rate` of [`Rates::diia_percent_for`] as an operand of a trace.
    pub fn diia_percent_t(&self, c: &mut Calc, code: &'static str, rate: Percent) -> Val {
        c.rate(code, rate.fraction(), || {
            self.src
                .diia_pdfo_rate
                .clone()
                .unwrap_or_else(|| self.src.pdfo_rate.clone())
        })
    }

    /// The military levy rate.
    pub fn military_levy_rate_t(&self, c: &mut Calc, code: &'static str) -> Val {
        c.rate(code, self.military_levy_rate.fraction(), || {
            self.src.military_levy_rate.clone()
        })
    }

    /// The basic social tax benefit (`payroll.psp_amount`).
    pub fn psp_amount_t(&self, c: &mut Calc, code: &'static str) -> Val {
        c.amount(code, self.psp_amount, || self.src.psp_amount.clone())
    }

    /// The income limit of the social tax benefit (`payroll.psp_income_limit`).
    pub fn psp_limit_t(&self, c: &mut Calc, code: &'static str) -> Val {
        c.amount(code, self.psp_limit, || self.src.psp_limit.clone())
    }
}

/// Minimum monthly wage on a date.
pub fn min_wage(ctx: &dyn engine::BoundedReads, date: NaiveDate) -> Result<Amount> {
    norms::MIN_WAGE.on(ctx, date)
}

/// Hourly minimum wage on a date (ст. 3-1 Закону «Про оплату праці»: applies to the hourly pay;
/// laws on the State Budget, ст. 8): the parameter is to the kopeck.
pub fn min_wage_hourly(ctx: &dyn engine::BoundedReads, date: NaiveDate) -> Result<Amount> {
    Ok(payroll_norms::MIN_WAGE_HOURLY
        .on(ctx, date)?
        .round(kernel::Rounding::Kopeck))
}

/// The maximum monthly ESV base on a date. Before 01.01.2018 it was a multiple of the subsistence
/// minimum, so such a date is rejected ([`norms::ESV_MAX_BASE_BEFORE_2018`]).
pub fn max_base(ctx: &dyn engine::BoundedReads, date: NaiveDate) -> Result<Amount> {
    let mult = norms::ESV_MAX_BASE_MULT
        .on(ctx, date)?
        .ok_or_else(|| Error::business(norms::ESV_MAX_BASE_BEFORE_2018))?;
    Ok(rules::esv_max_base_of(min_wage(ctx, date)?, mult))
}

/// Whether, on `date`, the military levy base of non-cash income is grossed up by the natural
/// coefficient of п. 164.5 ПКУ ([`payroll_norms::MILITARY_LEVY_NATURAL`]). Before the levy was
/// introduced (03.08.2014, Закон № 1621-VII) the norm is not in force: there is no levy and no
/// coefficient.
fn levy_natural(ctx: &dyn engine::BoundedReads, date: NaiveDate) -> Result<bool> {
    Ok(matches!(
        payroll_norms::MILITARY_LEVY_NATURAL.on(ctx, date)?,
        Some(true)
    ))
}

/// Limits of deductions from wages in force on a date (КЗпП ст. 128; Закон № 1404-VIII ст. 70):
/// the norms of the legislation `payroll.deduction_limit_general`, `payroll.deduction_limit_writs_total`,
/// `payroll.deduction_limit_alimony` and `payroll.deduction_limit_damage`.
pub fn deduction_limits(
    ctx: &dyn engine::BoundedReads,
    date: NaiveDate,
) -> Result<rules::DeductionLimits> {
    Ok(rules::DeductionLimits {
        general: payroll_norms::DEDUCTION_LIMIT_GENERAL.on(ctx, date)?,
        writs_total: payroll_norms::DEDUCTION_LIMIT_WRITS_TOTAL.on(ctx, date)?,
        alimony: payroll_norms::DEDUCTION_LIMIT_ALIMONY.on(ctx, date)?,
        damage: payroll_norms::DEDUCTION_LIMIT_DAMAGE.on(ctx, date)?,
    })
}

/// Reads a `0`/`1` norm on a date; `false` if there is no version on that date.
pub fn flag(ctx: &dyn engine::BoundedReads, key: Norm<bool>, date: NaiveDate) -> Result<bool> {
    Ok(key.version(ctx, date)?.is_some_and(|(on, _)| on))
}

/// The average month length for the Order 1266 caps on a date (Порядок № 1266, п. 4: the maximum
/// ЄСВ base / 30,44; п. 5: the salary or the minimum wage / 30,44), from the norm
/// [`payroll_norms::AVG_MONTH_DAYS`]. If there is no version on the date, the error is «Норму «…»
/// на … не задано».
pub fn avg_month_days(ctx: &dyn PostingReads, date: NaiveDate) -> Result<Decimal> {
    Ok(avg_month_days_src(ctx, date)?.0)
}

/// The average number of calendar days in a month (30,44) with the version of the norm it was read
/// from ([`avg_month_days_src`]).
pub type AvgMonthDays = (Decimal, Source);

/// [`avg_month_days`] with where it was read: the norm with its date and reference.
pub fn avg_month_days_src(ctx: &dyn engine::BoundedReads, date: NaiveDate) -> Result<AvgMonthDays> {
    // No version on the date: the error of the key («Норму «…» на … не задано»).
    match payroll_norms::version_on(ctx, payroll_norms::AVG_MONTH_DAYS, date)? {
        (v, p) if v.decimal() > Decimal::ZERO => Ok((
            v.decimal(),
            Source::norm(AVG_MONTH_DAYS_NORM, p.valid_from, p.legal_ref),
        )),
        (_, p) => Err(Error::business(format!(
            "Норма «{AVG_MONTH_DAYS_NORM}» має бути додатним числом днів, а не «{}»",
            p.value
        ))),
    }
}

/// The days of sick leave that the employer pays (ч. 2 ст. 15 Закону № 1105-XIV, the norm
/// [`payroll_norms::SICK_EMPLOYER_DAYS`]). If there is no version on the date, the error is «Норму
/// «…» на … не задано».
pub fn sick_employer_days(ctx: &dyn engine::BoundedReads, date: NaiveDate) -> Result<i64> {
    Ok(payroll_norms::SICK_EMPLOYER_DAYS.on(ctx, date)?.get())
}

/// Whether the employer pays the first days of a temporary disability with this cause code
/// ([`SickCause::employer_pays_first_days`], ч. 2 ст. 15 Закону № 1105-XIV). An empty cause means
/// illness (the document's default); for a code that is not on the list the answer is no.
pub fn employer_pays_first_days(cause: &str) -> bool {
    SickCause::of_code(cause).is_some_and(SickCause::employer_pays_first_days)
}

/// Days of a sick leave of a cause paid by the employer: [`sick_employer_days`] for the causes of
/// [`employer_pays_first_days`]; for an accident at work and an occupational disease
/// ([`SickCause::is_work_injury`]) the first days of абз. 3 ч. 3 ст. 36 Закону № 1105-XIV (17 since
/// 04.04.2025); otherwise 0 (the Fund pays from the first day).
pub fn sick_employer_days_for(
    ctx: &dyn engine::BoundedReads,
    date: NaiveDate,
    cause: &str,
) -> Result<i64> {
    if employer_pays_first_days(cause) {
        sick_employer_days(ctx, date)
    } else if SickCause::of_code(cause).is_some_and(SickCause::is_work_injury) {
        Ok(payroll_norms::SICK_ACCIDENT_EMPLOYER_DAYS
            .on(ctx, date)?
            .get())
    } else {
        Ok(0)
    }
}

/// Flags of a sick leave that change the day limit of a care leave (ст. 15 Закону № 1105-XIV,
/// ст. 30 Закону № 796-XII).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CareMarks {
    /// Абз. 2 ч. 3 ст. 15: the child is in an inpatient hospital with the employee, so the whole
    /// stay counts.
    pub child_inpatient: bool,
    /// П. 2 ч. 1 ст. 30 Закону № 796-XII: a child affected by the Chornobyl catastrophe, covered
    /// «за весь період хвороби».
    pub child_chernobyl: bool,
    /// Ч. 4 ст. 15: an exceptional case of care for a family member allows 7 days instead of 3.
    pub care_exceptional: bool,
}

/// The maximum number of calendar days of the benefit for a sick leave of `cause` that began on
/// `from`; `None` if there is no limit (Закон № 1105-XIV, ст. 15). Care of a sick child under 14 is
/// paid «не більш як за 14 календарних днів», and if the child «потребує стаціонарного лікування»,
/// «за весь час її перебування у стаціонарі разом з хворою дитиною» (ч. 3); a child affected by the
/// Chornobyl catastrophe, «за весь період хвороби» (п. 2 ч. 1 ст. 30 Закону № 796-XII). Care of a
/// sick family member: «не більш як за три календарні дні, а у виняткових випадках, з урахуванням
/// тяжкості хвороби члена сім'ї та побутових обставин, - не більш як за сім календарних днів»
/// (ч. 4). The numbers are the dated norms `payroll.sick_child_care_days`,
/// `payroll.sick_family_care_days` and `payroll.sick_family_care_exceptional_days` on the first
/// day.
pub fn sick_benefit_days_limit(
    ctx: &dyn engine::BoundedReads,
    from: NaiveDate,
    cause: &str,
    marks: CareMarks,
) -> Result<Option<i64>> {
    use crate::payroll::model::norms::{
        SICK_CHILD_CARE_DAYS, SICK_FAMILY_CARE_DAYS, SICK_FAMILY_CARE_EXCEPTIONAL_DAYS,
    };
    Ok(match SickCause::of_code(cause) {
        Some(SickCause::ChildCare) if marks.child_inpatient || marks.child_chernobyl => None,
        Some(SickCause::ChildCare) => Some(SICK_CHILD_CARE_DAYS.on(ctx, from)?.get()),
        Some(SickCause::Care) if marks.care_exceptional => {
            Some(SICK_FAMILY_CARE_EXCEPTIONAL_DAYS.on(ctx, from)?.get())
        }
        Some(SickCause::Care) => Some(SICK_FAMILY_CARE_DAYS.on(ctx, from)?.get()),
        Some(
            SickCause::Illness
            | SickCause::Injury
            | SickCause::ChildUnder3Care
            | SickCause::Quarantine
            | SickCause::Epidemic
            | SickCause::Occupational
            | SickCause::WorkAccident,
        )
        | None => None,
    })
}

/// The last day the benefit of a sick leave `from..=to` is paid for: `to`, or the last day within
/// the limit of [`sick_benefit_days_limit`] minus `used`. `used` counts the days of the same case
/// that the leaves this one continues have already taken from the limit (the limit is «за період»,
/// not per certificate, and days in an inpatient hospital are not counted in it). Nobody pays for
/// the days after it (the employee is absent). `None` if no day of the leave is paid.
pub fn sick_benefit_to(
    ctx: &dyn engine::BoundedReads,
    (from, to): (NaiveDate, NaiveDate),
    cause: &str,
    marks: CareMarks,
    used: i64,
) -> Result<Option<NaiveDate>> {
    Ok(match sick_benefit_days_limit(ctx, from, cause, marks)? {
        Some(days) if days - used > 0 => {
            Some(kernel::dates::add_days(from, days - used - 1).min(to))
        }
        Some(_) => None,
        None => Some(to),
    })
}

/// Until 31.12.2022: «Застрахованим особам, які працюють на сезонних і тимчасових роботах, допомога
/// по тимчасовій непрацездатності внаслідок захворювання або травми, не пов'язаної з нещасним
/// випадком на виробництві, надається не більш як за 75 календарних днів протягом календарного
/// року» (абз. 4 ч. 2 ст. 22 Закону № 1105-XIV; before 2015, абз. 4 ч. 2 ст. 35 Закону № 2240-III).
/// Care of a sick child under 14 is given «в порядку та розмірах, передбачених абзацом четвертим
/// частини другої» (абз. 3 ч. 3). Returns the days per year of the Fund for the causes it covers
/// (an illness, an injury, care of a child); `None` if there is no such limit: another cause, or
/// the norm `payroll.sick_seasonal_year_days` is not in force (from 01.01.2023, Закон № 2620-IX).
pub fn sick_seasonal_year_days(
    ctx: &dyn engine::BoundedReads,
    from: NaiveDate,
    cause: &str,
) -> Result<Option<i64>> {
    let covered = match SickCause::of_code(cause) {
        Some(SickCause::Illness | SickCause::Injury | SickCause::ChildCare) => true,
        Some(
            SickCause::Care
            | SickCause::ChildUnder3Care
            | SickCause::Quarantine
            | SickCause::Epidemic
            | SickCause::Occupational
            | SickCause::WorkAccident,
        )
        | None => false,
    };
    if !covered {
        return Ok(None);
    }
    Ok(crate::payroll::model::norms::SICK_SEASONAL_YEAR_DAYS
        .on(ctx, from)?
        .map(|d| d.get()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The module has a built-in deduction limit for damage to health (in its norms data file):
    /// 0,50 from the accounting floor date (Закон № 606-XIV) and from 05.10.2016, the day Закон
    /// № 1404-VIII came into force.
    #[test]
    fn the_damage_limit_of_the_module_is_built_in() {
        let code = crate::payroll::calc::deductions::DAMAGE_LIMIT;
        let data = engine::norms::NormData {
            file: "mod-payroll/norms/payroll.yaml",
            text: include_str!("../../../norms/payroll.yaml"),
        };
        let builtin: Vec<_> = engine::norms::parse_norm_data(&data, "payroll")
            .expect("the data file of the module")
            .into_iter()
            .map(|b| b.version)
            .filter(|p| p.code == code)
            .collect();
        // From the accounting floor date 01.01.2011: Закон № 606-XIV, ст. 70; from 05.10.2016:
        // Закон № 1404-VIII. The same 50 % in both.
        assert_eq!(builtin.len(), 2, "{builtin:?}");
        let (old, p) = (&builtin[0], &builtin[1]);
        assert_eq!(old.value, "0.50");
        assert_eq!(old.valid_from, NaiveDate::from_ymd_opt(2011, 1, 1).unwrap());
        assert!(
            old.legal_ref.contains("Закон № 606-XIV"),
            "{}",
            old.legal_ref
        );
        assert_eq!(p.value, "0.50");
        assert_eq!(p.valid_from, NaiveDate::from_ymd_opt(2016, 10, 5).unwrap());
        assert!(p.legal_ref.contains("Закон № 1404-VIII"), "{}", p.legal_ref);
        assert!(
            payroll_norms::DEFS.iter().any(|d| d.code == code),
            "declared by the module"
        );
    }

    /// The parameters the module seeds and the calculation rules name are declared.
    #[test]
    fn the_seeded_parameters_of_the_averages_are_declared() {
        let codes: Vec<&str> = payroll_norms::DEFS.iter().map(|d| d.code).collect();
        for code in [
            AVG_MONTH_DAYS_NORM,
            SICK_EMPLOYER_DAYS_NORM,
            SICK_SHORT_TENURE_CAP_NORM,
        ] {
            assert!(codes.contains(&code), "{code}");
        }
    }
}
