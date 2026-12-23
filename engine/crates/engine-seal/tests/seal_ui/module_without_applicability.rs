//! A module must say when it applies to an organization (`.applies(..)` or
//! `.applies_to_all(reason)`), or its manifest is not a module manifest: `Manifest::new` alone is a
//! `Manifest<Undeclared>`, and `Module::manifest` returns a declared one. No module is visible to
//! everybody just because its author said nothing.
use engine::{Manifest, Module, ModuleBuilder};

struct Silent;

impl Module for Silent {
    fn manifest(&self) -> Manifest {
        Manifest::new("silent", "Мовчазний").version("0.1.0")
    }
    fn register(&self, _m: &mut ModuleBuilder<'_>) {}
}

fn main() {}
