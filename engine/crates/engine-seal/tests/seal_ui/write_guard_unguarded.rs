//! A module lifts the guard of the core tables and deletes entries behind the back of the
//! write API (`write_guard::unguarded` exists only with the test features of the engine).
fn damage(ctx: &engine::ReadCtx<'_>) {
    let _ = engine::platform::write_guard::unguarded(|| {
        ctx.conn().execute("DELETE FROM led_core_gl_entries", [])
    });
}

fn main() {
    let _ = damage;
}
