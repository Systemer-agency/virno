//! A computation whose work grows with the volume of the books, run as a task in parts:
//! [`Computation`].
//!
//! A check of the books over a period, or a recalculation that rebuilds what it checks, needs a
//! write to show its numbers, like a [`super::Trial`], but its work grows with the number of months
//! in the period. Run as a single trial, it holds the database writer for the whole period and,
//! because it gives way to every write, starts over each time: on a large database it never
//! finishes while colleagues are working. So a computation runs as a task in the queue of long
//! operations (`crate::platform::steps`, the same queue as a [`super::Job`]). Its start
//! (`<name>.start`, `x-kind: JOB`, `x-effect: NONE`) writes the task and returns its ticket. Every
//! **part** (a month) is a separate step: a trial on the writer, always rolled back, that gives way
//! to a write and to a preview the user is waiting for (`x-holdsWriter: COMPUTATION`). After a
//! part, only the cursor, with what the parts so far gathered, is kept with the task. The writer is
//! free between parts; a part that gave way is tried again when the database is free; after a
//! server stop the task resumes from the last part it kept. `job.get` shows the progress («2 з 12»)
//! and, once done, the result; `job.cancel` stops it.
//!
//! Nothing a computation computes is kept: its parts and the row of its task are not a change to
//! the database, so there is no journal operation and no entry in the change feed.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::{
    API_BASELINE, Access, AgentPolicy, Audience, ErrorCode, Next, Plan, Stability, Validate,
    Workflow,
};
use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::Result;

/// A computation in parts (module docs). The descriptive constants are those of [`super::Trial`].
pub trait Computation: Send + Sync + 'static {
    /// The method that starts it: `<prefix>[.<entity>].start`.
    const NAME: &'static str;
    /// See [`super::Trial::DESCRIPTION`]: also the title of the task unless [`Self::TITLE`].
    const DESCRIPTION: &'static str;
    /// See [`super::Trial::DETAILS`].
    const DETAILS: &'static str = "";
    /// See [`super::Trial::ACCESS`]: checked when it starts and again before every part.
    const ACCESS: Access;
    /// See [`super::Trial::AGENT`].
    const AGENT: AgentPolicy = AgentPolicy::ByEffect;
    /// See [`super::Trial::LABELS`].
    const LABELS: &'static [(&'static str, &'static str)] = &[];
    /// See [`super::Trial::HINTS`].
    const HINTS: &'static [(&'static str, &'static str)] = &[];
    /// See [`super::Trial::ERRORS`].
    const ERRORS: &'static [ErrorCode] = &[];
    /// See [`super::Trial::AUDIENCE`].
    const AUDIENCE: Audience = Audience::Public;
    /// See [`super::Trial::STABILITY`].
    const STABILITY: Stability = Stability::Stable;
    /// See [`super::Trial::SINCE`].
    const SINCE: &'static str = API_BASELINE;
    /// See [`super::Trial::WORKFLOW`].
    const WORKFLOW: Workflow = Workflow::NONE;
    /// The title of the task, with optional parts filled from its params («Перевірка
    /// перепроведення[ {from}–{to}]»); `None` uses [`Self::DESCRIPTION`].
    const TITLE: Option<&'static str> = None;
    /// See [`super::Trial::RULES`].
    const RULES: &'static [&'static str] = &[];
    /// The input, validated at the start and again before every part, from the params kept with the
    /// task.
    type Input: Validate;
    /// Where the next part begins, with what the parts so far gathered for the result.
    type Cursor: Serialize + DeserializeOwned;
    /// The result, kept with the finished task (`job.get`).
    type Output: Serialize + DeserializeOwned;

    /// The JSON Schema of the result.
    fn result_schema() -> Option<Value> {
        None
    }

    /// The parts and where the first begins, read as a computation; an error refuses the start
    /// (the fields of the input, an unknown organization).
    fn plan(&self, input: &Self::Input, ctx: &ReadCtx<'_>) -> Result<Plan<Self::Cursor>>;

    /// Runs one part starting at `from` on the trial executor. Whatever it writes is rolled back,
    /// and it stops with 1009 `GAVE_WAY` when a writer is waiting; the part is tried again later.
    fn part(
        &self,
        input: &Self::Input,
        from: Self::Cursor,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<Next<Self::Cursor, Self::Output>>;

    /// The number of parts done when the next one begins at `at`, in the units of [`Plan::total`];
    /// `None` counts one part per step.
    fn progress(&self, at: &Self::Cursor) -> Option<u64> {
        let _ = at;
        None
    }
}
