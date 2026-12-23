//! `job.get {id}` returns a task: its state, progress, reason and result.

use serde_json::Value;

use super::JobIdInput;
use crate::error::Result;
use crate::platform::api::interactive::InteractiveReads;
use crate::platform::steps::JobView;
use crate::usecase::{Access, ErrorCode, Fast, Query};

pub struct JobGet;

impl Query for JobGet {
    const NAME: &'static str = "job.get";
    const DESCRIPTION: &'static str = "Стан задачі";
    const ACCESS: Access = Access::Public;
    const DETAILS: &'static str = "Задачу бачить той, хто її почав; задачі інших — лише адміністратор бази (право «Ця база»), для решти чужа задача не знайдена.";
    /// Who sees a task is checked by the read (`ReadCtx::job_view`,
    /// `crate::platform::steps::administers_tasks`).
    const LABELS: &'static [(&'static str, &'static str)] = &[("id", "Задача")];
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    /// One task row by its key, and the name of the user who started it.
    type Speed = Fast;
    type Input = JobIdInput;
    type Output = JobView;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<JobView>()
    }

    fn execute(&self, input: JobIdInput, ctx: &dyn InteractiveReads) -> Result<JobView> {
        ctx.job_view(&input.id)?
            .ok_or_else(|| crate::platform::steps::not_found(&input.id))
    }
}
