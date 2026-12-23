//! A [`Computation`] on the task machinery (the trait is `crate::usecase::Computation`): its
//! [`Runner`] and the bridge of its start method (`x-kind: JOB`, `x-effect: NONE`,
//! `x-holdsWriter: COMPUTATION`).
//!
//! **The start** reads the plan and writes the task row, like the start of a
//! [`crate::usecase::Job`], but reserves no area: a computation changes nothing that anyone else
//! could run into.
//!
//! **A part** is the work of a step. It runs on the trial executor (`crate::platform::trial::run`,
//! rank `Computation`) in a probe that is always rolled back, so it gives way to a write and to a
//! preview a user is waiting for. An interrupted part rolls the whole step back (1009 `GAVE_WAY`,
//! which the driver of the steps treats as a busy database: it runs the same part again after a
//! pause). Only the cursor is kept.
//!
//! **Not a change of the database.** The task row written by the start and by every part is the
//! state of the queue: the call does not count these rows as changed
//! ([`crate::platform::ctx::uncounted`]), so neither the start nor a part is a journal operation or
//! a change in the feed. The plan of a computation step is that of a trial of its rank, never of a
//! write (`App::computes`, `rpc::plan`).

use std::marker::PhantomData;
use std::sync::Arc;

use serde_json::Value;

use super::{Row, Runner, Stepped, cancel_outdated, now, title_of};
use crate::app::App;
use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::Result;
use crate::platform::storage::tables::JobState;
use crate::platform::writers::Rank;
use crate::usecase::{
    Access, AuditPolicy, Computation, DryRun, EngineExt, ErrorCode, Hold, InputCtx, IntoMethod,
    Next, ReadClass, ReplayPolicy, RpcMethod, Runs, TrialClass, Validate,
};

/// The [`Runner`] of a [`Computation`].
pub(crate) struct RunnerOf<C: Computation>(pub(crate) Arc<C>);

impl<C: Computation> RunnerOf<C> {
    fn input(&self, app: &App, raw: &Value) -> Result<C::Input> {
        C::Input::validate(raw.clone(), &InputCtx::new(app, C::LABELS))
    }
}

impl<C: Computation> Runner for RunnerOf<C> {
    fn name(&self) -> &'static str {
        C::NAME
    }

    fn access(&self) -> Access {
        C::ACCESS
    }

    /// A part holds the writer only while nobody of a higher rank is waiting (it gives way), so no
    /// write class measures it.
    fn hold(&self) -> Hold {
        Hold::Click
    }

    fn computes(&self) -> bool {
        true
    }

    fn title(&self, input: &Value) -> String {
        title_of(C::TITLE, C::DESCRIPTION, input)
    }

    fn start(&self, raw: Value, ctx: &mut WriteCtx<'_>) -> Result<Row> {
        let app = ctx.app();
        let input = self.input(app, &raw)?;
        cancel_outdated(ctx)?;
        let plan = self.0.plan(&input, &ctx.read())?;
        let at = now();
        Ok(Row {
            id: kernel::Id::new(),
            method: C::NAME.to_string(),
            input: raw,
            cursor: serde_json::to_value(&plan.start)?,
            done: 0,
            total: Some(plan.total),
            state: JobState::Running,
            reason: None,
            scope: crate::usecase::Scope::default(),
            started_by: ctx.actor().user_id,
            build_id: app.revision().to_string(),
            release: App::release().to_string(),
            created_at: at.clone(),
            updated_at: at,
        })
    }

    fn step(&self, row: &Row, ctx: &mut WriteCtx<'_>) -> Result<Stepped> {
        let input = self.input(ctx.app(), &row.input)?;
        let at: C::Cursor = serde_json::from_value(row.cursor.clone())?;
        // This is the trial executor: it runs on the writer, in a probe that is rolled back
        // whatever happens, and gives way to a write and to a preview a user is waiting for.
        let conn = ctx.conn();
        let next = crate::platform::trial::run(conn, Rank::of(TrialClass::Computation), || {
            ctx.probe(|c| self.0.part(&input, at, c))
        })?;
        Ok(match next {
            Next::More(c) => Stepped::More {
                done: self.0.progress(&c),
                cursor: serde_json::to_value(c)?,
                title: None,
            },
            Next::Done(o) => Stepped::Done {
                result: serde_json::to_value(o)?,
                title: None,
            },
        })
    }

    fn respond(&self, receipt: &Value, _ctx: &ReadCtx<'_>) -> Result<Value> {
        // The result as it was kept, read as its type: a row of another shape is an error.
        let done: C::Output = serde_json::from_value(receipt.clone())?;
        Ok(serde_json::to_value(done)?)
    }
}

/// The method that starts a [`Computation`]: the row of the task, its ticket. Registered by
/// [`crate::app::ModuleBuilder::computation`].
pub struct StartOf<C: Computation> {
    runner: RunnerOf<C>,
}

impl<C: Computation> StartOf<C> {
    pub(crate) fn new(computation: Arc<C>) -> Self {
        StartOf {
            runner: RunnerOf(computation),
        }
    }
}

/// The bridge of a [`Computation`] to the contract of a description of the kit.
pub struct Computations<C>(PhantomData<C>);

impl<C: Computation> rpc_kit::Described for Computations<C> {
    type Ext = EngineExt;
    type Error = ErrorCode;
    const NAME: &'static str = C::NAME;
    const DESCRIPTION: &'static str = C::DESCRIPTION;
    const DETAILS: &'static str = C::DETAILS;
    const LABELS: &'static [(&'static str, &'static str)] = C::LABELS;
    const HINTS: &'static [(&'static str, &'static str)] = C::HINTS;
    const AUDIENCE: crate::usecase::Audience = C::AUDIENCE;
    const STABILITY: crate::usecase::Stability = C::STABILITY;
    const SINCE: &'static str = C::SINCE;
    const WORKFLOW: crate::usecase::Workflow = C::WORKFLOW;
    const PAGING: Option<crate::usecase::Paging> = None;
    const TITLE: Option<&'static str> = C::TITLE;
    const ERRORS: &'static [ErrorCode] = C::ERRORS;

    fn input() -> Value {
        C::Input::schema()
    }

    fn objects() -> &'static [rpc_kit::ObjectParam] {
        C::Input::objects()
    }

    fn result() -> Option<Value> {
        C::result_schema()
    }

    fn ext() -> EngineExt {
        EngineExt {
            module: String::new(),
            access: C::ACCESS,
            agent: C::AGENT,
            // Its handler writes the task row (D05): the state of the queue, not a change of the
            // database, so `x-effect: NONE`, no journal operation and no feed.
            read_only: false,
            // Its start, like its parts, waits for the writer as a computation, so a preview a user
            // is waiting for never waits for it (`x-holdsWriter: COMPUTATION`).
            trial: Some(TrialClass::Computation),
            read_class: ReadClass::SlowOnLargeData,
            audit: AuditPolicy::Skip,
            audit_kind: None,
            replay: ReplayPolicy::Store,
            effect: Some(crate::usecase::Effect::None),
            consent: crate::usecase::Consent::None,
            api_only: None,
            calc_rules: C::RULES.iter().map(|r| (*r).to_string()).collect(),
            output: Value::Null,
            secret_params: Vec::new(),
            filtered_refs: Vec::new(),
            export: None,
            runs: Runs::Handler,
            // The handler writes the row of the task.
            reads: false,
            read_token_dry_run: false,
            job: true,
            // A dry run of a computation is the computation itself.
            dry_run: Some(DryRun::Never),
            class_of: None,
            input_errors: Some(crate::usecase::InputErrors::of::<C::Input>(C::LABELS)),
            respond: None,
            speed: None,
            speed_rule: None,
            // The task (`job.get`): its fields are the receipt of the start.
            receipt: Some("RECORD"),
            // The start is a short transaction; the parts give way (`x-holdsWriter`).
            hold: Hold::Click,
        }
    }
}

impl<C: Computation> IntoMethod<Computations<C>> for StartOf<C> {
    fn into_method(self) -> RpcMethod {
        let start = Arc::new(self);
        RpcMethod::new(
            rpc_kit::info::<Computations<C>>(),
            Arc::new(move |ctx: &mut WriteCtx<'_>, params: Value| {
                // The start validates the input itself ([`Runner::start`]) and keeps it as it came.
                let params = crate::usecase::object_params(params)?;
                super::start(&start.runner, params, ctx)
            }),
        )
    }
}
