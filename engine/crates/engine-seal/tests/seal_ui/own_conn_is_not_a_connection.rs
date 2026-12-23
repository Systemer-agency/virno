//! The handle of `WriteCtx::write_own` is not a connection: no transaction, savepoint, cached
//! statement, pragma or hook, and no `Deref` to `rusqlite::Connection`, only statements on the
//! module's own tables.
use engine::prelude::*;

const T: engine::storage::Table = engine::table! {
    tier: Primary, owner: seal, entity: rows,
    columns: { id: Text [pk] },
};

fn write(ctx: &mut WriteCtx<'_>) -> Result<()> {
    ctx.write_own(T, None, ChangeFrom::Start, |own| {
        own.execute_batch("PRAGMA query_only = 0")?;
        let c: &rusqlite::Connection = own;
        let _ = c;
        Ok(())
    })
}

fn main() {
    let _ = write;
}
