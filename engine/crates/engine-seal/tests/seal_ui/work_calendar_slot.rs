//! A module tries to overwrite the production calendar of the date rule in place: the calendar is a
//! port (`m.contribute::<dyn WorkCalendar>`; a second provider is a `build` error), and the slot
//! that keeps it is `pub(crate)`.
fn register(app: &mut engine::AppBuilder) {
    app.slot_mut::<dyn engine::WorkCalendar>();
}

fn main() {
    let _ = register;
}
