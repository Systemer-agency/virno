//! The builder sets the module of a contribution, so a module cannot make a
//! contribution of another (`Contribution` has private fields).
fn forge(module: engine::ModuleId) {
    let _ = engine::app::Contribution::<String> {
        module,
        item: std::sync::Arc::new(String::new()),
    };
}

fn main() {
    let _ = forge;
}
