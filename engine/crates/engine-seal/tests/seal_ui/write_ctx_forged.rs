//! Module code tries to make its own write context from the connection of the one it was given.
//! Such a context would have no module and an empty scope, so the judges of the owner of an
//! information register (`engine.info_written_by_owner`), of a calculator's scope and of a closing
//! step's outcome would see a «code without a module» and stay silent. Only the platform makes a
//! write context: the dispatcher (as the module of the method), `App::init` (a seeder as its
//! module), `App::write_as_module` (the composition root, with `&mut Connection`) and the test
//! harness.
use engine::prelude::*;

fn from_a_read(ctx: &ReadCtx<'_>) -> Result<()> {
    let mut tx = WriteCtx::new(ctx.app(), ctx.conn());
    tx.notify(engine::audit::AuditEntity::Document, "1", "SAVED");
    Ok(())
}

fn from_a_step(cx: &StepCtx<'_, '_>) -> Result<()> {
    let mut tx = WriteCtx::with_actor(cx.app(), cx.conn(), cx.actor());
    tx.notify(engine::audit::AuditEntity::Document, "1", "SAVED");
    Ok(())
}

fn main() {
    let _ = from_a_read;
    let _ = from_a_step;
}
