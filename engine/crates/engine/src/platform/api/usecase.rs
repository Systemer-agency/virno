//! Use cases: the API layer of the application.
//!
//! Every JSON-RPC method is one use case: a type with a name, a description, an input validated
//! with LIVR and a serializable output. Its `execute` runs inside the dispatcher's transaction
//! and only orchestrates domain code (documents, registers, reports of the engine and the
//! modules).
//!
//! ```
//! use engine::prelude::*;
//! use engine::usecase::{Access, Query};
//!
//! engine::input! {
//!     pub struct DocNumberInput {
//!         id: ["required", "uuid"],
//!     }
//! }
//!
//! /// `test.docNumber {id}` — the number of a document.
//! pub struct DocNumber;
//!
//! impl Query for DocNumber {
//!     const NAME: &'static str = "test.docNumber";
//!     const DESCRIPTION: &'static str = "Номер документа";
//!     const ACCESS: Access = Access::Public;
//!     // a read of a form: the bounded reads and the platform ones (`SlowOnLargeData` — a report)
//!     type Speed = engine::usecase::Fast;
//!     type Input = DocNumberInput;
//!     type Output = String;
//!
//!     fn execute(&self, input: DocNumberInput, ctx: &dyn InteractiveReads) -> Result<String> {
//!         Ok(ctx.document(&input.id)?.number)
//!     }
//! }
//!
//! let mut t = engine::testing::TestApp::builder()
//!     .configure(|m| {
//!         m.usecase(DocNumber);
//!     })
//!     .build();
//! let err = t.err("test.docNumber", json!({"id": "x"}));
//! assert_eq!(err.code, 1001);
//! assert_eq!(err.data["messages"][0]["field"], "id");
//! assert_eq!(err.message, "Поле «Ідентифікатор»: некоректний ідентифікатор");
//! ```

pub mod codes;
mod command;
mod computation;
mod consent;
pub mod describe;
mod doc_read;
mod doc_receipt;
mod document;
mod job;
mod kind;
mod messages;
pub mod meta_schema;
mod method;
mod one_of;
mod query;
pub mod rules;
mod secret;
mod shape;
mod trial;

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::app::App;
use crate::ctx::WriteCtx;
use crate::error::{Error, FieldError, Result};

pub use super::access::{
    Access, AgentPolicy, CoreResolver, Lookup, ObjectRef, OwnerAction, Rule, Subject, Target,
    UserLookup,
};
/// Markers of shared components for the typed results (`#[schemars(with = "refs::CatalogItem")]`).
pub use super::openrpc::refs;
/// What a query returns as a file ([`Receipt::File`]).
pub use crate::audit::export::{Export, ExportFormat};
/// A method's type gives its effect: these write.
pub use command::{
    Admin, AdminCtx, Code, Command, CommandReceipt, DocNumber, DryRun, Messages, Notices,
    RECEIPT_KINDS, WriteEffect, receipt_seal,
};
/// A computation that grows with the volume of the books, run as a task in parts.
pub use computation::Computation;
pub use consent::{Consent, Irreversibility};
pub use describe::{API_BASELINE, API_NEXT, Audience, Paging, Stability, Workflow};
/// The receipt of a command that saves or changes a document.
pub use doc_receipt::{CatalogReceipt, DocReceipt};
pub(crate) use document::AnswerAfterCommit;
pub use document::{CatalogInput, DocInput, PendingAnswer, document_answer, posting_answer};
/// A long write: the classes of a hold and the steps of a [`Job`].
pub use job::{Budget, Hold, Job, LongHold, Next, Plan, Scope, StopReason};
pub use kind::MethodKind;
pub use messages::{FieldLabel, common_label};
/// How the dispatcher runs a method: private to the engine.
pub(crate) use method::Runs;
pub use method::{
    Commands, Engine, EngineExt, Granted, InputErrors, InputErrorsFn, MethodInfo, Queries,
    RpcHandler, RpcMethod, raw_info,
};
/// The params whose values are the codes of a list (`{"one_of": Enum}`).
pub use one_of::{CodeRule, OneOf, code_of, codes_or_null, one_of};
/// A method's type gives its effect: these read, each with a class.
pub use query::{
    DependsOnParams, Fast, FastOrComputes, FastOrComputesAnswer, Phase, Query, Receipt,
    SlowOnLargeData, Speed, SpeedClass, SpeedOf,
};
/// The typed output of the custom rules in [`input!`](crate::input) schemas (`rpc-kit`).
pub use rpc_kit::Valid;
#[doc(hidden)]
pub use rpc_kit::{
    AnyObjectHasNoSchemaUseObjectWithItsType, no_bare_object as rpc_kit_no_bare_object,
    object_rule as rpc_kit_object_rule,
};
pub use rpc_kit::{LIVR_STANDARD_RULES, LIVR_VERSION};
/// The object params of an input described by their types: [`input!`](crate::input)
/// writes them from its `objects { … }`.
pub use rpc_kit::{
    ObjectParam, Objects, ParsedObject, SchemaByMetadata, inline_schema_of, param_schema_of,
};
/// A trial run of writing code that keeps nothing.
pub use trial::{Trial, TrialClass, Trials};

/// Reads the value of an object param as its type `T` at `path`. The type that describes the param
/// ([`ObjectParam::of`]) and validated the input also reads it in the handler, so there is one
/// source. Its errors are field errors (1001).
pub fn read_object<T: ParsedObject>(value: &Value, path: &str) -> Result<T> {
    rpc_kit::read_object::<T>(value, path).map_err(|messages| Error::Validation { messages })
}
/// A secret in a method's response: serializing it marks the response.
pub use secret::{Secret, Witness, X_SECRET, schema_has_secret};
/// `serde` for [`receipt!`](crate::receipt), so that a module does not have to depend on it
/// separately.
#[doc(hidden)]
pub use serde as receipt_serde;
/// The bounded shapes of an answer.
pub use shape::{Page, Shown, TOTAL_BOUND, TOTAL_PROBE, Total};

/// The input of a use case, validated from the raw JSON-RPC params.
///
/// Types made by [`input!`](crate::input) (`livr::schema!` with the custom rules of [`rules`])
/// implement it. Implement it by hand if the input's rules depend on the data (a document is
/// validated by the rules of its type, see [`DocInput`]).
pub trait Validate: Sized {
    /// Validates and cleans the params (`{}` if the request had none). All field errors are
    /// reported together as one validation error (1001), see [`InputCtx::livr_error`].
    fn validate(data: Value, ctx: &InputCtx<'_>) -> Result<Self>;

    /// The LIVR schema of the input as JSON, published by `rpc.discover`; `null` when the input
    /// has no fixed schema.
    fn schema() -> Value {
        Value::Null
    }

    /// The input's object fields and the types that describe them. An input implemented by hand
    /// describes its objects with the generator's shared schemas.
    fn objects() -> &'static [ObjectParam] {
        &[]
    }
}

/// Every typed input is made by [`input!`](crate::input): the macro declares its object fields
/// ([`Objects`]), so a type made by `livr::schema!` alone cannot be the input of a use case.
impl<T: livr::Schema + Objects> Validate for T {
    /// Applies the LIVR rules and the types of the object fields ([`ObjectParam::errors_in`]) and
    /// reports all errors together.
    fn validate(data: Value, ctx: &InputCtx<'_>) -> Result<Self> {
        Ok(rpc_kit::check_with_objects::<T>(data, &ctx.kit)?)
    }

    /// The schema as published: the rules for lists of codes appear as `one_of` with the codes
    /// ([`rpc_kit::input_schema_of`]).
    fn schema() -> Value {
        rpc_kit::input_schema_of::<T>()
    }

    fn objects() -> &'static [ObjectParam] {
        T::OBJECTS
    }
}

/// The input of a use case without params: anything the request sends is ignored.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NoInput;

impl Validate for NoInput {
    fn validate(_data: Value, _ctx: &InputCtx<'_>) -> Result<Self> {
        Ok(NoInput)
    }

    fn schema() -> Value {
        json!({})
    }
}

/// What validation has access to: the application (metadata for rules that depend on the data) and
/// the field labels for messages, with the API's input language ([`rules::INPUTS`]).
pub struct InputCtx<'a> {
    app: &'a App,
    kit: rpc_kit::InputCtx<'a>,
}

impl<'a> InputCtx<'a> {
    /// A context with the labels of the use case's fields (see [`Query::LABELS`]).
    pub fn new(app: &'a App, labels: &'a [(&'static str, &'static str)]) -> Self {
        InputCtx {
            app,
            // Checking an object param may need what the build declares (the module parts of the
            // wizard's draft): its type reads the app through `host`.
            kit: rpc_kit::InputCtx::new(&rules::INPUTS, labels).with_host(app),
        }
    }

    pub fn app(&self) -> &'a App {
        self.app
    }

    /// The check of an input of `rpc-kit` with the app as its host: what an object param is
    /// checked by ([`ObjectParam::errors_in`]).
    pub fn kit(&self) -> &rpc_kit::InputCtx<'a> {
        &self.kit
    }

    /// The label of a parameter for messages: the use case's own label for the path (without list
    /// indexes, e.g. `codes.kind`) or for the field name, otherwise the one in the common
    /// dictionary ([`common_label`]). `None` if unknown (the message then names the parameter).
    pub fn label(&self, path: &str) -> Option<String> {
        self.kit.label(path)
    }

    /// LIVR errors of `data` validated with `schema` as a validation error (1001): one Ukrainian
    /// message per invalid field, in the order of the schema, with paths like `goods[2].qty`.
    pub fn livr_error(&self, errors: &livr::Errors, schema: &Value, data: &Value) -> Error {
        self.kit.livr_error(errors, schema, data).into()
    }

    /// LIVR errors as field messages labelled by [`InputCtx::label`].
    pub fn field_errors(
        &self,
        errors: &livr::Errors,
        schema: &Value,
        data: &Value,
    ) -> Vec<FieldError> {
        self.kit.field_errors(errors, schema, data)
    }
}

/// Converts the kit's input errors into engine errors: a non-object is −32602
/// ([`rpc_kit::InputError::NOT_OBJECT`]), field errors are 1001.
impl From<rpc_kit::InputError> for Error {
    fn from(e: rpc_kit::InputError) -> Self {
        match e {
            rpc_kit::InputError::NotObject => {
                Error::InvalidParams(rpc_kit::InputError::NOT_OBJECT.into())
            }
            rpc_kit::InputError::Fields(messages) => Error::Validation { messages },
        }
    }
}

/// Whether the dispatcher records a call as an operation in the change journal.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AuditPolicy {
    /// Every committed call that changed the database is a journal operation.
    #[default]
    Auto,
    /// For a method that writes drafts or interface settings, or only previews: no journal
    /// operation (its own `audit_entry` records still work). The inventory test
    /// `audit_policy_inventory` lists every such method with a reason.
    Skip,
}

/// What the dispatcher keeps of a writing call with a `requestId` for its repeat.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ReplayPolicy {
    /// The response is stored with the call (table `sys_core_api_requests`, 7 days): a repeat with
    /// the same `requestId` and params returns it instead of running the call again.
    #[default]
    Store,
    /// The response holds a secret that the database keeps only as a hash (an agent token), so it
    /// is not stored. The call is recorded without its response, and a repeat with the same
    /// `requestId` is rejected with 1005 and this message instead of running a second time.
    Refuse(&'static str),
}

/// How heavy a read is for the read connections of a database. The server gives the calls of
/// [`ReadClass::SlowOnLargeData`] at most `readers − 1` of the read connections of a database, so
/// one is always left for interactive reads: a document, a list and the light signals do not wait
/// behind four reports or heavy signals (1,69 s on x86 with all four taken, up to 16 s on the
/// stand). The class is a constant of the query's type ([`SpeedClass`]), not a line in a
/// configuration.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ReadClass {
    /// A read of a form or a list: O(result), answered immediately ([`Speed::Fast`]).
    #[default]
    Fast,
    /// A computation over a period or the whole database ([`Speed::SlowOnLargeData`]): a report,
    /// the heavy signals of «Потребує уваги», a check of the books (the trial reclosing writes
    /// inside its dry run, so it takes the write connection, not a read one).
    SlowOnLargeData,
}

/// A method whose name is known only at run time (one method per registered form). As for a typed
/// use case, the input `I` is validated with the `labels` before `run`. `read_only` methods run
/// inside a dry run, so nothing they write is kept. `access` is required and has no default. The
/// rest of the description (errors, effect, details …) is set with [`rpc_kit::Method::with_info`]
/// before the method is registered ([`crate::app::CoreBuilder::rpc_usecase`]).
pub fn method_at_run_time<I, F>(
    name: impl Into<String>,
    description: impl Into<String>,
    read_only: bool,
    access: Access,
    labels: &'static [(&'static str, &'static str)],
    run: F,
) -> RpcMethod
where
    I: Validate + 'static,
    F: Fn(I, &mut WriteCtx<'_>) -> Result<Value> + Send + Sync + 'static,
{
    let name = name.into();
    let mut info = raw_info(&name, &description.into(), access);
    info.labels = own_labels(labels);
    info.input = I::schema();
    info.objects = I::objects().to_vec();
    info.ext.input_errors = Some(InputErrors::of::<I>(labels));
    info.ext.read_only = read_only;
    // The handler below runs `run` inside a dry run exactly then.
    info.ext.reads = read_only;
    if read_only {
        info.ext.audit = AuditPolicy::Skip;
    }
    RpcMethod::new(
        info,
        Arc::new(move |ctx: &mut WriteCtx<'_>, params: Value| {
            let input = I::validate(object_params(params)?, &InputCtx::new(ctx.app(), labels))?;
            if read_only {
                ctx.probe(|c| run(input, c))
            } else {
                run(input, ctx)
            }
        }),
    )
}

/// A use case that can be registered: implemented for every [`Query`], [`Command`] and
/// [`Trial`].
pub trait IntoMethod<M> {
    /// [`Command::AUDIT_FILES`]; a query or a trial is never journaled.
    const AUDIT_FILES: Option<(&'static [&'static str], &'static str)> = None;
    fn into_method(self) -> RpcMethod;
}

/// The [`IntoMethod::AUDIT_FILES`] of a use case given by value.
fn audit_files_of<M, U: IntoMethod<M>>(_: &U) -> Option<(&'static [&'static str], &'static str)> {
    U::AUDIT_FILES
}

/// `null` params are an empty object; anything but an object is a protocol error (-32602).
pub(crate) fn object_params(params: Value) -> Result<Value> {
    Ok(rpc_kit::object_params(params)?)
}

impl<U: Query> IntoMethod<Queries<U>> for U {
    fn into_method(self) -> RpcMethod {
        let uc = Arc::new(self);
        RpcMethod::new(
            rpc_kit::info::<Queries<U>>(),
            Arc::new(move |ctx: &mut WriteCtx<'_>, params: Value| {
                let labels = InputCtx::new(ctx.app(), U::LABELS);
                let input = U::Input::validate(object_params(params.clone())?, &labels)?;
                ctx.probe(|c| {
                    let read = c.read();
                    let first = Phase::Bounded(&read);
                    let first = match <U::Speed as SpeedClass>::SPEED {
                        Speed::SlowOnLargeData => Phase::Scan(&read),
                        // The second phase of the server: at its computation.
                        Speed::FastOrComputes
                            if crate::platform::verdict::escalation::in_second() =>
                        {
                            Phase::Scan(&read)
                        }
                        Speed::DependsOnParams
                            if <U::Speed as SpeedClass>::pool(&input)
                                == ReadClass::SlowOnLargeData =>
                        {
                            Phase::Scan(&read)
                        }
                        Speed::Fast | Speed::FastOrComputes | Speed::DependsOnParams => first,
                    };
                    match query::run_query(&*uc, input, &first)? {
                        query::Step::Done(v) => Ok(v),
                        // The second phase runs the same call as a computation. In the server's
                        // first phase it is rejected, and the server runs the message again under a
                        // lease of a computation (`platform::verdict::escalation`); elsewhere (a
                        // process, a test, the server's second phase) it runs here.
                        query::Step::NeedsComputation => {
                            crate::platform::verdict::escalation::computing()?;
                            let input = U::Input::validate(object_params(params)?, &labels)?;
                            match query::run_query(&*uc, input, &Phase::Scan(&read))? {
                                query::Step::Done(v) => Ok(v),
                                query::Step::NeedsComputation => Err(Error::internal(
                                    "an escalating read asked to escalate in its second phase",
                                )),
                            }
                        }
                    }
                })
            }),
        )
    }
}

impl<U: Command> IntoMethod<Commands<U>> for U {
    const AUDIT_FILES: Option<(&'static [&'static str], &'static str)> = U::AUDIT_FILES;
    fn into_method(self) -> RpcMethod {
        let uc = Arc::new(self);
        let mut info = rpc_kit::info::<Commands<U>>();
        let responder = Arc::clone(&uc);
        info.ext.respond = Some(method::Respond(Arc::new(
            move |reads: &crate::ctx::ReadCtx<'_>, receipt: &Value| {
                let done: U::Output = serde_json::from_value(receipt.clone())?;
                responder.respond(&done, reads)
            },
        )));
        RpcMethod::new(
            info,
            Arc::new(move |ctx: &mut WriteCtx<'_>, params: Value| {
                let input = store::perf::span("usecase:input").run(|| {
                    U::Input::validate(object_params(params)?, &InputCtx::new(ctx.app(), U::LABELS))
                })?;
                if let Some(title) = uc.audit_title(&input) {
                    ctx.set_op_title(title);
                }
                let done = uc.execute(input, ctx)?;
                // Under the writer the call produces only the receipt: the full response is built
                // after the commit on a snapshot, and again for a repeat of the `requestId`. A
                // receipt with a secret is never kept, so it is answered immediately.
                if document::answer_later() && !<U::Output as CommandReceipt>::SECRET {
                    return Ok(document::receipt_answer(
                        U::NAME,
                        serde_json::to_value(&done)?,
                    ));
                }
                uc.respond(&done, &*ctx)
            }),
        )
    }
}

fn own_labels(labels: &[(&str, &str)]) -> Vec<(String, String)> {
    labels
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

/// An error case a method declares: the OpenRPC document lists them under `errors` with the schema
/// of `data` and a hint of what to do next.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    /// 1001: a field of the params (or of a document) is invalid.
    Validation,
    /// 1002: the date is in a locked period.
    PeriodLocked,
    /// 1003: a balance would become negative.
    InsufficientStock,
    /// 1004: no object with the id (or code).
    NotFound,
    /// 1005: the object was changed by someone else (`version`).
    Conflict,
    /// 1006: a rule of the books forbids the action.
    Business,
    /// 1006 with data: `data.kind` names the case (`OTHER_SESSIONS`, `NOT_HIRED`, …).
    Refused(&'static str),
    /// 1008: the operation would break a rule of the books (a defect of the program).
    Integrity,
}

/// What a method changes (`x-effect`). When the effect depends on a flag (`post`, `save`), the
/// highest one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Effect {
    /// Nothing is stored.
    None,
    /// Interface settings, drafts of a wizard, presence.
    Preferences,
    /// Catalogs, drafts of documents, legislation parameters, the policy.
    Data,
    /// Entries of the general ledger and register movements (posting, closing).
    Ledger,
    /// Submissions, the register of tax invoices, approved statements.
    Reporting,
    /// Who can sign in to the database and what they can do: users, roles, sessions, agent tokens
    /// (`ADMIN` covers only the database or the server as a whole). Never for an agent.
    Access,
    /// The database or the server as a whole: creating, copying, restoring, resetting or deleting a
    /// database, and the server settings (`x-kind: ADMIN`). Never for an agent.
    Admin,
    /// An action outside the program (a GitHub issue, the file manager, a shutdown).
    External,
}

impl Effect {
    /// The effect of a method that writes, by the group of its journal operations
    /// (`audit::kinds::AuditKind`).
    pub fn of_audit_kind(kind: crate::audit::AuditKind) -> Effect {
        use crate::audit::AuditKind;
        match kind {
            AuditKind::Document | AuditKind::Closing | AuditKind::Import => Effect::Ledger,
            AuditKind::Reporting => Effect::Reporting,
            AuditKind::Users => Effect::Access,
            AuditKind::Base => Effect::Admin,
            AuditKind::Catalog
            | AuditKind::Period
            | AuditKind::Settings
            | AuditKind::ReportVariants
            | AuditKind::Files
            | AuditKind::PersonalExport
            | AuditKind::Other => Effect::Data,
        }
    }

    /// `UPPER_SNAKE_CASE` code (`x-effect`).
    pub fn code(self) -> &'static str {
        match self {
            Effect::None => "NONE",
            Effect::Preferences => "PREFERENCES",
            Effect::Data => "DATA",
            Effect::Ledger => "LEDGER",
            Effect::Reporting => "REPORTING",
            Effect::Access => "ACCESS",
            Effect::Admin => "ADMIN",
            Effect::External => "EXTERNAL",
        }
    }

    /// Every effect, for explaining the codes in `rpc.discover`.
    pub const ALL: [Effect; 8] = [
        Effect::None,
        Effect::Preferences,
        Effect::Data,
        Effect::Ledger,
        Effect::Reporting,
        Effect::Access,
        Effect::Admin,
        Effect::External,
    ];

    /// A short Ukrainian explanation of the code for `rpc.discover`.
    pub const fn explain(self) -> &'static str {
        match self {
            Effect::None => "Нічого не змінює",
            Effect::Preferences => "Налаштування інтерфейсу, чернетки помічників",
            Effect::Data => {
                "Довідники, чернетки документів, параметри законодавства, облікова політика"
            }
            Effect::Ledger => "Проводки й рухи регістрів: проведення, закриття періоду",
            Effect::Reporting => {
                "Звітність: подання, реєстр податкових накладних, затверджена звітність"
            }
            Effect::Access => {
                "Доступ до бази: користувачі, ролі, сесії, токени агентів; агентам недоступно"
            }
            Effect::Admin => {
                "База або сервер цілком: створити, скопіювати, відновити, очистити, видалити; агентам недоступно"
            }
            Effect::External => {
                "Дія поза програмою: повідомлення про проблему, файловий менеджер, вимкнення; агентам недоступно"
            }
        }
    }
}

/// The draft-07 schema of `T` for [`Query::result_schema`]: as the type serializes
/// (`schemars` `for_serialize`, serde attributes respected), shared types referenced as
/// `#/components/schemas/<Name>` (the kernel types: `Amount`, `Id`, `Period` …).
pub fn result_schema_of<T: schemars::JsonSchema>() -> Option<Value> {
    rpc_kit::result_schema_of::<T>()
}

/// The schema of a closed list of codes with the names the accountant sees: `type: string`, the
/// codes in `enum` in list order and their names in `x-enumLabels`. A field's list
/// (`openrpc::bodies::field`) and `LinkKind` have the same form, and the client's enum generator
/// (the client tool «server enums») reads it. [`labelled_codes!`](crate::labelled_codes) derives
/// `Serialize` and `JsonSchema` for a list of codes from its `ALL`, `code` and `label`.
pub fn labelled_codes_schema<'a>(
    values: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> schemars::Schema {
    let (codes, labels): (Vec<Value>, serde_json::Map<String, Value>) = values
        .into_iter()
        .map(|(code, label)| (json!(code), (code.to_string(), json!(label))))
        .unzip();
    let mut m = serde_json::Map::new();
    m.insert("type".into(), json!("string"));
    m.insert("enum".into(), Value::Array(codes));
    m.insert(
        super::openrpc::extensions::Ext::EnumLabels.key().into(),
        Value::Object(labels),
    );
    schemars::Schema::from(m)
}

/// Implements `Serialize` (the code) and `JsonSchema` (the codes and their names,
/// [`labelled_codes_schema`](crate::usecase::labelled_codes_schema)) for a list of codes with
/// `ALL`, `code` and `label` (`#[derive(CodeEnum)]` with `label = …`), so the store, the response
/// and `rpc.discover` share one declaration of the codes and names.
///
/// ```ignore
/// engine::labelled_codes!(RunState, "StatementsRunState");
/// ```
#[macro_export]
macro_rules! labelled_codes {
    ($ty:ty, $name:literal) => {
        impl ::serde::Serialize for $ty {
            fn serialize<S: ::serde::Serializer>(
                &self,
                s: S,
            ) -> ::core::result::Result<S::Ok, S::Error> {
                s.serialize_str(self.code())
            }
        }

        impl ::schemars::JsonSchema for $ty {
            fn schema_name() -> ::std::borrow::Cow<'static, str> {
                $name.into()
            }

            fn json_schema(_: &mut ::schemars::SchemaGenerator) -> ::schemars::Schema {
                $crate::usecase::labelled_codes_schema(
                    <$ty>::ALL.iter().map(|v| (v.code(), v.label())),
                )
            }
        }
    };
}

/// The tables a method returns (`rpc.discover`, `output`): where each list of rows is in the result
/// and what its columns mean, described like form fields ([`FieldMeta`]: `name`, `label`, `kind`,
/// `refType`, `enumValues`, `semantic`…). A column of kind `REF` comes with its display value in
/// `<name>$`, as everywhere in the API.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputSchema {
    pub tables: Vec<OutputTable>,
}

/// One list of rows of a result ([`OutputSchema`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputTable {
    /// JSON Pointer (RFC 6901) of the array of rows in the result: `""` if the result itself is the
    /// array, otherwise e.g. `/rows`, `/diffs`.
    pub pointer: String,
    pub label: String,
    /// The columns: keys of a row object.
    pub columns: Vec<crate::meta::FieldMeta>,
}

impl OutputSchema {
    /// A result that is one list of rows at `pointer`.
    pub fn table(pointer: &str, label: &str, columns: Vec<crate::meta::FieldMeta>) -> Self {
        OutputSchema::default().and_table(pointer, label, columns)
    }

    /// Adds a list of rows.
    pub fn and_table(
        mut self,
        pointer: &str,
        label: &str,
        columns: Vec<crate::meta::FieldMeta>,
    ) -> Self {
        self.tables.push(OutputTable {
            pointer: pointer.to_string(),
            label: label.to_string(),
            columns,
        });
        self
    }

    /// The JSON for `rpc.discover`; the columns get the descriptive attributes that other forms
    /// have (`semantic`, `computed`… — [`crate::meta::FieldMeta::derive_descriptive`]).
    pub fn to_json(&self) -> Value {
        let mut schema = self.clone();
        for t in &mut schema.tables {
            for c in &mut t.columns {
                c.derive_descriptive(crate::meta::FieldPlace::Other);
            }
        }
        // saturate: a schema of schemars always serializes to JSON
        serde_json::to_value(schema).unwrap_or(Value::Null)
    }
}

/// The names of every LIVR rule that a server schema may use (`livrRules` of `rpc.discover` and
/// `meta.model`): the LIVR 2.0 rules, then [`rules::RULES`] (the rules of the model and the LIVR
/// 2.5 ones), without repeats (`iso_date` is in both).
pub fn livr_rule_names() -> Vec<&'static str> {
    rules::INPUTS.rule_names()
}

/// The callable RPC methods of the application, in registration order.
pub fn methods(app: &App) -> impl Iterator<Item = &RpcMethod> {
    app.rpc_methods()
}

/// The description of a method ([`RpcMethod::info`]).
pub fn info(app: &App, method: &str) -> Option<MethodInfo> {
    app.rpc_method(method).map(|m| m.info().clone())
}

impl crate::app::ModuleBuilder<'_> {
    /// Adds a module's RPC method from its use case: `m.usecase(DocSave)`. Works for [`Query`],
    /// [`Command`] and [`Trial`]; registering a name twice makes `build` fail. The files of
    /// [`Command::AUDIT_FILES`] are passed to the journal rules ([`crate::audit::redact`]).
    // surface: a module's RPC method, given by its use case
    pub fn usecase<M>(&mut self, usecase: impl IntoMethod<M>) -> &mut Self {
        let files = audit_files_of(&usecase);
        let method = usecase.into_method();
        let app = self.app();
        if let Some((keep, list)) = files {
            app.hooks
                .audit_files
                .push(crate::platform::audit::redact::FileParams::new(
                    method.name(),
                    keep,
                    list,
                ));
        }
        app.rpc_usecase(method);
        self
    }

    /// Adds a module's long write from its [`Job`] (`crate::platform::steps`): its method starts a
    /// task, and the steps run after the call, each in its own transaction.
    // surface: a module registers a long write as a Job, the only way to write for longer than one
    // call (demo.seed, demo.extend)
    pub fn job<J: Job>(&mut self, job: J) -> &mut Self {
        let job = Arc::new(job);
        let runner: Arc<dyn crate::platform::steps::Runner> =
            Arc::new(crate::platform::steps::RunnerOf(job.clone()));
        self.app().hooks.jobs.insert(J::NAME.to_string(), runner);
        self.usecase(crate::platform::steps::StartOf::new(job))
    }

    /// Adds a module computation whose work grows with the volume of the books, from its
    /// [`Computation`] (`crate::platform::steps::computation`): its method `<name>.start` starts a
    /// task, and every part (a month) runs after the call as a separate trial.
    // surface: a check over a period or a recalculation of a module runs in parts as a task of
    // the queue
    pub fn computation<C: Computation>(&mut self, computation: C) -> &mut Self {
        let computation = Arc::new(computation);
        let runner: Arc<dyn crate::platform::steps::Runner> = Arc::new(
            crate::platform::steps::computation::RunnerOf(computation.clone()),
        );
        self.app().hooks.jobs.insert(C::NAME.to_string(), runner);
        self.usecase(crate::platform::steps::computation::StartOf::new(
            computation,
        ))
    }
}

/// Validates params as the input of the command `U` would be (for tests of the rules, and for
/// `system.reset`, which the dispatcher runs itself).
pub fn validate_input<U: Command>(app: &App, params: Value) -> Result<U::Input> {
    U::Input::validate(object_params(params)?, &InputCtx::new(app, U::LABELS))
}

/// [`validate_input`] for a [`Job`], whose start and every step validate the parameters.
pub fn validate_job_input<J: Job>(app: &App, params: Value) -> Result<J::Input> {
    J::Input::validate(object_params(params)?, &InputCtx::new(app, J::LABELS))
}

/// [`validate_input`] for a [`Query`].
pub fn validate_read_input<U: Query>(app: &App, params: Value) -> Result<U::Input> {
    U::Input::validate(object_params(params)?, &InputCtx::new(app, U::LABELS))
}

/// A typed LIVR input: `livr::schema!` with the custom rules of [`rules`] declared, so their
/// outputs are typed: `uuid` → [`Valid`]`<Id>`, `amount` / `qty` / `price` / `rate` / `number` →
/// `Valid<Amount | Qty | Price | Rate | Decimal>`, `date` → `Valid<Date>`, `period` →
/// `Valid<Period>`, `account` → `String`; `schema!` infers `bool` for `boolean` (LIVR 2.5). `uuid`
/// is the library's rule, declared only to give it a type.
///
/// An object field takes the rule `object`, and its type is declared once, after the struct
/// (`rpc_kit::ObjectParam`); `rpc.discover` gives the schema of the type. A field listed in
/// `objects { … }` is read by its type ([`ParsedObject`]: the input is checked by deserializing it,
/// each error is reported at its field, and the handler reads it with [`read_object`]). A field
/// listed in `by_metadata { … }` has a hand-written schema, and its type explains why
/// ([`SchemaByMetadata`]). An object field without a type does not compile, and neither does
/// `any_object` itself (its output type has no conversion from LIVR,
/// `rpc_kit::AnyObjectHasNoSchemaUseObjectWithItsType`).
///
/// ```ignore
/// engine::input! {
///     pub struct Input {
///         spec: ["required", "object"],
///         rows: {"list_of_objects": {"values": "object"}},
///     }
///     objects { spec: ReportSpec }
///     by_metadata { "rows.values": RowValues }
/// }
/// ```
///
/// An object field with its type compiles:
///
/// ```
/// engine::input! {
///     pub struct Typed {
///         values: ["required", "object"],
///     }
///     objects { values: engine::platform::prefs::UiPrefValues }
/// }
/// ```
///
/// `any_object` does not (a guarantee):
///
/// ```compile_fail,E0277
/// engine::input! {
///     pub struct Bare {
///         values: ["required", "any_object"],
///     }
/// }
/// ```
///
/// A crate that uses it needs `livr` among its dependencies (the generated code names `::livr`).
#[macro_export]
macro_rules! input {
    (
        $(#[$attr:meta])*
        $vis:vis struct $name:ident $body:tt
        $(objects { $($path:tt : $ty:ty),* $(,)? })?
        $(by_metadata { $($mpath:tt : $mty:ty),* $(,)? })?
    ) => {
        $crate::input!(@schema $(#[$attr])* $vis struct $name $body);
        impl $crate::usecase::Objects for $name {
            const OBJECTS: &'static [$crate::usecase::ObjectParam] = &[
                $($($crate::usecase::ObjectParam::of::<$ty>($crate::input!(@path $path)),)*)?
                $($($crate::usecase::ObjectParam::by_metadata::<$mty>($crate::input!(@path $mpath)),)*)?
            ];
            const CODES: &'static [$crate::usecase::CodeRule] = $name::__LIVR_CODES;
        }
    };
    (@path $path:ident) => { ::core::stringify!($path) };
    (@path $path:literal) => { $path };
    (@schema $($body:tt)*) => {
        $crate::__input_schema! {
            #[rule(object = $crate::usecase::rpc_kit_object_rule, output = ::serde_json::Map<::std::string::String, ::serde_json::Value>)]
            #[rule(any_object = $crate::usecase::rpc_kit_no_bare_object, output = $crate::usecase::AnyObjectHasNoSchemaUseObjectWithItsType)]
            #[rule(uuid = $crate::usecase::rules::uuid, output = $crate::usecase::Valid<$crate::kernel::Id>)]
            #[rule(amount = $crate::usecase::rules::amount, output = $crate::usecase::Valid<$crate::kernel::Amount>)]
            #[rule(qty = $crate::usecase::rules::qty, output = $crate::usecase::Valid<$crate::kernel::Qty>)]
            #[rule(price = $crate::usecase::rules::price, output = $crate::usecase::Valid<$crate::kernel::Price>)]
            #[rule(rate = $crate::usecase::rules::rate, output = $crate::usecase::Valid<$crate::kernel::Rate>)]
            #[rule(number = $crate::usecase::rules::number, output = $crate::usecase::Valid<$crate::kernel::Decimal>)]
            #[rule(date = $crate::usecase::rules::date, output = $crate::usecase::Valid<$crate::kernel::Date>)]
            #[rule(period = $crate::usecase::rules::period, output = $crate::usecase::Valid<$crate::kernel::Period>)]
            #[rule(account = $crate::usecase::rules::account, output = ::std::string::String)]
            #[rule(analytic_type_code = $crate::usecase::rules::analytic_type_code, output = ::std::string::String)]
            #[rule(analytics = $crate::usecase::rules::analytics, output = $crate::analytics::Analytics)]
            $($body)*
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TestApp;

    crate::input! {
        #[derive(Debug)]
        pub struct EchoInput {
            org: ["required", "uuid"],
            from: "date",
            amount: "amount",
            post: "boolean",
            rows: {"list_of_objects": {
                qty: ["required", "qty"],
                kind: {"one_of": ["GOODS", "SERVICE"]},
            }},
        }
    }

    struct Echo;

    crate::receipt! {
        /// The typed, cleaned input that `test.echo` returns.
        struct Echoed {
            org: kernel::Id,
            from: Option<chrono::NaiveDate>,
            amount: Option<kernel::Amount>,
            post: Option<bool>,
            rows: Option<usize>,
        }
    }

    impl Command for Echo {
        const NAME: &'static str = "test.echo";
        const DESCRIPTION: &'static str = "Перевірка";
        const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
        const AGENT: AgentPolicy = AgentPolicy::Never;
        const EFFECT: WriteEffect = WriteEffect::Data;
        const DRY_RUN: DryRun = DryRun::Person;
        const LABELS: &'static [(&'static str, &'static str)] = &[("rows", "Рядки")];
        type Input = EchoInput;
        type Output = Echoed;

        fn execute(&self, input: EchoInput, ctx: &mut WriteCtx<'_>) -> Result<Echoed> {
            ctx.notify(crate::testing::TestEntity::Test, *input.org, "ECHO");
            Ok(Echoed {
                org: *input.org,
                from: input.from.map(|d| *d),
                amount: input.amount.map(|a| *a),
                post: input.post,
                rows: input.rows.map(|r| r.len()),
            })
        }
    }

    struct Peek;

    // It writes on purpose, to show the trial rolls it back: the write lock first.
    impl Trial for Peek {
        const NAME: &'static str = "test.peek";
        const DESCRIPTION: &'static str = "Читання";
        const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
        const CLASS: TrialClass = TrialClass::Interactive;
        type Input = NoInput;
        type Output = i64;

        fn execute(&self, _input: NoInput, ctx: &mut WriteCtx<'_>) -> Result<i64> {
            // A trial runs in a probe: whatever it writes is rolled back.
            ctx.conn()
                .execute("CREATE TABLE sys_test_peek_probes(x INTEGER)", [])?;
            Ok(1)
        }
    }

    crate::input! {
        pub struct CostInput {
            cost: "string",
        }
    }

    /// A query whose input chooses the form of its reads (`DependsOnParams`).
    struct Cost;

    impl SpeedOf for Cost {
        type Input = CostInput;
        const RULE: &'static str = "Швидко з cost: LIGHT";
        fn speed_of(input: &CostInput) -> ReadClass {
            if input.cost.as_deref() == Some("LIGHT") {
                ReadClass::Fast
            } else {
                ReadClass::SlowOnLargeData
            }
        }
    }

    impl Query for Cost {
        const NAME: &'static str = "test.cost";
        const DESCRIPTION: &'static str = "Читання за входом";
        const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
        type Speed = DependsOnParams<Cost>;
        type Input = CostInput;
        type Output = &'static str;

        fn execute<'c>(&self, _input: CostInput, ctx: &'c Phase<'c>) -> Result<&'static str> {
            Ok(match ctx.scan() {
                Some(_) => "scan",
                None => "bounded",
            })
        }
    }

    /// A query that escalates from the bounded reads to a computation.
    struct Climb;

    impl Query for Climb {
        const NAME: &'static str = "test.climb";
        const DESCRIPTION: &'static str = "Читання з ескалацією";
        const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
        type Speed = FastOrComputes;
        type Input = NoInput;
        type Output = &'static str;

        fn execute<'c>(
            &self,
            _input: NoInput,
            ctx: &'c Phase<'c>,
        ) -> Result<FastOrComputesAnswer<&'static str>> {
            Ok(match ctx.scan() {
                None => FastOrComputesAnswer::NeedsComputation,
                Some(_) => FastOrComputesAnswer::Done("second phase"),
            })
        }
    }

    crate::receipt! {
        pub struct Noted {
            pub id: kernel::Id,
            pub count: usize,
            pub notices: Notices,
        }
    }

    /// A command: a receipt under the writer, the full answer from it.
    struct Note;

    impl Command for Note {
        const NAME: &'static str = "test.note";
        const DESCRIPTION: &'static str = "Запис";
        const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
        const AGENT: AgentPolicy = AgentPolicy::Never;
        const EFFECT: WriteEffect = WriteEffect::Data;
        type Input = NoInput;
        type Output = Noted;

        fn execute(&self, _input: NoInput, ctx: &mut WriteCtx<'_>) -> Result<Noted> {
            let id = kernel::Id::new();
            ctx.notify(crate::testing::TestEntity::Test, id, "NOTED");
            Ok(Noted {
                id,
                count: 2,
                notices: Notices::default(),
            })
        }

        fn respond(&self, done: &Noted, ctx: &dyn crate::InteractiveReads) -> Result<Value> {
            Ok(json!({"id": done.id, "count": done.count, "today": ctx.today()}))
        }
    }

    /// A command that gets part of what it writes from a trial its code calls, as demo database
    /// seeding gets the rows of `payroll.preview` (`mod-payroll`,
    /// `setup/demo/volume/hr/advance.rs`).
    struct Ask;

    impl Command for Ask {
        const NAME: &'static str = "test.ask";
        const DESCRIPTION: &'static str = "Запис з попереднім розрахунком";
        const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
        const AGENT: AgentPolicy = AgentPolicy::Never;
        const EFFECT: WriteEffect = WriteEffect::Data;
        type Input = NoInput;
        type Output = Noted;

        fn execute(&self, _input: NoInput, ctx: &mut WriteCtx<'_>) -> Result<Noted> {
            let peeked = ctx.call_handler("test.peek", json!({}))?;
            let id = kernel::Id::new();
            ctx.notify(crate::testing::TestEntity::Test, id, "ASKED");
            Ok(Noted {
                id,
                count: usize::try_from(peeked.as_i64().unwrap_or_default()).unwrap_or_default(),
                notices: Notices::default(),
            })
        }
    }

    crate::receipt! {
        pub struct Counted {
            pub row: i64,
            pub notices: Notices,
        }
    }

    /// The table that `test.count` and `test.issue` write: the module's own, in tier `sys` (no
    /// period lock, no mark), written through the writer of a module's tables.
    const COUNT_ROWS: crate::storage::Table =
        crate::table! { tier: System, owner: test, entity: count_rows };

    /// A command that writes a row and returns the current number of rows.
    struct Count;

    impl Command for Count {
        const NAME: &'static str = "test.count";
        const DESCRIPTION: &'static str = "Запис рядка";
        const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
        const AGENT: AgentPolicy = AgentPolicy::Never;
        const EFFECT: WriteEffect = WriteEffect::Data;
        type Input = NoInput;
        type Output = Counted;

        fn execute(&self, _input: NoInput, ctx: &mut WriteCtx<'_>) -> Result<Counted> {
            ctx.write_own(
                COUNT_ROWS,
                None,
                crate::platform::ledger::writer::ChangeFrom::Start,
                |c| c.execute("INSERT INTO sys_test_count_rows(x) VALUES (1)", []),
            )?;
            ctx.notify(crate::testing::TestEntity::Test, "rows", "COUNTED");
            Ok(Counted {
                row: ctx.conn().last_insert_rowid(),
                // A code of a catalogue the core registers: a receipt read back on a repeat checks
                // it (`notice::Notices`).
                notices: Notices::from(
                    crate::notice::Notice::new(
                        crate::platform::notices::PlatformNotice::StepSkipped,
                        "Заповнено автоматично",
                    )
                    .at("x"),
                ),
            })
        }

        fn respond(&self, done: &Counted, ctx: &dyn crate::InteractiveReads) -> Result<Value> {
            let rows: i64 = crate::platform::api::interactive::platform_reads(ctx)
                .conn()
                .query_row("SELECT COUNT(*) FROM sys_test_count_rows", [], |r| r.get(0))?;
            Ok(json!({"row": done.row, "notices": done.notices, "rows": rows}))
        }
    }

    crate::receipt! {
        pub struct Issued {
            pub token: Secret<String>,
        }
    }

    /// A command whose receipt holds a secret.
    struct Issue;

    impl Command for Issue {
        const NAME: &'static str = "test.issue";
        const DESCRIPTION: &'static str = "Видача секрету";
        const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
        const AGENT: AgentPolicy = AgentPolicy::Never;
        const EFFECT: WriteEffect = WriteEffect::Admin;
        type Input = NoInput;
        type Output = Issued;

        fn execute(&self, _input: NoInput, ctx: &mut WriteCtx<'_>) -> Result<Issued> {
            ctx.write_own(
                COUNT_ROWS,
                None,
                crate::platform::ledger::writer::ChangeFrom::Start,
                |c| c.execute("INSERT INTO sys_test_count_rows(x) VALUES (2)", []),
            )?;
            Ok(Issued {
                token: Secret::new(kernel::Id::new().to_string()),
            })
        }
    }

    /// A command whose code calls `test.echo` (`WriteCtx::call_method`) with a key the method does
    /// not declare: a call from code is checked as strictly as a client's (`key::nested`).
    struct Relay;

    crate::receipt! {
        pub struct Relayed {
            pub called: bool,
        }
    }

    impl Command for Relay {
        const NAME: &'static str = "test.relay";
        const DESCRIPTION: &'static str = "Виклик з коду";
        const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
        const AGENT: AgentPolicy = AgentPolicy::Never;
        const EFFECT: WriteEffect = WriteEffect::Data;
        type Input = NoInput;
        type Output = Relayed;

        fn execute(&self, _input: NoInput, ctx: &mut WriteCtx<'_>) -> Result<Relayed> {
            let org = kernel::Id::new().to_string();
            ctx.call_method("test.echo", json!({"org": org, "save": true}))?;
            Ok(Relayed { called: true })
        }
    }

    fn app() -> TestApp {
        TestApp::builder()
            .configure(|m| {
                // The table `test.peek` creates (and the dry run rolls back): the module's own.
                const TABLES: &[crate::storage::Table] = &[
                    crate::table! { tier: System, owner: test, entity: peek_probes },
                    COUNT_ROWS,
                ];
                m.tables(TABLES);
                let mut app = m.app().core();
                app.usecase(Echo)
                    .usecase(Peek)
                    .usecase(Cost)
                    .usecase(Climb)
                    .usecase(Note)
                    .usecase(Ask)
                    .usecase(Count)
                    .usecase(Issue)
                    .usecase(Relay);
            })
            .build()
    }

    #[test]
    fn valid_input_is_typed_and_cleaned() {
        let mut t = app();
        let org = kernel::Id::new();
        let r = t.ok(
            "test.echo",
            json!({"org": org.to_string().to_uppercase(), "from": " 2026-03-01 ", "amount": "1 200,5",
                   "rows": [{"qty": 2}]}),
        );
        assert_eq!(
            r,
            json!({"org": org, "from": "2026-03-01", "amount": "1200.50", "post": null, "rows": 1})
        );
        assert_eq!(t.changes.len(), 1);
    }

    /// A key the schema does not declare gets 1001 `UNKNOWN_FIELD` for a user too (there is no
    /// agent token here), at the top level and in an item of a list of objects, in the same
    /// response as the other field errors. Every method accepts the dispatcher's params.
    #[test]
    fn unknown_params_are_refused_for_every_caller() {
        let mut t = app();
        let org = kernel::Id::new().to_string();
        let err = t.err(
            "test.echo",
            json!({"org": org, "extra": 1, "rows": [{"qty": 2}, {"qty": 1, "qyt": 3}],
                   "amount": "not a sum"}),
        );
        assert_eq!(err.code, 1001);
        let got: Vec<(&str, &str, &str)> = err.data["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| {
                (
                    m["field"].as_str().unwrap(),
                    m["code"].as_str().unwrap_or_default(),
                    m["pointer"].as_str().unwrap_or_default(),
                )
            })
            .collect();
        assert_eq!(
            got[..2],
            [
                ("extra", "UNKNOWN_FIELD", "/extra"),
                ("rows[1].qyt", "UNKNOWN_FIELD", "/rows/1/qyt"),
            ]
        );
        // A known field's error arrives in the same response.
        assert_eq!(got.len(), 3, "{got:?}");
        assert_eq!(got[2].0, "amount", "{got:?}");
        assert_eq!(
            err.data["messages"][1]["message"],
            "Рядки, рядок 2: невідоме поле «qyt». Допустимі поля: kind, qty. Схожі: qty"
        );
        // Every method accepts the dispatcher's params.
        t.ok("test.echo", json!({"org": org, "requestId": "r-1"}));
    }

    /// Code calls a method the way a client does (`WriteCtx::call_method`, `key::nested`), so a key
    /// the method does not declare is 1001 there too, not dropped. Otherwise a mistake goes
    /// unnoticed, such as the sample of `payroll.sheet` sending `save` to `payroll.calculate`.
    #[test]
    fn a_call_from_code_has_the_same_strict_params() {
        let mut t = app();
        let err = t.err("test.relay", json!({}));
        assert_eq!(err.code, 1001, "{err:?}");
        assert_eq!(err.data["messages"][0]["field"], "save", "{err:?}");
        assert_eq!(err.data["messages"][0]["code"], "UNKNOWN_FIELD", "{err:?}");
        assert!(t.changes.is_empty(), "{:?}", t.changes);
    }

    #[test]
    fn every_field_error_is_reported_at_once() {
        let mut t = app();
        let err = t.err(
            "test.echo",
            json!({"from": "31.12.2026", "amount": "1e20", "post": "так",
                   "rows": [{"qty": "2"}, {"kind": "x"}]}),
        );
        assert_eq!(err.code, 1001);
        let fields: Vec<(&str, &str)> = err.data["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| (m["field"].as_str().unwrap(), m["message"].as_str().unwrap()))
            .collect();
        assert_eq!(
            fields,
            vec![
                ("org", "Не заповнено поле «Організація»"),
                (
                    "from",
                    "Поле «Початок періоду»: некоректна дата (очікується РРРР-ММ-ДД)"
                ),
                (
                    "amount",
                    "Поле «Сума»: значення перевищує допустиму межу ±10 000 000 000 000"
                ),
                (
                    "post",
                    "Поле «Провести»: очікується так/ні (true або false)"
                ),
                (
                    "rows[1].qty",
                    "Рядки, рядок 2: не заповнено поле «Кількість»"
                ),
                (
                    "rows[1].kind",
                    "Рядки, рядок 2: поле «Вид»: недопустиме значення «x» (допустимі: GOODS, SERVICE)"
                ),
            ]
        );
    }

    #[test]
    fn params_must_be_an_object() {
        let mut t = app();
        assert_eq!(t.err("test.echo", json!([1])).code, -32602);
        // Null params are an empty object.
        assert_eq!(t.err("test.echo", Value::Null).code, 1001);
    }

    #[test]
    fn trials_never_write() {
        let mut t = app();
        assert_eq!(t.ok("test.peek", json!({})), json!(1));
        // The table created by the use case was rolled back.
        assert_eq!(t.ok("test.peek", json!({})), json!(1));
        assert_eq!(
            info(&t.app, "test.peek").unwrap().ext.trial,
            Some(TrialClass::Interactive)
        );
    }

    /// A trial called from the code of a write (demo database seeding gets the rows of
    /// `payroll.preview`) is part of that write, a probe that does not give way. A waiting writer
    /// stops a trial run, never a write: the interrupt would roll back the whole write, which would
    /// lose its work every time someone queued. Called on its own, the same trial gives way.
    #[test]
    fn a_trial_called_from_a_write_does_not_give_way() {
        let mut t = app();
        let alone = crate::platform::trial::give_way_at_once(|| t.err("test.peek", json!({})));
        assert_eq!(alone.code, 1009, "{}", alone.message);
        assert_eq!(alone.data["kind"], "GAVE_WAY", "{}", alone.data);
        let asked = crate::platform::trial::give_way_at_once(|| t.ok("test.ask", json!({})));
        assert_eq!(asked["count"], 1, "{asked}");
        // The trial's probe kept nothing: the table it created was rolled back.
        assert_eq!(t.ok("test.peek", json!({})), json!(1));
    }

    #[test]
    fn discovery_info_is_kept_next_to_the_method() {
        let t = app();
        let echo = info(&t.app, "test.echo").unwrap();
        assert!(!echo.ext.read_only);
        assert_eq!(echo.ext.agent, AgentPolicy::Never);
        assert_eq!(echo.ext.access.x_access(), "public");
        assert_eq!(echo.input["org"], json!(["required", "uuid"]));
        assert!(info(&t.app, "test.peek").unwrap().ext.read_only);
        assert!(methods(&t.app).any(|m| m.name() == "test.echo"));
        let input = validate_input::<Echo>(&t.app, json!({"org": kernel::Id::new()})).unwrap();
        assert!(input.rows.is_none());
    }

    /// The validated input chooses the class of a `DependsOnParams` query: the pool reads the class
    /// before the call, and `execute` gets the reads of that form.
    #[test]
    fn a_query_by_input_reads_in_the_form_its_input_chooses() {
        let mut t = app();
        assert_eq!(
            t.ok("test.cost", json!({"cost": "LIGHT"})),
            json!("bounded")
        );
        assert_eq!(t.ok("test.cost", json!({"cost": "HEAVY"})), json!("scan"));
        let ext = info(&t.app, "test.cost").unwrap().ext;
        assert_eq!(
            ext.class_of_call(&t.app, &json!({"cost": "LIGHT"})),
            ReadClass::Fast
        );
        assert_eq!(
            ext.class_of_call(&t.app, &json!({"cost": "HEAVY"})),
            ReadClass::SlowOnLargeData
        );
        assert!(ext.read_only && ext.effect == Some(Effect::None));
    }

    /// An escalating query asks for the second phase; the dispatcher repeats the same call as a
    /// computation.
    #[test]
    fn an_escalating_query_is_repeated_as_a_computation() {
        let mut t = app();
        assert_eq!(t.ok("test.climb", json!({})), json!("second phase"));
    }

    /// A command responds with `respond` over its receipt; its effect is its constant, dry runs are
    /// closed unless the command opens them, and a query is never run dry.
    #[test]
    fn a_command_answers_from_its_receipt() {
        let mut t = app();
        let r = t.ok("test.note", json!({}));
        assert_eq!(r["count"], 2);
        assert!(r["today"].is_string(), "{r}");
        let ext = info(&t.app, "test.note").unwrap().ext;
        assert_eq!(ext.effect, Some(Effect::Data));
        assert_eq!(ext.dry_run_access(), Some(DryRun::Never));
        assert_eq!(ext.replay, ReplayPolicy::Store);
        for method in ["test.note", "test.cost"] {
            let e = t.err(method, json!({"dryRun": true}));
            assert_eq!(e.code, 1001, "{method}: {}", e.message);
        }
    }

    /// The receipt of a `requestId`: the seal keeps the receipt, not the response. A repeat after
    /// another call has written returns the same receipt, notices included, with a response built
    /// from the current state, and writes nothing again.
    #[test]
    fn a_repeat_gives_the_kept_receipt_and_the_current_answer() {
        let mut t = app();
        t.conn
            .execute_batch("CREATE TABLE sys_test_count_rows(x INTEGER)")
            .unwrap();
        let first = t.ok("test.count", json!({"requestId": "r-count-1"}));
        assert_eq!(first["rows"], 1, "{first}");
        assert_eq!(first["notices"][0]["field"], "x", "{first}");
        let kept: String = t
            .conn
            .query_row(
                "SELECT result FROM sys_core_api_requests WHERE request_id = 'r-count-1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(
            kept.contains("$receipt") && !kept.contains("\"rows\""),
            "{kept}"
        );
        // Another call writes between the two.
        t.ok("test.count", json!({}));
        let repeat = t.ok("test.count", json!({"requestId": "r-count-1"}));
        assert_eq!(repeat["row"], first["row"], "the same receipt: {repeat}");
        assert_eq!(repeat["notices"], first["notices"], "{repeat}");
        assert_eq!(
            repeat["rows"], 2,
            "the answer of the current state: {repeat}"
        );
        let rows: i64 = t
            .conn
            .query_row("SELECT COUNT(*) FROM sys_test_count_rows", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 2, "the repeat wrote nothing");
    }

    /// A receipt with a secret is never kept (the database holds only the hash of a token): the
    /// call returns it immediately, and a repeat is rejected (1005) without a second write.
    #[test]
    fn a_receipt_with_a_secret_is_not_kept_and_its_repeat_is_refused() {
        let mut t = app();
        t.conn
            .execute_batch("CREATE TABLE sys_test_count_rows(x INTEGER)")
            .unwrap();
        let first = t.ok("test.issue", json!({"requestId": "r-issue-1"}));
        assert!(
            first["token"].as_str().is_some_and(|s| !s.is_empty()),
            "{first}"
        );
        let kept: String = t
            .conn
            .query_row(
                "SELECT result FROM sys_core_api_requests WHERE request_id = 'r-issue-1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!kept.contains(first["token"].as_str().unwrap()), "{kept}");
        let e = t.err("test.issue", json!({"requestId": "r-issue-1"}));
        assert_eq!(e.code, 1005, "{}", e.message);
        let rows: i64 = t
            .conn
            .query_row("SELECT COUNT(*) FROM sys_test_count_rows", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 1, "the repeat wrote nothing");
        assert!(matches!(
            info(&t.app, "test.issue").unwrap().ext.replay,
            ReplayPolicy::Refuse(_)
        ));
    }

    #[test]
    fn livr_rule_names_are_known_to_the_validator() {
        let names = livr_rule_names();
        for n in &names {
            assert!(
                livr::Registry::builtin().contains(n) || rules::registry().unwrap().contains(n),
                "{n}"
            );
        }
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), names.len(), "no repeats");
        assert!(names.contains(&"iban") && names.contains(&"required"));
    }
}
