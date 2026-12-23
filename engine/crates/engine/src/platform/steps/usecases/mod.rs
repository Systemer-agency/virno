//! The task methods: the start of a [`Job`] by its own method ([`StartOf`], the bridge of a job to
//! the registry, `x-kind: JOB`) and the core's `job.step`, `job.get`, `job.list` and `job.cancel`,
//! one file per method.

mod cancel;
mod get;
mod list;
mod step;

use std::marker::PhantomData;
use std::sync::Arc;

use serde_json::Value;

pub use cancel::JobCancel;
pub use get::JobGet;
pub use list::JobList;
pub use step::JobStep;

/// The name of the method that runs a task step.
pub const STEP: &str = <JobStep as crate::usecase::Command>::NAME;

use super::RunnerOf;
use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::usecase::{
    Audience, AuditPolicy, CommandReceipt, DryRun, EngineExt, ErrorCode, Hold, InputCtx,
    IntoMethod, Job, Paging, ReadClass, ReplayPolicy, RpcMethod, Runs, Stability, Validate,
    Workflow,
};

/// The validated input of a job with its params as received: the params are stored with the task
/// and validated again before every step.
pub struct Kept<I> {
    raw: Value,
    _input: PhantomData<I>,
}

impl<I: Validate> Validate for Kept<I> {
    fn validate(data: Value, ctx: &InputCtx<'_>) -> Result<Self> {
        I::validate(data.clone(), ctx)?;
        Ok(Kept {
            raw: data,
            _input: PhantomData,
        })
    }

    fn schema() -> Value {
        I::schema()
    }
}

/// The method of a [`Job`], which starts a task (`crate::platform::steps`, module docs). Its
/// description is the job's, and it answers with the ticket that the dispatcher drives to the
/// result ([`Job::respond`] of its receipt). Registered by [`crate::app::ModuleBuilder::job`].
pub struct StartOf<J: Job> {
    runner: RunnerOf<J>,
}

impl<J: Job> StartOf<J> {
    pub(crate) fn new(job: Arc<J>) -> Self {
        StartOf {
            runner: RunnerOf(job),
        }
    }
}

/// Bridges a [`Job`] to the description contract of the kit.
pub struct Jobs<J>(PhantomData<J>);

impl<J: Job> rpc_kit::Described for Jobs<J> {
    type Ext = EngineExt;
    type Error = ErrorCode;
    const NAME: &'static str = J::NAME;
    const DESCRIPTION: &'static str = J::DESCRIPTION;
    const DETAILS: &'static str = J::DETAILS;
    const LABELS: &'static [(&'static str, &'static str)] = J::LABELS;
    const HINTS: &'static [(&'static str, &'static str)] = J::HINTS;
    const AUDIENCE: Audience = J::AUDIENCE;
    const STABILITY: Stability = J::STABILITY;
    const SINCE: &'static str = J::SINCE;
    const WORKFLOW: Workflow = J::WORKFLOW;
    const PAGING: Option<Paging> = None;
    const TITLE: Option<&'static str> = J::TITLE;
    const ERRORS: &'static [ErrorCode] = J::ERRORS;

    fn input() -> Value {
        J::Input::schema()
    }

    fn objects() -> &'static [rpc_kit::ObjectParam] {
        J::Input::objects()
    }

    fn result() -> Option<Value> {
        J::result_schema()
    }

    fn ext() -> EngineExt {
        EngineExt {
            module: String::new(),
            access: J::ACCESS,
            agent: J::AGENT,
            read_only: false,
            trial: None,
            read_class: ReadClass::Fast,
            // The start writes only the row of the task: the steps are the operations.
            audit: AuditPolicy::Auto,
            audit_kind: J::AUDIT_KIND,
            // Repeating a `requestId` returns the ticket again: the dispatcher waits for the same
            // task, and the response is its result.
            replay: ReplayPolicy::Store,
            effect: Some(J::EFFECT.effect()),
            consent: J::CONSENT,
            api_only: J::API_ONLY.map(str::to_string),
            calc_rules: Vec::new(),
            output: Value::Null,
            secret_params: Vec::new(),
            filtered_refs: Vec::new(),
            export: None,
            runs: Runs::Handler,
            reads: false,
            read_token_dry_run: false,
            job: true,
            // A dry run would hold the writer for the whole operation (`Job`).
            dry_run: Some(DryRun::Never),
            class_of: None,
            input_errors: Some(crate::usecase::InputErrors::of::<Kept<J::Input>>(J::LABELS)),
            respond: None,
            speed: None,
            speed_rule: None,
            receipt: Some(<J::Output as CommandReceipt>::KIND),
            // The class of a step, not of the start (a short transaction within it): it is what the
            // other users of the database wait for while the job runs (`x-hold`, `x-blocksOthers`).
            hold: const {
                assert!(
                    !matches!(J::STEP_HOLD, Hold::Click | Hold::Heavy | Hold::Memo),
                    "a job of Click or Memo steps is a Command: its work fits one call"
                );
                J::STEP_HOLD
            },
        }
    }
}

impl<J: Job> IntoMethod<Jobs<J>> for StartOf<J> {
    fn into_method(self) -> RpcMethod {
        let start = Arc::new(self);
        RpcMethod::new(
            rpc_kit::info::<Jobs<J>>(),
            Arc::new(move |ctx: &mut WriteCtx<'_>, params: Value| {
                let input = store::perf::span("usecase:input").run(|| {
                    Kept::<J::Input>::validate(
                        crate::usecase::object_params(params)?,
                        &InputCtx::new(ctx.app(), J::LABELS),
                    )
                })?;
                super::start(&start.runner, input.raw, ctx)
            }),
        )
    }
}

crate::input! {
    /// The `{id}` input of the task methods.
    #[derive(Debug)]
    pub struct JobIdInput {
        id: ["required", "uuid"],
    }
}
