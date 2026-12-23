//! The sums of the parts of a sick leave: the employer's first days and the Pension Fund days by
//! month (one product for all the days of a source), the monthly caps and the minimum wage warning
//! for a specialist of a Дія Сіті resident.

use super::*;
use kernel::Percent;

/// How the parts of a sick leave are paid: the percentage with its source (a field of the document
/// or the self-isolation norm; 100 if there is none) and the cap for a calendar month that the paid
/// days of the sick leave cover entirely.
#[derive(Clone, Copy)]
pub(super) struct SickPay<'a> {
    pub(super) percent: Percent,
    pub(super) percent_src: Option<&'a Source>,
    pub(super) month_cap: Option<&'a crate::payroll::calc::average::MonthCap>,
    /// The first and last paid days of the sick leave (nobody pays the days after the limit on care
    /// or the yearly limit). A month they cover entirely is capped.
    pub(super) paid: (NaiveDate, NaiveDate),
}

/// The Pension Fund days split into month parts ([`SickPay::pfu_parts_t`]).
pub(super) struct FundParts {
    pub(super) parts: Vec<Val>,
    /// A cap reduced a part.
    pub(super) capped: bool,
    /// The months in which the monthly cap cut the Pension Fund benefit only because the employer's
    /// days count towards it: what the cap alone would leave, `min(part, cap)`, and what it leaves
    /// with the employer's days.
    pub(super) employer_cut: Vec<(Amount, Amount)>,
}

impl SickPay<'_> {
    /// The operands `days` of `from..=to` and `percent` of a part.
    fn operands_t(&self, c: &mut Calc, (from, to): (NaiveDate, NaiveDate)) -> (Val, Val) {
        let d = c.days("days", i64::from(calendar_days(from, to)), || {
            Source::calendar(from, to)
        });
        let p = match self.percent_src {
            Some(src) => c.percent("percent", self.percent.value(), || src.clone()),
            None => c.operand(
                "percent",
                self.percent.value(),
                Unit::Percent,
                Source::Constant,
            ),
        };
        (d, p)
    }

    /// The parts of the employer's first days by months: one product for all of them, the last
    /// month the rest ([`month_part_t`]); not limited.
    pub(super) fn employer_parts_t(
        &self,
        c: &mut Calc,
        avg: &Average,
        months: &[(Period, NaiveDate, NaiveDate)],
    ) -> Vec<Val> {
        let ranges: Vec<(NaiveDate, NaiveDate)> = months.iter().map(|(_, f, t)| (*f, *t)).collect();
        (0..ranges.len())
            .map(|i| {
                let (d, p) = self.operands_t(c, ranges[i]);
                month_part_t(c, avg, &ranges, i, &d, &p)
            })
            .collect()
    }

    /// The Pension Fund days by month, computed as the payroll computes them (`calc::sick`): one
    /// product for all of them, with the last month taking the rest ([`month_part_t`]). Then the
    /// monthly caps apply: the one for a specialist of a Дія Сіті resident (ст. 17 ч. 3 Закону
    /// № 1105-XIV: × the Pension Fund days of the month) and the maximum base for a whole month,
    /// which limits these parts together with the employer's days of that month. Also returns
    /// whether a cap reduced a part and what the employer's days cut.
    pub(super) fn pfu_parts_t(
        &self,
        c: &mut Calc,
        avg: &Average,
        months: &[(Period, NaiveDate, NaiveDate)],
        employer_by_month: &[(Period, Amount)],
    ) -> FundParts {
        let ranges: Vec<(NaiveDate, NaiveDate)> = months.iter().map(|(_, f, t)| (*f, *t)).collect();
        let mut capped = false;
        let mut employer_cut = Vec::new();
        let mut out = Vec::with_capacity(months.len());
        for (i, (period, from, to)) in months.iter().enumerate() {
            let (n, p) = self.operands_t(c, (*from, *to));
            let v = month_part_t(c, avg, &ranges, i, &n, &p);
            let uncapped = v.amount();
            let v = avg.diia_capped_t(c, v, &n);
            // The paid days of the sick leave cover the whole calendar month.
            let whole = self.paid.0 <= period.first_day() && self.paid.1 >= period.last_day();
            let v = match self.month_cap {
                Some(cap) if whole => {
                    let employer = employer_by_month
                        .iter()
                        .filter(|(p, _)| p == period)
                        .map(|(_, a)| *a)
                        .sum();
                    let capped = cap.apply_rest_t(c, &v, employer);
                    // Without the employer's days the cap would leave min(v, cap).
                    let within = v.amount().min_of(cap.amount());
                    if within > capped.amount() {
                        employer_cut.push((within, capped.amount()));
                    }
                    capped
                }
                Some(_) | None => v,
            };
            capped |= v.amount() < uncapped;
            out.push(v);
        }
        FundParts {
            parts: out,
            capped,
            employer_cut,
        }
    }
}

/// The accepted method: in the months when the accrued salary of a specialist of a Дія Сіті
/// resident was below the minimum wage, the average and the cap are computed from the minimum wage
/// the contribution was paid from (ст. 17 ч. 1 п. 6, ч. 3 Закону № 1105-XIV). The ESV report shows
/// the accrued salary and the top-up to the minimum separately. If the Pension Fund calculates from
/// the accrued salary, it finances less, so the warning names the last such month and the
/// difference, found by recomputing the sum at the expense of the Pension Fund from the accrued
/// salary (`accrued` is that average, `parts_t` gives the parts of the Pension Fund days by it).
/// `None` if there is no such month or the sums are equal.
pub(super) fn diia_min_wage_warning(
    avg: &Average,
    amount: Amount,
    accrued: impl FnOnce() -> Result<Average>,
    parts_t: impl Fn(&mut Calc, &Average) -> Vec<Val>,
) -> Result<Option<Reason>> {
    let Some((month, paid)) = avg
        .parts
        .months
        .iter()
        .filter_map(|m| m.esv_paid.filter(|p| *p > m.earnings).map(|p| (m, p)))
        .max_by_key(|(m, _)| m.period)
    else {
        return Ok(None);
    };
    let accrued = accrued()?;
    let mut off = Calc::off();
    let parts = parts_t(&mut off, &accrued);
    let by_accrued: Amount = parts.iter().map(Val::amount).sum();
    if by_accrued >= amount {
        return Ok(None);
    }
    let topup = paid - month.earnings;
    Ok(Some(
        Reason::new(r::SICK_DIIA_MIN_WAGE_BASE)
            .param(bp::MONTH, Value::text(month.period.label_ua()))
            .param(bp::ACCRUED, month.earnings)
            .param(bp::TOPUP, topup)
            .param(bp::LESS, amount - by_accrued),
    ))
}

/// The sum of the parts: a single part is returned as is, and no parts give zero.
pub(super) fn sum_t(c: &mut Calc, parts: &[Val]) -> Val {
    match parts {
        [] => rules::taxes::zero_t(c),
        [one] => one.clone(),
        many => {
            let s = c.sum(many);
            c.as_unit(s, Unit::Money)
        }
    }
}
