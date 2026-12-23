//! The writer of the books and the tokens that open it. The book rows (`led_core_*`) are written
//! only through [`LedgerWriter`], and a [`LedgerWriter`] is opened only with a token: that of the
//! posting pipeline (`document::posting::PostingCap`) or of the derived writer
//! (`ledger::derived::DerivedCap`). Each token has a private constructor in the module that holds
//! it, so nothing else in the crate can create one. The compiler guards the entry points of the
//! writer, and the lint `ledger-writes` keeps raw SQL over the books inside this module (inside the
//! crate `engine` a raw statement is caught by the lint, not by the compiler).

use kernel::Id;

use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::platform::ledger::source::MovementSource;
use crate::{Chart, CostingRequest, GlEntry, Recorder, RegMovement};

mod sealed {
    /// Only the tokens of this module's list open the writer of the books.
    pub trait Token {}
}

/// A token that opens the writer of the books ([`WriteCtx::ledger`]). The list is closed: the
/// posting pipeline, the derived writer, the trial of a closing step, the ledger's own writers and
/// the tests.
pub trait LedgerCap: sealed::Token {}

impl sealed::Token for crate::platform::document::posting::PostingCap {}
impl LedgerCap for crate::platform::document::posting::PostingCap {}
impl sealed::Token for crate::platform::ledger::derived::DerivedCap {}
impl LedgerCap for crate::platform::ledger::derived::DerivedCap {}
impl sealed::Token for crate::platform::closing::TrialCap {}
impl LedgerCap for crate::platform::closing::TrialCap {}
impl sealed::Token for BooksCap {}
impl LedgerCap for BooksCap {}
#[cfg(any(test, feature = "test-stubs"))]
impl sealed::Token for TestCap {}
#[cfg(any(test, feature = "test-stubs"))]
impl LedgerCap for TestCap {}

/// The token of the ledger's own writers (`platform::ledger`: opening balances, replacing a
/// reference in the rows of a document), created only inside the ledger.
pub struct BooksCap(());

impl BooksCap {
    /// The token of the ledger's own writers (`platform::ledger` only).
    pub(in crate::platform::ledger) fn new() -> Self {
        BooksCap(())
    }
}

/// The token for test code (`accounting::testing`): built only with the feature `test-stubs`, so no
/// release can reach it.
#[cfg(any(test, feature = "test-stubs"))]
#[derive(Default)]
pub struct TestCap(());

#[cfg(any(test, feature = "test-stubs"))]
impl TestCap {
    /// The token of a test.
    pub fn new() -> Self {
        TestCap(())
    }
}

/// The writer of the books within a transaction. Its methods write every row of
/// `led_core_gl_entries`, `led_core_reg_movements`, `led_core_costing_requests` and the other book
/// tables, and each notes the change (`Entries` / `Movements(<register>)` of the organization from
/// the date of the row) in the events of the transaction.
pub struct LedgerWriter<'c, 'a> {
    ctx: &'c mut WriteCtx<'a>,
}

impl<'a> WriteCtx<'a> {
    /// Opens the writer of the books with the token `cap` ([`LedgerCap`]).
    pub fn ledger<'c>(&'c mut self, _cap: &impl LedgerCap) -> LedgerWriter<'c, 'a> {
        LedgerWriter { ctx: self }
    }
}

impl LedgerWriter<'_, '_> {
    /// The author of the rows that a writer of `source` writes for `recorder`
    /// ([`WriteCtx::writer_author`]): the module of the calculator or closing step of the source,
    /// otherwise of the document type.
    pub(crate) fn author(&mut self, recorder: &Id, source: &str) -> Result<super::Author> {
        self.ctx.writer_author(recorder, source)
    }

    /// Inserts an entry of `source` written by `author`, validated against the chart (an empty
    /// entry is skipped and gives `None`), and notes the change to the organization's entries from
    /// its date.
    pub(crate) fn insert_gl_entry(
        &mut self,
        recorder: &Recorder,
        source: &MovementSource,
        e: &GlEntry,
        chart: &Chart,
        author: super::Author,
    ) -> Result<Option<i64>> {
        self.ctx.insert_gl_entry(recorder, source, e, chart, author)
    }

    /// Deletes the entries of a recorder (of one source and/or line).
    pub(crate) fn delete_gl_entries(
        &mut self,
        recorder_id: &Id,
        source: Option<&MovementSource>,
        line_no: Option<i64>,
    ) -> Result<usize> {
        self.ctx
            .delete_gl_entries(recorder_id, source.map(MovementSource::as_str), line_no)
    }

    /// Inserts one movement of a register written by `author` (validated against its
    /// definition).
    pub(crate) fn insert_movement(
        &mut self,
        recorder: &Recorder,
        source: &MovementSource,
        m: &RegMovement,
        author: super::Author,
    ) -> Result<i64> {
        self.ctx.insert_movement(recorder, source, m, author)
    }

    /// Deletes the movements of a recorder (of one source and/or line).
    pub(crate) fn delete_movements(
        &mut self,
        recorder_id: &Id,
        source: Option<&MovementSource>,
        line_no: Option<i64>,
    ) -> Result<usize> {
        self.ctx
            .delete_movements(recorder_id, source.map(MovementSource::as_str), line_no)
    }

    /// [`Self::delete_movements`], the keys marked dirty by the engine (`by_engine`: the cancel
    /// of a posting).
    pub(crate) fn delete_movements_marked(
        &mut self,
        recorder_id: &Id,
        source: Option<&MovementSource>,
        line_no: Option<i64>,
        by_engine: bool,
    ) -> Result<usize> {
        self.ctx.delete_movements_marked(
            recorder_id,
            source.map(MovementSource::as_str),
            line_no,
            by_engine,
        )
    }

    /// Deletes the movements of one line of one register of a recorder's `source`.
    pub(crate) fn delete_register_line(
        &mut self,
        recorder_id: &Id,
        source: &MovementSource,
        line_no: i64,
        register: &str,
    ) -> Result<usize> {
        self.ctx
            .delete_register_line(recorder_id, source, line_no, register)
    }

    /// Stores a costing request of a document.
    pub(crate) fn insert_costing_request(
        &mut self,
        recorder: &Recorder,
        req: &CostingRequest,
    ) -> Result<i64> {
        self.ctx.insert_costing_request(recorder, req)
    }

    /// Deletes the costing requests of a document.
    pub(crate) fn delete_costing_requests(&mut self, recorder_id: &Id) -> Result<usize> {
        self.ctx.delete_costing_requests(recorder_id)
    }
}
