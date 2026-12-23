//! The slots of the core are `pub(crate)` (`slot_mut`, `slot_ref`, `App::slot`): a module
//! cannot reach them by another name either.
fn register(app: &mut engine::AppBuilder) {
    app.slot_mut::<engine::accounts::ChartPatches>().0.clear();
}

fn main() {
    let _ = register;
}
