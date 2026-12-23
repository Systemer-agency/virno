//! The engine's extension points for over-ledger modules: what the `module-sdk` host
//! (`module-host`) registers their declarations with, and the second line of defence of the
//! boundary «an over-ledger module does not write the books».
//!
//! * [`ModuleBuilder::extension_method`] and [`ModuleBuilder::extension_report`] register a method
//!   described as data (its name, LIVR input and labels are known only at run time; the core's LIVR
//!   validates the input and reports every field error at once, 1001) and a report. Their handlers
//!   get a [`HostRead`] or a [`HostWrite`]. Only a module of tier [`ModuleTier::Extension`] can
//!   register them (otherwise the build fails), so a regulated module never gets a host or the
//!   host's calls from a reading context.
//! * [`HostRead::call`] / [`HostWrite::command`]: a nested call of a public core method **with the
//!   rights of the user** of the outer call. The static and object parts of the nested method's
//!   `ACCESS` are checked for that user here, because a method call from code
//!   (`WriteCtx::call_handler`, the key `nested`) trusts the check at the entry of the outer call
//!   and checks nothing about the nested method. A reading call runs in a dry run (rolled back).
//! * [`findings`]: the build check that a module of tier `Extension` declared nothing that belongs
//!   to the books (a document, a closing step, a calculator, a section of the accounting policy, a
//!   rule over the entries, an accumulation register or its ledger mirror, a regulated analytic
//!   type), and that every information register it declares is `Protected`, that is, not an input
//!   of the closing.

use std::sync::Arc;

use serde_json::Value;

use crate::app::{AppBuilder, ModuleBuilder, RepDecl};
use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::{Error, Result};
use crate::meta::ReportMeta;
use crate::platform::manifest::ModuleTier;
use crate::platform::report::{Report, ReportResult};
use crate::usecase::{Access, AuditPolicy, DryRun, Effect, InputCtx, RpcMethod};

/// What a handler of a module over the books reads through: the context of the call it runs in.
/// Made only by the engine for a handler registered with [`ModuleBuilder::extension_report`] or
/// [`ModuleBuilder::extension_method`].
pub struct HostRead<'c, 'a> {
    ctx: &'c ReadCtx<'a>,
}

impl<'c, 'a> HostRead<'c, 'a> {
    /// The call context (the module's register records, the business date).
    pub fn ctx(&self) -> &'c ReadCtx<'a> {
        self.ctx
    }

    /// Calls the public core method `method` with `params` for reading, with the rights of the
    /// outer call's user, in a dry run: nothing it writes is kept.
    pub fn call(&self, method: &str, params: Value) -> Result<Value> {
        let m = reading(self.ctx, method)?;
        allowed(self.ctx, m, &params)?;
        let mut nested = self.ctx.nested_write();
        nested
            .dry_call_method(method, params)?
            .ok_or_else(|| Error::MethodNotFound(method.to_string()))
    }
}

/// What a writing handler of a module over the books works through: the context of the call.
pub struct HostWrite<'c, 'a> {
    ctx: &'c mut WriteCtx<'a>,
}

impl<'a> HostWrite<'_, 'a> {
    /// The context of the call: the handler runs as its module (the records of its registers).
    pub fn ctx(&mut self) -> &mut WriteCtx<'a> {
        self.ctx
    }

    /// The context of the call to read (the business date, the records of the registers).
    pub fn reader(&self) -> &ReadCtx<'a> {
        self.ctx
    }

    /// [`HostRead::call`] inside this transaction: a dry run of it.
    pub fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        let m = reading(self.ctx, method)?;
        allowed(self.ctx, m, &params)?;
        self.ctx
            .dry_call_method(method, params)?
            .ok_or_else(|| Error::MethodNotFound(method.to_string()))
    }

    /// Calls the public core method `method` with `params` for writing, with the rights of the
    /// outer call's user, inside its transaction.
    pub fn command(&mut self, method: &str, params: Value) -> Result<Value> {
        let m = self
            .ctx
            .app()
            .rpc_method(method)
            .ok_or_else(|| Error::MethodNotFound(method.to_string()))?;
        allowed(self.ctx, m, &params)?;
        self.ctx.call_handler(method, params)
    }
}

/// The method `method`, a reading one.
fn reading<'a>(ctx: &ReadCtx<'a>, method: &str) -> Result<&'a RpcMethod> {
    let m = ctx
        .app()
        .rpc_method(method)
        .ok_or_else(|| Error::MethodNotFound(method.to_string()))?;
    if !m.ext().reads {
        return Err(Error::internal(format!(
            "метод «{method}» записує дані: модуль над обліком читає ним лише як командою"
        )));
    }
    Ok(m)
}

/// Checks access to method `m` with `params` for the user of `ctx`: the static part, then the
/// object part (5), as the dispatcher does at the entry of a call.
fn allowed(ctx: &ReadCtx<'_>, m: &RpcMethod, params: &Value) -> Result<()> {
    use crate::platform::api::access::check;
    let view = ctx.access();
    let access = &m.ext().access;
    check::check_static(
        ctx.app(),
        view,
        m.name(),
        access,
        params,
        &ctx.actor().user_id,
    )?;
    check::check_object(view, m.name(), access, &m.ext().filtered_refs, params, ctx)
}

/// Validates `params` against the LIVR schema `input` (built at run time, with the core's rules).
/// Returns the cleaned params, or every field error at once (1001), labelled with `labels`.
pub fn validate(
    app: &crate::app::App,
    input: &Value,
    labels: &'static [(&'static str, &'static str)],
    params: Value,
) -> Result<Value> {
    let params = crate::usecase::object_params(params)?;
    let validator = crate::usecase::rules::validator(input)?;
    validator
        .validate(&params)
        .map_err(|e| InputCtx::new(app, labels).livr_error(&e, input, &params))
}

/// The handler of an over-ledger module's method.
pub type HostHandler = Arc<dyn Fn(&mut HostWrite<'_, '_>, Value) -> Result<Value> + Send + Sync>;

/// The handler of a report of a module over the books: the params as the client sent them.
pub type HostReportFn =
    Arc<dyn Fn(&HostRead<'_, '_>, &Value) -> Result<ReportResult> + Send + Sync>;

/// An over-ledger module's method, described as data.
pub struct HostMethod {
    pub name: String,
    pub description: String,
    /// A reading method (`x-effect: NONE`, run in a dry run) or a writing one (`DATA`).
    pub reads: bool,
    pub access: Access,
    /// The LIVR schema of the input (`rpc.discover`, the check of the params).
    pub input: Value,
    pub labels: &'static [(&'static str, &'static str)],
    pub run: HostHandler,
}

/// A report of an over-ledger module.
struct HostReport {
    meta: ReportMeta,
    run: HostReportFn,
}

impl Report for HostReport {
    fn meta(&self) -> ReportMeta {
        self.meta.clone()
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        (self.run)(&HostRead { ctx }, params)
    }
}

impl ModuleBuilder<'_> {
    /// Whether the module being registered is a module over the books; an error of the build
    /// naming `what` when it is not.
    fn extension_only(&mut self, what: &str) -> bool {
        let module = self.id().as_str().to_string();
        let tier = self
            .app_ref()
            .manifests
            .iter()
            .find(|m| m.code == module)
            .map(|m| m.tier);
        if tier == Some(ModuleTier::Extension) {
            return true;
        }
        self.app().errors.push(format!(
            "модуль «{module}»: {what} з хостом module-sdk реєструє лише модуль ярусу над обліком"
        ));
        false
    }

    /// Whether the build has the catalog type `code`, registered earlier (by the core, the
    /// regulated modules or this module). The `module-sdk` host checks field references against it.
    // surface: the host of module-sdk checks the references of a declaration
    pub fn knows_catalog(&self, code: &str) -> bool {
        self.app_ref().catalogs.contains_key(code)
    }

    /// Whether the build has the section `code` of the menu (registered before).
    // surface: the host of module-sdk checks the place of a declaration
    pub fn knows_section(&self, code: &str) -> bool {
        self.app_ref().sections.contains_key(code)
    }

    /// The `module-sdk` host's rejections of an over-ledger module's declarations (a code outside
    /// the namespace, an unresolved reference, a contract version the build does not meet): build
    /// errors, all reported at once.
    // surface: the host of module-sdk fails the build with the findings of a
    // module over the books
    pub fn extension_findings(&mut self, findings: Vec<String>) -> &mut Self {
        if self.extension_only("перелік знахідок") {
            self.app().errors.extend(findings);
        }
        self
    }

    /// Registers an over-ledger module's method described as data. The core's LIVR validates its
    /// input before the handler runs and reports every field error at once (1001); a reading method
    /// runs in a dry run. Only a module of tier [`ModuleTier::Extension`] can register one.
    // surface: a method of a module over the books described as data, registered
    // by the host of module-sdk
    pub fn extension_method(&mut self, method: HostMethod) -> &mut Self {
        if !self.extension_only("метод") {
            return self;
        }
        let HostMethod {
            name,
            description,
            reads,
            access,
            input,
            labels,
            run,
        } = method;
        let mut info = crate::usecase::raw_info(&name, &description, access);
        info.labels = labels
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        info.input = input.clone();
        info.ext.read_only = reads;
        info.ext.reads = reads;
        info.ext.dry_run = Some(DryRun::Never);
        info.ext.effect = Some(if reads { Effect::None } else { Effect::Data });
        if reads {
            info.ext.audit = AuditPolicy::Skip;
        }
        let schema = input.clone();
        info.ext.input_errors = Some(crate::usecase::InputErrors(Arc::new(
            move |app: &crate::app::App, params: &Value| match validate(
                app,
                &schema,
                labels,
                params.clone(),
            ) {
                Err(Error::Validation { messages }) => messages,
                // saturate: only field errors are returned here; any other input error is the
                // handler's own and is raised when it runs
                Ok(_) | Err(_) => Vec::new(),
            },
        )));
        let handler = move |ctx: &mut WriteCtx<'_>, params: Value| -> Result<Value> {
            let params = validate(ctx.app(), &input, labels, params)?;
            if reads {
                ctx.probe(|c| run(&mut HostWrite { ctx: c }, params))
            } else {
                run(&mut HostWrite { ctx }, params)
            }
        };
        self.app()
            .rpc_usecase(RpcMethod::new(info, Arc::new(handler)));
        self
    }

    /// A report of a module over the books: its handler reads through a [`HostRead`]. Only a
    /// module of the tier [`ModuleTier::Extension`].
    // surface: a report of a module over the books, registered by the host of
    // module-sdk
    pub fn extension_report(&mut self, meta: ReportMeta, run: HostReportFn) -> RepDecl<'_> {
        self.extension_only("звіт");
        self.report(HostReport { meta, run })
    }
}

/// The second line of defence that keeps an over-ledger module out of the books (the first: the
/// `ExtensionRegistrar` of `module-sdk` has no method that touches the books). Lists what a module
/// of tier [`ModuleTier::Extension`] declared that belongs to the books, each as a build error in
/// Ukrainian.
pub(crate) fn findings(b: &AppBuilder) -> Vec<String> {
    let mut out = Vec::new();
    for m in b
        .manifests
        .iter()
        .filter(|m| m.tier == ModuleTier::Extension)
    {
        let module = m.code;
        let mut refuse = |what: String| {
            out.push(format!(
                "модуль над обліком «{module}» оголошує {what}: модуль над обліком не пише в облік і не бере участі в закритті"
            ));
        };
        for (code, e) in &b.documents {
            if e.meta.module == module {
                refuse(format!("документ «{code}», що проводиться в обліку"));
            }
        }
        for owner in &b.closing_step_modules {
            if owner == module {
                refuse("крок закриття місяця".to_string());
            }
        }
        for owner in &b.calculator_modules {
            if owner == module {
                refuse("калькулятор рухів регістрів".to_string());
            }
        }
        for o in b.policy_options.iter().filter(|o| o.module == module) {
            refuse(format!("параметр облікової політики «{}»", o.field.name));
        }
        for s in b.policy_sections.iter().filter(|s| s.key == module) {
            refuse(format!("розділ облікової політики «{}»", s.key));
        }
        for _ in b.invariants.iter().filter(|(_, owner)| owner == module) {
            refuse("правило над проводками".to_string());
        }
        for (code, owner) in &b.register_modules {
            if owner == module {
                refuse(format!("регістр накопичення «{code}» з рухами"));
            }
        }
        // An information register of the module is `protected`: the closing does not read it, so
        // writing a plan into a closed month leaves the month closed.
        for (code, owner) in &b.info_register_modules {
            let class = b.info_registers.get(code).map(|d| d.class);
            if owner == module && class != Some(crate::typed::DataClass::Protected) {
                refuse(format!(
                    "регістр відомостей «{code}» як вхід закриття місяця (клас {})",
                    // saturate: a register always has a class; «—» only names an impossible gap
                    class.map_or("—", crate::typed::DataClass::code)
                ));
            }
        }
        if let Some(types) = b.slot_ref::<crate::platform::analytics::decl::DeclaredTypes>() {
            for t in types
                .0
                .iter()
                .filter(|t| t.module == module && t.spec.regulated)
            {
                refuse(format!("регламентований вид аналітики «{}»", t.spec.code));
            }
        }
    }
    out
}
