//! A method that runs the engine's write code to show what it would do, and keeps nothing:
//! [`Trial`].
//!
//! Some methods need a write to show their numbers: a preview of a month closing, of the payroll or
//! of an import, the impact of a change on closed months, the costing check, and checks of the
//! books that rebuild what they check. A trial runs on the trial executor
//! ([`crate::platform::trial`]): on the database writer, inside a probe that is always rolled back,
//! giving way to a waiting writer. So it changes nothing (`x-effect: NONE`, `x-kind: QUERY`), is
//! never journaled, and holds the writer only while nobody is waiting for it (`x-holdsWriter` with
//! its [`TrialClass`]). A method that only reads is a [`super::Query`] (it uses a reader, never the
//! writer), and a method that keeps a change is a [`super::Command`].

use std::marker::PhantomData;
use std::sync::Arc;

use serde::Serialize;
use serde_json::Value;

use super::method::{ClassPick, EngineExt, Runs};
use super::{
    API_BASELINE, Access, AgentPolicy, Audience, AuditPolicy, Consent, Effect, ErrorCode, InputCtx,
    IntoMethod, OutputSchema, Paging, ReadClass, ReplayPolicy, RpcMethod, Stability, Validate,
    Workflow, object_params,
};
use crate::ctx::WriteCtx;
use crate::error::Result;

/// What happens to a trial that gave way (`x-holdsWriter`, [`crate::platform::trial`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrialClass {
    /// A user is waiting for the answer (a preview of one month or of a payroll, a command's dry
    /// run). The server repeats it behind the writers that waited, then runs it once more, giving
    /// way only after it has held the writer longer than a limit.
    Interactive,
    /// A computation over many months or documents (the impact of a change, a check of the books
    /// with a recalculation, an import preview). The server repeats it behind the writers that
    /// waited, then answers 1009 `GAVE_WAY`. It is repeated when the database is free and never
    /// holds the writer while another writer waits.
    Computation,
}

impl TrialClass {
    /// Every class, for the explanations of the codes in `rpc.discover`.
    pub const ALL: [TrialClass; 2] = [TrialClass::Interactive, TrialClass::Computation];

    /// The code (`x-holdsWriter`).
    pub const fn code(self) -> &'static str {
        match self {
            TrialClass::Interactive => "INTERACTIVE",
            TrialClass::Computation => "COMPUTATION",
        }
    }

    /// A short Ukrainian explanation of the code for `rpc.discover`.
    pub const fn explain(self) -> &'static str {
        match self {
            TrialClass::Interactive => {
                "Попередній розрахунок на записувачі бази: поступається записам, що чекають; сервер повторює його сам"
            }
            TrialClass::Computation => {
                "Довга перевірка чи розрахунок на записувачі бази: поступається записам, що чекають; якщо база довго зайнята — 1009 GAVE_WAY, повторіть пізніше"
            }
        }
    }
}

/// A trial (module docs). The descriptive constants are those of [`super::Query`].
pub trait Trial: Send + Sync + 'static {
    /// The JSON-RPC method, `<prefix>[.<entity>].<verb>` in camelCase.
    const NAME: &'static str;
    /// One Ukrainian sentence of what the method does (OpenRPC `summary`, ≤ 120 characters, no
    /// full stop).
    const DESCRIPTION: &'static str;
    /// Markdown details (OpenRPC `description`); empty — none.
    const DETAILS: &'static str = "";
    /// The access the method needs, required.
    const ACCESS: Access;
    /// Whether an agent token may call the method (`x-agent`).
    const AGENT: AgentPolicy = AgentPolicy::ByEffect;
    /// What happens when it gives way (`x-holdsWriter`), required: a person waits for it or it is
    /// a computation.
    const CLASS: TrialClass;
    /// Labels of the input fields for validation messages.
    const LABELS: &'static [(&'static str, &'static str)] = &[];
    /// Hints of the params when the label is not enough.
    const HINTS: &'static [(&'static str, &'static str)] = &[];
    /// The errors the method returns besides the global ones.
    const ERRORS: &'static [ErrorCode] = &[];
    /// Who the method is for (`x-audience`).
    const AUDIENCE: Audience = Audience::Public;
    /// How settled the method is (`x-stability`).
    const STABILITY: Stability = Stability::Stable;
    /// The version since which the method has this name (`x-since`).
    const SINCE: &'static str = API_BASELINE;
    /// The place of the method in a business flow (`x-workflow`).
    const WORKFLOW: Workflow = Workflow::NONE;
    /// How the method pages its result (`x-paging`).
    const PAGING: Option<Paging> = None;
    /// The title template of a long call.
    const TITLE: Option<&'static str> = None;
    /// The calculation rules whose numbers the method computes (`x-calcRules`).
    const RULES: &'static [&'static str] = &[];
    /// The params that are secrets, by path.
    const SECRET_PARAMS: &'static [&'static str] = &[];
    type Input: Validate;
    type Output: Serialize;

    /// Runs on the trial executor: whatever it writes is rolled back, and it stops with 1009
    /// `GAVE_WAY` when a writer is waiting for the database.
    fn execute(&self, input: Self::Input, ctx: &mut WriteCtx<'_>) -> Result<Self::Output>;

    /// The tables of the result for `rpc.discover`.
    fn output() -> Option<OutputSchema> {
        None
    }

    /// The JSON Schema of the result.
    fn result_schema() -> Option<Value> {
        None
    }
}

/// The bridge from a [`Trial`] to the kit's description contract.
pub struct Trials<U>(PhantomData<U>);

impl<U: Trial> rpc_kit::Described for Trials<U> {
    type Ext = EngineExt;
    type Error = ErrorCode;
    const NAME: &'static str = U::NAME;
    const DESCRIPTION: &'static str = U::DESCRIPTION;
    const DETAILS: &'static str = U::DETAILS;
    const LABELS: &'static [(&'static str, &'static str)] = U::LABELS;
    const HINTS: &'static [(&'static str, &'static str)] = U::HINTS;
    const AUDIENCE: Audience = U::AUDIENCE;
    const STABILITY: Stability = U::STABILITY;
    const SINCE: &'static str = U::SINCE;
    const WORKFLOW: Workflow = U::WORKFLOW;
    const PAGING: Option<Paging> = U::PAGING;
    const TITLE: Option<&'static str> = U::TITLE;
    const ERRORS: &'static [ErrorCode] = U::ERRORS;

    fn input() -> Value {
        U::Input::schema()
    }

    fn objects() -> &'static [rpc_kit::ObjectParam] {
        U::Input::objects()
    }

    fn result() -> Option<Value> {
        U::result_schema()
    }

    fn ext() -> EngineExt {
        EngineExt {
            module: String::new(),
            access: U::ACCESS,
            agent: U::AGENT,
            // It changes nothing: no journal operation, no feed, no `requestId` replay, and it asks
            // for no consent.
            read_only: true,
            trial: Some(U::CLASS),
            read_class: ReadClass::SlowOnLargeData,
            audit: AuditPolicy::Skip,
            audit_kind: None,
            replay: ReplayPolicy::Store,
            effect: Some(Effect::None),
            consent: Consent::None,
            api_only: None,
            calc_rules: super::method::owned(U::RULES),
            output: super::method::output(U::output()),
            secret_params: super::method::owned(U::SECRET_PARAMS),
            // The dispatcher checks every param that names an object: a trial filters none by the
            // caller's access itself.
            filtered_refs: Vec::new(),
            export: None,
            runs: Runs::Handler,
            // Its call plan: no operation, no feed, and the database write lock first
            // (`EngineExt::trial`).
            reads: true,
            read_token_dry_run: false,
            job: false,
            dry_run: None,
            class_of: None::<ClassPick>,
            // The strict params: the errors of the input with the unknown keys.
            input_errors: Some(super::method::InputErrors::of::<U::Input>(U::LABELS)),
            respond: None,
            speed: None,
            speed_rule: None,
            receipt: None,
            hold: super::Hold::Click,
        }
    }
}

impl<U: Trial> IntoMethod<Trials<U>> for U {
    fn into_method(self) -> RpcMethod {
        let uc = Arc::new(self);
        RpcMethod::new(
            rpc_kit::info::<Trials<U>>(),
            Arc::new(move |ctx: &mut WriteCtx<'_>, params: Value| {
                let input = store::perf::span("usecase:input").run(|| {
                    U::Input::validate(object_params(params)?, &InputCtx::new(ctx.app(), U::LABELS))
                })?;
                // When a write's code calls it (seeding a demo database takes the rows of
                // `payroll.preview`), the trial is part of that write: a probe that does not give
                // way. An interrupt would roll back the whole write, so the write would lose its
                // work each time somebody queued for the database. Inside a trial run it is part of
                // that run, which gives way itself (`trial::run` on the same connection).
                let output = if crate::platform::api::call::in_code_call() {
                    ctx.probe(|c| uc.execute(input, c))?
                } else {
                    // Runs on the trial executor: on the writer, in a probe that is always rolled
                    // back, giving way to a waiting writer.
                    let conn = ctx.conn();
                    crate::platform::trial::run(
                        conn,
                        crate::platform::writers::Rank::of(U::CLASS),
                        || ctx.probe(|c| uc.execute(input, c)),
                    )?
                };
                Ok(serde_json::to_value(output)?)
            }),
        )
    }
}
