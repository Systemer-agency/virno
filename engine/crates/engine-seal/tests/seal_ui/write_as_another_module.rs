//! `App::write_as_module` runs a closure as code of any module of the application. Requiring a
//! `&mut` connection would not be enough to protect it. Module code has only the shared connection
//! of its context, but a module can open its own connection to the same database (`App::open` with
//! the path of the database, from `App::db_path` or the shared connection's `Connection::path`) and
//! write through it as another module: the owner check of an information register
//! (`engine.info_written_by_owner`) and the scope of a calculator would then see that other module.
//! So the type leaves this door to the root alone: it takes `&mut App`, which module code never has
//! (a module gets `&App` from its context).
use engine::prelude::*;

fn execute(ctx: &ReadCtx<'_>) -> Result<()> {
    // A module has no connection (`ReadCtx::conn` is the engine's), but the path of the database is
    // public: only the type still keeps the door below shut.
    let path = ctx.app().db_path().unwrap_or_default().to_string();
    let mut conn = ctx.app().open(&path)?;
    ctx.app().write_as_module(&mut conn, "payroll", |tx| {
        tx.notify(engine::audit::AuditEntity::Document, "1", "SAVED");
        Ok(())
    })
}

fn main() {
    let _ = execute;
}
