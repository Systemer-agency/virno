//! The owner of a point checks the contributions through a view that it gets only from the builder
//! (`Point::verify`): a view reads but cannot change the registrations, and a module cannot make
//! one over a builder.
fn forge(app: &engine::AppBuilder) {
    let _ = engine::app::BuildView::new(app);
}

fn main() {
    let _ = forge;
}
