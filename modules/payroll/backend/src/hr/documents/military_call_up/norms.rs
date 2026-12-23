//! The norm of the average earnings of an employee called up for military service (ч. 3 ст. 119
//! КЗпП). The module only declares the norm; its versions with the dates and the bases are in the
//! data file `norms/hr.yaml`.

use chrono::NaiveDate;
use engine::norms::keys::def;
use engine::norms::{NormChoice, NormKind, NormVariant, NormVariants};
use engine::prelude::*;

/// Whether the average earnings of an employee called up for military service are kept, and at
/// whose expense (ч. 3 ст. 119 КЗпП in its redactions).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeepsAverage {
    /// The average earnings are not kept, only the job and the position: before Закон № 1169-VII
    /// (01.04.2014) and since Закон № 2352-IX (19.07.2022).
    No,
    /// Kept at the expense of the employer (01.04–07.06.2014; 07.01.2017–18.07.2022).
    Employer,
    /// Kept by the employer and compensated from the budget (08.06.2014–06.01.2017, Закон
    /// № 1275-VII): the sums are those of the employer, the compensation is outside the program.
    EmployerBudgetCompensated,
}

impl KeepsAverage {
    /// Whether the days are paid by the average earnings.
    pub fn keeps(self) -> bool {
        match self {
            KeepsAverage::No => false,
            KeepsAverage::Employer | KeepsAverage::EmployerBudgetCompensated => true,
        }
    }
}

impl NormVariants for KeepsAverage {
    const VARIANTS: &'static [NormVariant] = &[
        NormVariant {
            code: "NO",
            label: "не зберігається: лише місце роботи і посада",
        },
        NormVariant {
            code: "EMPLOYER",
            label: "зберігається за рахунок роботодавця",
        },
        NormVariant {
            code: "EMPLOYER_BUDGET_COMPENSATED",
            label: "зберігається, роботодавцю компенсується з бюджету",
        },
    ];

    fn of_code(code: &str) -> Option<Self> {
        match code {
            "NO" => Some(KeepsAverage::No),
            "EMPLOYER" => Some(KeepsAverage::Employer),
            "EMPLOYER_BUDGET_COMPENSATED" => Some(KeepsAverage::EmployerBudgetCompensated),
            _ => None,
        }
    }
}

/// [`KeepsAverage`] on a day of the military service: the boundary is the date of the paid day,
/// not of the call-up (Закон № 2352-IX has no transitional rule).
pub const KEEPS_AVERAGE: NormChoice<KeepsAverage> = NormChoice::new(def(
    "hr.military_service_keeps_average",
    "Призваному на військову службу зберігається середній заробіток (ч. 3 ст. 119 КЗпП)",
    NormKind::Code,
    None,
));

/// The days of `from..=to` split by [`KEEPS_AVERAGE`]: consecutive spans `(from, to, kept)` at
/// the starts of its versions, in date order.
pub fn spans(
    ctx: &dyn engine::BoundedReads,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<(NaiveDate, NaiveDate, bool)>> {
    if to < from {
        return Ok(Vec::new());
    }
    let mut starts: Vec<NaiveDate> = KEEPS_AVERAGE
        .versions(ctx)?
        .into_iter()
        .filter(|v| v.status.applies() && from < v.valid_from && v.valid_from <= to)
        .map(|v| v.valid_from)
        .collect();
    starts.sort();
    starts.dedup();
    let mut out: Vec<(NaiveDate, NaiveDate, bool)> = Vec::new();
    let mut at = from;
    for next in starts.into_iter().chain(to.succ_opt()) {
        let Some(end) = next.pred_opt() else { break };
        if end < at {
            continue;
        }
        let kept = KEEPS_AVERAGE.on(ctx, at)?.keeps();
        match out.last_mut() {
            Some(last) if last.2 == kept => last.1 = end,
            Some(_) | None => out.push((at, end, kept)),
        }
        at = next;
    }
    Ok(out)
}

/// The last day of `from..=to` with the average earnings kept, if they are kept on the first day
/// (`averageKeptUntil` of the order); `None` if they are not kept on the first day.
pub fn kept_until(
    ctx: &dyn engine::BoundedReads,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Option<NaiveDate>> {
    Ok(spans(ctx, from, to)?
        .first()
        .filter(|(_, _, kept)| *kept)
        .map(|(_, end, _)| *end))
}

/// The description of the norm (`m.norms`), in the group of the payroll.
pub const DEFS: &[engine::norms::NormDef] =
    &engine::norms::in_group(engine::norms::NormGroup::Payroll, [KEEPS_AVERAGE.def()]);
