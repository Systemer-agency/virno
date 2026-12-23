//! The marks of the input classes of an artifact at the «база + дата» level: the part of the key
//! that says its input has not changed. **The contract for the folds** (the class marks
//! `drv_core_change_marks`):
//!
//! * an artifact declares the classes it reads ([`ChangeClass`], `Artifact::CLASSES`);
//! * [`ClassMarks::class_mark`] gives a text that **changes whenever a row of a declared class was
//!   committed** since. It is monotone: an equal mark means equal input, while a different one may
//!   also appear without a change in input (the only possible error is an extra computation);
//! * the property `conditional_reads_are_honest` (`tests/it/artifacts.rs`): a cached response is
//!   returned only when the full computation gives the same bytes, after every step, across
//!   midnight and after the database is replaced. It must stay green when the source changes.
//!
//! The only source now is [`FeedMarks`]: the highest `seq` the change feed has ever issued
//! (`sqlite_sequence` of `sys_core_change_feed`, `AUTOINCREMENT`: never reused and not lowered by
//! the purge) and the count of committed calls that changed rows without naming a change
//! (`change_feed::UNDECLARED`, written by the seal of the call, so a write moves the mark whatever
//! it declared). It does not tell the classes apart (every committed change of the database moves
//! it), because the entities of the feed are open strings of the modules (`inventory.costing`,
//! `statements` …): a list of entities per class would miss a change from a module that names a new
//! one. For what the feed does not see (the seeding of the demo data, `App::is_seeding_method`),
//! the server forgets artifacts with `App::forget_base_artifacts`. The folds are to replace
//! [`FeedMarks`] with the marks of the declared classes, with no change to the artifacts or the
//! client.

use rusqlite::OptionalExtension;

use crate::ctx::ReadCtx;
use crate::error::Result;

/// An input class of a database artifact: what it reads. The mark classes (`drv_core_change_marks`)
/// map onto these.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChangeClass {
    /// The entries of the books and their totals (documents posted or not, the closing).
    Books,
    /// The documents as a list: which exist, of which type, their state.
    Documents,
    /// The database's chart of accounts.
    Accounts,
    /// The organizations and their profile (the tax status, the activities).
    Organizations,
    /// The saved variants of the reports and their places in the menu.
    ReportVariants,
    /// The roles and the permissions.
    Access,
}

impl ChangeClass {
    /// The class name (used in keys and logs).
    pub fn code(self) -> &'static str {
        match self {
            ChangeClass::Books => "books",
            ChangeClass::Documents => "documents",
            ChangeClass::Accounts => "accounts",
            ChangeClass::Organizations => "organizations",
            ChangeClass::ReportVariants => "reportVariants",
            ChangeClass::Access => "access",
        }
    }
}

/// The source of the class marks (see the module documentation for its contract).
pub trait ClassMarks: Send + Sync {
    /// The mark of `classes` in the database of `ctx`: it stays equal while none of them has
    /// changed.
    fn class_mark(&self, ctx: &ReadCtx<'_>, classes: &[ChangeClass]) -> Result<String>;
}

/// Marks from the change feed: one mark shared by all classes (see the module documentation).
#[derive(Debug, Default, Clone, Copy)]
pub struct FeedMarks;

impl ClassMarks for FeedMarks {
    fn class_mark(&self, ctx: &ReadCtx<'_>, _classes: &[ChangeClass]) -> Result<String> {
        let seq: Option<i64> = ctx
            .conn()
            .prepare_cached("SELECT seq FROM sqlite_sequence WHERE name = 'sys_core_change_feed'")?
            .query_row([], |r| r.get(0))
            .optional()?;
        let undeclared = crate::platform::change_feed::undeclared(ctx.conn())?;
        // saturate: no change has ever been recorded. `sqlite_sequence` has no row for the feed
        // until its first insert, and the mark of a database without changes is 0
        Ok(format!("f{}.{undeclared}", seq.unwrap_or(0)))
    }
}
