//! A `CoreBuilder` is made only by `AppBuilder::core` (the composition root) and
//! `AppBuilder::add_platform_module` (a crate of the platform level); its field (the
//! `ModuleBuilder` it derefs to) is private, so a module cannot write one as a literal around the
//! builder it got.
fn forge<'a>(m: engine::app::ModuleBuilder<'a>) -> engine::app::CoreBuilder<'a> {
    engine::app::CoreBuilder { m }
}

fn main() {
    let _ = forge;
}
