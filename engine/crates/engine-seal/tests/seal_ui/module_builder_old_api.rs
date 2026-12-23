//! A module registers through its `ModuleBuilder`, which has no
//! `Deref` to `AppBuilder`. A function only the core needs — a kind of subconto, a step of
//! `build` — is not a verb of a module: it is a function of `CoreBuilder`, which a module cannot
//! get (`module_builder_core.rs`).
fn register(m: &mut engine::ModuleBuilder<'_>) {
    m.subconto_kind("x_kind", "Вид", None);
    m.build_step(|_, _| {});
}

fn main() {
    let _ = register;
}
