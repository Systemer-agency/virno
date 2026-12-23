//! The same, through the transformation slot of the ledger write path.
fn register(app: &mut engine::AppBuilder) {
    app.slot_mut::<engine::platform::ledger::transform::EntryTransforms>()
        .0
        .clear();
}

fn main() {
    let _ = register;
}
