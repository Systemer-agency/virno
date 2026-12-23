//! `review.recalculation.start {org, from, to, checks?}` — the heavy review: the core checks that
//! use a dry run, as a computation in parts (`crate::usecase::Computation`). The first part runs
//! the book rules with a recalculation (`engine.rules_recalculated`: a calculator recalculates the
//! organization's whole history, so once for the whole review). Then there is a part for every
//! month of the period: a dry run of closing an open month (`engine.closing_preview`) and of
//! reposting its documents (`engine.repost`). A part runs in a trial that gives way to users'
//! writes and previews, and the writer is free between parts. Its remarks cannot be marked.
//!
//! The parts gather the answer: the remarks of every part and each check's summary across the
//! parts. Its counts are summed; `failed` is the first part it failed in (the check was not done
//! wholly); `notApplicable` is set only when it applied in none of the parts it ran in.

use chrono::NaiveDate;
use kernel::{Id, Period};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::{Error, Result};
use crate::platform::review::run::{Caller, CheckSummary, Weight, run_checks};
use crate::platform::review::{Remark, ReviewScope};
use crate::usecase::{Computation, ErrorCode, Next, Plan};

crate::input! {
    #[derive(Debug)]
    pub struct RecalculationInput {
        org: ["required", "uuid"],
        from: ["required", "date"],
        to: ["required", "date"],
        checks: {"list_of": ["required", "string"]},
    }
}

/// The check of the first part, run once per review.
const ONCE: &str = "engine.rules_recalculated";

/// Result of `review.recalculation.start`: the review of the whole period.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ReviewRecalculationResult")]
pub struct RecalculationOutput {
    pub org: Id,
    /// When the last part ended.
    pub checked_at: String,
    /// Each check across all parts (see the module docs).
    pub summary: Vec<CheckSummary>,
    /// The remarks of every part, in the shape a remark is returned in.
    #[schemars(with = "Vec<Remark>")]
    pub remarks: Vec<Value>,
}

/// Where the next part begins and what the parts so far found.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecalculationCursor {
    /// The parts done: 0 for the first (the rules), `k` for month `k` of the period.
    done: u64,
    summary: Vec<CheckSummary>,
    remarks: Vec<Value>,
}

pub struct ReviewRecalculationStart;

/// The months of the period `from..=to`.
fn months(from: NaiveDate, to: NaiveDate) -> u64 {
    // saturate: the period runs forward (a later start is refused before, review::mod), at least 1 month
    u64::try_from(Period::of(from).months_until(Period::of(to)) + 1).unwrap_or(1)
}

/// The summary of a check of one part added to the summary over the parts (module docs).
fn merge(into: &mut Vec<CheckSummary>, part: CheckSummary) {
    let Some(seen) = into.iter_mut().find(|s| s.check == part.check) else {
        into.push(part);
        return;
    };
    seen.total += part.total;
    seen.marked += part.marked;
    for (severity, n) in part.by_severity {
        *seen.by_severity.entry(severity).or_default() += n;
    }
    if seen.failed.is_none() {
        seen.failed = part.failed;
    }
    // Applies to the review when it applied in a part.
    if part.not_applicable.is_none() {
        seen.not_applicable = None;
    }
}

impl Computation for ReviewRecalculationStart {
    const NAME: &'static str = "review.recalculation.start";
    /// Program metadata: every remark is filtered by the right needed to see it.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Перевірка з перерахунком";
    const DETAILS: &'static str = "Перерахунок без запису йде у фоні частинами: калькулятори й закриті місяці — першою частиною, далі по частині на місяць — пробне закриття відкритого місяця й перепроведення. Хід і результат — job.get, скасувати — job.cancel. Поки триває частина, записи колег мають перевагу: частина повторюється, коли база вільна. Перша частина перераховує всю історію бази, і її час залежить від її обсягу. Повну перевірку запускає людина з панелі «Потребує уваги»: агентам метод недоступний.";
    const SINCE: &'static str = crate::usecase::API_NEXT;
    // The first part recalculates the database's whole history, so a person starts it, after the
    // warning, and never an agent (not even with a read-only token).
    const AGENT: crate::usecase::AgentPolicy = crate::usecase::AgentPolicy::Never;
    const TITLE: Option<&'static str> = Some("Перевірка з перерахунком[ {from}][ — {to}]");
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("from", "Початок періоду"),
        ("to", "Кінець періоду"),
        ("checks", "Перевірки"),
    ];
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::Validation, ErrorCode::NotFound];
    type Input = RecalculationInput;
    type Cursor = RecalculationCursor;
    type Output = RecalculationOutput;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn plan(
        &self,
        input: &RecalculationInput,
        ctx: &ReadCtx<'_>,
    ) -> Result<Plan<RecalculationCursor>> {
        let (org, from, to) = (*input.org, *input.from, *input.to);
        // Reports all field errors at once, then checks the organization.
        let mut errors = super::period_errors(from, to);
        super::selected(ctx, input.checks.as_deref(), true, &mut errors);
        super::check_fields(ctx, &org, errors)?;
        Ok(Plan {
            total: 1 + months(from, to),
            start: RecalculationCursor {
                done: 0,
                summary: Vec::new(),
                remarks: Vec::new(),
            },
        })
    }

    fn part(
        &self,
        input: &RecalculationInput,
        mut at: RecalculationCursor,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<Next<RecalculationCursor, RecalculationOutput>> {
        let read = ctx.read();
        let ctx = &read;
        let (org, from, to) = (*input.org, *input.from, *input.to);
        // The plan refused a wrong field.
        let checks = super::selected(ctx, input.checks.as_deref(), true, &mut Vec::new());
        let caller = Caller {
            view: ctx.access(),
            today: ctx.today(),
        };
        let first = at.done == 0;
        let scope = if first {
            ReviewScope {
                org,
                from,
                to,
                today: caller.today,
            }
        } else {
            let k = i32::try_from(at.done - 1)
                .map_err(|_| Error::internal("review.recalculation.start: the month of a part"))?;
            let month = Period::of(from).add_months(k);
            ReviewScope {
                org,
                from: from.max(month.first_day()),
                to: to.min(month.last_day()),
                today: caller.today,
            }
        };
        let ran = run_checks(
            ctx,
            &caller,
            &scope,
            Weight::Heavy,
            &|m| checks.contains(&m.code) && (m.code == ONCE) == first,
            None,
        )?;
        for s in ran.summary {
            merge(&mut at.summary, s);
        }
        for r in &ran.remarks {
            at.remarks.push(serde_json::to_value(r)?);
        }
        at.done += 1;
        if at.done > months(from, to) {
            return Ok(Next::Done(RecalculationOutput {
                org,
                checked_at: crate::ctx::now_ts(),
                summary: at.summary,
                remarks: at.remarks,
            }));
        }
        Ok(Next::More(at))
    }

    fn progress(&self, at: &RecalculationCursor) -> Option<u64> {
        Some(at.done)
    }
}
