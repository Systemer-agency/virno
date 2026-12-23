//! The salary «з якої фактично сплачено страхові внески» of a specialist of a Дія Сіті resident in
//! the Порядок № 1266 average (ст. 17 ч. 1 п. 6, ч. 3, ст. 19 ч. 1 Закону № 1105-XIV): the earnings
//! of a month of the minimum contribution and the cap of the benefit.

use chrono::NaiveDate;
use engine::prelude::*;
use kernel::FractionalDays;
use kernel::trace::Source;

use super::{AverageInputs, AverageMonth, Cap, CapKind, min_wage_src};

/// The salary «з якої фактично сплачено страхові внески» of a month of the minimum contribution
/// of a specialist of a Дія Сіті resident whose accrued salary is below the minimum wage
/// ([`AverageInputs::diia_esv_paid`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DiiaBase {
    /// The minimum wage the contribution was paid from: used for the sick pay of an employee and of
    /// a gig specialist, and for the maternity benefit (the law uses the same words).
    MinimumWage,
    /// The accrued salary, not above the minimum wage. Used only for the warning of the sick leave:
    /// this is how the Pension Fund may count it from the report on the ESV.
    AccruedUpToMinimumWage,
}

impl AverageInputs<'_> {
    /// The salary of a Порядок № 1266 base month «з якої фактично сплачено страхові внески» for a
    /// specialist of a Дія Сіті resident: ст. 17 ч. 1 п. 6 Закону № 1105-XIV («суми заробітної
    /// плати (доходу) застрахованої особи, яка є працівником або гіг-спеціалістом резидента Дія
    /// Сіті, з якої фактично сплачено страхові внески»), п. 3 абз. 1 Порядку № 1266 (останнє
    /// речення: «В такому ж порядку обчислюється середньоденна сума заробітної плати … резидента
    /// Дія Сіті, з якої фактично сплачено страхові внески»), Порядок № 440 п. 5 (the first 5 days
    /// are paid «в розмірах, визначених частиною першою статті 17»).
    ///
    /// In a month of the minimum contribution
    /// ([`crate::payroll::queries::diia::surcharge::minimum_contribution_month`]: preferential and
    /// not failing the requirements) with preferential wages (wages, gig fee), the ESV is paid from
    /// the minimum wage (ч. 14¹ ст. 8 Закону № 2464-VI, п. 5 ч. 1 ст. 1) plus the ordinary ESV of
    /// the other income (sick pay). `rule` ([`DiiaBase`]) then decides:
    ///
    /// * [`DiiaBase::MinimumWage`]: the sick pay and the maternity benefit of an employee and of a
    ///   gig specialist: `earnings − preferential + МЗП`, with the minimum wage the contribution
    ///   was paid from even when the accrued salary (fee) is below it. The daily average comes from
    ///   the minimum wage the ESV was actually paid from, not from the accrued sums: ст. 17 ч. 1
    ///   п. 6, ч. 3 and ст. 19 ч. 1 use the same words «працівником або гіг-спеціалістом резидента
    ///   Дія Сіті, … з якого фактично сплачено страхові внески», and the contribution on the gig
    ///   fee is the same minimum (ч. 14¹ ст. 8 п. 2 Закону № 2464-VI);
    /// * [`DiiaBase::AccruedUpToMinimumWage`]: the sick pay as the Pension Fund may count it from
    ///   the accrued salary (only the warning of the sick leave): the earnings less the
    ///   preferential part plus that part up to the minimum wage, never above what was accrued.
    ///
    /// `None` means the ordinary rule (accrued earnings): not a specialist (a civil-law contract),
    /// not a resident's month of the minimum contribution (a month that fails the requirements pays
    /// 22 % of the wages, and the closing surcharges them), or a month without preferential wages
    /// (sick pay only, so no minimum contribution). The maximum ESV base applies on top
    /// ([`Self::months_1266_of`]).
    pub(super) fn diia_esv_paid(
        &self,
        ctx: &dyn engine::BoundedReads,
        period: Period,
        earnings: Amount,
        rule: DiiaBase,
    ) -> Result<Option<Amount>> {
        let emp = self.employee;
        let Some(org) = emp.org else {
            return Ok(None);
        };
        if !crate::payroll::queries::diia::is_specialist(emp)
            || !crate::payroll::queries::diia::surcharge::minimum_contribution_month(
                ctx, &org, period,
            )?
        {
            return Ok(None);
        }
        let preferential: Amount = self
            .facts
            .iter()
            .filter(|f| f.employee == emp.id && f.action == period)
            .filter(|f| {
                self.kinds
                    .get(&f.kind)
                    .is_some_and(|k| k.avg1266 && k.diia_preferential)
            })
            .map(|f| f.amount)
            .sum();
        if !preferential.is_positive() {
            return Ok(None);
        }
        // Uses the minimum wage of the whole month, even in a month with a hire or a dismissal in
        // the middle of it. A provisional decision: how the Pension Fund counts such a month is
        // open.
        let (min_wage, _) = min_wage_src(ctx, period.first_day())?;
        let paid = match rule {
            DiiaBase::MinimumWage => min_wage,
            DiiaBase::AccruedUpToMinimumWage => preferential.min_of(min_wage),
        };
        Ok(Some(earnings - preferential + paid))
    }

    /// The cap of the benefit of a specialist of a Дія Сіті resident on `at`. Under ст. 17 ч. 3
    /// речення 2 Закону № 1105-XIV «сума допомоги … на місяць … не має перевищувати розмір
    /// заробітної плати (доходу) таких осіб, з якого фактично сплачено страхові внески», and ст. 19
    /// ч. 1 says the same for the maternity benefit. Порядок № 1266, п. 2 абз. 4 takes the salary
    /// the ESV was paid from «в останньому місяці розрахункового періоду» / 30,44 × the days. The
    /// salary is the counted earnings of that month ([`Self::diia_esv_paid`] within the maximum
    /// base). `None` if the person is not a specialist of a resident on `at`, or if the last month
    /// of the base period has no such salary (no earnings: the law gives no amount to compare with,
    /// unverified).
    pub(super) fn diia_benefit_cap(
        &self,
        ctx: &dyn engine::BoundedReads,
        at: NaiveDate,
        months: &[AverageMonth],
        (avg_days, avg_days_src): &crate::payroll::model::rates::AvgMonthDays,
    ) -> Result<Option<Cap>> {
        let emp = self.employee;
        let Some(org) = emp.org else {
            return Ok(None);
        };
        if !crate::payroll::queries::diia::is_specialist(emp)
            || crate::payroll::queries::diia::month_regime(ctx, &org, Period::of(at))?.is_none()
        {
            return Ok(None);
        }
        let last = Period::of(at).prev();
        let Some(m) = months.iter().find(|m| m.period == last) else {
            return Ok(None);
        };
        if !m.counted.is_positive() {
            return Ok(None);
        }
        Ok(Some(Cap {
            kind: CapKind::DiiaEsvPaid,
            month: last,
            min_wage: m.counted,
            // The accruals of that month (the table `months` is not in the trace of the payment).
            min_wage_src: Source::register(crate::payroll::registers::payroll_accruals::ACCRUALS)
                .filter("employee", emp.id)
                .filter("actionPeriod", last),
            mult: None,
            avg_days: FractionalDays::new(*avg_days),
            avg_days_src: avg_days_src.clone(),
            before: Amount::ZERO,
        }))
    }
}
