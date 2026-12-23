//! `Access::Resolve` (the permissions that the data show) belongs to the core: a module cannot
//! build a `CoreResolver` (its field is private, its constructor the core's) nor call
//! `Access::resolve`; it takes `Access::switch`, whose table `build` checks.
use engine::usecase::{Access, CoreResolver};

fn resolve() {
    let _ = CoreResolver::new(|_, _| Ok(Vec::new()));
    let _ = CoreResolver(|_, _| Ok(Vec::new()));
    let _ = Access::resolve(|_, _| Ok(Vec::new()));
}

fn main() {
    let _ = resolve;
}
