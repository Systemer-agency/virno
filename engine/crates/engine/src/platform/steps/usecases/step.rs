//! `job.step {id}` runs one step of a task (`crate::platform::steps`). The server queue calls it as
//! the user who started the task, and the engine calls it when it drives a task to its end.

use serde_json::Value;

use super::JobIdInput;
use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::platform::api::interactive::InteractiveReads;
use crate::usecase::{
    Access, AgentPolicy, Audience, Command, ErrorCode, Hold, LongHold, WriteEffect,
};

pub struct JobStep;

impl Command for JobStep {
    const NAME: &'static str = "job.step";
    /// A step writes what its job writes: the highest of them, the books (the closing, a repost).
    const EFFECT: WriteEffect = WriteEffect::Ledger;
    /// The widest class a step can have (a month of the closing). [`crate::platform::steps::holds`]
    /// checks each step against the class of its task (`Job::STEP_HOLD`).
    const HOLD: Hold = Hold::Long(LongHold::MONTH_CLOSING);
    const DESCRIPTION: &'static str = "Наступний крок довгої операції";
    const DETAILS: &'static str = "Крок виконується від імені того, хто почав задачу: перед ним програма наново перевіряє його право, збірку й умови кроку; курсор і стан записуються в тій самій транзакції. Задача, що не виконується, повертається як є.";
    /// The right to the method of the task is checked inside, before the step.
    const ACCESS: Access = Access::Public;
    const AGENT: AgentPolicy = AgentPolicy::ByEffect;
    const AUDIENCE: Audience = Audience::Client;
    const API_ONLY: Option<&'static str> = Some(
        "Кроки довгої операції виконує черга сервера (або сам сервер до кінця операції); окремого екрана немає",
    );
    const LABELS: &'static [(&'static str, &'static str)] = &[("id", "Задача")];
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound, ErrorCode::Business];
    type Input = JobIdInput;
    /// The task.
    type Output = kernel::Id;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<crate::platform::steps::JobView>()
    }

    /// The task after the step, without its result unless finished.
    fn respond(&self, id: &kernel::Id, ctx: &dyn InteractiveReads) -> Result<Value> {
        crate::platform::steps::view_answer(ctx, id)
    }

    fn execute(&self, input: JobIdInput, ctx: &mut WriteCtx<'_>) -> Result<kernel::Id> {
        crate::platform::steps::step(ctx, &input.id)?;
        Ok(*input.id)
    }
}
