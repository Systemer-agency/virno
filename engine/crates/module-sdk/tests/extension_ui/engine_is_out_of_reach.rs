//! An over-ledger module cannot name the engine: `engine` is not a dependency of `module-sdk`, so
//! the module can reach neither a context of the core nor the builder of a regulated module.
use engine::ModuleBuilder;

fn register(m: &mut ModuleBuilder<'_>) {
    let _ = m;
}

fn main() {
    let _ = register;
    let _: Option<engine::WriteCtx<'static>> = None;
}
