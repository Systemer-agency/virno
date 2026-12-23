//! What a review reads with: [`ReviewCtx`] over the context of the rule check ([`CheckCtx`], with
//! the same memos of month-end balances and names), and what it looks at ([`ReviewScope`]).

use chrono::NaiveDate;
use kernel::Id;

use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::platform::integrity::CheckCtx;

/// The context of one review call, shared by every check of it; nothing is kept between calls.
pub struct ReviewCtx<'a> {
    check: CheckCtx<'a>,
    /// One code of a check of the core to count (`review.remark.get`).
    only: Option<String>,
    /// The module of the running check (set by the run before each check): a check shows only the
    /// rejections of its own module's rules ([`ReviewCtx::refusals`]).
    owner: std::cell::RefCell<String>,
}

impl<'a> ReviewCtx<'a> {
    pub(crate) fn new(read: ReadCtx<'a>) -> Result<Self> {
        Ok(ReviewCtx {
            check: CheckCtx::new(read)?,
            only: None,
            owner: std::cell::RefCell::new(String::new()),
        })
    }

    /// Records that the check of `owner` is now running.
    pub(crate) fn running(&self, owner: &str) {
        *self.owner.borrow_mut() = owner.to_string();
    }

    /// The module of the running check.
    pub(crate) fn owner(&self) -> String {
        self.owner.borrow().clone()
    }

    /// The context counting only the code `code` of an adapter of the core.
    pub(crate) fn only(mut self, code: Option<&str>) -> Self {
        self.only = code.map(str::to_string);
        self
    }

    /// Whether an adapter of the core counts the code `code` in this call.
    pub(crate) fn wants(&self, code: &str) -> bool {
        self.only.as_deref().is_none_or(|c| c == code)
    }

    /// Read access to the database (a review only reads; a write is rejected).
    pub fn read(&self) -> ReadCtx<'a> {
        self.check.read
    }

    /// The context of the rule check (month-end account balances, names, the memo of one call).
    pub fn check(&self) -> &CheckCtx<'a> {
        &self.check
    }

    /// The business date.
    pub fn today(&self) -> NaiveDate {
        self.check.read.today()
    }

    /// What the approval (`Gate::Approve`) would reject now for the organization of `scope` at the
    /// end of its period: the blocking findings of the state rules of the books **of the running
    /// check's module** with that gate, evaluated by the core as the approval evaluates them (the
    /// only `ERROR` of a module's review). Neither another gate nor the rules of another module are
    /// included: seeing the rules of the books takes `special:audit`, so a review shows only the
    /// rejections of its own approval under its own right.
    pub fn refusals(&self, scope: &ReviewScope) -> Result<Vec<super::Refusal>> {
        super::sources::rules::refusals(self, scope, &self.owner())
    }
}

/// What a review looks at: an organization and a period (both ends inclusive), on the business
/// date `today`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviewScope {
    pub org: Id,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub today: NaiveDate,
}
