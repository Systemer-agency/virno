//! The same through the test harness (`engine::testing::unguarded`).
fn damage(ctx: &engine::ReadCtx<'_>) {
    let _ = engine::testing::unguarded(|| ctx.conn().execute("DELETE FROM pri_core_audit_entries", []));
}

fn main() {
    let _ = damage;
}
