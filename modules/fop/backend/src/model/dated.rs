//! The dated facts of the status of a single tax payer as types: the status of a month for the
//! fixed tax is in force, before the start of the books, or none ([`MonthStatus`]). How a new
//! status differs from the one in force before it (the rule «з першого числа кварталу») is decided
//! by one function of the core, `engine::tax_profile::rules::changes_group_or_rate`.
//!
//! A month before the start of the books is not a month without a status: the payer was on the
//! single tax then, the books just do not keep it. With `Option` a caller could skip such a month
//! silently (and the annual declaration of a payer who started the books in December would take the
//! military levy of one month only), so [`MonthStatus::BeforeStart`] is a branch every caller
//! handles by name (the facts of the opening data).
//!
//! ```compile_fail,E0004
//! use mod_fop::model::dated::MonthStatus;
//! fn due(m: MonthStatus<u32>) -> u32 {
//!     match m {
//!         MonthStatus::InForce(x) => x,
//!         MonthStatus::Exempt => 0,
//!     } // the months before the start of the books are not handled
//! }
//! ```

use kernel::{Amount, Date, Period};

use super::status::{FopStatus, StatusReason};

/// The status of one month in a single tax payer's year.
#[derive(Debug, Clone, PartialEq)]
pub enum MonthStatus<T> {
    /// The books keep the month: its status (or what it gives).
    InForce(T),
    /// The month is before the start of the books: the timeline has no record of it, the payer
    /// was on the single tax with the status the books start with.
    BeforeStart(PreStartFacts),
    /// The month owes nothing of the kind asked about: it has no status for it (not registered,
    /// terminated, another group or the general system).
    Exempt,
}

impl<T> MonthStatus<T> {
    /// The value of a month the books keep. For a month before their start, it is what `before`
    /// makes of its facts (the caller names the branch; `None` means the month gives nothing here);
    /// for a month that owes nothing, it is `None`.
    pub fn or_before_start(self, before: impl FnOnce(PreStartFacts) -> Option<T>) -> Option<T> {
        match self {
            MonthStatus::InForce(v) => Some(v),
            MonthStatus::BeforeStart(facts) => before(facts),
            MonthStatus::Exempt => None,
        }
    }

    /// The value of a month the books keep.
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> MonthStatus<U> {
        match self {
            MonthStatus::InForce(v) => MonthStatus::InForce(f(v)),
            MonthStatus::BeforeStart(p) => MonthStatus::BeforeStart(p),
            MonthStatus::Exempt => MonthStatus::Exempt,
        }
    }
}

/// What the books know of a month before their start.
#[derive(Debug, Clone, PartialEq)]
pub struct PreStartFacts {
    pub period: Period,
    /// The first day the books keep (the status «Стан на початок ведення обліку в програмі»).
    pub books_from: Date,
    /// The status the books start with (the group and the rate before the start are the same
    /// unless the opening data say otherwise).
    pub status_at_start: FopStatus,
    /// The single tax and the levy of groups 1–2 for the month, as the opening data hold them
    /// («Вступні дані єдиного податку»); `None` means there are no opening data for the month.
    pub month: Option<PreStartMonth>,
}

/// The single tax and the military levy of groups 1–2 of a month before the start of the books,
/// as the opening data hold them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PreStartMonth {
    pub single_tax: Amount,
    pub military_levy: Amount,
}

impl PreStartFacts {
    /// The facts of `period`, if it ends before the first record of the timeline and that record is
    /// the state at the start of the books (not a state registration, before which there was no
    /// payer).
    pub fn of(period: Period, first: Option<&FopStatus>) -> Option<Self> {
        let first = first?;
        (first.reason == Some(StatusReason::Initial) && period.last_day() < first.valid_from).then(
            || PreStartFacts {
                period,
                books_from: first.valid_from,
                status_at_start: first.clone(),
                month: None,
            },
        )
    }
}
