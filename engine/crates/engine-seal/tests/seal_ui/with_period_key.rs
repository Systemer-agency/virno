//! A module tries to open a closed period for its own writes (`WriteCtx::with_period_key` belongs
//! to the closing run and the verification, inside the engine).
fn backdate(tx: &mut engine::WriteCtx<'_>, org: engine::kernel::Id) -> engine::Result<()> {
    let day = engine::kernel::parse_date("2026-01-01")?;
    tx.with_period_key(engine::PeriodKey::closing_run(org, day), |_tx| Ok(()))
}

fn main() {
    let _ = backdate;
}
