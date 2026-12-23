//! A module tries to rewrite the entries of every module on their way to the ledger
//! (`EntryTransformExt::entry_transform`, which is only for class 8 of the accounting core).
use engine::platform::ledger::transform::EntryTransformExt;

fn register(app: &mut engine::AppBuilder) {
    app.entry_transform(|_ctx, _write, _entry| Ok(Some(Vec::new())));
}

fn main() {
    let _ = register;
}
