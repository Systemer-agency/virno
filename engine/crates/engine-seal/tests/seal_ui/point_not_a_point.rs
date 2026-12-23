//! `CoreBuilder::point` declares only an extension point; the error message says how to declare
//! one.
fn register(c: &mut engine::app::CoreBuilder<'_>) {
    c.point::<String>();
}

fn main() {
    let _ = register;
}
