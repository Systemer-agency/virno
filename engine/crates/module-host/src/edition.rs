//! The module list of an edition: which modules a build of `ledgerd` registers, as data.
//!
//! The engine does not know any module. An edition, such as Community (`edition-community`) or
//! Enterprise (`ee/`), is a separate crate that lists its modules in an [`Edition`] and passes it
//! to the server (`server::Composition::of`); the server puts the engine platform in front of it
//! (`server::modules::ENGINE`). The list uses engine types alone, so an engine test can take an
//! edition as its dev-dependency without a second copy of the server.

use engine::{AppBuilder, Module, PlatformModule};

/// How the composition root registers an entry: which crates are the platform is decided by the
/// table, in one place.
#[derive(Clone, Copy)]
pub enum Registration {
    /// A module of the application (`AppBuilder::add_module`): only the module verbs are available
    /// to it.
    Module(&'static dyn Module),
    /// A platform-level crate, such as the core, `print`, `regforms`, `report-builder`
    /// (`AppBuilder::add_platform_module`): it has the module verbs and also registers as the core
    /// does.
    Platform(&'static dyn PlatformModule),
}

/// A module of the application and the Cargo package that defines it.
#[derive(Clone, Copy)]
pub struct Entry {
    /// The Cargo package (`mod-trade`), as `engine/xtask/ownership.json` names it.
    pub krate: &'static str,
    pub registration: Registration,
}

impl Entry {
    /// The module of the entry, however it registers.
    pub fn module(&self) -> &'static dyn Module {
        match self.registration {
            Registration::Module(m) => m,
            Registration::Platform(p) => p,
        }
    }

    /// The crate of the platform level of the entry; `None` for a module of the application.
    pub fn platform(&self) -> Option<&'static dyn PlatformModule> {
        match self.registration {
            Registration::Module(_) => None,
            Registration::Platform(p) => Some(p),
        }
    }

    /// The module code (`trade`), from its manifest.
    pub fn code(&self) -> &'static str {
        self.module().manifest().code
    }

    /// Registers the entry in `app` as a module or as a platform crate.
    pub fn register_in(&self, app: &mut AppBuilder) {
        match self.registration {
            Registration::Module(m) => app.add_module(m),
            Registration::Platform(p) => app.add_platform_module(p),
        };
    }
}

/// An edition: its modules after the platform of the engine, in registration order.
#[derive(Clone, Copy)]
pub struct Edition {
    /// The platform crates the edition adds and its modules, in dependency order: a provider comes
    /// before the module that reads it. A comment in the edition explains the order.
    pub entries: &'static [Entry],
    /// The code of the module right before which a regulated module of another edition is
    /// registered (`server::Composition::with_module`): the month closing, which reads every
    /// module. `None` if such a module goes last.
    pub regulated_before: Option<&'static str>,
}

impl Edition {
    /// The engine alone: no modules and no platform crates beyond the engine's own.
    pub const BARE: Edition = Edition {
        entries: &[],
        regulated_before: None,
    };
}
