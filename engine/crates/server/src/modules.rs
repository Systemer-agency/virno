//! The composition of `ledgerd`: which modules a build registers, as a value ([`Composition`]).
//! **The engine knows no module**: the server registers the engine platform ([`ENGINE`]: the core,
//! `print`, `regforms`) and the modules of the edition it is given, a list from another crate
//! ([`Edition`], `module_host::edition`). The open build is the crate `edition-community`
//! (`edition_community::EDITION`, its binary `ledgerd`); another edition is that edition plus its
//! own modules. `cargo xtask check-deps` (`deps`) keeps the engine free of dependencies on any
//! module crate.
//!
//! **Order.** The engine and the modules are ordered by dependency: the engine platform first, then
//! the edition's list in its own order (the edition explains that order). The order of the entries
//! is the order of every application registry (`meta.*`, `rpc.discover`), so moving one changes the
//! snapshots.
//!
//! **Requirements.** What a module needs from others is the required extension points in its
//! manifest (`Manifest::requires`): a module of the build that contributes to such a point is a
//! requirement, transitively ([`requires`]). [`Composition::without`] removes modules together with
//! the modules that require them ([`dependents`]).

use std::collections::BTreeSet;
use std::sync::Arc;

use channel::Channel;

use engine::platform::api::openrpc::prompt::Way;
use engine::{App, AppBuilder, EngineModule, Module, PlatformModule};
pub use module_host::edition::{Edition, Entry, Registration};
use module_sdk::ExtensionModule;

use crate::ServerError;
use crate::cli::ExtraCommand;
use crate::extension::ServerExtension;

/// The core's code: every build has it, and it cannot be removed.
pub const CORE: &str = "engine";

/// The engine platform, in registration order: the core, the print forms and the tax form journal.
/// Every build registers them before its edition.
pub const ENGINE: &[Entry] = &[
    Entry {
        krate: "engine",
        registration: Registration::Platform(&EngineModule),
    },
    Entry {
        krate: "print",
        registration: Registration::Platform(&print::PrintModule),
    },
    Entry {
        krate: "regforms",
        registration: Registration::Platform(&regforms::RegformsModule),
    },
];

/// The platform of the engine and the entries of `edition`, in registration order.
pub fn entries_of(edition: &Edition) -> Vec<Entry> {
    ENGINE.iter().chain(edition.entries).copied().collect()
}

/// A builder with the given modules registered in their order.
pub fn builder_of<'a>(entries: impl IntoIterator<Item = &'a Entry>) -> AppBuilder {
    let mut app = AppBuilder::new();
    for e in entries {
        e.register_in(&mut app);
    }
    app
}

/// The modules `code` requires in `app`: the contributors to its required points and,
/// transitively, theirs. Without `code` itself, the core and the composition root.
pub fn requires(app: &App, code: &str) -> BTreeSet<&'static str> {
    let mut out = BTreeSet::new();
    let mut todo = vec![code.to_string()];
    while let Some(current) = todo.pop() {
        let Some(manifest) = app.manifest(&current) else {
            continue;
        };
        for point in &manifest.requires {
            for provider in app.contributors(point.name) {
                let c = provider.as_str();
                if !c.is_empty() && c != code && c != CORE && out.insert(c) {
                    todo.push(c.to_string());
                }
            }
        }
    }
    out
}

/// The modules of `app` that require `code`, transitively ([`requires`]).
pub fn dependents(app: &App, code: &str) -> BTreeSet<&'static str> {
    app.manifests()
        .iter()
        .map(|m| m.code)
        .filter(|&c| c != code && requires(app, c).contains(code))
        .collect()
}

/// The composition of an edition: which modules a `ledgerd` registers, as a value. An edition's
/// binary is a few lines of `main` (`src/main.rs` of the crate `edition-community`):
///
/// ```text
/// fn main() -> std::process::ExitCode {
///     server::cli::run(server::Composition::of(&edition_community::EDITION))
/// }
/// ```
///
/// Another edition passes its own composition (`Composition::of(&…).with_module(…)`). The
/// repository's snapshots (`engine/xtask/ownership.json`, `rpc.discover`, `docs/api`) are of the
/// open build; an edition is the open build plus its modules, and every object it adds lives in its
/// modules' namespace (`tests/composition.rs`).
///
/// **Order of registration** (the order of every registry, see the module comment): the engine
/// platform ([`ENGINE`]); an added platform crate ([`Composition::with_platform`]), right after the
/// last platform crate; the edition's list; another edition's regulated modules, right before
/// [`Edition::regulated_before`] (`closing`), in the order added; over-ledger modules after every
/// regulated module (they read the books, and nothing reads them).
///
/// **Checked when assembled.** The builder methods do not fail, so a composition reads as one
/// chain. Removing a code the composition lacks, removing the core or adding a module twice fails
/// [`Composition::entries`] and every build of the composition, with a Ukrainian message
/// (`ServerError::Composition`). `server::cli::run` resolves the composition before any command, so
/// such a `ledgerd` build stops at startup.
#[derive(Clone)]
pub struct Composition {
    /// The core, the platform and the regulated modules, in registration order.
    regulated: Vec<Entry>,
    /// The code a regulated module of another edition registers before ([`Edition::regulated_before`]).
    regulated_before: Option<&'static str>,
    /// Over-ledger modules in the order added; they are registered after every regulated module.
    extension_modules: Vec<Entry>,
    /// The codes taken off ([`Composition::without`]), with the modules that require them.
    off: Vec<String>,
    /// The channels mounted at `/{name}` by a server of the composition, in the order of their
    /// routes ([`crate::channels`]): none in the open build.
    channels: Vec<Arc<dyn Channel>>,
    /// The commands of the command line the edition adds to those of `ledgerd`
    /// ([`crate::cli::run`]): none in the open build.
    commands: Vec<&'static dyn ExtraCommand>,
    /// Help pages of edition parts that are not modules (channels), registered at the server level
    /// ([`Composition::with_help_page`]); the open build has none.
    help_pages: Vec<EditionHelpPage>,
    /// The extensions of the server ([`Composition::with_extension`]): each is off until its
    /// variables switch it on.
    extensions: Vec<&'static dyn ServerExtension>,
}

/// A help page from an edition part that is not a module (such as another edition's channel):
/// Markdown with the «Як перевірити результат» and «Обмеження» sections, like a module page
/// (`engine::ModuleBuilder::help_page`).
#[derive(Debug, Clone, Copy)]
pub struct EditionHelpPage {
    /// Its address: latin letters, digits and dashes.
    pub slug: &'static str,
    pub title: &'static str,
    pub markdown: &'static str,
}

/// The module a page of help of the composition is of: the server level, as the page of the
/// administration (`engine/docs/help/19-admin.md`, `modules: [server]`).
const SERVER_LEVEL: &str = "server";

impl Composition {
    /// The build of `edition`: the platform of the engine ([`ENGINE`]) and the table of the
    /// edition.
    pub fn of(edition: &Edition) -> Self {
        Composition {
            regulated: entries_of(edition),
            regulated_before: edition.regulated_before,
            extension_modules: Vec::new(),
            off: Vec::new(),
            channels: Vec::new(),
            commands: Vec::new(),
            help_pages: Vec::new(),
            extensions: Vec::new(),
        }
    }

    /// The engine alone ([`Edition::BARE`]): the engine platform with no modules, as the engine
    /// tests build it.
    pub fn bare() -> Self {
        Self::of(&Edition::BARE)
    }

    /// A crate of the platform level of another edition (`report-builder` in Enterprise),
    /// registered right after the crates of the platform at the head of the composition.
    #[must_use]
    pub fn with_platform(
        mut self,
        krate: &'static str,
        module: &'static dyn PlatformModule,
    ) -> Self {
        // The platform comes first in every composition (the engine's, then the edition's).
        let at = self
            .regulated
            .iter()
            .take_while(|e| e.platform().is_some())
            .count();
        self.regulated.insert(
            at,
            Entry {
                krate,
                registration: Registration::Platform(module),
            },
        );
        self
    }

    /// A regulated module of another edition (`mod-template`): an engine module of the crate
    /// `krate`, registered right before [`Edition::regulated_before`] (`closing`).
    #[must_use]
    pub fn with_module(mut self, krate: &'static str, module: &'static dyn Module) -> Self {
        let before = self.regulated_before;
        let at = self
            .regulated
            .iter()
            .position(|e| Some(e.code()) == before)
            // saturate: an edition without the module (or naming none) puts the module last
            .unwrap_or(self.regulated.len());
        self.regulated.insert(
            at,
            Entry {
                krate,
                registration: Registration::Module(module),
            },
        );
        self
    }

    /// Adds another edition's channel, which every server of the composition (`ledgerd app`,
    /// `ledgerd serve`) mounts at `/{name}` after the ones added earlier. Its name and HTTP methods
    /// and headers are checked when the server starts ([`crate::channels::Mounted::new`]).
    #[must_use]
    pub fn with_channel(mut self, channel: Arc<dyn Channel>) -> Self {
        self.channels.push(channel);
        self
    }

    /// A command of the command line of another edition: `ledgerd <name>` runs it
    /// ([`crate::cli::run`]). A name of a command of `ledgerd` or one added twice stops the start
    /// with «Склад програми: …».
    #[must_use]
    pub fn with_command(mut self, command: &'static dyn ExtraCommand) -> Self {
        self.commands.push(command);
        self
    }

    /// Adds a help page of an edition part that is not a module (a channel). The program serves it
    /// like module pages (`server::help`); a build without it has neither the page nor a link to
    /// it.
    #[must_use]
    pub fn with_help_page(mut self, page: EditionHelpPage) -> Self {
        self.help_pages.push(page);
        self
    }

    /// Adds a server extension (`crate::extension`): a part of a build outside the program, with
    /// its server-level methods, its variables and, once the variables switch it on
    /// (`ledgerd serve --data-dir`), its dispatcher hooks. A duplicate extension code, an invalid
    /// code, or a method name that the program or a module already has stops startup with «Склад
    /// програми: …».
    #[must_use]
    pub fn with_extension(mut self, extension: &'static dyn ServerExtension) -> Self {
        self.extensions.push(extension);
        self
    }

    /// The composition's server extensions, in the order added.
    pub fn extensions(&self) -> &[&'static dyn ServerExtension] {
        &self.extensions
    }

    /// The methods of the server level of the extensions, in the order of the extensions.
    pub fn extension_methods(&self) -> Vec<&'static crate::usecases::Method> {
        self.extensions
            .iter()
            .flat_map(|e| e.methods().iter())
            .collect()
    }

    /// The composition's channels, in route order.
    pub fn channels(&self) -> Vec<Arc<dyn Channel>> {
        self.channels.clone()
    }

    /// The command-line commands the composition adds.
    pub fn commands(&self) -> &[&'static dyn ExtraCommand] {
        &self.commands
    }

    /// The variables of the environment the commands of the composition bring
    /// ([`ExtraCommand::vars`]), besides those of the program (`crate::config::VARS`).
    pub fn vars(&self) -> Vec<crate::config::Var> {
        self.commands
            .iter()
            .flat_map(|c| c.vars().iter().copied())
            .chain(
                self.extensions
                    .iter()
                    .flat_map(|e| e.vars().iter().copied()),
            )
            .collect()
    }

    /// Adds an over-ledger module from crate `krate` (`module-sdk`), registered through
    /// `module_host::bridge` after every regulated module. The bridge is created once, here, and
    /// lives as long as the process.
    #[must_use]
    pub fn with_extension_module(
        mut self,
        krate: &'static str,
        module: &'static dyn ExtensionModule,
    ) -> Self {
        self.extension_modules.push(Entry {
            krate,
            registration: Registration::Module(module_host::bridge(module)),
        });
        self
    }

    /// Without the modules `codes` and the modules that require them ([`dependents`]). The
    /// core cannot come off; an unknown code is a refusal of the assembly.
    #[must_use]
    pub fn without(mut self, codes: &[&str]) -> Self {
        self.off.extend(codes.iter().map(|c| (*c).to_string()));
        self
    }

    /// [`Composition::without`] for a comma-separated list (`" fuel, retail "`), the format of the
    /// `OBLIK_MODULES_OFF` build variable an edition binary reads (`option_env!`, so a reduced
    /// build is set by data, not by editing a list in code); spaces and empty items are ignored.
    #[must_use]
    pub fn without_listed(self, list: &str) -> Self {
        let codes: Vec<&str> = list
            .split(',')
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .collect();
        self.without(&codes)
    }

    /// All composition entries, before removals, in registration order.
    fn every(&self) -> Vec<Entry> {
        self.regulated
            .iter()
            .chain(&self.extension_modules)
            .copied()
            .collect()
    }

    /// The composition with the modules taken off applied: its entries are the ones it builds.
    /// Refuses a module twice, the core taken off and a code the composition lacks.
    pub fn resolve(self) -> Result<Self, ServerError> {
        self.check_extensions()?;
        let every = self.every();
        let mut seen = BTreeSet::new();
        for e in &every {
            if !seen.insert(e.code()) {
                return Err(ServerError::Composition(format!(
                    "модуль «{}» у складі двічі",
                    e.code()
                )));
            }
        }
        if self.off.is_empty() {
            return Ok(self);
        }
        for code in &self.off {
            if code == CORE {
                return Err(ServerError::Composition(format!(
                    "ядро «{CORE}» не знімається"
                )));
            }
            if !seen.contains(code.as_str()) {
                let known: Vec<&str> = every.iter().map(Entry::code).collect();
                return Err(ServerError::Composition(format!(
                    "модуля «{code}» немає в цій збірці; є: {}",
                    known.join(", ")
                )));
            }
        }
        let full = builder_of(&every).build()?;
        let mut off: BTreeSet<&str> = BTreeSet::new();
        for code in &self.off {
            off.insert(code.as_str());
            off.extend(dependents(&full, code));
        }
        let keep = |entries: &[Entry]| -> Vec<Entry> {
            entries
                .iter()
                .filter(|e| !off.contains(e.code()))
                .copied()
                .collect()
        };
        Ok(Composition {
            regulated: keep(&self.regulated),
            regulated_before: self.regulated_before,
            extension_modules: keep(&self.extension_modules),
            off: Vec::new(),
            channels: self.channels,
            commands: self.commands,
            help_pages: self.help_pages,
            extensions: self.extensions,
        })
    }

    /// Checks that the extensions fit the program: each code is valid and unique, and each method
    /// name is unique and does not clash with a server method of the program.
    fn check_extensions(&self) -> Result<(), ServerError> {
        let mut codes = BTreeSet::new();
        let mut names = BTreeSet::new();
        for e in &self.extensions {
            let code = e.code();
            if !crate::extension::is_code(code) {
                return Err(ServerError::Composition(format!(
                    "код розширення сервера «{code}» не має вигляду [a-z][a-z0-9_]*"
                )));
            }
            if !codes.insert(code) {
                return Err(ServerError::Composition(format!(
                    "розширення сервера «{code}» у складі двічі"
                )));
            }
            for m in e.methods() {
                let name = m.name();
                if let Some(problem) = rpc_kit::name_problem(name) {
                    return Err(ServerError::Composition(format!(
                        "метод «{name}» розширення «{code}»: {problem}"
                    )));
                }
                if crate::usecases::registry().get(name).is_some() || !names.insert(name) {
                    return Err(ServerError::Composition(format!(
                        "метод «{name}» розширення «{code}» уже є в складі"
                    )));
                }
            }
        }
        Ok(())
    }

    /// The modules the composition registers, in registration order ([`Composition::resolve`]).
    pub fn entries(&self) -> Result<Vec<Entry>, ServerError> {
        Ok(self.clone().resolve()?.every())
    }

    /// A builder with the modules of the composition, without the server level.
    pub fn modules_builder(&self) -> Result<AppBuilder, ServerError> {
        Ok(builder_of(&self.entries()?))
    }

    /// The application builder of the composition: its modules, the server level and what its
    /// channels say about themselves ([`channel::About`]).
    pub fn app_builder(&self) -> Result<AppBuilder, ServerError> {
        let mut b = crate::with_server_level(self.modules_builder()?);
        for p in &self.help_pages {
            b.help_page(SERVER_LEVEL, p.slug, p.title, p.markdown);
        }
        // A channel brings its own texts (its way in `api.prompt` and its paragraph in the agent
        // guide), so a build without the channel names neither.
        let mut core = b.core();
        let catalog = core.api_catalog();
        // Server extension methods are part of this composition's API description, like the
        // program's (`crate::api::register`).
        catalog.methods(
            self.extension_methods()
                .into_iter()
                .map(|m| -> &'static engine::platform::api::openrpc::Published { m.info() }),
        );
        for channel in &self.channels {
            let about = channel.about();
            if let Some(way) = about.prompt {
                if let Some(problem) = way.code_problem() {
                    return Err(ServerError::Composition(problem));
                }
                catalog.prompt_way(Way {
                    code: way.code,
                    hint: way.hint,
                    calling: way.calling,
                });
            }
            if !about.guide.is_empty() {
                catalog.agent_note(about.guide);
            }
        }
        Ok(b)
    }

    /// Builds the composition's application and runs the assembly checks; `system.info.get` reports
    /// `db_path`.
    ///
    /// The application gets the reference data packs from the server's pack locations
    /// ([`crate::reference_data::load`]).
    pub fn build_app(&self, db_path: Option<&str>) -> Result<App, ServerError> {
        self.check_extensions()?;
        let app = crate::assemble(
            self.app_builder()?
                .reference_packs(crate::reference_data::load()),
            db_path,
        )?;
        // A method of an extension a module also registers would be hidden behind it.
        if let Some(m) = self
            .extension_methods()
            .into_iter()
            .find(|m| app.rpc_method(m.name()).is_some())
        {
            return Err(ServerError::Composition(format!(
                "метод «{}» розширення сервера вже є в модулі складу",
                m.name()
            )));
        }
        Ok(app)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The engine platform is the core, `print` and `regforms`, and the engine builds on its own,
    /// without any module. The open build adds no platform crate (the report builder belongs to the
    /// Enterprise edition, [`Composition::with_platform`]). The application lists them in
    /// registration order (`App::platform_modules`, which `regforms::in_app` reads).
    #[test]
    fn the_platform_of_the_engine_is_the_core_print_and_regforms() {
        let bare = builder_of(ENGINE).build().expect("the engine builds alone");
        assert_eq!(bare.platform_modules(), ["engine", "print", "regforms"]);
        assert!(
            bare.manifests()
                .iter()
                .all(|m| m.code == CORE || ENGINE.iter().any(|e| e.code() == m.code))
        );
        let open = entries_of(&edition_community::EDITION);
        let app = builder_of(&open).build().expect("the open build builds");
        assert_eq!(app.platform_modules(), ["engine", "print", "regforms"]);
        let table: Vec<&str> = open
            .iter()
            .filter(|e| e.platform().is_some())
            .map(Entry::code)
            .collect();
        assert_eq!(table, app.platform_modules());
        assert!(regforms::in_app(&app));
        let without = builder_of(open.iter().filter(|e| e.code() != regforms::MODULE))
            .build()
            .expect("builds without the journal of submissions");
        assert!(!regforms::in_app(&without));
    }

    /// A help page of an edition part that is not a module is a server-level page of the
    /// composition's application; the open build has none.
    #[test]
    fn a_page_of_help_of_the_composition_is_of_its_application() {
        let page = EditionHelpPage {
            slug: "channel-probe",
            title: "Канал (приклад)",
            markdown: "## Призначення\n",
        };
        let with = Composition::bare().with_help_page(page);
        let app = with
            .app_builder()
            .expect("assembles")
            .build()
            .expect("builds");
        let pages = app.module_help_pages();
        assert_eq!(pages.len(), 1);
        assert_eq!(
            (pages[0].module.as_str(), pages[0].slug.as_str()),
            (SERVER_LEVEL, "channel-probe")
        );
        let twice = with
            .with_help_page(page)
            .app_builder()
            .expect("assembles")
            .build();
        assert!(twice.is_err(), "an address taken twice fails the build");
        let open = Composition::of(&edition_community::EDITION)
            .app_builder()
            .expect("assembles")
            .build()
            .expect("builds");
        assert!(open.module_help_pages().is_empty());
    }

    /// Another edition's platform crate goes after the last platform crate, and its regulated
    /// module before the code the edition names.
    #[test]
    fn the_verbs_of_a_composition_keep_the_order() {
        let entries = Composition::bare()
            .with_platform("report-builder", &report_builder_probe::Probe)
            .entries()
            .expect("the composition");
        let codes: Vec<&str> = entries.iter().map(Entry::code).collect();
        assert_eq!(
            codes,
            ["engine", "print", "regforms", "report_builder_probe"]
        );
    }

    /// A platform crate for [`the_verbs_of_a_composition_keep_the_order`].
    mod report_builder_probe {
        pub struct Probe;
        impl engine::Module for Probe {
            fn manifest(&self) -> engine::Manifest {
                engine::Manifest::new("report_builder_probe", "Проба платформи")
                    .applies_to_all("тестова реєстрація")
                    .version("0.1.0")
                    .of_tests()
            }
            fn register(&self, _m: &mut engine::ModuleBuilder<'_>) {}
        }
        impl engine::PlatformModule for Probe {
            fn register_core(&self, _c: &mut engine::app::CoreBuilder<'_>) {}
        }
    }
}
