//! A calculator tries to write a row of another source (the document's own `primary`) through its
//! context. `DerivedTx` takes no source parameter: every row it writes or deletes has the source of
//! the calculator.
use engine::prelude::*;

fn forge(
    tx: &mut DerivedTx<'_, '_>,
    rec: &Recorder,
    m: &RegMovement,
    e: &GlEntry,
    chart: &Chart,
) -> Result<()> {
    tx.insert_movement(rec, "primary", m)?;
    tx.insert_gl_entry(rec, "primary", e, chart)?;
    let primary: Option<&str> = Some("primary");
    tx.delete_movements(&rec.id(), primary, None)?;
    tx.write_movements(rec, "primary", MovementSet::new())?;
    Ok(())
}

fn main() {
    let _ = forge;
}
