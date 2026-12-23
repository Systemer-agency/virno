//! A module gets no connection to the base (the protection is
//! in the types): `conn()` is the platform's own, `test_conn()` exists only with the test features
//! of the engine. The module reads its tables through `own_tables()` and writes them through
//! `WriteCtx::write_own`.
fn raw(ctx: &engine::ReadCtx<'_>) {
    let _ = ctx.conn();
    let _ = ctx.test_conn();
}

fn main() {
    let _ = raw;
}
