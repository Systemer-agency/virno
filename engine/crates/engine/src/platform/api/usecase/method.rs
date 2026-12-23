//! The engine as a service of `rpc-kit`: what it adds to a method's description ([`EngineExt`]),
//! its handler, its access key ([`crate::platform::api::access::key`]) and the bridges from its use
//! case traits to the kit's description contract ([`Queries`], [`Commands`], [`super::Trials`]).
//! One builder, [`rpc_kit::info`], makes the description of every method.

use std::marker::PhantomData;
use std::sync::Arc;

use serde_json::Value;

use super::{
    Access, AgentPolicy, Audience, AuditPolicy, Command, CommandReceipt, Consent, DryRun, Effect,
    ErrorCode, Paging, Query, ReadClass, ReplayPolicy, SpeedClass, Stability, TrialClass, Validate,
    Workflow,
};
use crate::app::App;
use crate::ctx::{Actor, WriteCtx};
use crate::error::Result;

/// The engine as a service of the kit: its methods are [`RpcMethod`]s.
#[derive(Debug, Clone, Copy)]
pub struct Engine;

/// The handler of a method of the engine: runs inside the transaction of the call.
pub type RpcHandler = Arc<dyn Fn(&mut WriteCtx<'_>, Value) -> Result<Value> + Send + Sync>;

/// A registered method of the engine: its description and its handler, which only the proof of
/// access opens ([`Granted`]).
pub type RpcMethod = rpc_kit::Method<Engine>;

/// The description of a method of the engine.
pub type MethodInfo = rpc_kit::MethodInfo<EngineExt>;

/// The proof that the access of a call of a method of the engine was checked.
pub type Granted<'m> = rpc_kit::Granted<'m, Engine>;

impl rpc_kit::Host for Engine {
    type Ext = EngineExt;
    type Handler = RpcHandler;
    type Actor<'m> = &'m Actor;
    type Key<'m> = crate::platform::api::access::key::Key<'m>;
    type Ctx<'c> = WriteCtx<'c>;
    type Out = Result<Value>;

    fn invoke(handler: &RpcHandler, ctx: &mut WriteCtx<'_>, params: Value) -> Result<Value> {
        handler(ctx, params)
    }
}

/// What the engine adds to a method's description: the module that registered it, the access it
/// needs, its agent policy, what it changes and how the dispatcher records it (the journal, a
/// repeat of a `requestId`), the calculation rules behind its numbers and the tables of its result.
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent properties of a method of the API declared by its use case (reads, read-only, dry run, a job)"
)]
pub struct EngineExt {
    /// The module that registered the method (`x-module`); set by the registration.
    pub module: String,
    /// The access of the method (`x-access`, [`Query::ACCESS`], [`Command::ACCESS`]).
    pub access: Access,
    /// Whether an agent token may call the method (`x-agent`).
    pub agent: AgentPolicy,
    /// A [`Query`] or a [`super::Trial`]: it changes nothing and is never journaled.
    pub read_only: bool,
    /// A [`super::Trial`] and its class (`x-holdsWriter`). It runs on the trial executor
    /// (`crate::platform::trial`), on the writer, so its transaction takes the write lock and a
    /// read-only connection cannot serve the call.
    pub trial: Option<TrialClass>,
    /// The speed of a [`Query`] ([`SpeedClass`]): how many read connections of a database its calls
    /// may take. A writing method is [`super::ReadClass::Fast`]. Not published.
    pub read_class: super::ReadClass,
    /// [`Command::AUDIT`]; a query or a trial is [`AuditPolicy::Skip`].
    pub audit: AuditPolicy,
    /// [`Command::AUDIT_KIND`]: the operation's group if it differs from the one its name gives.
    pub audit_kind: Option<crate::audit::AuditKind>,
    /// What a repeat of the `requestId` gets: [`ReplayPolicy::Refuse`] for a receipt with a secret
    /// ([`CommandReceipt::SECRET`]), otherwise [`ReplayPolicy::Store`].
    pub replay: ReplayPolicy,
    /// [`Command::EFFECT`]; a query or a trial is [`Effect::None`].
    pub effect: Option<Effect>,
    /// What the user is asked before the call (`x-confirmText`, `x-irreversible`,
    /// [`Command::CONSENT`]); published only for a method that writes.
    pub consent: Consent,
    /// [`Command::API_ONLY`] (`x-apiOnly`): why the method has no screen; a query or a trial
    /// has none.
    pub api_only: Option<String>,
    /// The calculation rules of the method (`x-calcRules`).
    pub calc_rules: Vec<String>,
    /// The tables of the result (`output` of the use case) as JSON (`result.x-tables`); `null` when not described.
    pub output: Value,
    /// The secret params of the use case: the params that are secrets, by path. Not published.
    pub secret_params: Vec<String>,
    /// [`Query::FILTERED_REFS`]: the params naming stored objects the method filters by the
    /// access of the caller itself, which the dispatcher does not refuse. Not published.
    pub filtered_refs: Vec<String>,
    /// Set if the query returns a file ([`super::Receipt::File`]). An export of personal data is a
    /// journal operation written after the read ([`crate::audit::export`]), so the call needs the
    /// write connection of the database. Not published.
    pub export: Option<crate::audit::export::Export>,
    /// How the dispatcher runs a call of the method: through its handler or, for the only method
    /// the core registers this way (`system.reset`), by recreating the database instead
    /// ([`crate::platform::api::rpc::Planned`]). Not published. Private to the engine: a module, a
    /// platform crate or the server can neither set nor read it (`Method::with_info` in their code
    /// does not see the field), and the build rejects a reset that is not the single core method
    /// with the effect `ADMIN` (`platform::api::access::reset_findings`).
    pub(crate) runs: Runs,
    /// Whether the handler keeps nothing because it runs its use case inside a probe (the bridges
    /// `Queries` and `Trials`, `method_at_run_time` with `read_only`). Only the constructors of the
    /// engine set it. The plan of a call reads this field (a snapshot, no journal operation, no
    /// feed), not [`EngineExt::read_only`], which a module's `with_info` could change on a writing
    /// handler. The build checks that the two agree (D05).
    pub(crate) reads: bool,
    /// Set if a dry run of the method is open to a read-only agent token ([`DryRun::ReadToken`],
    /// `x-dryRun: READ`). Only the command bridge sets it, and it is private to the engine like
    /// [`EngineExt::runs`]: a module can neither set it with `with_info` nor copy it from a core
    /// method (`engine-seal`: `read_token_dry_run_from_a_module`);
    /// [`EngineExt::read_token_dry_run`] reads it. The build rejects it outside the closed list
    /// (`platform::api::access::dry_run_findings`).
    pub(crate) read_token_dry_run: bool,
    /// [`Command::HOLD`] (a read gets [`super::Hold::Click`]; the steps of a task get the class of
    /// the task, `crate::platform::steps`). Private to the engine like [`EngineExt::runs`]: a
    /// module can neither raise the class of its method with `with_info` nor name a long one;
    /// [`EngineExt::hold`] reads it.
    pub(crate) hold: super::Hold,
    /// The method starts a [`super::Job`] (`x-kind: JOB`): set by its bridge
    /// (`crate::platform::steps::StartOf`) only.
    pub(crate) job: bool,
    /// [`Command::DRY_RUN`]: who may run the method with `dryRun: true`. `None` for a trial or a raw method, whose dry run is open by its effect (`DATA`, `LEDGER`). Private to the engine like [`EngineExt::runs`].
    pub(crate) dry_run: Option<DryRun>,
    /// The class of one call by its validated input, for a [`Query`] ([`super::DependsOnParams`],
    /// [`SpeedClass::pool`]); `None` means every call gets [`EngineExt::read_class`]. Not
    /// published.
    pub(crate) class_of: Option<ClassPick>,
    /// Returns the input field errors for some params without running the method. The key of a call
    /// adds them to the unknown params (`access::check_params`), so that a call gets all its field
    /// errors together. Set by the use case bridges ([`InputErrors::of`]); `None` for a raw method,
    /// whose unknown params are reported on their own. Not published.
    pub(crate) input_errors: Option<InputErrors>,
    /// [`Command::respond`]: the full answer from the receipt, after the commit and for a
    /// repeat of a `requestId` ([`super::PendingAnswer`]). Set by the registration of a command;
    /// private to the engine.
    pub(crate) respond: Option<Respond>,
    /// The speed of a [`Query`] (`x-speed`); `None` for other kinds of methods.
    pub(crate) speed: Option<super::Speed>,
    /// The rule of a [`super::DependsOnParams`] query ([`super::SpeedOf::RULE`], `x-speedRule`).
    pub(crate) speed_rule: Option<&'static str>,
    /// What the call gives besides its response (`x-receipt`): the receipt type of a [`Command`]
    /// ([`CommandReceipt::KIND`]), or `FILE` for a query that returns a file
    /// ([`super::Receipt::File`]).
    pub(crate) receipt: Option<&'static str>,
}

/// The function of [`Respond`]: the full answer from the read context after the commit and the
/// receipt.
pub type RespondFn = dyn Fn(&crate::ctx::ReadCtx<'_>, &Value) -> Result<Value> + Send + Sync;

/// The full answer of a command from its receipt ([`EngineExt::respond`]).
#[derive(Clone)]
pub struct Respond(pub(crate) Arc<RespondFn>);

impl std::fmt::Debug for Respond {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Respond")
    }
}

impl PartialEq for Respond {
    fn eq(&self, other: &Respond) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// The function inside [`InputErrors`]: the input's field errors for a call's params.
pub type InputErrorsFn = dyn Fn(&App, &Value) -> Vec<crate::error::FieldError> + Send + Sync;

/// The function that returns a method's input field errors ([`EngineExt::input_errors`]).
#[derive(Clone)]
pub struct InputErrors(pub(crate) Arc<InputErrorsFn>);

impl InputErrors {
    /// The errors of input `I` with the labels of its use case: only the input check, with no
    /// database and no effect, which is what the handler would answer before running.
    pub(crate) fn of<I: super::Validate + 'static>(
        labels: &'static [(&'static str, &'static str)],
    ) -> Self {
        InputErrors(Arc::new(move |app: &App, params: &Value| {
            let checked = super::object_params(params.clone())
                .and_then(|p| I::validate(p, &super::InputCtx::new(app, labels)));
            match checked {
                Err(crate::error::Error::Validation { messages }) => messages,
                // saturate: only field errors count here: the handler raises any other input error
                // itself when it runs
                Ok(_) | Err(_) => Vec::new(),
            }
        }))
    }
}

impl std::fmt::Debug for InputErrors {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("InputErrors")
    }
}

impl PartialEq for InputErrors {
    fn eq(&self, other: &InputErrors) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// Chooses a call's class from its params ([`EngineExt::class_of`]): one function per query type,
/// compared by address.
#[derive(Debug, Clone, Copy)]
pub struct ClassPick(pub(crate) fn(&App, &Value) -> ReadClass);

impl PartialEq for ClassPick {
    fn eq(&self, other: &ClassPick) -> bool {
        std::ptr::fn_addr_eq(self.0, other.0)
    }
}

/// How the dispatcher runs a call of a method ([`EngineExt::runs`]): what the plan of the call is
/// made of, not a branch by the method name. Private to the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Runs {
    /// The handler, in the transaction of the call.
    Handler,
    /// The database is recreated (and the demo data seeded) as one unit outside the transaction of
    /// a call; the handler never runs. Only the registration of the core sets it.
    ResetBase,
}

impl EngineExt {
    /// The class that a call with `params` gets in the pool of a database's read connections: by
    /// its validated input for a [`super::DependsOnParams`] query, otherwise the class of the
    /// method.
    pub fn class_of_call(&self, app: &App, params: &Value) -> ReadClass {
        match self.class_of {
            Some(pick) => (pick.0)(app, params),
            None => self.read_class,
        }
    }

    /// Whether a call of the method runs on a database reader (the type decides the route): a read
    /// whose handler writes nothing, not even inside a dry run. That is a [`Query`] (including one
    /// with `Receipt::File`, whose record is a separate short write after the read), never a
    /// [`super::Trial`]. It reads what the engine set, not the published [`EngineExt::read_only`],
    /// which a module's `with_info` could change.
    pub fn runs_on_reader(&self) -> bool {
        self.reads && self.trial.is_none()
    }

    /// Who may run the method with `dryRun: true`; `None` means its effect decides (a trial or a
    /// raw method).
    pub fn dry_run_access(&self) -> Option<DryRun> {
        self.dry_run
    }

    /// Whether a dry run of the method is open to an agent token of reading
    /// ([`DryRun::ReadToken`], `x-dryRun: READ`).
    pub fn read_token_dry_run(&self) -> bool {
        self.read_token_dry_run
    }

    /// How long a call of the method may hold the database writer ([`Command::HOLD`]; for a job,
    /// the class of its step).
    pub fn hold(&self) -> super::Hold {
        self.hold
    }

    /// Whether the method starts a [`super::Job`] (`x-kind: JOB`).
    pub fn is_job(&self) -> bool {
        self.job
    }

    /// The journal group of method `method` with this extension.
    pub fn kind(&self, app: &App, method: &str) -> crate::audit::AuditKind {
        self.audit_kind.unwrap_or_else(|| app.audit_kind_of(method))
    }
}

/// The calculation rules as the description keeps them.
fn rules(rules: &[&str]) -> Vec<String> {
    owned(rules)
}

/// A list of names in the form the description stores.
pub(super) fn owned(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| (*n).to_string()).collect()
}

/// A result's tables in the form the description stores.
pub(super) fn output(output: Option<super::OutputSchema>) -> Value {
    match output {
        Some(o) => o.to_json(),
        // Not described: `result.x-tables` is absent.
        None => Value::Null,
    }
}

impl rpc_kit::DeclaredError for ErrorCode {
    fn declared(self) -> rpc_kit::Declared {
        use rpc_kit::{Code, Declared};
        match self {
            ErrorCode::Validation => Declared::validation(),
            ErrorCode::PeriodLocked => Declared::application(Code::application::<1002>()),
            ErrorCode::InsufficientStock => Declared::application(Code::application::<1003>()),
            ErrorCode::NotFound => Declared::not_found(),
            ErrorCode::Conflict => Declared::conflict(),
            ErrorCode::Business => Declared::business(),
            ErrorCode::Refused(kind) => Declared::refused(kind),
            ErrorCode::Integrity => Declared::application(Code::application::<1008>()),
        }
    }
}

impl ErrorCode {
    /// The engine case that a declared error of the description stands for (the inverse of
    /// [`rpc_kit::DeclaredError::declared`]); `None` for a code the engine does not declare.
    pub fn of(declared: rpc_kit::Declared) -> Option<ErrorCode> {
        Some(match (declared.code().number(), declared.kind()) {
            (1001, _) => ErrorCode::Validation,
            (1002, _) => ErrorCode::PeriodLocked,
            (1003, _) => ErrorCode::InsufficientStock,
            (1004, _) => ErrorCode::NotFound,
            (1005, _) => ErrorCode::Conflict,
            (1006, None) => ErrorCode::Business,
            (1006, Some(kind)) => ErrorCode::Refused(kind),
            (1008, _) => ErrorCode::Integrity,
            _ => return None,
        })
    }
}

/// Bridges a [`Query`] to the kit's description contract.
pub struct Queries<U>(PhantomData<U>);

/// Bridges a [`Command`] to the kit's description contract.
pub struct Commands<U>(PhantomData<U>);

/// The class of a call of the query `U` with `params` ([`EngineExt::class_of`]): by its validated
/// input; params that do not validate are refused by the call itself, as an interactive one.
fn class_of_query<U: Query>(app: &App, params: &Value) -> ReadClass {
    let params = match super::object_params(params.clone()) {
        Ok(p) => p,
        Err(_) => return ReadClass::Fast,
    };
    match U::Input::validate(params, &super::InputCtx::new(app, U::LABELS)) {
        Ok(input) => <U::Speed as SpeedClass>::pool(&input),
        Err(_) => ReadClass::Fast,
    }
}

impl<U: Query> rpc_kit::Described for Queries<U> {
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
        let speed = <U::Speed as SpeedClass>::SPEED;
        EngineExt {
            module: String::new(),
            access: U::ACCESS,
            agent: U::AGENT,
            read_only: true,
            trial: None,
            read_class: match speed {
                super::Speed::SlowOnLargeData => ReadClass::SlowOnLargeData,
                super::Speed::Fast
                | super::Speed::FastOrComputes
                | super::Speed::DependsOnParams => ReadClass::Fast,
            },
            audit: AuditPolicy::Skip,
            audit_kind: None,
            replay: ReplayPolicy::Store,
            effect: Some(Effect::None),
            consent: Consent::None,
            api_only: None,
            calc_rules: rules(U::RULES),
            output: output(U::output()),
            secret_params: owned(U::SECRET_PARAMS),
            filtered_refs: owned(U::FILTERED_REFS),
            export: U::RECEIPT.export(),
            runs: Runs::Handler,
            reads: true,
            read_token_dry_run: false,
            job: false,
            dry_run: Some(DryRun::Never),
            class_of: (speed == super::Speed::DependsOnParams)
                .then_some(ClassPick(class_of_query::<U>)),
            input_errors: Some(InputErrors::of::<U::Input>(U::LABELS)),
            respond: None,
            speed: Some(speed),
            speed_rule: <U::Speed as SpeedClass>::RULE,
            receipt: U::RECEIPT.export().map(|_| "FILE"),
            hold: super::Hold::Click,
        }
    }
}

impl<U: Command> rpc_kit::Described for Commands<U> {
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
            read_only: false,
            trial: None,
            read_class: ReadClass::Fast,
            audit: U::AUDIT,
            audit_kind: U::AUDIT_KIND,
            // A receipt with a secret is never kept: its repeat is refused.
            replay: if <U::Output as CommandReceipt>::SECRET {
                ReplayPolicy::Refuse(U::SECRET_REPEAT)
            } else {
                ReplayPolicy::Store
            },
            effect: Some(U::EFFECT.effect()),
            consent: U::CONSENT,
            api_only: U::API_ONLY.map(str::to_string),
            calc_rules: rules(U::RULES),
            output: output(U::output()),
            secret_params: owned(U::SECRET_PARAMS),
            filtered_refs: Vec::new(),
            export: None,
            runs: Runs::Handler,
            reads: false,
            read_token_dry_run: U::DRY_RUN == DryRun::ReadToken,
            job: false,
            dry_run: Some(U::DRY_RUN),
            class_of: None,
            input_errors: Some(InputErrors::of::<U::Input>(U::LABELS)),
            respond: None,
            speed: None,
            speed_rule: None,
            receipt: Some(<U::Output as CommandReceipt>::KIND),
            hold: const {
                // Splitting work by a budget is for a step of a job, never a call; a heavy document
                // is a class of its type, which widens the call that posts it
                // (`steps::note_heavy`).
                assert!(
                    !matches!(U::HOLD, super::Hold::Step | super::Hold::Heavy),
                    "Hold::Step is the hold of a step of a Job, Hold::Heavy that of a call that posted a heavy document type: a command is Click, Long or Memo"
                );
                U::HOLD
            },
        }
    }
}

/// The description of a method registered with a raw handler (`CoreBuilder::rpc`, the tests of the
/// platform): its name, description and access, with free params, journaled under its name and with
/// nothing else declared. Every method in the registry has a description.
pub fn raw_info(name: &str, description: &str, access: Access) -> MethodInfo {
    MethodInfo {
        name: name.to_string(),
        description: description.to_string(),
        details: String::new(),
        labels: Vec::new(),
        hints: Vec::new(),
        audience: Audience::Public,
        stability: Stability::Stable,
        since: super::API_BASELINE.to_string(),
        workflow: Workflow::NONE,
        paging: None,
        title: None,
        errors: Vec::new(),
        input: Value::Null,
        objects: Vec::new(),
        result: None,
        ext: EngineExt {
            module: String::new(),
            access,
            agent: AgentPolicy::ByEffect,
            read_only: false,
            trial: None,
            read_class: super::ReadClass::Fast,
            audit: AuditPolicy::Auto,
            audit_kind: None,
            replay: ReplayPolicy::Store,
            effect: None,
            consent: Consent::None,
            api_only: None,
            calc_rules: Vec::new(),
            output: Value::Null,
            secret_params: Vec::new(),
            filtered_refs: Vec::new(),
            export: None,
            runs: Runs::Handler,
            reads: false,
            read_token_dry_run: false,
            job: false,
            dry_run: None,
            class_of: None,
            input_errors: None,
            respond: None,
            speed: None,
            speed_rule: None,
            receipt: None,
            hold: super::Hold::Click,
        },
    }
}
