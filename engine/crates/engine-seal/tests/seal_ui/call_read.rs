//! A module calls a method of another module by its name and reads the JSON
//! (`ReadCtx::call_read`; the queries between modules are ports): the method exists only in the
//! tests of the engine.
fn headcount(ctx: &engine::ReadCtx<'_>) -> engine::Result<Option<engine::kernel::Id>> {
    let _ = ctx.call_read("payroll.averageHeadcount", Default::default())?;
    Ok(None)
}

fn main() {
    let _ = headcount;
}
