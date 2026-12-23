//! A module tries to add a rule to the recalculation of every document of every module
//! (`RecalcRules`, which is only for the rate of the VAT lines of the accounting core): neither the
//! type nor the slot that keeps it is reachable.
fn register(app: &mut engine::AppBuilder) {
    app.slot_mut::<engine::document::RecalcRules>().0.clear();
}

fn main() {
    let _ = register;
}
