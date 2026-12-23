//! The compiler guarantees the boundary of `CoreBuilder`. A module gets only its `ModuleBuilder`,
//! and none of its methods gives the `AppBuilder` or a `CoreBuilder`: what only the core registers
//! (points, steps of `build`, raw methods, forms on `Any*`) is out of a module's reach by its type.
//! A `CoreBuilder` is made only by `AppBuilder::core` (the composition root) and
//! `AppBuilder::add_platform_module` (a crate of the platform level), and it cannot be written as a
//! literal either (`core_builder_literal.rs`).
fn register(m: &mut engine::ModuleBuilder<'_>) {
    m.core();
    engine::ModuleBuilder::core(m);
    m.legacy();
}

fn main() {
    let _ = register;
}
