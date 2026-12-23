//! A module replaces a slot of the core in place — here the patches of the chart of
//! accounts. The slots of the core are `pub(crate)` (`slot_mut`, `slot_ref`, `App::slot`): the
//! old door of the registries of the platform (`extension_mut`, `App::extension`, the trait
//! `Registry`) is gone, the crates of the platform give theirs through the points of
//! contribution. And the composition root, which still holds the builder,
//! does not reach the slots either.
fn register(app: &mut engine::AppBuilder) {
    app.slot_mut::<engine::accounts::ChartPatches>().0.clear();
}

fn read(app: &engine::App) -> bool {
    app.slot::<engine::accounts::ChartPatches>().is_some()
}

fn main() {
    let _ = (register, read);
}
