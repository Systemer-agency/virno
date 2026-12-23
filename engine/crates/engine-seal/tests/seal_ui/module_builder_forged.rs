//! The owner is not written — the builder takes it. A module
//! cannot make a builder of another module, nor an identity of one — neither directly nor from a
//! manifest of its own making: only `add_module` makes a `ModuleBuilder`, with the code of the
//! manifest of the module it registers.
fn forge(app: &mut engine::AppBuilder) {
    let id = engine::ModuleId("vat");
    let _m = engine::ModuleBuilder::new(app, id);
    let _vat = engine::Manifest::new("vat", "ПДВ").id();
}

fn main() {
    let _ = forge;
}
