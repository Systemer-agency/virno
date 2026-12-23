//! What the write API of the ledger keeps in a transaction for its guarantees (stages 7 and 9 of
//! the posting): the open derived writer, the changes of the controlled keys and, for a
//! verification, the digests of the recorders before their first write. A rolled back savepoint or
//! dry run drops what it added ([`LedgerTx::mark`]); commit seals the rest
//! ([`WriteCtx::seal_ledger`]).

use std::collections::BTreeMap;

use kernel::Id;

use super::derived::{ControlMove, DerivedWriter};
use super::digest::recorder_digests;
use crate::ctx::WriteCtx;
use crate::error::Result;

/// The digests by source of recorders (`super::digest`).
pub type Digests = BTreeMap<Id, BTreeMap<String, String>>;

/// See the module documentation.
#[derive(Default)]
pub(crate) struct LedgerTx {
    /// The derived writers currently open (a stack, because the write of a step runs the
    /// calculators).
    pub(crate) scopes: Vec<DerivedWriter>,
    /// The modules whose RPC methods are running (a stack, because one method can call another):
    /// the writers of a direct `set_info` (`engine.info_written_by_owner`, `info.rs`).
    pub(crate) modules: Vec<String>,
    pub(crate) moves: Vec<ControlMove>,
    /// The accounts the costing requests of a recorder name, read once per run of a
    /// calculator (`derived.rs`).
    pub(crate) requests: std::collections::HashMap<Id, Vec<String>>,
    /// The document type of every recorder a primary movement was written for, read once per
    /// transaction (`engine.movement_register_granted`, `registers.rs`).
    pub(crate) recorder_types: std::collections::HashMap<Id, String>,
    /// The digests of the recorders before their first write, while a verification captures
    /// them ([`WriteCtx::capturing`]).
    pub(crate) capture: Option<Digests>,
    /// The events of the transaction since the last seal (`writer::TxChanges`).
    pub(crate) changes: super::writer::TxChanges,
    /// What runs after the seal (`WriteCtx::after_seal`).
    pub(crate) after_seal: Vec<super::writer::AfterSeal>,
    /// The sets of dimensions inserted in this transaction, in their order: a set is inserted once,
    /// then only its key is written; a rolled back savepoint forgets those it inserted.
    pub(crate) dim_sets: Vec<crate::platform::analytics::DimSetKey>,
    /// The analytics of an organization at a date, read once per transaction by the decomposition
    /// of a side (`gl.rs`, `WriteCtx::resolve_entry`); a write of a rule forgets them all.
    pub(crate) analytics: std::collections::HashMap<
        (Id, chrono::NaiveDate),
        std::sync::Arc<crate::platform::analytics::resolve::OrgAnalytics>,
    >,
}

/// A point to roll the ledger state of a transaction back to.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LedgerMark {
    moves: usize,
    changes: super::writer::changes::TxChangesPoint,
    after_seal: usize,
    dim_sets: usize,
}

impl LedgerTx {
    pub(crate) fn mark(&self) -> LedgerMark {
        LedgerMark {
            moves: self.moves.len(),
            changes: self.changes.point(),
            after_seal: self.after_seal.len(),
            dim_sets: self.dim_sets.len(),
        }
    }

    pub(crate) fn rollback_to(&mut self, mark: LedgerMark) {
        self.moves.truncate(mark.moves);
        self.changes.rollback_to(mark.changes);
        self.after_seal.truncate(mark.after_seal);
        self.dim_sets.truncate(mark.dim_sets);
        self.analytics.clear();
    }
}

impl<'a> WriteCtx<'a> {
    /// The write API before the first write of a recorder in this transaction: keeps the
    /// digests of its rows while a verification captures them.
    pub(crate) fn capture_before_write(&mut self, recorder: &Id) -> Result<()> {
        let captured = match &self.integrity_state().ledger.capture {
            Some(c) => c.contains_key(recorder),
            None => return Ok(()),
        };
        if captured {
            return Ok(());
        }
        let digests = recorder_digests(self.conn(), recorder)?;
        if let Some(c) = self.integrity_state().ledger.capture.as_mut() {
            c.insert(*recorder, digests);
        }
        Ok(())
    }

    /// Runs `f` and returns its result with the digests of every recorder it wrote, as they
    /// were before its first write (`Calculator::verify`, `integrity.repost.start`). Meant to
    /// run inside a dry run.
    pub(crate) fn capturing<R>(
        &mut self,
        f: impl FnOnce(&mut WriteCtx<'a>) -> Result<R>,
    ) -> Result<(R, Digests)> {
        let outer = self
            .integrity_state()
            .ledger
            .capture
            .replace(Digests::new());
        let result = f(self);
        let captured = std::mem::replace(&mut self.integrity_state().ledger.capture, outer)
            .unwrap_or_default();
        Ok((result?, captured))
    }

    /// Stage 9 «seal» of the ledger at commit: the connection's fold buffer is written into the
    /// fold tables ([`super::folds`]), the changed recorders into the journal of the movements, and
    /// the changes into the counters and marks (`writer::seal`). Then whatever waits for the seal
    /// runs with its proof.
    pub(crate) fn seal_ledger(
        &mut self,
        recorders: &[Id],
        ledger: LedgerTx,
    ) -> Result<super::writer::Sealed> {
        super::folds::flush(self.conn())?;
        self.seal_journal(recorders)?;
        self.seal_changes(ledger.changes, ledger.after_seal)
    }
}
