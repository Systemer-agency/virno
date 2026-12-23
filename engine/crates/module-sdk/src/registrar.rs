//! An over-ledger module and its registrar.
//!
//! [`ExtensionRegistrar`] can register what a module needs for its own data: analytic types (never
//! regulated), catalogs, information registers, reports, methods, menu sections and help pages. It
//! **cannot** touch the ledger: there is no document that posts, no closing step, no accounting
//! policy section, no rule over the entries, no movement in a core register, no port of working
//! hours. It also exposes no core builder, so a posting from an over-ledger module does not compile
//! (`tests/extension_ui/`). The registrar only collects the declarations ([`Declarations`]); the
//! host checks them and registers them in the core when it assembles the application
//! (`module-host`), reporting all findings together on failure.

use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::code::{ModuleCode, ObjectCode};
use crate::decl::{
    AnalyticTypeDecl, CatalogDecl, HelpPage, MethodDecl, RegisterDecl, ReportDecl, SectionDecl,
};
use crate::host::{Host, ReadHost};
use crate::report::ReportTable;
use crate::{SdkError, SdkRequirement};

/// What an over-ledger module says about itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ModuleManifest {
    /// The module code: the namespace of every object and method it declares.
    pub code: ModuleCode,
    /// Its Ukrainian name (`system.info.get`, the menu).
    pub label: String,
    /// One line about the module for an agent (`api.overview`).
    pub summary: String,
    /// The module's own version (`env!("CARGO_PKG_VERSION")`). It is required for every module, and
    /// the core shows it next to the module (`system.info.get`).
    pub version: String,
    /// The contract version the module needs ([`crate::sdk_requirement!`]).
    pub sdk: SdkRequirement,
}

/// The handler of a report: the table from the parameters, reading through the host.
pub trait ReportHandler: Send + Sync {
    fn run(&self, host: &mut dyn ReadHost, params: &Value) -> Result<ReportTable, SdkError>;
}

/// The handler of a read-only method.
pub trait QueryMethod: Send + Sync {
    fn call(&self, host: &mut dyn ReadHost, params: Value) -> Result<Value, SdkError>;
}

/// The handler of a method that writes the module's data or saves a draft.
pub trait CommandMethod: Send + Sync {
    fn call(&self, host: &mut dyn Host, params: Value) -> Result<Value, SdkError>;
}

/// A module over the books. Its crate exports a `pub struct XxxModule;` implementing it; the
/// composition of an edition lists it (`server::Composition::with_extension_module`).
pub trait ExtensionModule: Send + Sync {
    /// What the module is and which version of the contract it needs.
    fn manifest(&self) -> ModuleManifest;
    /// Declares what the module owns.
    fn register(&self, r: &mut ExtensionRegistrar);
}

/// A declaration with its handler.
pub struct Handled<D, H: ?Sized> {
    pub decl: D,
    pub handler: Arc<H>,
}

/// Everything a module declared, as the registrar collected it, and what the registrar refused.
pub struct Declarations {
    pub manifest: ModuleManifest,
    pub analytic_types: Vec<AnalyticTypeDecl>,
    pub catalogs: Vec<CatalogDecl>,
    pub registers: Vec<RegisterDecl>,
    pub sections: Vec<SectionDecl>,
    pub help: Vec<HelpPage>,
    pub reports: Vec<Handled<ReportDecl, dyn ReportHandler>>,
    pub queries: Vec<Handled<MethodDecl, dyn QueryMethod>>,
    pub commands: Vec<Handled<MethodDecl, dyn CommandMethod>>,
    /// Refusals of the registrar (a code outside the namespace of the module, a code twice), in
    /// Ukrainian: the host fails the assembly with them.
    pub findings: Vec<String>,
}

/// A module's metadata: its declarations without the handlers, all plain data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ModuleMetadata {
    pub manifest: ModuleManifest,
    pub analytic_types: Vec<AnalyticTypeDecl>,
    pub catalogs: Vec<CatalogDecl>,
    pub registers: Vec<RegisterDecl>,
    pub sections: Vec<SectionDecl>,
    pub help: Vec<HelpPage>,
    pub reports: Vec<ReportDecl>,
    pub queries: Vec<MethodDecl>,
    pub commands: Vec<MethodDecl>,
}

impl Declarations {
    /// The declarations of `module`: its manifest and what its `register` declared.
    pub fn of(module: &dyn ExtensionModule) -> Self {
        let manifest = module.manifest();
        let mut r = ExtensionRegistrar {
            decls: Declarations {
                manifest,
                analytic_types: Vec::new(),
                catalogs: Vec::new(),
                registers: Vec::new(),
                sections: Vec::new(),
                help: Vec::new(),
                reports: Vec::new(),
                queries: Vec::new(),
                commands: Vec::new(),
                findings: Vec::new(),
            },
            seen: Vec::new(),
        };
        module.register(&mut r);
        r.decls
    }

    /// The declarations as data, without the handlers.
    pub fn metadata(&self) -> ModuleMetadata {
        ModuleMetadata {
            manifest: self.manifest.clone(),
            analytic_types: self.analytic_types.clone(),
            catalogs: self.catalogs.clone(),
            registers: self.registers.clone(),
            sections: self.sections.clone(),
            help: self.help.clone(),
            reports: self.reports.iter().map(|h| h.decl.clone()).collect(),
            queries: self.queries.iter().map(|h| h.decl.clone()).collect(),
            commands: self.commands.iter().map(|h| h.decl.clone()).collect(),
        }
    }
}

/// The registrar of an over-ledger module: it registers the module's own data and has no access to
/// the ledger. Only [`Declarations::of`] creates it.
pub struct ExtensionRegistrar {
    decls: Declarations,
    /// The codes declared, to refuse a code twice.
    seen: Vec<String>,
}

impl ExtensionRegistrar {
    pub fn module(&self) -> &ModuleCode {
        &self.decls.manifest.code
    }

    /// Rejects a code outside the module's namespace or declared twice; returns `true` if the code
    /// is accepted.
    fn accept(&mut self, what: &str, code: &str, module_of_code: &str) -> bool {
        let module = self.decls.manifest.code.as_str();
        if module_of_code != module {
            self.decls.findings.push(format!(
                "модуль «{module}»: {what} «{code}» — поза простором назв модуля ({module}.…)"
            ));
            return false;
        }
        if self.seen.iter().any(|c| c == code) {
            self.decls.findings.push(format!(
                "модуль «{module}»: {what} «{code}» оголошено двічі"
            ));
            return false;
        }
        self.seen.push(code.to_string());
        true
    }

    fn accept_object(&mut self, what: &str, code: &ObjectCode) -> bool {
        self.accept(what, code.as_str(), code.module())
    }

    /// An analytic type of the module (never regulated).
    pub fn analytic_type(&mut self, decl: AnalyticTypeDecl) -> &mut Self {
        if self.accept_object("вид аналітики", &decl.code) {
            self.decls.analytic_types.push(decl);
        }
        self
    }

    /// Declares a catalog.
    pub fn catalog(&mut self, decl: CatalogDecl) -> &mut Self {
        if self.accept_object("довідник", &decl.code) {
            self.decls.catalogs.push(decl);
        }
        self
    }

    /// Declares an information register.
    pub fn register(&mut self, decl: RegisterDecl) -> &mut Self {
        if self.accept_object("регістр", &decl.code) {
            self.decls.registers.push(decl);
        }
        self
    }

    /// Declares a menu section.
    pub fn section(&mut self, decl: SectionDecl) -> &mut Self {
        if self.accept_object("розділ меню", &decl.code) {
            self.decls.sections.push(decl);
        }
        self
    }

    /// Declares a help page.
    pub fn help_page(&mut self, page: HelpPage) -> &mut Self {
        // The address of a page is the code of the module with `-` for `_`, alone or followed by
        // `-…` (`projects`, `projects-result`).
        let slug = page.slug.to_string();
        let prefix = self.decls.manifest.code.as_str().replace('_', "-");
        let owned = slug == prefix || slug.starts_with(&format!("{prefix}-"));
        let module_of_slug = if owned {
            self.decls.manifest.code.to_string()
        } else {
            String::new()
        };
        if self.accept("сторінка довідки", &format!("help:{slug}"), &module_of_slug)
        {
            self.decls.help.push(page);
        }
        self
    }

    /// Declares a report and its handler.
    pub fn report(&mut self, decl: ReportDecl, handler: impl ReportHandler + 'static) -> &mut Self {
        if self.accept_object("звіт", &decl.code) {
            self.decls.reports.push(Handled {
                decl,
                handler: Arc::new(handler),
            });
        }
        self
    }

    /// Declares a read-only method.
    pub fn query(&mut self, decl: MethodDecl, handler: impl QueryMethod + 'static) -> &mut Self {
        if self.accept("метод", &decl.name.to_string(), decl.name.module()) {
            self.decls.queries.push(Handled {
                decl,
                handler: Arc::new(handler),
            });
        }
        self
    }

    /// Declares a method that writes the module's data or saves a draft.
    pub fn command(
        &mut self,
        decl: MethodDecl,
        handler: impl CommandMethod + 'static,
    ) -> &mut Self {
        if self.accept("метод", &decl.name.to_string(), decl.name.module()) {
            self.decls.commands.push(Handled {
                decl,
                handler: Arc::new(handler),
            });
        }
        self
    }
}

/// Parses a handler's parameters into its typed input. A value that does not parse is reported as
/// invalid user input (the host has already validated the declared fields).
pub fn params<T: DeserializeOwned>(params: &Value) -> Result<T, SdkError> {
    serde_json::from_value(params.clone()).map_err(|e| {
        SdkError::invalid(vec![crate::error::FieldError {
            path: "params".to_string(),
            message: e.to_string(),
        }])
    })
}
