//! `job.list` returns the running tasks of the database and the last finished ones: what the
//! screens show («іде закриття року, 6 з 12»).

use serde_json::Value;

use crate::error::Result;
use crate::platform::api::interactive::InteractiveReads;
use crate::platform::steps::JobView;
use crate::usecase::{Access, Fast, NoInput, Query};

pub struct JobList;

/// How many tasks `job.list` gives besides the running ones.
const LATEST: u32 = 20;

impl Query for JobList {
    const NAME: &'static str = "job.list";
    const DESCRIPTION: &'static str = "Довгі операції бази";
    const DETAILS: &'static str = "Ті, що виконуються, і останні завершені, з поступом: задачі, які почав той, хто питає; адміністратор бази (право «Ця база») бачить задачі всіх.";
    /// The read decides whose tasks are listed (`ReadCtx::job_views`,
    /// `crate::platform::steps::administers_tasks`).
    const ACCESS: Access = Access::Public;
    /// The running tasks (a few: one per area) and the last [`LATEST`] by the index of the moment.
    type Speed = Fast;
    type Input = NoInput;
    type Output = Vec<JobView>;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<Vec<JobView>>()
    }

    fn execute(&self, _input: NoInput, ctx: &dyn InteractiveReads) -> Result<Vec<JobView>> {
        ctx.job_views(LATEST)
    }
}
