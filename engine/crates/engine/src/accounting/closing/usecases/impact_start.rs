//! `closing.impact.start {org, from?, months?, progress?}`: what re-closing the closed months would
//! change in the closing entries, the trial balance and the VAT return, computed in a dry run.
//! `months` limits the report to that many months from the first (the «Закриття» screen asks for
//! the selected month alone, `months: 1`). `months: 0` returns only `from`: the first closed month
//! that needs a re-closing (from the given `from` on), without the dry run (the screen opens that
//! month and computes its impact when the accountant asks). `progress` is a client token (a fresh
//! UUID): while a month is re-closed, `closing.impactProgress.get` reports the step it is at.
//!
//! This is a computation in parts (`crate::usecase::Computation`): a part is a month. The month
//! that a part re-closes sees the months re-closed before it, because the dry runs of the earlier
//! parts are carried to it as a SQLite changeset ([`WriteCtx::carrying`]). So the report for a
//! range equals that of one dry run of all its months, while each part re-closes one month. The
//! state before each month (the stored closing it is compared with) is read from the books as they
//! are kept.

use serde::{Deserialize, Serialize};

use crate::prelude::*;
use crate::usecase::{Computation, Next, Plan};

use crate::accounting::closing::impact::{self, ImpactReport, MonthImpact, Planned};
use crate::platform::carry::Carried;

crate::input! {
    #[derive(Debug)]
    pub struct ImpactInput {
        org: ["required", "uuid"],
        from: "period",
        months: ["integer", {"min_number": 0}],
        progress: "uuid",
    }
}

/// Where the next part begins and what the parts so far found.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImpactCursor {
    /// The report the plan already has (no month to re-close, `months: 0`).
    ready: Option<ImpactReport>,
    /// The first month of the report.
    start: Option<Period>,
    /// The months to re-close, in order.
    periods: Vec<Period>,
    /// The months done.
    done: u64,
    months: Vec<MonthImpact>,
    /// The dry runs of the months done ([`Carried`]).
    carried: Carried,
}

pub struct ClosingImpactStart;

/// `months` of the input.
fn months_of(input: &ImpactInput) -> Result<Option<usize>> {
    input
        .months
        .map(|m| {
            usize::try_from(m).map_err(|_| {
                Error::field("months", format!("Значення {m} поза допустимим діапазоном"))
            })
        })
        .transpose()
}

impl Computation for ClosingImpactStart {
    const NAME: &'static str = "closing.impact.start";
    /// A method of the «Вплив виправлень минулих періодів» processor (it only reads).
    const ACCESS: crate::usecase::Access = crate::usecase::Access::processor(
        "closing.impact.start",
        crate::platform::access::ProcAction::View,
    );
    const DESCRIPTION: &'static str =
        "Звіт впливу перезакриття: зміни проводок закриття, ОСВ і декларації ПДВ";
    const DETAILS: &'static str = "Звіт рахується у фоні місяць за місяцем: кожен закритий місяць пробно перезакривається з урахуванням пробно перезакритих попередніх і нічого не зберігає. Хід і результат — job.get, скасувати — job.cancel. Поки триває місяць, записи колег мають перевагу: місяць повторюється, коли база вільна; якщо між місяцями дані закритих місяців змінилися, звіт зупиняється з причиною.";
    const TITLE: Option<&'static str> = Some("Звіт впливу перезакриття[ з {from}]");
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("from", "Перший місяць"),
        ("months", "Скільки місяців"),
        ("progress", "Ключ поступу"),
    ];
    const HINTS: &'static [(&'static str, &'static str)] = &[
        (
            "months",
            "скільки місяців рахувати (екран «Закриття» — 1; 0 — лише перший місяць, що потребує перезакриття, без пробного перезакриття)",
        ),
        (
            "progress",
            "новий UUID клієнта: поки перезакривається місяць, за цим ключем можна дізнатися його крок",
        ),
    ];
    type Input = ImpactInput;
    type Cursor = ImpactCursor;
    type Output = ImpactReport;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn plan(&self, input: &ImpactInput, ctx: &ReadCtx<'_>) -> Result<Plan<ImpactCursor>> {
        let planned = impact::plan(
            ctx,
            &input.org,
            input.from.map(Valid::into_inner),
            months_of(input)?,
        )?;
        let start = match planned {
            Planned::Ready(report) => ImpactCursor {
                ready: Some(report),
                start: None,
                periods: Vec::new(),
                done: 0,
                months: Vec::new(),
                carried: Carried::default(),
            },
            Planned::Months { start, periods } => ImpactCursor {
                ready: None,
                start: Some(start),
                periods,
                done: 0,
                months: Vec::new(),
                carried: Carried::default(),
            },
        };
        Ok(Plan {
            total: u64::try_from(start.periods.len())
                // saturate: a count of months fits u64; a ready report is one part (max(1))
                .unwrap_or(u64::MAX)
                .max(1),
            start,
        })
    }

    fn part(
        &self,
        input: &ImpactInput,
        mut at: ImpactCursor,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<Next<ImpactCursor, ImpactReport>> {
        if let Some(report) = at.ready.take() {
            return Ok(Next::Done(report));
        }
        let n = usize::try_from(at.done)
            .map_err(|_| Error::internal("closing.impact.start: the month of a part"))?;
        let period = *at
            .periods
            .get(n)
            .ok_or_else(|| Error::internal("closing.impact.start: a part past its months"))?;
        let token = input
            .progress
            .map(|p| crate::accounting::closing::progress::Token(p.into_inner()));
        let (month, failed, carried) = impact::month(
            ctx,
            &input.org,
            period,
            (n + 1, at.periods.len()),
            &at.carried,
            token,
        )?;
        at.months.push(month);
        at.carried = carried;
        at.done += 1;
        if failed || n + 1 == at.periods.len() {
            return Ok(Next::Done(ImpactReport {
                org: *input.org,
                from: at.start,
                // The last month of the range, also when a month that failed ended it (one run).
                to: at.periods.last().copied(),
                up_to_date: false,
                months: at.months,
            }));
        }
        Ok(Next::More(at))
    }

    fn progress(&self, at: &ImpactCursor) -> Option<u64> {
        Some(at.done)
    }
}
