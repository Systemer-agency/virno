//! A method that reads: [`Query`].
//!
//! A method's type states its effect. A [`Query`] has no [`crate::WriteCtx`] (its `execute` gets
//! the reads of its class), so it never takes the writer of a database: the dispatcher runs it on a
//! snapshot of a read connection (`server::rpc::route_of` reads the kind of the method, not a
//! flag). A [`super::Command`] changes data, a long write is a [`super::Job`], and [`super::Admin`]
//! works with the database as a file.
//!
//! **The speed of a query** (`x-speed`) is a type from a closed list ([`Speed`]): [`Fast`]
//! (independent of the data volume, such as a form or a list: `&dyn InteractiveReads`, O(result),
//! held by `read_budget`), [`SlowOnLargeData`] (a report or a check of the books: the whole
//! [`ReadCtx`] and a computation permit of the database), [`FastOrComputes`] (the bounded reads
//! come first; when they are not enough, it answers [`FastOrComputesAnswer::NeedsComputation`] and
//! the server itself runs the call again as a computation) and [`DependsOnParams`] (the validated
//! input chooses the speed: `review.signal.list` with `cost: LIGHT` is fast. The query makes the
//! choice in [`SpeedOf::speed_of`] and states its rule in [`SpeedOf::RULE`], and a
//! `DependsOnParams` query without them does not compile).
//!
//! **A receipt of a read** ([`Receipt::File`]): a printed form or a report file is read on a
//! reader. Then, if it contains personal data, a short record of the export is written to the
//! journal before the file is returned. If writing that record fails, the call fails with that
//! error.

use std::any::Any;

use serde::Serialize;
use serde_json::Value;

use super::{
    API_BASELINE, Access, AgentPolicy, Audience, ErrorCode, Export, OutputSchema, Paging,
    ReadClass, Stability, Validate, Workflow,
};
use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::platform::api::interactive::InteractiveReads;

mod sealed {
    /// The speeds of a query are the engine's: [`super::Fast`], [`super::SlowOnLargeData`],
    /// [`super::FastOrComputes`], [`super::DependsOnParams`].
    pub trait Class {}
}

/// The speed of a query (`x-speed`): what the database pool gives the call and what its `execute`
/// reads through. `rpc.discover` uses the same names ([`Speed::code`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speed {
    /// Independent of the data volume: the bounded reads of a form or a list on a read connection
    /// (enforced by `read_budget`).
    Fast,
    /// Grows with the data volume, like a report over a period or the whole database: it reads
    /// through the whole [`ReadCtx`] and takes a computation permit of the database.
    SlowOnLargeData,
    /// Fast or slow by the validated params ([`SpeedOf`], `x-speedRule`).
    DependsOnParams,
    /// Usually fast: bounded reads of stored verdicts. When a verdict has to be computed, the
    /// server itself runs the same call again as a computation (with a computation permit of the
    /// database). The caller gets the answer later and is never asked to repeat the call.
    FastOrComputes,
}

impl Speed {
    /// Every speed, for the explanations of the codes in `rpc.discover`.
    pub const ALL: [Speed; 4] = [
        Speed::Fast,
        Speed::SlowOnLargeData,
        Speed::DependsOnParams,
        Speed::FastOrComputes,
    ];

    /// The code (`x-speed`).
    pub const fn code(self) -> &'static str {
        match self {
            Speed::Fast => "FAST",
            Speed::SlowOnLargeData => "SLOW_ON_LARGE_DATA",
            Speed::DependsOnParams => "DEPENDS_ON_PARAMS",
            Speed::FastOrComputes => "FAST_OR_COMPUTES",
        }
    }

    /// A short Ukrainian explanation of the code for `rpc.discover`.
    pub const fn explain(self) -> &'static str {
        match self {
            Speed::Fast => "Швидко за будь-якого обсягу даних: читає лише те, що повертає",
            Speed::SlowOnLargeData => {
                "Повільніше на великих даних: проходить період або всю базу (звіт, перевірка)"
            }
            Speed::DependsOnParams => "Швидкість залежить від параметрів: правило — у x-speedRule",
            Speed::FastOrComputes => {
                "Зазвичай миттєво; якщо треба дорахувати — сервер дораховує сам і відповідає пізніше"
            }
        }
    }
}

/// The reads of one phase of a query that picks its form at run time ([`FastOrComputes`],
/// [`DependsOnParams`]): either the bounded reads of a form or the whole context of a computation.
#[derive(Clone, Copy)]
pub enum Phase<'c> {
    /// The bounded reads ([`Fast`]).
    Bounded(&'c (dyn InteractiveReads + 'c)),
    /// The reads of a computation ([`SlowOnLargeData`]).
    Scan(&'c ReadCtx<'c>),
}

impl<'c> Phase<'c> {
    /// The bounded reads, also available to a computation: whatever a form reads, a computation may
    /// read.
    pub fn bounded(&self) -> &'c (dyn InteractiveReads + 'c) {
        match *self {
            Phase::Bounded(r) => r,
            Phase::Scan(r) => r,
        }
    }

    /// The reads of a computation; `None` in the first, bounded phase.
    pub fn scan(&self) -> Option<&'c ReadCtx<'c>> {
        match *self {
            Phase::Bounded(_) => None,
            Phase::Scan(r) => Some(r),
        }
    }
}

/// The answer of a [`FastOrComputes`] query: done, or a request for the server to repeat the call
/// as a computation. No other class has that variant, so only an escalating query can ask for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FastOrComputesAnswer<T> {
    /// The answer.
    Done(T),
    /// The bounded reads are not enough: the dispatcher repeats the call in the second phase
    /// ([`Phase::Scan`]) on a new snapshot, with a computation permit.
    NeedsComputation,
}

/// The class of the reads of a [`Query`], as a type (module docs). Sealed: a module picks one of
/// the engine's classes.
pub trait SpeedClass: sealed::Class + Send + Sync + 'static {
    /// What `execute` reads through.
    type Reads<'c>: ?Sized + 'c;
    /// What `execute` answers: the output, or [`FastOrComputesAnswer`] of a [`FastOrComputes`]
    /// query.
    type Out<T>;
    /// The speed (`x-speed`).
    const SPEED: Speed;
    /// The rule of a speed chosen by the params (`x-speedRule`, [`SpeedOf::RULE`]).
    const RULE: Option<&'static str> = None;
    /// The class of one call in the database's pool of read connections, from its validated input
    /// (only [`DependsOnParams`] reads the input).
    #[doc(hidden)]
    fn pool(input: &dyn Any) -> ReadClass;
    /// Runs the phase `phase` of `execute` (the bridge of the registry, [`run_query`]).
    #[doc(hidden)]
    fn run<'c, T>(
        phase: &'c Phase<'c>,
        f: impl FnOnce(&'c Self::Reads<'c>) -> Result<Self::Out<T>>,
    ) -> Result<Step<T>>;
}

/// What one phase of a query gave ([`SpeedClass::run`]).
#[doc(hidden)]
pub enum Step<T> {
    Done(T),
    NeedsComputation,
}

/// The speed of reading a form or a list: O(result) however large the database is
/// ([`Speed::Fast`]).
pub enum Fast {}

impl sealed::Class for Fast {}

impl SpeedClass for Fast {
    type Reads<'c> = dyn InteractiveReads + 'c;
    type Out<T> = T;
    const SPEED: Speed = Speed::Fast;
    fn pool(_input: &dyn Any) -> ReadClass {
        ReadClass::Fast
    }
    fn run<'c, T>(
        phase: &'c Phase<'c>,
        f: impl FnOnce(&'c Self::Reads<'c>) -> Result<T>,
    ) -> Result<Step<T>> {
        f(phase.bounded()).map(Step::Done)
    }
}

/// The speed of a computation over a period or the whole database, such as a report or a check of
/// the books ([`Speed::SlowOnLargeData`]).
pub enum SlowOnLargeData {}

impl sealed::Class for SlowOnLargeData {}

impl SpeedClass for SlowOnLargeData {
    type Reads<'c> = ReadCtx<'c>;
    type Out<T> = T;
    const SPEED: Speed = Speed::SlowOnLargeData;
    fn pool(_input: &dyn Any) -> ReadClass {
        ReadClass::SlowOnLargeData
    }
    fn run<'c, T>(
        phase: &'c Phase<'c>,
        f: impl FnOnce(&'c Self::Reads<'c>) -> Result<T>,
    ) -> Result<Step<T>> {
        match phase.scan() {
            Some(reads) => f(reads).map(Step::Done),
            None => Err(crate::error::Error::internal(
                "a computation was given the bounded reads of a form",
            )),
        }
    }
}

/// The class of a query that tries bounded reads first, such as the sections of «Закриття» or
/// `doc.get` with a stored verdict. Its `execute` gets [`Phase`] and returns
/// [`FastOrComputesAnswer`].
pub enum FastOrComputes {}

impl sealed::Class for FastOrComputes {}

impl SpeedClass for FastOrComputes {
    type Reads<'c> = Phase<'c>;
    type Out<T> = FastOrComputesAnswer<T>;
    const SPEED: Speed = Speed::FastOrComputes;
    fn pool(_input: &dyn Any) -> ReadClass {
        // The first phase is a form; the second takes its permit when it is asked for.
        ReadClass::Fast
    }
    fn run<'c, T>(
        phase: &'c Phase<'c>,
        f: impl FnOnce(&'c Self::Reads<'c>) -> Result<FastOrComputesAnswer<T>>,
    ) -> Result<Step<T>> {
        Ok(match f(phase)? {
            FastOrComputesAnswer::Done(t) => Step::Done(t),
            FastOrComputesAnswer::NeedsComputation if phase.scan().is_none() => {
                Step::NeedsComputation
            }
            // The second phase does not ask again: it is already a computation.
            FastOrComputesAnswer::NeedsComputation => {
                return Err(crate::error::Error::internal(
                    "an escalating read asked to escalate in its second phase",
                ));
            }
        })
    }
}

/// The class of a query whose form is chosen by its validated input:
/// `type Speed = DependsOnParams<Self>`, and the query implements [`SpeedOf`]. Its `execute` gets
/// the [`Phase`] of the chosen form.
pub struct DependsOnParams<Q: SpeedOf>(std::marker::PhantomData<fn() -> Q>);

/// How a [`DependsOnParams`] query chooses its form from the validated input.
pub trait SpeedOf: Send + Sync + 'static {
    /// The input of the query (the same type as [`Query::Input`]).
    type Input: 'static;
    /// The rule of the choice in one Ukrainian sentence (`x-speedRule`): which params make the call
    /// fast.
    const RULE: &'static str;
    fn speed_of(input: &Self::Input) -> ReadClass;
}

impl<Q: SpeedOf> sealed::Class for DependsOnParams<Q> {}

impl<Q: SpeedOf> SpeedClass for DependsOnParams<Q> {
    type Reads<'c> = Phase<'c>;
    type Out<T> = T;
    const SPEED: Speed = Speed::DependsOnParams;
    const RULE: Option<&'static str> = Some(Q::RULE);
    fn pool(input: &dyn Any) -> ReadClass {
        match input.downcast_ref::<Q::Input>() {
            Some(input) => Q::speed_of(input),
            // The bridge passes the query's own input; any other input counts as a computation.
            None => ReadClass::SlowOnLargeData,
        }
    }
    fn run<'c, T>(
        phase: &'c Phase<'c>,
        f: impl FnOnce(&'c Phase<'c>) -> Result<T>,
    ) -> Result<Step<T>> {
        f(phase).map(Step::Done)
    }
}

/// What a read gives besides its answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Receipt {
    /// Nothing: the read never touches the writer.
    #[default]
    None,
    /// A file, such as a printed form or a report in PDF or XLSX ([`Export`]). When it contains
    /// personal data (`Manifest::personal_data`), a short service write records the export in the
    /// journal after the read and before the file is returned (Типовий порядок обробки персональних
    /// даних № 1/02-14, п. 3.11).
    File(Export),
}

impl Receipt {
    /// The export, if the receipt is a file.
    pub const fn export(self) -> Option<Export> {
        match self {
            Receipt::None => None,
            Receipt::File(e) => Some(e),
        }
    }
}

/// A method that only reads (see the module docs): its `execute` gets the reads of its class
/// ([`SpeedClass`]) and never a write context, so it runs on a reader and never takes the writer.
/// Its descriptive constants are the same as in [`super::Command`].
pub trait Query: Send + Sync + 'static {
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
    /// Params that name stored objects by id and that the query itself **filters** by the caller's
    /// access, so the dispatcher does not reject them (`doc.list {ids}` leaves out a document of a
    /// type the caller may not read). Every other param that names a document or a catalog item
    /// requires `READ` / `CHOOSE` access to it (`access::check::param_refs`).
    const FILTERED_REFS: &'static [&'static str] = &[];
    /// What the read gives besides its answer: [`Receipt::File`] for a file.
    const RECEIPT: Receipt = Receipt::None;
    /// The speed of the query (`x-speed`, see the module docs). No default: every query declares
    /// it.
    type Speed: SpeedClass;
    type Input: Validate + 'static;
    type Output: Serialize;

    fn execute<'c>(
        &self,
        input: Self::Input,
        ctx: &'c <Self::Speed as SpeedClass>::Reads<'c>,
    ) -> Result<<Self::Speed as SpeedClass>::Out<Self::Output>>;

    /// The tables of the result for `rpc.discover`.
    fn output() -> Option<OutputSchema> {
        None
    }

    /// The JSON Schema of the result.
    fn result_schema() -> Option<Value> {
        None
    }
}

/// Runs the query `q` with `input` in phase `phase` (used by the registry bridge). Returns the
/// answer, or [`Step::NeedsComputation`] when a [`FastOrComputes`] query asks for the second phase.
#[doc(hidden)]
pub fn run_query<'c, Q: Query>(
    q: &Q,
    input: Q::Input,
    phase: &'c Phase<'c>,
) -> Result<Step<Value>> {
    let step = <Q::Speed as SpeedClass>::run(phase, |reads| q.execute(input, reads))?;
    Ok(match step {
        Step::Done(out) => Step::Done(serde_json::to_value(out)?),
        Step::NeedsComputation => Step::NeedsComputation,
    })
}
