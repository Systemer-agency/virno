//! A savepoint ends by consuming its guard, `release(self)` or `rollback(self)`, so nothing writes
//! through it afterwards: a loop cannot go on writing through a savepoint whose transaction SQLite
//! has rolled back (`Error::Fatal`).
use engine::prelude::*;

fn after_release(ctx: &mut WriteCtx<'_>) -> Result<()> {
    let mut sp = ctx.begin_savepoint()?;
    sp.release()?;
    sp.notify(engine::audit::AuditEntity::Engine, 1, "AFTER");
    Ok(())
}

fn main() {
    let _ = after_release;
}
