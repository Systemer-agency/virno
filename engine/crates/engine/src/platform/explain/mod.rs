//! Explanations of calculations: the platform part between the trace builder ([`kernel::trace`])
//! and the API.
//!
//! * **Collecting.** A calculation of a document builds its numbers with a [`Calc`] and hands the
//!   trace of a number to the context's collector: `ctx.explain().put(subject, trace)`
//!   ([`Explain`]). The collector is on only where the platform records: the recalculation of
//!   `doc.save` ([`Origin::Recalc`]) and the hook [`DocumentType::explain_filled`]
//!   ([`Origin::Fill`]). Everywhere else (`doc.recalculate`, `doc.new`, `doc.copy`, a check of the
//!   errors of a save, a posting) `ctx.explain().calc()` is [`Calc::off`] and `put` keeps nothing,
//!   so the same code costs nothing there.
//! * **Storing** ([`store`]). A version of a document has a set of explanations: the subjects
//!   ([`Subject`]) with the rule, the result and the trace, whose body is stored once by the hash
//!   of its canonical JSON. A version computed anew has a `COMPUTED` set; a version whose body did
//!   not change (`doc.post`, `doc.unpost`, `doc.markDeleted`, a repost, a save that gives the same
//!   subjects) carries the set of the version it was computed in (`CARRIED`). A version without a
//!   set has no explanation, which is normal for a document of a type no rule explains and for the
//!   versions written before a module started tracing.
//! * **Checking** ([`reconcile`]). Before a set is written every trace is checked: the rule is
//!   registered, the tree gives its result ([`kernel::trace::Trace::verify`]), the trace fits the
//!   budget, and its result is the value of the document at its address. A trace of the
//!   recalculation that does not agree is a defect of the program ([`ExplainPolicy`]). A trace of a
//!   filled value that does not agree is stored as [`ItemState::NotReproduced`] with the number the
//!   calculation would give (the value was changed by hand, or the data changed after the filling).
//! * **The registry of calculation rules** ([`rules`]): what the API adds to a trace when it is
//!   read (names, norms, parameters, options of the policy). A module registers its rules with a
//!   contribution to the point [`rules::CalcRules`].
//!
//! # A module explains a number
//!
//! ```
//! use engine::explain::{CalcRule, CalcRules, Subject};
//! use engine::Basis;
//! use engine::prelude::*;
//! use kernel::trace::{Source, Unit};
//!
//! /// The recalculation of a document: the tax of every line, rounded to the kopeck.
//! fn recalc(ctx: &ReadCtx<'_>, doc: &mut Document) -> engine::Result<()> {
//!     let rate = doc.header.get_amount("rate")?.decimal() / Decimal::from(100);
//!     for i in 0..doc.rows("lines").len() {
//!         let mut c = ctx.explain().calc(); // `Calc::on()` only when the platform records
//!         let base = c.amount("base", doc.rows("lines")[i].get_amount("amount")?, || {
//!             Source::field(format!("lines/{i}/amount"))
//!         });
//!         let r = c.rate("rate", rate, || Source::field("rate"));
//!         let tax = c.mul(&base, &r);
//!         let tax = c.money(&tax);
//!         doc.rows_mut("lines")[i].put("tax", tax.amount());
//!         ctx.explain()
//!             .put(|| Subject::cell("lines", i, "tax"), c.finish("test.tax", &tax));
//!     }
//!     Ok(())
//! }
//!
//! /// The registration of the rule, next to the document type.
//! fn register(m: &mut engine::app::ModuleBuilder<'_>) {
//!     m.contribute::<CalcRules>(
//!         CalcRule::new("test.tax", "Податок рядка")
//!             .norm(Basis::new("ПКУ", "п. 167.1"))
//!             .operand("base", "Сума рядка", Unit::Money)
//!             .operand("rate", "Ставка", Unit::Rate)
//!             .subject("test_doc", "field:lines/*/tax")
//! ,
//!     );
//! }
//! # let _ = (recalc, register);
//! ```
//!
//! [`DocumentType::explain_filled`]: crate::document::DocumentType::explain_filled

pub mod inventory;
pub mod port;
pub mod reconcile;
pub(crate) mod record;
pub mod rules;
pub mod store;
pub mod subject;
pub mod text;

use std::cell::RefCell;

use kernel::trace::{Calc, Trace};
use serde::{Deserialize, Serialize};

pub use port::{CHECKED, Explanations, present_norm, presented};
pub use reconcile::{Agreement, SetProblem, SetProblemKind, Target};
pub use rules::{
    CalcRule, CalcRuleRegistry, CalcRules, ExplainPolicy, NormOfKind, OperandDef, ReasonDef,
    RuleNorm, RuleSubject, TableDef, Tone,
};
pub use store::{ExplanationItem, ExplanationSet, Lookup};
pub use subject::{Subject, SubjectKind, SubjectPattern};

/// The rule of the books under whose code a defect of an explanation is reported
/// (`WriteCtx::write_rule_violation`): a trace of the recalculation that does not agree with the
/// document, an unknown rule, a trace over the budget. If no layer registers the rule, a defect
/// under [`ExplainPolicy::Record`] only drops the trace and logs a warning.
pub const EXPLANATION_RULE: &str = "engine.explanation_matches_document";

/// Where a trace was recorded.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
    crate::CodeEnum,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Origin {
    /// The recalculation of `doc.save` ([`crate::document::DocumentType::fill`]).
    #[value(code = "RECALC")]
    Recalc,
    /// The values a command of the form filled, traced again on saving
    /// ([`crate::document::DocumentType::explain_filled`]).
    #[value(code = "FILL")]
    Fill,
    /// The posting and the calculators.
    #[value(code = "POST")]
    Post,
    /// The closing steps.
    #[value(code = "STEP")]
    Step,
}

/// The state of a subject in a set.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
    crate::CodeEnum,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ItemState {
    /// The trace explains the value of the document.
    #[value(code = "EXPLAINED")]
    Explained,
    /// A filled value that the calculation does not reproduce: it was changed by hand, or the data
    /// changed after the filling. The item keeps the number the calculation gives.
    #[value(code = "NOT_REPRODUCED")]
    NotReproduced,
}

/// The state of a version's set.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
    crate::CodeEnum,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SetState {
    /// Computed in this version.
    #[value(code = "COMPUTED")]
    Computed,
    /// Carried over from an earlier version (`calcVersion`): the body of the document did not
    /// change, or the calculation gave the same subjects.
    #[value(code = "CARRIED")]
    Carried,
}

/// One trace handed to the collector.
#[derive(Debug, Clone)]
pub(crate) struct Collected {
    /// The address as the module gave it.
    pub subject: Subject,
    pub trace: Trace,
}

/// Collects the traces of one pass of a calculation ([`Origin`]). It lives on the stack of the
/// platform call that records, and code reaches it through the context ([`Explain`]).
pub struct ExplainSink {
    origin: Origin,
    items: RefCell<Vec<Collected>>,
}

impl ExplainSink {
    /// A collector for the traces of `origin`.
    pub fn new(origin: Origin) -> Self {
        ExplainSink {
            origin,
            items: RefCell::new(Vec::new()),
        }
    }

    pub fn origin(&self) -> Origin {
        self.origin
    }

    /// The number of traces collected so far.
    pub fn len(&self) -> usize {
        self.items.borrow().len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.borrow().is_empty()
    }

    /// The traces collected, in the order they came.
    pub(crate) fn take(&self) -> Vec<Collected> {
        std::mem::take(&mut self.items.borrow_mut())
    }
}

/// The address of a subject for [`Explain::put`]: a [`Subject`], or a closure that makes it
/// (called only when the collector is on).
pub trait IntoSubject {
    fn into_subject(self) -> Subject;
}

impl IntoSubject for Subject {
    fn into_subject(self) -> Subject {
        self
    }
}

impl<F: FnOnce() -> Subject> IntoSubject for F {
    fn into_subject(self) -> Subject {
        self()
    }
}

/// The collector of a context (`ctx.explain()`): on during the passes the platform records,
/// off everywhere else. `Copy`, so a calculation passes it on freely.
#[derive(Clone, Copy, Default)]
pub struct Explain<'a>(Option<&'a ExplainSink>);

impl<'a> Explain<'a> {
    /// A collector that keeps nothing.
    pub const OFF: Explain<'static> = Explain(None);

    pub(crate) fn of(sink: Option<&'a ExplainSink>) -> Self {
        Explain(sink)
    }

    /// Whether traces are being recorded now.
    pub fn is_on(&self) -> bool {
        self.0.is_some()
    }

    /// The pass that records, or `None` when recording is off.
    pub fn origin(&self) -> Option<Origin> {
        self.0.map(ExplainSink::origin)
    }

    /// A builder for one number: [`Calc::on`] when the traces are recorded, otherwise [`Calc::off`]
    /// (the same numbers, nothing allocated).
    pub fn calc(&self) -> Calc {
        if self.is_on() {
            Calc::on()
        } else {
            Calc::off()
        }
    }

    /// The number of traces kept so far (0 when off). With [`Self::rollback`], a calculation drops
    /// the traces of a trial it does not keep (a document that keeps its sums).
    pub fn mark(&self) -> usize {
        match self.0 {
            Some(sink) => sink.items.borrow().len(),
            // off: nothing is kept, so the mark is zero
            None => 0,
        }
    }

    /// Drops the traces kept after `mark` ([`Self::mark`]).
    pub fn rollback(&self, mark: usize) {
        if let Some(sink) = self.0 {
            sink.items.borrow_mut().truncate(mark);
        }
    }

    /// Keeps the trace of the value at `subject`. Nothing is kept for `None` (the builder was off)
    /// or when the collector is off; the closure of the address is not called then.
    pub fn put(&self, subject: impl IntoSubject, trace: Option<Trace>) {
        let (Some(sink), Some(trace)) = (self.0, trace) else {
            return;
        };
        sink.items.borrow_mut().push(Collected {
            subject: subject.into_subject(),
            trace,
        });
    }
}
