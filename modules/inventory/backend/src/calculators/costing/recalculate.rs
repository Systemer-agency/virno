//! Full recalculation of the cost of an organization from a given moment
//! (`inventory.costing.recalculate`, the closing step `inventory.costing_check`): every key is
//! replayed from scratch.

use engine::prelude::*;
use schemars::JsonSchema;

use super::run::{CostingRun, Mode};
use engine::stock::store::{self, Layouts};

use crate::queries::costing_checkpoints as checkpoints;

engine::receipt! {
    /// Result of a full recalculation: the receipt of `inventory.costing.recalculate`.
    #[derive(Copy, PartialEq, Eq, Default, JsonSchema)]
    #[schemars(rename = "InventoryRecalcSummary")]
    pub struct RecalcSummary {
        /// Number of keys recalculated (place × item of every valued register).
        pub keys: usize,
        /// Costing requests whose movements and entries were rewritten (plus removed stale rows).
        pub changed_entries: usize,
    }
}

/// Full recalculation of an organization from `from`: every key is replayed from scratch,
/// checkpoints are rebuilt and the derived rows from `from` on are rewritten where they differ.
///
/// `tx` is the context of the calculator `inventory.costing` ([`engine::DerivedTx`]): a use case gets it
/// through `WriteCtx::derived`.
pub fn recalculate(tx: &mut DerivedTx<'_, '_>, org: &Id, from: Moment) -> Result<RecalcSummary> {
    let read = tx.read();
    let layouts = Layouts::of(read.app())?;
    let keys = checkpoints::all_keys(&read, &layouts, org)?;
    let mut removed = 0;
    for (recorder, line) in store::orphan_derived(&read, org, from)? {
        tx.delete_movements(&recorder, Some(line))?;
        tx.delete_gl_entries(&recorder, Some(line))?;
        removed += 1;
    }
    let mut run = CostingRun::new(tx, *org, Mode::Full)?;
    for key in &keys {
        run.enqueue(key.clone(), from);
    }
    run.run()?;
    Ok(RecalcSummary {
        keys: run.keys.len(),
        changed_entries: run.changed + removed,
    })
}
