//! Commands as data: the standard commands of every document and catalog type, the form commands,
//! and the `availableActions` of an instance.
//!
//! * [`resolve`] (called by `App::build`) fills the `actions` of every document type, catalog type
//!   and processor: the standard commands ([`StandardCommand`]) and the module's form commands
//!   ([`crate::meta::DocumentCommand`]), each with the `permission` of its method from
//!   `rpc.discover`.
//! * [`decorate_document`] / [`decorate_catalog_item`] add
//!   `availableActions: [{id, enabled, reason?}]` and `fieldStates` ([`crate::field_states`]) to
//!   every method that returns a document or a catalog item (`doc.get`, `doc.new`, `doc.save`, the
//!   form commands …): the server decides whether a command can run on this object now, and
//!   `reason` is the Ukrainian text the method returns when it is called anyway. `doc.list` gives
//!   every row the commands of a row ([`JournalRows`]).
//!
//! Caller permissions: a command whose method the caller may not call on this object is disabled
//! with the text of the 1007 rejection its method would return ([`Refusals`]); the permission is
//! checked first, then the state of the object. List responses carry the commands of the list
//! ([`list_actions`]), and forms carry what the caller may do with the objects of their reference
//! fields ([`RefAccess`]). For «Адміністратор» nothing changes.

use serde::Serialize;
use serde_json::Value;

use crate::app::AppBuilder;
use crate::catalog::CatalogItem;
use crate::ctx::ReadCtx;
use crate::document::Document;
use crate::error::Result;
use crate::fields::Fields;
use crate::meta::{
    CatalogCommand, CommandMeta, CommandScope, DocumentCommand, DocumentTypeMeta, StandardCommand,
};

/// Method that creates a document draft (`CREATE`).
pub const DOC_CREATE: &str = "doc.new";
pub const DOC_COPY: &str = "doc.copy";
pub const DOC_EDIT: &str = "doc.save";
pub const DOC_MARK_DELETION: &str = "doc.markDeleted";
pub const DOC_POST: &str = "doc.post";
pub const DOC_UNPOST: &str = "doc.unpost";
pub const CATALOG_CREATE: &str = "catalog.new";
pub const CATALOG_EDIT: &str = "catalog.save";
pub const CATALOG_MARK_DELETION: &str = "catalog.markDeleted";

/// Ids of the standard commands (`action:<id>` in the client).
pub fn standard_id(standard: StandardCommand) -> &'static str {
    match standard {
        StandardCommand::Create => "create",
        StandardCommand::Copy => "copy",
        StandardCommand::Edit => "edit",
        StandardCommand::MarkDeletion => "markDeletion",
        StandardCommand::Post => "post",
        StandardCommand::Unpost => "unpost",
        StandardCommand::Print => "print",
    }
}

fn standard(
    standard: StandardCommand,
    label: &str,
    scope: CommandScope,
    method: &str,
) -> CommandMeta {
    CommandMeta {
        id: standard_id(standard).to_string(),
        label: label.to_string(),
        scope,
        method: method.to_string(),
        needs: Vec::new(),
        destructive: false,
        irreversible: false,
        confirm: None,
        standard: Some(standard),
        permission: None,
        hint: None,
        params: Vec::new(),
    }
}

fn destructive(mut cmd: CommandMeta, confirm: &str) -> CommandMeta {
    cmd.destructive = true;
    cmd.confirm = Some(confirm.to_string());
    cmd
}

fn hint(mut cmd: CommandMeta, text: &str) -> CommandMeta {
    cmd.hint = Some(text.to_string());
    cmd
}

/// The standard commands of a document type: `CREATE`, `COPY`, `EDIT`, `MARK_DELETION`; `POST`,
/// `UNPOST` for postable types; `PRINT` when the type has print forms and printing is registered
/// (`print` is the method that prints a document, from the `PrintMethods` extension point).
pub fn document_standard_actions(meta: &DocumentTypeMeta, print: Option<&str>) -> Vec<CommandMeta> {
    use CommandScope as S;
    use StandardCommand as C;
    let mut out = vec![
        hint(
            standard(C::Create, "Створити", S::List, DOC_CREATE),
            "Нова чернетка документа (Ins)",
        ),
        hint(
            standard(C::Copy, "Скопіювати", S::Item, DOC_COPY),
            "Нова чернетка з тими самими реквізитами (F9)",
        ),
        hint(
            standard(C::Edit, "Записати", S::Item, DOC_EDIT),
            "Записати зміни документа (Ctrl+S)",
        ),
        destructive(
            standard(
                C::MarkDeletion,
                "Позначити на вилучення",
                S::Item,
                DOC_MARK_DELETION,
            ),
            "Позначити документ на вилучення? Проведення документа буде скасовано.",
        ),
    ];
    if meta.postable {
        out.push(hint(
            standard(C::Post, "Провести", S::Item, DOC_POST),
            "Записати рухи документа (Ctrl+Enter)",
        ));
        out.push(destructive(
            standard(C::Unpost, "Скасувати проведення", S::Item, DOC_UNPOST),
            "Скасувати проведення документа? Його рухи буде вилучено.",
        ));
    }
    if let Some(method) = print.filter(|_| meta.printable) {
        out.push(hint(
            standard(C::Print, "Друк", S::Item, method),
            "Друкована форма документа (Ctrl+P)",
        ));
    }
    out
}

/// The standard commands of a catalog type: `CREATE`, `EDIT`, `MARK_DELETION`, and `PRINT` when the
/// type has print forms (`print` is the method that prints a catalog item). Catalogs have no copy
/// method, so there is no `COPY`.
pub fn catalog_standard_actions(print: Option<&str>) -> Vec<CommandMeta> {
    use CommandScope as S;
    use StandardCommand as C;
    let mut out = vec![
        hint(
            standard(C::Create, "Створити", S::List, CATALOG_CREATE),
            "Новий елемент довідника (Ins)",
        ),
        hint(
            standard(C::Edit, "Записати", S::Item, CATALOG_EDIT),
            "Записати зміни елемента (Ctrl+S)",
        ),
        destructive(
            standard(
                C::MarkDeletion,
                "Позначити на вилучення",
                S::Item,
                CATALOG_MARK_DELETION,
            ),
            "Позначити елемент на вилучення?",
        ),
    ];
    if let Some(method) = print {
        out.push(hint(
            standard(C::Print, "Друк", S::Item, method),
            "Друкована форма елемента (Ctrl+P)",
        ));
    }
    out
}

/// A form command of a document type as a [`CommandMeta`]: `id` is the method.
pub fn form_command(cmd: &DocumentCommand) -> CommandMeta {
    CommandMeta {
        id: cmd.method.clone(),
        label: cmd.label.clone(),
        scope: CommandScope::Item,
        method: cmd.method.clone(),
        needs: cmd.needs.clone(),
        destructive: false,
        irreversible: false,
        confirm: None,
        standard: None,
        permission: None,
        hint: cmd.hint.clone(),
        params: cmd.params.clone(),
    }
}

/// A catalog card command as a [`CommandMeta`]; `id` is the method.
pub fn card_command(cmd: &CatalogCommand) -> CommandMeta {
    CommandMeta {
        id: cmd.method.clone(),
        label: cmd.label.clone(),
        scope: CommandScope::Item,
        method: cmd.method.clone(),
        needs: Vec::new(),
        destructive: false,
        irreversible: false,
        confirm: None,
        standard: None,
        permission: None,
        hint: cmd.hint.clone(),
        params: Vec::new(),
    }
}

/// Checks the params of a catalog card command's method against its calling convention
/// ([`CatalogCommand`]: `{org, id}`): the LIVR schema has `id`, and no key other than `org` and
/// `id` is required, because the card has nothing else to give. A method without a fixed schema is
/// not checked.
pub fn card_command_problems(method: &str, input: &Value) -> Vec<String> {
    let Some(schema) = input.as_object() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if !schema.contains_key("id") {
        out.push(format!(
            "command `{method}` of a card: the method takes no `id` (the card calls it with {{org, id}})"
        ));
    }
    for (key, rule) in schema {
        if key != "id" && key != "org" && is_required(rule) {
            out.push(format!(
                "command `{method}` of a card: the method requires `{key}`, which the card does not give (it calls with {{org, id}})"
            ));
        }
    }
    out
}

/// Checks a form command's parameters against the input of its method. Every `required` key of the
/// method's LIVR schema other than `doc` must be a command parameter, because the accountant has no
/// other way to give it (otherwise a form sending `{doc}` to `hr.staffSchedule.fill`, which
/// requires `source`, would make «Заповнити» always fail). Every command parameter must be a key of
/// the schema. A method without a fixed schema is not checked.
pub fn command_params_problems(cmd: &DocumentCommand, input: &Value) -> Vec<String> {
    let Some(schema) = input.as_object() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (key, rule) in schema {
        if key != "doc" && is_required(rule) && !cmd.params.iter().any(|p| &p.name == key) {
            out.push(format!(
                "command `{}` requires the parameter `{key}` that the form cannot give: declare it with `DocumentCommand::param`",
                cmd.method
            ));
        }
    }
    for p in &cmd.params {
        if p.name == "doc" || !schema.contains_key(&p.name) {
            out.push(format!(
                "command `{}`: parameter `{}` is not a parameter of the method",
                cmd.method, p.name
            ));
        }
    }
    out
}

/// Whether a rule of a LIVR schema requires its key.
fn is_required(rule: &Value) -> bool {
    match rule {
        Value::Array(rules) => rules.iter().any(|r| r == "required"),
        Value::String(r) => r == "required",
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::Object(_) => false,
    }
}

/// The permission of a command's method, its `x-access`; `None` if there is no such method.
fn permission_of(rpc: &rpc_kit::Registry<crate::usecase::Engine>, method: &str) -> Option<String> {
    rpc.get(method).map(|m| m.ext().access.x_access())
}

/// Fills the `actions` of all registered types and processors (`App::build` calls it after
/// resolving the print forms and processors). A module may give its own `actions`, which are kept
/// after the generated ones. Every method must be registered. The engine's standard methods are
/// left out when the application does not register them (an engine without its generic methods,
/// tests), and so is printing without the `print` crate.
pub(crate) fn resolve(app: &mut AppBuilder, errors: &mut Vec<String>) {
    let rpc = &app.rpc;
    for (code, e) in &app.catalogs {
        for cmd in e.meta.actions.iter().filter(|c| c.standard.is_none()) {
            if let Some(input) = rpc.get(&cmd.method).map(|m| m.info()) {
                errors.extend(
                    card_command_problems(&cmd.method, &input.input)
                        .into_iter()
                        .map(|p| format!("catalog `{code}`: {p}")),
                );
            }
        }
    }
    for (code, e) in &app.documents {
        for cmd in &e.meta.commands {
            if let Some(input) = rpc.get(&cmd.method).map(|m| m.info()) {
                errors.extend(
                    command_params_problems(cmd, &input.input)
                        .into_iter()
                        .map(|p| format!("document `{code}`: {p}")),
                );
            }
        }
    }
    let has = |m: &str| rpc.contains(m);
    let mut finish = |what: &str, generated: Vec<CommandMeta>, own: &mut Vec<CommandMeta>| {
        let mut all: Vec<CommandMeta> = generated
            .into_iter()
            .filter(|c| c.standard.is_none() || has(&c.method))
            .collect();
        all.append(own);
        let mut seen = std::collections::HashSet::new();
        for c in &mut all {
            if !has(&c.method) {
                errors.push(format!(
                    "{what}: command `{}` calls method `{}` that is not registered",
                    c.id, c.method
                ));
            }
            if !seen.insert(c.id.clone()) {
                errors.push(format!("{what}: command `{}` is given twice", c.id));
            }
            c.permission = permission_of(rpc, &c.method);
        }
        *own = all;
    };
    let print_metas: Vec<crate::platform::print::PrintFormMeta> =
        app.print_forms.values().map(|e| e.meta.clone()).collect();
    let (doc_print, catalog_print) = match &app.hooks.print_methods {
        Some((d, c)) => (
            Some(d.as_str()).filter(|m| has(m)),
            Some(c.as_str()).filter(|m| has(m)),
        ),
        None => (None, None),
    };
    for (code, e) in app.documents.iter_mut() {
        let mut generated = document_standard_actions(&e.meta, doc_print);
        generated.extend(e.meta.commands.iter().map(form_command));
        finish(
            &format!("document `{code}`"),
            generated,
            &mut e.meta.actions,
        );
    }
    for (code, e) in app.catalogs.iter_mut() {
        let printable = print_metas.iter().any(|f| f.prints_catalog(code));
        let generated = catalog_standard_actions(catalog_print.filter(|_| printable));
        finish(&format!("catalog `{code}`"), generated, &mut e.meta.actions);
    }
    for (code, p) in app.processors.iter_mut() {
        let generated = match &p.method {
            Some(m) => vec![CommandMeta {
                id: "run".to_string(),
                label: p.label.clone(),
                scope: CommandScope::List,
                method: m.clone(),
                needs: Vec::new(),
                destructive: false,
                irreversible: false,
                confirm: None,
                standard: None,
                permission: None,
                hint: p.hint.clone(),
                params: Vec::new(),
            }],
            None => Vec::new(),
        };
        finish(&format!("processor `{code}`"), generated, &mut p.actions);
    }
}

/// Whether a command of an instance can run now (`availableActions`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AvailableAction {
    pub id: String,
    pub enabled: bool,
    /// Why the command cannot run (Ukrainian), when `enabled` is `false`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(default)]
    pub reason: Option<String>,
    /// The values a form command with params proposes for this document (`{source:
    /// "PREVIOUS"}`: a staffing table in force is copied); the dialog of the command starts
    /// with them.
    // `crate::meta::DocumentCommand::params`, from `crate::DocumentType::command_params`
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(default)]
    pub params: Option<Value>,
}

impl AvailableAction {
    /// The command `id`: enabled without a `reason`, disabled with it.
    pub fn of(id: &str, reason: Option<String>) -> Self {
        AvailableAction {
            id: id.to_string(),
            enabled: reason.is_none(),
            reason,
            params: None,
        }
    }
}

/// Text of a document that is not stored yet.
pub const NOT_SAVED: &str = "Документ ще не записано";
/// Text of `UNPOST` of a document that is not posted.
pub const NOT_POSTED: &str = "Документ не проведено";
/// Text of `POST` of a document marked for deletion (the error of `doc.post`).
pub const MARKED_NOT_POSTABLE: &str =
    "Документ позначено на вилучення; зніміть позначку, щоб провести його";

/// Text of an item of a catalog that is not stored yet.
pub const ITEM_NOT_SAVED: &str = "Елемент ще не записано";

/// The text of the `PeriodLocked` error (1002) when `date` of `org` is in the closed period.
pub(crate) fn period_locked_text(
    ctx: &ReadCtx<'_>,
    org: &kernel::Id,
    date: chrono::NaiveDate,
) -> Result<Option<String>> {
    match ctx.check_period_open(org, date) {
        Ok(()) => Ok(None),
        Err(e @ crate::error::Error::PeriodLocked { .. }) => Ok(Some(e.to_string())),
        Err(e) => Err(e),
    }
}

/// The `PeriodLocked` text if one of the dates is in the closed period.
fn locked_reason(
    ctx: &ReadCtx<'_>,
    doc: &Document,
    stored: Option<&Document>,
) -> Result<Option<String>> {
    // The day each version is booked on (`DocumentType::booked_on`), none when not booked yet.
    let edited = ctx.booked_day(doc)?.map(|d| (doc.org, d));
    let stored = match stored {
        Some(s) => ctx.booked_day(s)?.map(|d| (s.org, d)),
        None => None,
    };
    for (org, date) in stored
        .filter(|stored| Some(*stored) != edited)
        .into_iter()
        .chain(edited)
    {
        if let Some(text) = period_locked_text(ctx, &org, date)? {
            return Ok(Some(text));
        }
    }
    Ok(None)
}

/// The object a command of an instance acts on: a document or a catalog item of the type, with
/// what the rules of its method's `ACCESS` look at.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Instance<'a> {
    /// `true` for a document type, `false` for a catalog type.
    pub document: bool,
    pub code: &'a str,
    /// The object is stored (`Rule::New`: `EDIT` instead of `CREATE`).
    pub stored: bool,
    /// The stored document is posted (`Rule::Save`, `Repost`: `POST`; `MarkPosted`: `UNPOST`).
    pub posted: bool,
}

/// The permissions the caller needs (all of them) to act on `s` through a method with `access`. A
/// target that the instance does not determine (a code of a parameter of another kind, a resolver)
/// needs nothing here, because the method checks it when it is called («availableActions»).
pub(crate) fn needs_of(
    access: &crate::usecase::Access,
    s: Instance<'_>,
) -> Vec<crate::platform::access::PermCode> {
    use crate::platform::access::{CatAction, DocAction, PermCode};
    use crate::usecase::{Access, OwnerAction, Rule, Target};
    let code_of = |t: Target, document: bool| -> Option<String> {
        match t {
            Target::Fixed(o) => Some(o.code().to_string()),
            Target::Param(_)
            | Target::Codes(_)
            | Target::Id(_)
            | Target::Body(_)
            | Target::Via(..)
                if s.document == document =>
            {
                Some(s.code.to_string())
            }
            Target::Param(_)
            | Target::Codes(_)
            | Target::Id(_)
            | Target::Body(_)
            | Target::Via(..) => None,
        }
    };
    let mut out: Vec<PermCode> = Vec::new();
    match *access {
        Access::Document(a, t, rule) => {
            let Some(code) = code_of(t, true) else {
                return out;
            };
            let a = match rule {
                Some(Rule::New(_) | Rule::Save { .. }) if !s.stored => DocAction::Create,
                Some(_) | None => a,
            };
            out.push(PermCode::document(&code, a));
            match rule {
                Some(Rule::Save { .. } | Rule::Repost) if s.stored && s.posted => {
                    out.push(PermCode::document(&code, DocAction::Post));
                }
                Some(Rule::MarkPosted) if s.posted => {
                    out.push(PermCode::document(&code, DocAction::Unpost));
                }
                Some(_) | None => {}
            }
        }
        Access::Catalog(a, t, rule) => {
            let Some(code) = code_of(t, false) else {
                return out;
            };
            let a = match rule {
                Some(Rule::New(_) | Rule::Save { .. }) if !s.stored => CatAction::Create,
                Some(_) | None => a,
            };
            out.push(PermCode::catalog(&code, a));
        }
        Access::Owner(a, _) => out.push(match (s.document, a) {
            (true, OwnerAction::Read) => PermCode::document(s.code, DocAction::Read),
            (true, OwnerAction::Edit) => PermCode::document(s.code, DocAction::Edit),
            (false, OwnerAction::Read) => PermCode::catalog(s.code, CatAction::Read),
            (false, OwnerAction::Edit) => PermCode::catalog(s.code, CatAction::Edit),
        }),
        Access::Processor(c, a) => out.push(PermCode::processor(c, a)),
        Access::Special(sp) => out.push(PermCode::special(sp.code())),
        Access::Report(Target::Fixed(o)) => out.push(PermCode::report(o.code())),
        Access::Object(k, action, Target::Fixed(o)) => {
            out.push(PermCode::object(k, o.code(), action));
        }
        Access::Report(_)
        | Access::Object(..)
        | Access::Anonymous
        | Access::Public
        | Access::SelfOr(..)
        | Access::Switch(..)
        | Access::Resolve(_) => {}
    }
    out
}

/// The caller's 1007 rejection texts (the `reason` of a disabled command is the text its method
/// returns), each computed once: a rejection names the roles that grant the permission, and the
/// journal asks for the same one on every row.
#[derive(Default)]
pub(crate) struct Refusals {
    memo: std::collections::HashMap<(String, String), String>,
}

impl Refusals {
    /// Why the caller cannot call `method` on `s`; `None` if they can, as far as the instance
    /// tells.
    pub(crate) fn of(
        &mut self,
        ctx: &ReadCtx<'_>,
        method: &str,
        s: Instance<'_>,
    ) -> Option<String> {
        let view = ctx.access();
        if view.is_all() {
            return None;
        }
        let access = ctx.app().rpc_method(method)?.ext().access;
        let perms = needs_of(&access, s);
        let missing = perms.iter().find(|p| !view.can_code(p))?;
        Some(
            self.memo
                .entry((method.to_string(), missing.as_str().to_string()))
                .or_insert_with(|| refusal_text(view, method, missing))
                .clone(),
        )
    }

    /// Why the caller lacks `p`; `None` if they have it.
    pub(crate) fn of_perm(
        &mut self,
        ctx: &ReadCtx<'_>,
        method: &str,
        p: &crate::platform::access::PermCode,
    ) -> Option<String> {
        let view = ctx.access();
        if view.can_code(p) {
            return None;
        }
        Some(
            self.memo
                .entry((method.to_string(), p.as_str().to_string()))
                .or_insert_with(|| refusal_text(view, method, p))
                .clone(),
        )
    }
}

/// Why the caller cannot change a stored or a new instance at all («Форма документа», «Довідник»:
/// «Коли немає жодного права змінювати — поля лише для читання»): the 1007 rejection of the type's
/// `EDIT` command («Записати», `doc.save` / `catalog.save`). It is the very `reason` of
/// `availableActions[id=edit]` ([`actions_of`], [`catalog_actions`]), so the form and the command
/// show one text. A stored document needs `EDIT` (and `POST` if it is posted, because saving a
/// posted document reposts it), a new one `CREATE` ([`needs_of`]). `None` if the caller may save
/// it, as far as the permissions tell (the closed period and the like are other sources of
/// `fieldStates`).
pub(crate) fn edit_refusal(ctx: &ReadCtx<'_>, s: Instance<'_>) -> Option<String> {
    if ctx.access().is_all() {
        return None;
    }
    let actions = if s.document {
        &ctx.app().document_meta(s.code)?.actions
    } else {
        &ctx.app().catalog_meta(s.code)?.actions
    };
    let edit = actions
        .iter()
        .find(|a| a.standard == Some(StandardCommand::Edit))?;
    Refusals::default().of(ctx, &edit.method, s)
}

/// The text of the 1007 `NO_PERMISSION` rejection.
fn refusal_text(
    view: &crate::platform::access::AccessView,
    method: &str,
    p: &crate::platform::access::PermCode,
) -> String {
    // `Display` of the refusal is its message
    crate::platform::api::access::refusal::no_permission(view, Some(method), Some(p)).to_string()
}

/// The commands of a type's list, decided for the type and not for a row: the `availableActions` of
/// the list response. The client uses them to enable Ins and F9 in the journal and the commands of
/// a catalog list, and shows the reason.
///
/// * The journal of a document type (`doc.list` with one type): «Створити» (Ins) and «Скопіювати»
///   (F9) need `CREATE` of the type; a system type (`month_closing`) is created only by its module.
///   The rows keep their own commands (`items[].availableActions`).
/// * A catalog list (`catalog.list`): every command of an item of the type («Створити», «Записати»,
///   «Позначити на вилучення», «Друк»). A catalog item has no state that changes them (no period
///   lock, no posting), so the rows carry none.
pub fn list_actions(
    ctx: &dyn crate::InteractiveReads,
    document: bool,
    code: &str,
) -> Vec<AvailableAction> {
    let ctx = crate::platform::api::interactive::platform_reads(ctx);
    let mut refusals = Refusals::default();
    if document {
        let Some(m) = ctx.app().document_meta(code) else {
            return Vec::new();
        };
        let system = m.system.then(|| {
            format!(
                "Документ «{}» є службовим і змінюється лише своїм модулем",
                m.label
            )
        });
        let s = Instance {
            document,
            code,
            stored: false,
            posted: false,
        };
        return m
            .actions
            .iter()
            .filter(|a| {
                matches!(
                    a.standard,
                    Some(StandardCommand::Create | StandardCommand::Copy)
                )
            })
            .map(|a| {
                let reason = refusals.of(ctx, &a.method, s).or_else(|| system.clone());
                AvailableAction::of(&a.id, reason)
            })
            .collect();
    }
    let Some(m) = ctx.app().catalog_meta(code) else {
        return Vec::new();
    };
    m.actions
        .iter()
        .map(|a| {
            let s = Instance {
                document,
                code,
                stored: a.scope != CommandScope::List,
                posted: false,
            };
            AvailableAction::of(&a.id, refusals.of(ctx, &a.method, s))
        })
        .collect()
}

/// The id of the journal's «Перепровести за період…» (`doc.repost {org, from, to}`). It is a
/// command of the journal, not of a type: it reposts the documents of every type in the range.
pub const JOURNAL_REPOST: &str = "repost";

/// The commands of the journal itself (`doc.list`, regardless of its types): «Перепровести за
/// період…» with `special:audit` (the brick «Журнал змін і цілісність»); without it, the command is
/// disabled with the text of the `doc.repost` rejection. None if the build has no `doc.repost`.
pub fn journal_actions(ctx: &dyn crate::InteractiveReads) -> Vec<AvailableAction> {
    let ctx = crate::platform::api::interactive::platform_reads(ctx);
    if ctx.app().rpc_method("doc.repost").is_none() {
        return Vec::new();
    }
    let any = Instance {
        document: true,
        code: "",
        stored: false,
        posted: false,
    };
    vec![AvailableAction::of(
        JOURNAL_REPOST,
        Refusals::default().of(ctx, "doc.repost", any),
    )]
}

/// What the caller may do with the objects that a reference field of a form names: «Відкрити
/// картку» (Shift+F4) or a base document needs `READ` of its type, «Створити з поля» needs
/// `CREATE`. Only the types where the caller lacks one of these are listed, so there are none for
/// «Адміністратор».
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RefAccess {
    /// `refType` of the fields (the code of a catalog or of a document type).
    pub ref_type: String,
    pub open: bool,
    pub create: bool,
    /// The text of the rejection for the first missing action (opening first).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// [`RefAccess`] of the reference fields `fields` (the header and the tables of an assembled form).
pub(crate) fn ref_access<'f>(
    ctx: &ReadCtx<'_>,
    fields: impl Iterator<Item = &'f crate::meta::FieldMeta>,
) -> Vec<RefAccess> {
    use crate::platform::access::{CatAction, DocAction, PermCode};
    if ctx.access().is_all() {
        return Vec::new();
    }
    let mut refusals = Refusals::default();
    let mut out: Vec<RefAccess> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for f in fields {
        let Some(ref_type) = f.ref_type.as_deref() else {
            continue;
        };
        if f.kind != crate::meta::FieldKind::Ref || !seen.insert(ref_type.to_string()) {
            continue;
        }
        let document = f.ref_kind == Some(crate::meta::RefKind::Document);
        let (read, create, open_method, create_method) = if document {
            (
                PermCode::document(ref_type, DocAction::Read),
                PermCode::document(ref_type, DocAction::Create),
                "doc.get",
                DOC_CREATE,
            )
        } else {
            (
                PermCode::catalog(ref_type, CatAction::Read),
                PermCode::catalog(ref_type, CatAction::Create),
                "catalog.get",
                CATALOG_CREATE,
            )
        };
        let no_open = refusals.of_perm(ctx, open_method, &read);
        let no_create = refusals.of_perm(ctx, create_method, &create);
        if no_open.is_none() && no_create.is_none() {
            continue;
        }
        out.push(RefAccess {
            ref_type: ref_type.to_string(),
            open: no_open.is_none(),
            create: no_create.is_none(),
            reason: no_open.or(no_create),
        });
    }
    out
}

/// `availableActions` of a document (the edited one for `doc.recalculate`, the stored one for
/// `doc.get`):
/// * a system type (`month_closing`): the commands that change it are unavailable, because its
///   module changes it (the text of the 1006 error of `doc.save`);
/// * not stored yet: `COPY`, `MARK_DELETION`, `UNPOST`, `PRINT` are unavailable;
/// * in the closed period (the stored date or the edited one): `EDIT`, `POST`, `UNPOST`,
///   `MARK_DELETION` are unavailable with the `PeriodLocked` text; `COPY` stays (the copy gets an
///   open date);
/// * marked for deletion: `POST` is unavailable (the error of `doc.post`);
/// * not posted: `UNPOST` is unavailable;
/// * frozen, because the withdrawal rule of the type or of its extensions refuses
///   ([`crate::platform::withdraw::document_reason`], the same rule that `doc.unpost` and
///   `doc.markDeleted` apply: a tax invoice registered in ЄРПН, a sale changed by an adjustment, a
///   filed declaration): `UNPOST` and setting the mark (`MARK_DELETION` of a document not marked
///   yet) are unavailable with the text of the rule;
/// * `PRINT`: no print form applies to the document;
/// * a form command: unavailable while one of its `needs` fields is blank («Заповніть …»), or while
///   the check of the fill command (`DocumentType::fill_command`, `fill_check`) gives a reason
///   against it.
pub fn document_actions(ctx: &ReadCtx<'_>, doc: &Document) -> Result<Vec<AvailableAction>> {
    let stored = ctx.document_opt(&doc.id)?;
    let locked = locked_reason(ctx, doc, stored.as_ref())?;
    actions_of(
        ctx,
        doc,
        stored.as_ref(),
        locked,
        &mut Refusals::default(),
        |_| true,
    )
}

/// The rows of one journal page (`doc.list`) and their `availableActions`
/// ([`JournalRows::actions`]). The closed period of each organization is read once per page,
/// because finding who set the lock date takes a query of the change log.
#[derive(Default)]
pub struct JournalRows {
    /// org → the lock date and its author; `None` if there is no closed period.
    locks: std::collections::HashMap<kernel::Id, Option<(chrono::NaiveDate, Option<String>)>>,
    /// The caller's rejection texts, each computed once per page.
    refusals: Refusals,
}

impl JournalRows {
    /// `availableActions` of a row: the commands the journal can run on the selected stored
    /// document (`COPY`, `MARK_DELETION`, `POST`, `UNPOST`, `PRINT`), with the reasons of
    /// [`document_actions`].
    pub fn actions(
        &mut self,
        ctx: &dyn crate::InteractiveReads,
        doc: &Document,
    ) -> Result<Vec<AvailableAction>> {
        let ctx = crate::platform::api::interactive::platform_reads(ctx);
        let locked = match ctx.booked_day(doc)? {
            Some(day) => self.locked_text(ctx, &doc.org, day)?,
            None => None,
        };
        actions_of(ctx, doc, Some(doc), locked, &mut self.refusals, |a| {
            matches!(
                a.standard,
                Some(
                    StandardCommand::Copy
                        | StandardCommand::MarkDeletion
                        | StandardCommand::Post
                        | StandardCommand::Unpost
                        | StandardCommand::Print
                )
            )
        })
    }

    /// [`period_locked_text`] with the lock of `org` read once.
    fn locked_text(
        &mut self,
        ctx: &ReadCtx<'_>,
        org: &kernel::Id,
        date: chrono::NaiveDate,
    ) -> Result<Option<String>> {
        if !self.locks.contains_key(org) {
            let lock = match ctx.lock_date(org)? {
                // The lock date error itself carries who set the lock.
                Some(lock) => match ctx.check_period_open(org, lock) {
                    Err(crate::error::Error::PeriodLocked { by, .. }) => Some((lock, by)),
                    Err(e) => return Err(e),
                    Ok(()) => None,
                },
                None => None,
            };
            self.locks.insert(*org, lock);
        }
        Ok(match self.locks.get(org).cloned().flatten() {
            Some((lock_date, by)) if date <= lock_date => Some(
                crate::error::Error::PeriodLocked {
                    date,
                    lock_date,
                    by,
                    hint: None,
                }
                .to_string(),
            ),
            _ => None,
        })
    }
}

/// [`document_actions`] for the commands that `which` selects. `stored` is the stored version,
/// `locked` the closed-period text.
fn actions_of(
    ctx: &ReadCtx<'_>,
    doc: &Document,
    stored: Option<&Document>,
    locked: Option<String>,
    refusals: &mut Refusals,
    which: impl Fn(&CommandMeta) -> bool,
) -> Result<Vec<AvailableAction>> {
    let Some(meta) = ctx.app().document_meta(&doc.doc_type) else {
        return Ok(Vec::new());
    };
    let system = meta.system.then(|| {
        format!(
            "Документ «{}» є службовим і змінюється лише своїм модулем",
            meta.label
        )
    });
    let posted = stored.is_some_and(Document::is_posted);
    // saturate: a new (unstored) document keeps its own deletion mark
    let marked = stored.map_or(doc.deletion_mark, |s| s.deletion_mark);
    let instance = Instance {
        document: true,
        code: &doc.doc_type,
        stored: stored.is_some(),
        posted,
    };
    // The withdrawal rule of the stored document, which `doc.unpost` and
    // `doc.markDeleted {mark: true}` consult after the closed-period check. It is consulted only
    // when one of the two commands gets that far: the document is posted (unposting) or not yet
    // marked (marking).
    let withdraws = meta.actions.iter().any(|a| {
        which(a)
            && match a.standard {
                Some(StandardCommand::Unpost) => posted,
                Some(StandardCommand::MarkDeletion) => !marked,
                Some(_) | None => false,
            }
    });
    let withdrawal = match stored {
        Some(stored) if withdraws && system.is_none() && locked.is_none() => {
            crate::platform::withdraw::document_reason(ctx, stored)?
        }
        Some(_) | None => None,
    };
    let mut out = Vec::new();
    for a in meta.actions.iter().filter(|a| which(a)) {
        // The permission comes first, because the method rejects the call before it looks at the
        // document; posting a not-yet-saved draft is `doc.save {post}`, which needs `CREATE` too.
        let denied = match a.standard {
            Some(StandardCommand::Post) if stored.is_none() => refusals
                .of(ctx, DOC_CREATE, instance)
                .or_else(|| refusals.of(ctx, &a.method, instance)),
            Some(_) | None => refusals.of(ctx, &a.method, instance),
        };
        let reason = match denied {
            Some(denied) => Some(denied),
            None => match a.standard {
                Some(StandardCommand::Create) => system.clone(),
                Some(StandardCommand::Copy) => system
                    .clone()
                    .or_else(|| stored.is_none().then(|| NOT_SAVED.to_string())),
                Some(StandardCommand::Edit) => system.clone().or_else(|| locked.clone()),
                // Clearing the mark of a marked document withdraws nothing.
                Some(StandardCommand::MarkDeletion) => system
                    .clone()
                    .or_else(|| stored.is_none().then(|| NOT_SAVED.to_string()))
                    .or_else(|| locked.clone())
                    .or_else(|| withdrawal.clone().filter(|_| !marked)),
                Some(StandardCommand::Post) => system
                    .clone()
                    .or_else(|| marked.then(|| MARKED_NOT_POSTABLE.to_string()))
                    .or_else(|| locked.clone()),
                Some(StandardCommand::Unpost) => system
                    .clone()
                    .or_else(|| stored.is_none().then(|| NOT_SAVED.to_string()))
                    .or_else(|| (!posted).then(|| NOT_POSTED.to_string()))
                    .or_else(|| locked.clone())
                    .or_else(|| withdrawal.clone()),
                Some(StandardCommand::Print) => match stored {
                    None => Some(NOT_SAVED.to_string()),
                    Some(stored) if !prints(ctx, stored)? => Some(format!(
                        "Для документа «{}» не зареєстровано друкованих форм",
                        meta.label
                    )),
                    Some(_) => None,
                },
                None => match needs_reason(meta, &a.needs, doc) {
                    Some(r) => Some(r),
                    None => fill_reason(ctx, doc, &a.method)?,
                },
            },
        };
        let mut action = AvailableAction::of(&a.id, reason);
        if a.standard.is_none() && !a.params.is_empty() && action.enabled {
            action.params = ctx
                .app()
                .document_type(&doc.doc_type)?
                .command_params(ctx, doc, &a.method)?;
        }
        out.push(action);
    }
    Ok(out)
}

/// Whether a print form of the type applies to the stored document (`print.form.list
/// {document}` is not empty), without reading the document again.
fn prints(ctx: &ReadCtx<'_>, doc: &Document) -> Result<bool> {
    let print = crate::PrintCtx::new(*ctx);
    for f in ctx.app().document_print_forms(&doc.doc_type) {
        if ctx.app().print_form_impl(&f.code)?.applies(&print, doc)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Why the type's fill command (`DocumentType::fill_command`) cannot run on `doc` now: the error
/// text of its declared cheap check (`DocumentType::fill_check`), the same error that rejects the
/// press. There is no trial fill, because a read does not recalculate. An internal error fails the
/// whole response.
fn fill_reason(ctx: &ReadCtx<'_>, doc: &Document, method: &str) -> Result<Option<String>> {
    let ty = ctx.app().document_type(&doc.doc_type)?;
    if ty.fill_command() != Some(method) {
        return Ok(None);
    }
    match ty.fill_check(ctx, doc) {
        Ok(()) => Ok(None),
        Err(e @ (crate::error::Error::Internal(_) | crate::error::Error::Fatal(_))) => Err(e),
        Err(e) => Ok(Some(e.to_string())),
    }
}

/// Checks whether the «Заповнити» form command `method` of the type of `doc` may run. The same
/// check decides whether the command is shown as available ([`document_actions`]). It fails if a
/// field the command needs is blank («Заповніть поля: …», as an error of the first such field) or
/// if the declared check of the type rejects it (`DocumentType::fill_check`). The core runs it
/// before the command (`DocInput::fill`). A method other than the fill command of the type is not
/// checked here.
pub(crate) fn fill_press_check(ctx: &ReadCtx<'_>, doc: &Document, method: &str) -> Result<()> {
    let ty = ctx.app().document_type(&doc.doc_type)?;
    if ty.fill_command() != Some(method) {
        return Ok(());
    }
    if let Some(meta) = ctx.app().document_meta(&doc.doc_type)
        && let Some(cmd) = meta.commands.iter().find(|c| c.method == method)
        && let Some((field, text)) = needs_missing(meta, &cmd.needs, doc)
    {
        return Err(crate::error::Error::field(field, text));
    }
    ty.fill_check(ctx, doc)
}

/// «Заповніть поля: Контрагент, Склад» when a field a form command needs is blank.
fn needs_reason(meta: &DocumentTypeMeta, needs: &[String], doc: &Document) -> Option<String> {
    needs_missing(meta, needs, doc).map(|(_, text)| text)
}

/// The first blank field a form command needs, and the message naming all of them («Заповніть поля:
/// Контрагент, Склад»). The message is the reason the command is unavailable and, on pressing
/// «Заповнити», the error of that field ([`fill_press_check`]).
fn needs_missing<'a>(
    meta: &DocumentTypeMeta,
    needs: &'a [String],
    doc: &Document,
) -> Option<(&'a str, String)> {
    let blank: Vec<&String> = needs.iter().filter(|f| doc.header.is_blank(f)).collect();
    let first = blank.first()?;
    let labels: Vec<&str> = blank
        .iter()
        .map(|f| {
            meta.header_field(f)
                // saturate: a field missing from the metadata is named by its key
                .map_or(f.as_str(), |m| m.label.as_str())
        })
        .collect();
    Some((
        first.as_str(),
        format!("Заповніть поля: {}", labels.join(", ")),
    ))
}

/// `availableActions` of a catalog item. Catalogs have no period lock and no posting, so every
/// command of a stored item is available (`MARK_DELETION` sets or clears the mark), except marking
/// a card that the withdrawal rule of its type rejects ([`crate::platform::withdraw::card_reason`],
/// the same rule `catalog.markDeleted` uses): that command is disabled with the rejection text. An
/// item not yet stored (`catalog.new`) cannot be marked or printed («Елемент ще не записано»). The
/// list still comes from the server, so the client renders catalogs and documents the same way.
pub fn catalog_actions(
    ctx: &dyn crate::InteractiveReads,
    item: &CatalogItem,
) -> Result<Vec<AvailableAction>> {
    let ctx = crate::platform::api::interactive::platform_reads(ctx);
    let Some(meta) = ctx.app().catalog_meta(&item.catalog_type) else {
        return Ok(Vec::new());
    };
    let saved = ctx.catalog_item_opt(&item.id)?;
    let stored = saved.is_some();
    let instance = Instance {
        document: false,
        code: &item.catalog_type,
        stored,
        posted: false,
    };
    // The withdrawal rule of the stored card, which `catalog.markDeleted {mark: true}` consults;
    // clearing the mark of a marked card withdraws nothing.
    let withdrawal = match &saved {
        Some(saved)
            if !saved.deletion_mark
                && meta
                    .actions
                    .iter()
                    .any(|a| a.standard == Some(StandardCommand::MarkDeletion)) =>
        {
            crate::platform::withdraw::card_reason(ctx, &item.catalog_type, saved)?
        }
        Some(_) | None => None,
    };
    let mut refusals = Refusals::default();
    Ok(meta
        .actions
        .iter()
        .map(|a| {
            // The permission first, as the method answers.
            let reason = refusals
                .of(ctx, &a.method, instance)
                .or_else(|| match a.standard {
                    Some(StandardCommand::MarkDeletion | StandardCommand::Print) if !stored => {
                        Some(ITEM_NOT_SAVED.to_string())
                    }
                    Some(StandardCommand::MarkDeletion) => withdrawal.clone(),
                    // A card command that a module adds (`CatalogCommand`) acts on a saved item.
                    None if !stored => Some(ITEM_NOT_SAVED.to_string()),
                    _ => None,
                });
            AvailableAction::of(&a.id, reason)
        })
        .collect())
}

/// Adds the state of a document (`availableActions`, `fieldStates` and the figures of its matrices,
/// `matrixInfo`) to its API representation. Every method that returns a document calls it (or
/// [`document_response`]), so after every command the form gets the server's current state.
pub fn decorate_document(ctx: &ReadCtx<'_>, doc: &Document, json: &mut Value) -> Result<()> {
    // Code, not a form, reads the response of a method called from code.
    if crate::platform::api::call::in_code_call() {
        return Ok(());
    }
    let actions = document_actions(ctx, doc)?;
    if !actions.is_empty() {
        json["availableActions"] = serde_json::to_value(actions)?;
    }
    if let Some(meta) = ctx.app().document_meta(&doc.doc_type) {
        let fields = meta
            .fields
            .iter()
            .chain(meta.tables.iter().flat_map(|t| t.fields.iter()));
        let refs = ref_access(ctx, fields);
        if !refs.is_empty() {
            json["refAccess"] = serde_json::to_value(refs)?;
        }
        // «Розподілити рядок»: the part amounts of each split row, for the «Сума» hint of the
        // dialog; the server splits them the way posting does
        let parts = crate::platform::analytics::split::amounts_of(meta, doc)?;
        if !parts.is_empty() {
            json["splitAmounts"] = serde_json::to_value(parts)?;
        }
        // The matrix figures that the grid shows around the cells.
        if let Ok(ty) = ctx.app().document_type(&doc.doc_type)
            && let Some(info) = super::matrix::document_info(ctx, meta, ty, doc)?
        {
            json["matrixInfo"] = info;
        }
    }
    // Where the values the blocks «Аналітика» took by default come from.
    let defaults = crate::platform::analytics::doc::default_sources(ctx, doc)?;
    if !defaults.is_empty() {
        json["analyticsDefaults"] = serde_json::to_value(defaults)?;
    }
    crate::field_states::decorate_document(ctx, doc, json)
}

/// The API representation of a document with its state ([`decorate_document`]).
///
/// A damaged stored document (`crate::document::damage`) opens too. The response is built from the
/// values that can be read, but it keeps the stored values of the damaged fields, so the form shows
/// what the database holds (saving rejects them until the accountant fixes them). It lists the
/// damaged fields in `damaged: [{field, message, code: "DAMAGED"}]`. Posting, printing and copying
/// are disabled, with the damage as the reason.
pub fn document_response(ctx: &dyn crate::InteractiveReads, doc: &Document) -> Result<Value> {
    use crate::document::damage::{merge, split, without_damaged};
    let ctx = crate::platform::api::interactive::platform_reads(ctx);
    let _perf = store::perf::span("doc:response");
    let mut damage = crate::document::damage::damaged(ctx, doc);
    if damage.is_empty() {
        match split(response_of(ctx, doc))? {
            Ok(v) => return Ok(v),
            // Building the response hit a value that the scan of the body does not detect.
            Err(m) => damage = m,
        }
    }
    let clean = without_damaged(doc, &damage);
    let mut v = match split(response_of(ctx, &clean))? {
        Ok(v) => v,
        Err(m) => {
            merge(&mut damage, m);
            // The bare stored document: nothing derived from it can be read.
            let mut v = serde_json::to_value(&clean)?;
            v["typeLabel"] = serde_json::json!(
                ctx.app()
                    .document_meta(&doc.doc_type)
                    .map(|m| m.label.clone())
                    // saturate: a stored document of a type no module registers shows its code only
                    .unwrap_or_default()
            );
            v
        }
    };
    restore_damaged(doc, &damage, &mut v);
    let reason = crate::error::Error::Damaged {
        document: Some(doc.id),
        messages: damage.clone(),
    }
    .to_string();
    if let Some(actions) = v.get_mut("availableActions").and_then(Value::as_array_mut) {
        for a in actions.iter_mut() {
            if matches!(
                a.get("id").and_then(Value::as_str),
                Some("post" | "print" | "copy")
            ) {
                a["enabled"] = Value::Bool(false);
                a["reason"] = Value::String(reason.clone());
            }
        }
    }
    v["damaged"] = serde_json::to_value(&damage)?;
    Ok(v)
}

/// [`ReadCtx::document_json`] with [`decorate_document`].
fn response_of(ctx: &ReadCtx<'_>, doc: &Document) -> Result<Value> {
    let mut v = ctx.document_json(doc)?;
    // A document of a module over the books the build lacks: read only, no state of a form (its
    // type has no metadata in this build).
    if crate::platform::modules_seen::is_absent_type(ctx.conn(), ctx.app(), &doc.doc_type)? {
        crate::platform::modules_seen::mark_read_only(
            ctx.conn(),
            ctx.app(),
            &doc.doc_type,
            &mut v,
        )?;
        return Ok(v);
    }
    decorate_document(ctx, doc, &mut v)?;
    Ok(v)
}

/// Puts the stored values of the damaged fields of `doc` back into its response `v`, which was
/// built without them, so the form shows what the database holds.
fn restore_damaged(doc: &Document, damage: &[crate::error::FieldError], v: &mut Value) {
    use super::choice::{Loc, parse_path};
    for m in damage {
        let Some((loc, field)) = parse_path(&m.field) else {
            continue;
        };
        let key = match field.split_once('.') {
            Some((whole, _)) => whole.to_string(),
            None => field,
        };
        match loc {
            Loc::Header => {
                if let Some(stored) = doc.header.get(&key) {
                    v["header"][&key] = stored.clone();
                }
            }
            Loc::Row(table, i) => {
                let stored = doc
                    .tables
                    .get(&table)
                    .and_then(|rows| rows.get(i))
                    .and_then(|r| r.get(&key));
                if let Some(stored) = stored
                    && let Some(row) = v
                        .get_mut("tables")
                        .and_then(|t| t.get_mut(&table))
                        .and_then(|rows| rows.get_mut(i))
                        .filter(|r| r.is_object())
                {
                    row[&key] = stored.clone();
                }
            }
        }
    }
}

/// Adds the state of a catalog item (`availableActions` and `fieldStates`) to its API
/// representation (see [`decorate_document`]).
pub fn decorate_catalog_item(
    ctx: &ReadCtx<'_>,
    item: &CatalogItem,
    json: &mut Value,
) -> Result<()> {
    // Code, not a form, reads the response of a method called from code.
    if crate::platform::api::call::in_code_call() {
        return Ok(());
    }
    let actions = catalog_actions(ctx, item)?;
    if !actions.is_empty() {
        json["availableActions"] = serde_json::to_value(actions)?;
    }
    if let Some(meta) = ctx.app().catalog_meta(&item.catalog_type) {
        let fields = meta
            .fields
            .iter()
            .chain(meta.tables.iter().flat_map(|t| t.fields.iter()));
        let refs = ref_access(ctx, fields);
        if !refs.is_empty() {
            json["refAccess"] = serde_json::to_value(refs)?;
        }
    }
    crate::field_states::decorate_catalog_item(ctx, item, json)
}

/// The API representation of a catalog item with its state ([`decorate_catalog_item`]).
pub fn catalog_item_response(
    ctx: &dyn crate::InteractiveReads,
    item: &CatalogItem,
) -> Result<Value> {
    let ctx = crate::platform::api::interactive::platform_reads(ctx);
    let mut v = ctx.catalog_item_json(item)?;
    // A card of a module over the books the build lacks: read only, no state of a form (its type
    // has no metadata in this build).
    if crate::platform::modules_seen::is_absent_type(ctx.conn(), ctx.app(), &item.catalog_type)? {
        crate::platform::modules_seen::mark_read_only(
            ctx.conn(),
            ctx.app(),
            &item.catalog_type,
            &mut v,
        )?;
        return Ok(v);
    }
    decorate_catalog_item(ctx, item, &mut v)?;
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::FieldMeta;
    use serde_json::json;

    #[test]
    fn a_required_parameter_of_the_method_must_be_a_parameter_of_the_command() {
        let input = json!({
            "doc": ["required", {"nested_object": {}}],
            "source": ["required", {"one_of": ["EMPLOYEES", "PREVIOUS"]}],
            "keepManual": "boolean",
        });
        let bare = DocumentCommand::new("x.fill", "Заповнити");
        let problems = command_params_problems(&bare, &input);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("`source`"), "{problems:?}");

        let asked = bare.clone().param(FieldMeta::enumeration(
            "source",
            "Джерело",
            &[("EMPLOYEES", "Розстановка"), ("PREVIOUS", "Чинний розпис")],
        ));
        assert!(command_params_problems(&asked, &input).is_empty());
        // An optional parameter may keep the server's default.
        assert!(
            !command_params_problems(&asked, &input)
                .iter()
                .any(|p| p.contains("keepManual"))
        );

        let unknown = asked.param(FieldMeta::boolean("nope", "Ні"));
        let problems = command_params_problems(&unknown, &input);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("`nope`"), "{problems:?}");
        // A method without a fixed schema is not checked.
        assert!(command_params_problems(&bare, &Value::Null).is_empty());
    }

    #[test]
    fn a_form_command_carries_its_parameters() {
        let cmd = DocumentCommand::new("x.fill", "Заповнити")
            .param(FieldMeta::boolean("keepManual", "Лишити введене"));
        let meta = form_command(&cmd);
        assert_eq!(meta.params.len(), 1);
        let v = serde_json::to_value(&meta).unwrap();
        assert_eq!(v["params"][0]["name"], "keepManual");
        let plain =
            serde_json::to_value(form_command(&DocumentCommand::new("x.pick", "П"))).unwrap();
        assert!(plain.get("params").is_none(), "{plain}");
        let state = serde_json::to_value(AvailableAction::of("x.fill", None)).unwrap();
        assert_eq!(state, json!({"id": "x.fill", "enabled": true}));
    }
}
