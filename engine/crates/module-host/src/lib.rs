//! `module-host`: the host side of `module-sdk`. It contains the bridge that registers an
//! over-ledger module (one that reads the books but never writes them) in the engine as a module of
//! the tier [`engine::ModuleTier::Extension`], and the host that serves the calls of its handlers
//! ([`module_sdk::host`]) with the user's rights, through the public methods of the core.
//!
//! Such a module never sees this crate: it depends on `module-sdk` alone. An edition's composition
//! (`server::Composition::with_extension_module`) calls [`bridge`].
//!
//! The crate also defines the module list of an edition ([`edition`]: [`Entry`], [`Edition`]), so
//! an edition can list its modules using only engine types, without the server.
//!
//! When the application is assembled ([`Module::register`]), the bridge:
//!
//! * checks the declarations: the contract version the module needs
//!   ([`module_sdk::SdkRequirement::is_met_by`] of [`module_sdk::SDK_VERSION`]), the declarations
//!   the registrar rejects ([`Declarations::findings`]), and the references (the catalog of a field
//!   [`FieldKind::Ref`](module_sdk::decl::FieldKind::Ref), the section of a
//!   [`Place`](module_sdk::decl::Place)). All findings are reported together as one build error;
//! * translates them into the core registries ([`translate`]): an analytic type (never regulated),
//!   catalogs, information registers of the module, reports, methods (`x-effect: NONE` for a
//!   reading method, `DATA` for a writing one; parameters are validated by the core's LIVR), menu
//!   sections and help pages.
//!
//! The rights to a module's method are those of its screen «<назва модуля>» (the processor
//! `<module>.workspace` in the module's first section): a reading method needs the right to see it
//! (`VIEW`), a writing one the right to work in it (`RUN`). A report has its own right, like every
//! report.
#![forbid(unsafe_code)]

pub mod edition;
mod errors;
mod host;
mod intern;
mod translate;

pub use edition::{Edition, Entry, Registration};
use engine::{Manifest, Module, ModuleBuilder};
use module_sdk::ExtensionModule;
use module_sdk::registrar::Declarations;

/// The engine module for an over-ledger module. It is made once for each module of a composition
/// and lives as long as the process (the engine's registries take `&'static`).
pub fn bridge(module: &'static dyn ExtensionModule) -> &'static dyn Module {
    Box::leak(Box::new(Bridged::new(module)))
}

/// A module over the books as a module of the engine.
struct Bridged {
    module: &'static dyn ExtensionModule,
    /// The code and the label of the manifest, kept for the `&'static str` of the engine.
    code: &'static str,
    label: &'static str,
    summary: &'static str,
    version: &'static str,
}

impl Bridged {
    fn new(module: &'static dyn ExtensionModule) -> Self {
        let m = module.manifest();
        Bridged {
            module,
            code: intern::text(m.code.as_str()),
            label: intern::text(&m.label),
            summary: intern::text(&m.summary),
            version: intern::text(&m.version),
        }
    }
}

impl Module for Bridged {
    fn manifest(&self) -> Manifest {
        Manifest::new(self.code, self.label)
            .applies_to_all("модуль над обліком: власні дані організації, облік не змінює")
            .summary(self.summary)
            .version(self.version)
            .without_guide(
                "модуль над обліком: рецептів api.guide у module-sdk ще немає; методи модуля — api.module",
            )
            .extension()
    }

    fn register(&self, m: &mut ModuleBuilder<'_>) {
        let decls = Declarations::of(self.module);
        let findings = translate::findings(&decls, m);
        if !findings.is_empty() {
            m.extension_findings(findings);
            return;
        }
        translate::register(&decls, m);
    }
}
