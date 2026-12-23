//! Rule templates: a rule declared as data instead of a hand-written `impl Invariant`. A template
//! is built when at least three rules of the catalogue need it. Every template is a
//! constant-constructible declaration with a builder
//! (`pub const RULE: Bounded = Bounded::state(…).bounds(&[…]).meta(…);`, registered with
//! `app.invariant(RULE)`): the code, the name and the norm, what the template judges, the text of a
//! finding, its cause and fix, the metadata ([`super::RuleMeta`]: gate, outcome, norms, cases) and,
//! for a rule written before the template, `finish`, which keeps the key and the figures of its
//! findings in their old form.
//!
//! * [`balance_sign`]: Т2 `BalanceSign` (with Т8 `ZeroAfterStep` and the bound of Т4 by another
//!   group), the side of a balance at a moment;
//! * [`bounded`]: Т4 `Bounded`, `A ≤ k × B` (or `≥`) of two aggregates under the same key, the
//!   multiplier a dated norm, at the owner's moments or for a document;
//! * [`rate_times_base`]: Т5 `RateTimesBase`, an amount of a register is its base × a rate;
//!   [`rate_by_key`] is its state mode, the sums of a key over every document;
//! * [`coverage`]: Т6 `CoverageByDeadline`, every event is covered by its deadline; [`covers`] is
//!   its mode `Covers` without a deadline: the consequences of a basis do not cover more than the
//!   basis, by key (judged at the write, against the state before the transaction);
//! * [`lifecycle`]: Т7 `Lifecycle`, an object of a catalog moves as its state allows;
//! * [`form_line`]: Т9 `FormLine`, lines of a form against the books and other forms, and the gate
//!   of the filing;
//! * [`recompute_doc`]: Т10 `Recompute` for documents, a dry run of the repost writes the recorded
//!   rows (for closing steps see `engine::closing::StepRecompute`);
//! * [`norm_present`]: Т11 `NormPresent`, what an operation needs is defined on its date;
//! * [`doc_totals_mirror`]: Т12 `DocTotalsMirror`, movements of a register = a total of the
//!   document;
//! * [`shared`]: a value computed once per check for several rules (the statements of a reporting
//!   date for Т9, the dry run of a closed month or of a document for Т10).

pub mod balance_sign;
pub mod bounded;
pub mod coverage;
pub mod covers;
pub mod doc_totals_mirror;
pub mod form_line;
pub mod lifecycle;
pub mod norm_present;
pub mod rate_by_key;
pub mod rate_times_base;
pub mod recompute_doc;
pub mod shared;

pub use balance_sign::{Allowed, BalanceSign, By, Moments, SignBreach, SignMoment};
pub use bounded::{
    Aggregate, BookSide, Bound, BoundBreach, Bounded, Factor, Relation, Since, Unkeyed,
};
pub use coverage::{CoverageByDeadline, Deadline, Event, ReportFrom, Uncovered};
pub use covers::{BasisRef, Claim, CoverKey, Covers, Excess, Judged, Offer, Parts, Share};
pub use doc_totals_mirror::{Compare, DocTotalsMirror, Total, TotalsBreach};
pub use form_line::{
    Filing, FormLine, FormSource, LineBreach, LineCheck, LineRelation, Span, Term,
};
pub use lifecycle::{Direction, Lifecycle, Moved, Permit, State, Through};
pub use norm_present::{Absent, Demand, Demands, NormPresent, Presence};
pub use rate_by_key::{KeyRateBreach, KeyRateFn, KeyRateOf, RateKey, RateTimesBaseByKey};
pub use rate_times_base::{Formula, Rate, RateBreach, RateDate, RateOf, RateTimesBase, Tolerance};
pub use recompute_doc::{DocRecompute, Recomputed, Unstable, Window, recompute_document};

/// The number a template reads from a version of a norm (a rate, a multiplier, a number of days). A
/// value that is not a number is an error in the norm, not «the norm is not defined»: the rule
/// fails with it instead of silently skipping the check.
fn norm_number<T: std::str::FromStr>(
    v: &crate::platform::ledger::norms::NormVersion,
) -> crate::error::Result<T> {
    v.value.trim().parse::<T>().map_err(|_| {
        crate::error::Error::internal(format!(
            "норма «{}» з {} має значення «{}», яке не є числом",
            v.code, v.valid_from, v.value
        ))
    })
}
