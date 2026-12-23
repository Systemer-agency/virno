//! `job.cancel {id}` cancels a running task; the steps already done stay.

use serde_json::Value;

use super::JobIdInput;
use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::platform::api::interactive::InteractiveReads;
use crate::usecase::{Access, Command, Consent, ErrorCode, WriteEffect};

pub struct JobCancel;

impl Command for JobCancel {
    const NAME: &'static str = "job.cancel";
    /// It writes the state of the task, which is stored with the data of the database.
    const EFFECT: WriteEffect = WriteEffect::Data;
    const DESCRIPTION: &'static str = "Скасувати задачу";
    const DETAILS: &'static str = "Скасувати може той, хто почав задачу, або адміністратор бази (право «Ця база»); агент — лише задачу свого користувача. Виконані кроки лишаються: кожен крок залишає базу коректною (закриті місяці лишаються закритими).";
    /// The method checks inside who may cancel: the user who started the task, or a database
    /// administrator (`crate::platform::steps::administers_tasks`).
    const ACCESS: Access = Access::Public;
    const LABELS: &'static [(&'static str, &'static str)] = &[("id", "Задача")];
    /// Another's task without the right to see it is not found; an agent on
    /// another's task is refused as a method of `ADMIN` (1007, not a code of the method).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    const CONSENT: Consent =
        Consent::Ask("Скасувати задачу: виконані кроки лишаться, решту не буде виконано");
    type Input = JobIdInput;
    /// The task.
    type Output = kernel::Id;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<crate::platform::steps::JobView>()
    }

    /// The task after the cancel.
    fn respond(&self, id: &kernel::Id, ctx: &dyn InteractiveReads) -> Result<Value> {
        crate::platform::steps::view_answer(ctx, id)
    }

    fn execute(&self, input: JobIdInput, ctx: &mut WriteCtx<'_>) -> Result<kernel::Id> {
        crate::platform::steps::cancel(ctx, &input.id)?;
        Ok(*input.id)
    }
}
