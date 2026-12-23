//! `module-surface`: every name of the registration API that a module sees is declared at its
//! place, with `// surface: <why>` on the line of the item or in the comment lines right above it.
//! These names are the verbs of `ModuleBuilder`; the `pub fn` of the handles, of `Manifest` and of
//! the types that the hooks of an `Extension` get; the items of the traits `Extension` and
//! `Module`; and the extension points that the core and the platform declare. The rule does not
//! shrink the surface, it only keeps it from growing unnoticed: a new name appears in the diff of
//! the core as a declaration with its reason, not as a line of an allowlist (the census and its
//! tables are in checks/module_surface.rs).
//!
//! Reads the production units of `engine` (for extension points, of every crate except the
//! modules).

use super::{Gate, Rule, Violation};
use crate::checks::module_surface;
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "module-surface",
    guarantee: "QL7",
    about: "A name of the registration API a module sees (a verb of ModuleBuilder, a pub fn of \
            a handle, of Manifest, of ExtRow/Checks/States/Values/Moves, an item of the traits \
            Extension and Module, a point of contribution) without its declaration \
            `// surface: <why>` at its place.",
    run,
    gate: Gate::Everywhere,
};

pub fn run(input: &Input) -> Vec<Violation> {
    match module_surface::undeclared(input) {
        Ok(names) => names
            .into_iter()
            .map(|(key, path, line)| {
                Violation::new(
                    &path,
                    line,
                    format!(
                        "`{key}`: a name of the registration API of the modules without its \
                         declaration `// surface: <why>`"
                    ),
                )
            })
            .collect(),
        Err(e) => vec![Violation::new(
            "engine/xtask/src/checks/module_surface.rs",
            1,
            e,
        )],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::fake::{input, krate};

    #[test]
    fn a_name_of_the_surface_is_declared_at_its_place() {
        let core = "pub trait Module {\n\
                    // surface: the manifest of a module\n\
                    fn manifest(&self) -> Manifest;\n\
                    fn register(&self, m: &mut ModuleBuilder<'_>);\n\
                    }\n\
                    pub trait Extension { }\n\
                    impl Manifest {}\n\
                    impl ModuleBuilder<'_> {\n\
                    /// A verb.\n\
                    // surface: the verb of a catalog\n\
                    pub fn catalog(&mut self) {}\n\
                    pub fn report(&mut self) {} // surface: the verb of a report\n\
                    // surface:\n\
                    pub fn rule(&mut self) {}\n\
                    }\n";
        let mut src = core.to_string();
        for ty in module_surface::HANDLES
            .iter()
            .chain(module_surface::EXTENSION_TYPES)
        {
            src.push_str(&format!("impl {ty} {{}}\n"));
        }
        let found: Vec<String> = run(&input(vec![krate("engine")], &[("engine", "app.rs", &src)]))
            .into_iter()
            .map(|v| format!("{} {}", v.line, v.what))
            .collect();
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(
            found
                .iter()
                .any(|f| f.starts_with("4 `module Module::register`")),
            "{found:?}"
        );
        assert!(
            found
                .iter()
                .any(|f| f.starts_with("14 `builder ModuleBuilder::rule`")),
            "no reason: {found:?}"
        );
    }
}
