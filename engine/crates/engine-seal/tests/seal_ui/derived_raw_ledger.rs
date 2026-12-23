//! A calculator tries to use the write API of the books beyond its context: a costing request of a
//! document, the removal of every row of a recorder, the write context itself. `DerivedTx` provides
//! none of them; the write context under it is the engine's (`engine::testing::derived_raw` only
//! with the test features).
use engine::prelude::*;

fn escape(tx: &mut DerivedTx<'_, '_>, rec: &Recorder, req: &CostingRequest) -> Result<()> {
    tx.insert_costing_request(rec, req)?;
    tx.clear_movements(&rec.id())?;
    let _ = engine::testing::derived_raw(tx);
    let raw: &mut WriteCtx<'_> = tx;
    raw.run_calculators()
}

fn main() {
    let _ = escape;
}
