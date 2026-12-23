//! The provision needed on a date (Положення № 879 розд. III п. 8.2): the unused days × the daily
//! average of Порядок № 100 × (1 + ESV), and the estimate by the months the program has.

use super::*;
use crate::payroll::rules::notices::PayrollNotice;
use engine::notice::Notice;
use kernel::Exact;

/// The provision needed on a date: by the employees' places of wages ([`ReserveKey`]) and in total,
/// plus the number of the Дія Сіті resident specialists counted without ESV and the employees whose
/// base period the program does not know in full.
pub(super) struct Need {
    pub(super) by_key: BTreeMap<ReserveKey, ReserveSum>,
    pub(super) total: Amount,
    pub(super) without_esv: usize,
    pub(super) estimated: Vec<Estimated>,
}

/// An employee whose need is an estimate by the months the program has.
pub(super) struct Estimated {
    pub(super) employee: String,
    pub(super) missing: Missing,
    pub(super) known: Vec<Period>,
}

impl Estimated {
    /// The warning of the employee.
    pub(super) fn text(&self) -> String {
        let mut lacking: Vec<Period> = self
            .missing
            .unknown
            .iter()
            .chain(&self.missing.not_accrued)
            .copied()
            .collect();
        lacking.sort();
        lacking.dedup();
        format!(
            "Для працівника {} відсутні дані заробітку за {}. Забезпечення розраховане за наявними даними ({}). Для точного розрахунку введіть початкові дані заробітку",
            self.employee,
            months_span(&lacking),
            if self.known.is_empty() {
                "даних немає — за окладом".to_string()
            } else {
                months_span(&self.known)
            }
        )
    }
}

/// The daily average that a provision takes from an average. A complete base gives the unrounded
/// average of Порядок № 100 (п. 2, 7). A base with months the program does not know (before the
/// start of accounting without the initial data, or not accrued yet) gives the earnings of the
/// months it has over their days (78 252,93 / 92), an estimate that the inventory names. If no
/// month with earnings and days is left, the partial average (by the salary) applies. The earnings
/// and the days that the daily average comes from go to the table of the inventory.
pub(super) struct ReserveDaily {
    pub(super) average: Average,
    pub(super) daily: Exact,
    pub(super) earnings: Amount,
    pub(super) days: u32,
    pub(super) estimate: Option<(Missing, Vec<Period>)>,
}

impl ReserveDaily {
    pub(super) fn of(result: AverageResult) -> Self {
        match result {
            AverageResult::Complete(average) => ReserveDaily {
                daily: Exact::new(average.daily_exact()),
                earnings: average.earnings,
                days: average.days.count(),
                average,
                estimate: None,
            },
            AverageResult::Incomplete { partial, missing } => {
                let known: Vec<_> = partial
                    .parts
                    .months
                    .iter()
                    .filter(|m| !missing.unknown.contains(&m.period))
                    .filter(|m| !missing.not_accrued.contains(&m.period))
                    .filter(|m| m.days > 0)
                    .collect();
                let earnings: Amount = known.iter().map(|m| m.counted).sum();
                let days: u32 = known.iter().map(|m| m.days).sum();
                let periods = known.iter().map(|m| m.period).collect();
                let (daily, earnings, days) = if earnings.is_positive() && days > 0 {
                    (earnings.decimal() / Decimal::from(days), earnings, days)
                } else {
                    (
                        partial.daily_exact(),
                        partial.earnings,
                        partial.days.count(),
                    )
                };
                ReserveDaily {
                    average: partial,
                    daily: Exact::new(daily),
                    earnings,
                    days,
                    estimate: Some((missing, periods)),
                }
            }
        }
    }
}

/// The provision needed on `on` (Положення № 879 розд. III п. 8.2): for every employee employed on
/// that day, the unused days of [`INVENTORIED_KINDS`] × the Order 100 daily average as of the day
/// after × (1 + ESV rate). It is rounded once per person: the pay of the days to the kopeck, the
/// ESV as the rest ([`ReservePart`]). `table` collects the rows of the act of the inventory.
pub(super) fn need_on(
    ctx: &ReadCtx<'_>,
    env: &Env<'_>,
    org: &Id,
    policy: &PayrollPolicy,
    on: NaiveDate,
    mut table: Option<&mut InventoryTable>,
) -> Result<Need> {
    let month = Period::of(on);
    let rates = Rates::on(ctx, month.first_day())?;
    // Дія Сіті (a provisional decision, `diia_decisions::RESERVE_WITHOUT_ESV`): the monthly minimum
    // contribution covers the vacation pay of a specialist of a resident in a month that complies
    // (ч. 14¹ ст. 8 Закону № 2464-VI), so the provision needed for it has no ESV (НП(С)БО 11,
    // п. 13, 17).
    let diia_covered =
        crate::payroll::queries::diia::surcharge::esv_covered_by_minimum(ctx, org, month)?;
    let mut out = Need {
        by_key: BTreeMap::new(),
        total: Amount::ZERO,
        without_esv: 0,
        estimated: Vec::new(),
    };
    for emp in Employee::list(ctx, org)? {
        if emp.employment.is_contractor() {
            continue;
        }
        let tl = Timeline::load(ctx, org, &emp)?;
        if !tl.is_employed_on(on) {
            continue;
        }
        let rights = vacation_rights(ctx, org, &emp, &tl, on, None)?;
        let unused = days_of(ctx, org, on, &rights)?;
        if unused <= 0 {
            continue;
        }
        let facts = env.accrual_facts(emp.reference(), history_bound_end(on), None)?;
        let absences = env.absences(&emp.id)?;
        let inputs = AverageInputs {
            cal: &env.cal,
            kinds: &env.kinds,
            employee: &emp,
            timeline: &tl,
            absences: &absences,
            facts: &facts,
            annual_bonus: policy.annual_bonus_avg_method,
            history_from: env.history_from,
            schedule_day: None,
            payroll_months: None,
        };
        // The unrounded daily average of Порядок № 100, with the need of a person rounded once
        // (only the money result is rounded). An incomplete base goes by the months the program
        // has.
        let r = ReserveDaily::of(inputs.order_100(ctx, kernel::dates::add_days(on, 1))?);
        let esv_rate = if diia_covered && crate::payroll::queries::diia::is_specialist(&emp) {
            out.without_esv += 1;
            kernel::Percent::ZERO
        } else {
            rates.esv_percent_for(emp.disabled)
        };
        // The unrounded vacation pay of the days. The need adds the ESV on it.
        let pay_exact = kernel::Exact::new(r.daily.decimal() * Decimal::from(unused));
        let need = Amount::new((pay_exact + pay_exact * esv_rate).decimal());
        // The vacation pay of the days to the kopeck; the ESV is the rest of the need.
        let pay = Amount::new(pay_exact.decimal());
        let sum = ReserveSum {
            pay,
            esv: need - pay,
        };
        out.total += need;
        // The need of the employee goes to their place of wages on that day: the account and the
        // division of the terms (a transfer names them).
        let place = tl.dims_on(&emp, on).into_value().wage();
        let account = place.expense_account.clone();
        if let Some(t) = table.as_deref_mut() {
            t.push(InventoryRow {
                employee: &emp,
                account: &account,
                rights: &rights,
                daily: &r,
                days: unused,
                esv_rate,
                sum,
            });
        }
        if let Some((missing, known)) = r.estimate {
            out.estimated.push(Estimated {
                employee: emp.name.clone(),
                missing,
                known,
            });
        }
        *out.by_key.entry(ReserveKey::of(&place)).or_default() += sum;
    }
    Ok(out)
}

/// The warnings of the employees whose need is an estimate, and the message of the document, which
/// stays on the posted closing and in the printed calculation.
pub(super) fn estimate_diagnostics(need: &Need, on: NaiveDate, out: &mut StepOutcome) {
    if need.estimated.is_empty() {
        return;
    }
    for e in &need.estimated {
        out.diagnostics.push(Diagnostic::from(Notice::new(
            PayrollNotice::VacationReserveEstimateEmployee,
            e.text(),
        )));
    }
    out.diagnostics.push(Diagnostic::from(Notice::new(
        PayrollNotice::VacationReserveEstimate,
        format!(
            "Забезпечення виплат відпусток на {} розраховано за неповними даними: для {} заробіток частини розрахункового періоду невідомий, середньоденна — за наявними місяцями (оцінка). Після введення початкових даних заробітку залишок забезпечення буде переглянуто на наступну дату балансу (НП(С)БО 11 п. 17)",
            kernel::format_date_ua(on),
            kernel::words::counted(
                need.estimated.iter().map(|_| 1_u64).sum::<u64>(),
                ["працівника", "працівників", "працівників"]
            )
        ),
    )));
}

/// The unused days of an employee's rights that the inventory counts ([`INVENTORIED_KINDS`]): the
/// sum of the exact balances of the kinds, rounded once by the policy (these are the days of
/// [`reserve_days`]; the columns of the act show the exact balances of the kinds).
pub(super) fn days_of(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    on: NaiveDate,
    r: &VacationRights,
) -> Result<i64> {
    let days: FractionalDays = INVENTORIED_KINDS
        .iter()
        .filter_map(|k| r.total(k))
        .map(|t| t.balance.positive_part())
        .sum();
    whole_days(days, days_rounding(ctx, org, on)?)
}

pub(super) fn history_bound_end(on: NaiveDate) -> MomentBound {
    MomentBound::end_of_day(on)
}
