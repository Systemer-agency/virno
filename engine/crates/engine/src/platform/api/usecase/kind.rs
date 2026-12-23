//! The kind of a method (`x-kind`): what the backend does with a call. Rust and `rpc.discover` use
//! the same names ([`MethodKind::code`], [`MethodKind::explain`]).

use super::Effect;

/// The kind of a method: [`super::Query`], [`super::Command`], [`super::Job`], [`super::Admin`].
///
/// The code is `x-kind` of the method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
pub enum MethodKind {
    /// Only reads, changes nothing (`x-effect: NONE`); has `x-speed`.
    #[value(code = "QUERY")]
    Query,
    /// A short change of the data with a receipt (`x-receipt`).
    #[value(code = "COMMAND")]
    Command,
    /// A long operation in the background: a change, or a computation in parts that keeps nothing
    /// (`x-effect: NONE`). It is a task with progress that resumes after an interruption.
    #[value(code = "JOB")]
    Job,
    /// The database or the server as a whole (`x-effect: ADMIN`).
    #[value(code = "ADMIN")]
    Admin,
}

impl MethodKind {
    /// The method kind by what it changes: a query if it changes nothing (or a job, if run in parts
    /// as a task), an admin method if it changes the database or the server as a whole, otherwise a
    /// command, or a job if it is long. Engine and server methods share this rule, so `x-kind` and
    /// `x-effect` never disagree.
    pub const fn of(effect: Effect, job: bool) -> MethodKind {
        match effect {
            // A computation in parts (`Computation`): a long operation that keeps nothing.
            Effect::None if job => MethodKind::Job,
            Effect::None => MethodKind::Query,
            Effect::Admin => MethodKind::Admin,
            Effect::Preferences
            | Effect::Data
            | Effect::Ledger
            | Effect::Reporting
            | Effect::Access
            | Effect::External => {
                if job {
                    MethodKind::Job
                } else {
                    MethodKind::Command
                }
            }
        }
    }

    /// A short Ukrainian explanation of the code for `rpc.discover`.
    pub const fn explain(self) -> &'static str {
        match self {
            MethodKind::Query => "Лише читає, нічого не змінює; швидкість — у x-speed",
            MethodKind::Command => "Коротка зміна даних; повертає квитанцію (x-receipt)",
            MethodKind::Job => {
                "Довга операція у фоні (зміна або обчислення частинами): повертає задачу, хід — job.get, продовжується після обриву"
            }
            MethodKind::Admin => "Дія над базою або сервером цілком; агентам недоступно",
        }
    }
}
