//! A module's use case tries to write the books other than by posting its document: the movements
//! and entries of any recorder (a document of another module) with any source, the costing requests
//! and information records of a recorder, the replacement of a document's movements, a system
//! document, a catalog row bypassing its validation, an account of the chart, a trial pass, the
//! lock date and the repost of a period, the round of the calculators. A use case writes the books
//! only by posting its own documents, through its own calculator's scope (`WriteCtx::derived`) and
//! by reposting its own posted document (`WriteCtx::repost_primary`); the rest is the engine's
//! (`engine::testing::raw` only with the test features).
use engine::prelude::*;

#[allow(clippy::too_many_arguments)]
fn execute(
    ctx: &mut WriteCtx<'_>,
    foreign: &Document,
    rec: &Recorder,
    m: &RegMovement,
    e: &GlEntry,
    req: &CostingRequest,
    item: &CatalogItem,
    account: &Account,
    day: Date,
) -> Result<()> {
    let chart = ctx.chart()?;
    ctx.insert_movement(rec, "inventory.costing", m)?;
    ctx.insert_gl_entry(rec, "primary", e, &chart)?;
    ctx.write_movements(rec, "primary", MovementSet::new())?;
    ctx.replace_movements(rec, "primary", MovementSet::new())?;
    ctx.replace_changed(rec, "primary", MovementSet::new())?;
    ctx.clear_movements(&foreign.id)?;
    ctx.delete_movements(&foreign.id, Some("primary"), None)?;
    ctx.delete_gl_entries(&foreign.id, None, None)?;
    ctx.insert_costing_request(rec, req)?;
    ctx.delete_costing_requests(&foreign.id)?;
    ctx.delete_info_by_recorder(&foreign.id)?;
    ctx.update_system_document_body(&foreign.id, Row::new(), Default::default(), Row::new())?;
    ctx.insert_catalog_row(item)?;
    ctx.upsert_account(account)?;
    ctx.provisional(|_| Ok(()))?;
    ctx.set_period_lock(&foreign.org, Some(day))?;
    ctx.repost_range(&foreign.org, day, day)?;
    ctx.run_calculators()
}

fn main() {
    let _ = execute;
}
