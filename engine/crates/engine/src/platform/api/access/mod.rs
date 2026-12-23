//! Access to a call: what a method declares ([`spec`]: [`Access`], [`AgentPolicy`]), the two checks
//! of the dispatcher over the permission view of the actor ([`check`]; the view is in [`source`]),
//! the 1007 `NO_PERMISSION` rejection ([`refusal`]) and the agent token check described below.
//!
//! The access of LLM agents is **one check** by the dispatcher for every call made with an agent
//! token ([`crate::users::AgentGrant`] of the [`crate::Actor`]). `App::call_as` runs it for the
//! methods of the engine and the modules, the server's dispatcher for its own methods
//! (`infobase.*`, `session.*`, …). It is the same function, with the facts both already have: the
//! effect of the method (`x-effect`) and its permission.
//!
//! An agent acts on behalf of the user who issued its token, with that user's access: it reads
//! everything the user sees in the interface, including salaries and personal data of employees,
//! and the program has no permissions that would narrow this. The check only guards against
//! mistakes of the agent:
//! 1. **Administration and actions outside the program are never for agents**: `x-effect` `ADMIN`
//!    (users, tokens, sessions, databases) and `EXTERNAL` (a GitHub issue, the file manager, a
//!    shutdown), and the methods of [`AgentPolicy::Never`] (the token list, `x-agent: NEVER`) get
//!    1007 `FORBIDDEN`. An agent cannot see or issue tokens.
//! 2. **`READ` runs only methods that change nothing** (`x-effect: NONE`). `PREFERENCES` (interface
//!    settings, wizard drafts, presence) is a write too and needs `WRITE`: a read-only token leaves
//!    no trace in the database. `WRITE` adds `PREFERENCES`, `DATA`, `LEDGER` and `REPORTING`. There
//!    is one exception, a closed list: a **dry run** (`dryRun: true`) of a method that declares it
//!    (`DryRun::ReadToken`, `x-dryRun: READ`: saving and posting a document) is open to `READ`; it
//!    runs every check and rolls everything back. [`dry_run_findings`] keeps the list closed at
//!    build time.
//!
//! [`check_params`] is the strict mode for the params of **every** call: a parameter the method
//! does not know, at the top level or inside an object its schema describes, is 1001
//! `UNKNOWN_FIELD` instead of being dropped silently. [`DISPATCHER_PARAMS`] (`requestId`, `dryRun`,
//! `background`) belong to the dispatcher and are known to every method. The call keys run it
//! ([`key::check_static`], [`key::nested`]), not the token check.
//!
//! The token is checked **after** both parts of the permissions of its user: an agent never has
//! more than its user, and a rejection names the role first (`NO_PERMISSION`), then the token
//! (`READ_ONLY`, `ADMIN`).

pub(crate) mod check;
#[cfg(test)]
mod dispatch_tests;
pub mod key;
#[cfg(test)]
mod key_sites;
pub mod refusal;
pub mod source;
pub mod spec;

pub use source::{RoleSource, UserRoles};

/// The access of reports that open only by drill-down (`RepDecl::drill_access`): report code →
/// (module, access). Such a report has no permission of its own in the catalog; `report.run` of it
/// needs this access instead (the movements of a document need `READ` on the document).
#[derive(Default)]
pub(crate) struct DrillAccess(pub std::collections::BTreeMap<String, (String, Access)>);

impl App {
    /// Checks `access` for the call of `method` by `actor` in the database of `conn` (the view, the
    /// static part, then the object part over a plain read). For the composition root that
    /// dispatches its own methods (the server: `ServerAccess::InBase`, `ServerAccess::Base`).
    pub fn check_access(
        &self,
        conn: &rusqlite::Connection,
        actor: &crate::ctx::Actor,
        method: &str,
        access: &Access,
        params: &Value,
    ) -> Result<()> {
        let view = self.access_view(conn, actor)?;
        check::check_static(self, &view, method, access, params, &actor.user_id)?;
        // A method of the root has no filtered params: every object a param names is checked.
        check::check_object(
            &view,
            method,
            access,
            &[],
            params,
            &crate::ctx::ReadCtx::with_actor(self, conn, actor),
        )
    }
}

/// The step of `build` after the catalog of permissions: the shared views of the actors and the
/// checks of the `ACCESS` of the methods (D05, D06).
pub(crate) fn build(b: &mut crate::app::AppBuilder) {
    source::build(b);
    let mut findings = Vec::new();
    crate::platform::declare::access_methods::check(b, &mut findings);
    let core = b.slot_ref::<CoreReset>().is_some();
    findings.extend(reset_findings(core, b.rpc.iter()));
    findings.extend(read_findings(b.rpc.iter()));
    findings.extend(dry_run_findings(b.rpc.iter()));
    let state = b.slot_mut::<crate::platform::declare::State>();
    for f in findings {
        state.findings.push(f);
    }
}

/// The mark that registering the core's `system.*` methods leaves in the builder: the core's
/// database reset is in the build ([`reset_findings`]).
#[derive(Default)]
pub(crate) struct CoreReset;

/// Only the registration of the core declares the plan «recreate the database» (`Runs::ResetBase`,
/// `system.reset`), the only call that drops the book data. A build with the core methods (`core`,
/// [`CoreReset`]) has exactly one such method, of module `engine`, with declared effect `ADMIN`
/// (never for agents, `authorize`); a build without them (a platform test) has none. Every other
/// combination fails the build (D05, an error).
pub(crate) fn reset_findings<'m>(
    core: bool,
    methods: impl Iterator<Item = &'m crate::usecase::RpcMethod>,
) -> Vec<crate::platform::declare::Finding> {
    use crate::platform::declare::{Check, ENGINE, Mode, finding};
    use crate::usecase::Runs;
    let mut resets = Vec::new();
    for m in methods {
        if m.ext().runs == Runs::ResetBase {
            resets.push(m);
        }
    }
    let mut out = Vec::new();
    for m in &resets {
        let module = m.ext().module.as_str();
        let mut problems = Vec::new();
        if module != ENGINE {
            problems.push(format!(
                "його оголошує модуль «{module}», а скидання бази — лише ядро"
            ));
        }
        if m.ext().effect != Some(Effect::Admin) {
            problems.push(format!(
                "його ефект {} замість ADMIN",
                match m.ext().effect {
                    Some(effect) => effect.code(),
                    None => "не оголошено",
                }
            ));
        }
        for p in problems {
            out.push(finding(
                Check::D05,
                Mode::Error,
                module,
                format!("method:{}:runs", m.name()),
                format!("метод «{}» оголошено скиданням бази, але {p}", m.name()),
            ));
        }
    }
    let count = resets.len();
    if count != usize::from(core) {
        let names: Vec<&str> = resets.iter().map(|m| m.name()).collect();
        out.push(finding(
            Check::D05,
            Mode::Error,
            ENGINE,
            "runs:reset".to_string(),
            if core {
                format!(
                    "скиданням бази має бути рівно один метод ядра, а їх {count}: {}",
                    if names.is_empty() {
                        "немає".to_string()
                    } else {
                        names.join(", ")
                    }
                )
            } else {
                format!(
                    "скидання бази оголошує лише реєстрація методів ядра, а її в цій збірці немає: {}",
                    names.join(", ")
                )
            },
        ));
    }
    out
}

/// The published «reads only» of a method (`EngineExt::read_only`, `x-audit`, the server routes)
/// must match its handler (`EngineExt::reads`, set by the engine): a module that marks a writing
/// handler as a read with `with_info` fails the build (D05, an error). The call plan reads `reads`
/// anyway, so such a method would still be journaled as a write.
pub(crate) fn read_findings<'m>(
    methods: impl Iterator<Item = &'m crate::usecase::RpcMethod>,
) -> Vec<crate::platform::declare::Finding> {
    use crate::platform::declare::{Check, Mode, finding};
    methods
        .filter(|m| m.ext().read_only != m.ext().reads)
        .map(|m| {
            let says = |b: bool| {
                if b {
                    "лише читає"
                } else {
                    "записує"
                }
            };
            finding(
                Check::D05,
                Mode::Error,
                &m.ext().module,
                format!("method:{}:read_only", m.name()),
                format!(
                    "опис методу «{}» каже, що він {}, а його обробник {}",
                    m.name(),
                    says(m.ext().read_only),
                    says(m.ext().reads)
                ),
            )
        })
        .collect()
}

/// Dry runs open to a read token (`EngineExt::read_token_dry_run`) are a closed list of the core. A
/// method with the mark must be one the dispatcher runs as a writing call of the engine that a dry
/// run rolls back whole: a method of the core (`engine`: saving and posting a document) with a
/// writing handler (`reads` is `false`, not a `Trial`: nothing of its dry run outlives the rollback
/// of its transaction), open to agents by its effect (`AgentPolicy::ByEffect`), with effect `DATA`
/// or `LEDGER` if declared (the effects a dry run exists for), and not the database reset. Any
/// other combination fails the build (D05, an error), so neither a module nor a description changed
/// with `with_info` can extend the list.
pub(crate) fn dry_run_findings<'m>(
    methods: impl Iterator<Item = &'m crate::usecase::RpcMethod>,
) -> Vec<crate::platform::declare::Finding> {
    use crate::platform::declare::{Check, ENGINE, Mode, finding};
    let mut out = Vec::new();
    for m in methods.filter(|m| m.ext().read_token_dry_run) {
        let ext = m.ext();
        let mut problems: Vec<String> = Vec::new();
        if ext.module != ENGINE {
            problems.push(format!(
                "його оголошує модуль «{}», а перелік — лише ядра",
                ext.module
            ));
        }
        if ext.reads || ext.read_only {
            problems.push("це метод читання".to_string());
        }
        if ext.trial.is_some() {
            problems.push("це пробний метод (Trial)".to_string());
        }
        if ext.agent != AgentPolicy::ByEffect {
            problems.push("він недоступний агентам (x-agent NEVER)".to_string());
        }
        if ext.runs != crate::usecase::Runs::Handler {
            problems.push("це скидання бази".to_string());
        }
        if let Some(effect) = ext.effect
            && !matches!(effect, Effect::Data | Effect::Ledger)
        {
            problems.push(format!(
                "його ефект {} замість DATA чи LEDGER",
                effect.code()
            ));
        }
        for p in problems {
            out.push(finding(
                Check::D05,
                Mode::Error,
                &ext.module,
                format!("method:{}:read_token_dry_run", m.name()),
                format!(
                    "пробний запуск методу «{}» відкрито токену читання, але {p}",
                    m.name()
                ),
            ));
        }
    }
    out
}

pub use spec::{
    Access, AgentPolicy, CoreResolver, Lookup, ObjectRef, OwnerAction, Resolver, Rule, Subject,
    Target, UserLookup,
};

use serde_json::{Value, json};

use crate::app::App;
use crate::error::{AuthErrorKind, Error, FieldError, Result};
use crate::usecase::Effect;
use crate::users::{AgentGrant, TokenAccess};

/// Params every method accepts: they belong to the dispatcher (`App::call_as`).
pub const DISPATCHER_PARAMS: &[&str] = &["requestId", "dryRun", "background"];

/// Code of the 1001 message of a parameter the method does not know.
pub const UNKNOWN_FIELD: &str = "UNKNOWN_FIELD";

/// What the check needs to know about a method.
#[derive(Debug, Clone, Copy)]
pub struct MethodAccess<'a> {
    pub name: &'a str,
    /// Its `x-effect`.
    pub effect: Effect,
    /// Its [`AgentPolicy`] (`x-agent`): `Never` means never for agents, like effect `ADMIN`
    /// (`user.agentToken.list` only reads, but tokens are administration).
    pub agent: AgentPolicy,
    /// Whether a `READ` token may dry-run it (`x-dryRun: READ`,
    /// [`crate::usecase::EngineExt::read_token_dry_run`]); `false` for every server method.
    pub read_dry_run: bool,
}

impl MethodAccess<'_> {
    /// Whether a call of the method that is a dry run (`dry_run`) is open to a `READ` token. Both
    /// must hold: the method says so ([`MethodAccess::read_dry_run`]) and its effect is one a dry
    /// run exists for (`DATA`, `LEDGER`; the dispatcher rejects `dryRun` for any other with 1001,
    /// `rpc::plan::Planned::of`). Otherwise the call is a write like any other.
    fn dry_run_for_reading(&self, dry_run: bool) -> bool {
        dry_run && self.read_dry_run && matches!(self.effect, Effect::Data | Effect::Ledger)
    }
}

/// The effect and agent policy of a method in the engine registry (`None` if there is no such
/// method).
pub fn engine_method(app: &App, name: &str) -> Option<(Effect, AgentPolicy)> {
    let m = app.rpc_method(name)?;
    let empty = super::openrpc::ApiCatalog::default();
    // saturate: a build without the catalog of the API (no module declares a method) reads the empty one
    let catalog = super::openrpc::catalog(app).unwrap_or(&empty);
    Some((
        super::openrpc::effect_with(app, catalog, name, m.info()),
        m.ext().agent,
    ))
}

/// Why an agent token is refused a method (`data.reason` of 1007 `FORBIDDEN`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
pub enum ForbiddenReason {
    /// The token only reads (`READ`) and the method writes.
    #[value(code = "READ_ONLY")]
    ReadOnly,
    /// Administration or an action outside the program: for humans only.
    #[value(code = "ADMIN")]
    Admin,
}

fn forbidden(message: String, data: Value) -> Error {
    Error::Auth {
        kind: AuthErrorKind::Forbidden,
        message,
        data: Some(data),
    }
}

/// The single check of a call with an agent token (see the module docs). `dry_run` is true when the
/// call is a dry run (`dryRun: true` in the dispatcher params): a `READ` token may dry-run a method
/// from the closed list ([`MethodAccess::read_dry_run`]); without `dryRun` the same method is
/// rejected with the usual code and text.
pub fn authorize(grant: &AgentGrant, method: MethodAccess<'_>, dry_run: bool) -> Result<()> {
    let name = method.name;
    let effect = method.effect;
    if matches!(effect, Effect::Access | Effect::Admin | Effect::External)
        || method.agent == AgentPolicy::Never
    {
        return Err(forbidden(
            format!(
                "Агентам недоступний метод «{name}» (x-effect {}): адміністрування і дії поза програмою виконує людина",
                effect.code()
            ),
            json!({"method": name, "effect": effect.code(), "reason": ForbiddenReason::Admin.code()}),
        ));
    }
    if grant.access == TokenAccess::Read
        && effect != Effect::None
        && !method.dry_run_for_reading(dry_run)
    {
        return Err(forbidden(
            format!(
                "Токен агента дає лише читання (READ), а метод «{name}» записує (x-effect {}). Попросіть людину видати токен з доступом WRITE",
                effect.code()
            ),
            json!({"method": name, "effect": effect.code(), "reason": ForbiddenReason::ReadOnly.code(),
                   "need": "WRITE"}),
        ));
    }
    Ok(())
}

/// Checks an act inside a method whose effect is higher than the method's own `x-effect`: a part
/// that only some calls perform, such as cancelling or stepping a task another user started
/// (`job.cancel`, `job.step`: their own effect for the caller's own task, `ADMIN` for someone
/// else's). An agent token is rejected for such an act as it is for a method of that effect
/// ([`authorize`]: code 1007, `data.reason` `ADMIN`). A human user and «Система» pass; the method
/// itself checks their right to the act.
pub fn authorize_act(
    actor: &crate::ctx::Actor,
    method: &str,
    act: &str,
    effect: Effect,
) -> Result<()> {
    if actor.agent.is_none() || !matches!(effect, Effect::Access | Effect::Admin | Effect::External)
    {
        return Ok(());
    }
    Err(forbidden(
        format!(
            "Агентам недоступно {act} (x-effect {}): адміністрування виконує людина",
            effect.code()
        ),
        json!({"method": method, "effect": effect.code(), "reason": ForbiddenReason::Admin.code()}),
    ))
}

/// Strict params for every call: every key that the method's LIVR schema (`info.input`; `null`
/// means free params, nothing to check) does not declare is an error, both at the top level (where
/// a dispatcher param is known too) and inside the objects the schema describes
/// ([`rpc_kit::unknown_keys_with`]: `nested_object`, `list_of_objects`, exactly where the method's
/// OpenRPC says `additionalProperties: false`). The envelope of a document (`doc`) and of a card
/// (`item`) is checked against its published schemas
/// ([`openrpc::own_body`](super::openrpc::own_body): `DocumentInput` ∪ `Document`,
/// `CatalogItemInput` ∪ `CatalogItem`, since a client sends back what it read), and the body inside
/// by its own strict input (api-contract «Невідомі ключі тіла»). All unknown keys are reported at
/// once (1001, code [`UNKNOWN_FIELD`], the path and pointer of the key, the near names); LIVR alone
/// would drop them silently. The call keys ([`key::check_static`], [`key::nested`], the server's
/// `access::check`) run it for users, tokens and code alike.
pub fn check_params<X>(info: &rpc_kit::MethodInfo<X>, params: &Value) -> Result<()> {
    let method = info.name.as_str();
    let fields = info.input.as_object();
    let own = |name: &str, rules: &Value| {
        fields.and_then(|f| super::openrpc::own_body(method, name, rules, f))
    };
    let mut unknown: Vec<rpc_kit::UnknownKey> =
        rpc_kit::unknown_keys_with(&info.input, params, &|name, rules| {
            own(name, rules).is_some()
        })
        .into_iter()
        .filter(|u| !(u.parent.is_empty() && DISPATCHER_PARAMS.contains(&u.key.as_str())))
        .collect();
    // The envelopes: their keys against the published schemas, in the order of the params.
    let mut near_of: Vec<Vec<String>> = Vec::new();
    for u in &unknown {
        near_of.push(super::openrpc::discovery::suggestions(
            &u.key,
            u.known.iter().map(String::as_str),
        ));
    }
    if let (Some(rules_of), Value::Object(given)) = (fields, params) {
        for (name, value) in given {
            let (Some(rules), Value::Object(body)) = (rules_of.get(name), value) else {
                continue;
            };
            let Some(super::openrpc::OwnBody::Envelope(envelope)) = own(name, rules) else {
                continue;
            };
            for key in body.keys().filter(|k| !envelope.knows(k)) {
                near_of.push(super::openrpc::discovery::suggestions(
                    key,
                    envelope.known(),
                ));
                unknown.push(rpc_kit::UnknownKey {
                    key: key.clone(),
                    path: format!("{name}.{key}"),
                    pointer: format!("/{name}/{}", key.replace('~', "~0").replace('/', "~1")),
                    parent: name.clone(),
                    row: None,
                    known: envelope.input().to_vec(),
                });
            }
        }
    }
    let messages: Vec<FieldError> = unknown
        .into_iter()
        .zip(near_of)
        .map(|(u, near)| unknown_message(info, u, near))
        .collect();
    Error::check(messages)
}

/// The 1001 message for one unknown key. At the top level it names the method and its params;
/// inside, where a user reads it, the label of the object or of the list with the 1-based row
/// («Коди таблиці даних, рядок 2»), as other errors on the same fields do. `near` holds the near
/// names.
fn unknown_message<X>(
    info: &rpc_kit::MethodInfo<X>,
    u: rpc_kit::UnknownKey,
    near: Vec<String>,
) -> FieldError {
    let method = info.name.as_str();
    let known = if u.known.is_empty() {
        "немає".to_string()
    } else {
        u.known.join(", ")
    };
    // For a misspelt name (`doc_type`, `serch`, `type` for `types`), name the one that was meant.
    let hint = if near.is_empty() {
        String::new()
    } else {
        format!(". Схожі: {}", near.join(", "))
    };
    let message = if u.parent.is_empty() {
        format!(
            "Невідомий параметр «{}»: метод «{method}» його не приймає. Допустимі параметри: {known}{hint}",
            u.key
        )
    } else {
        // In a row: the key relative to the row (`cod`, `filter.cod`); in an object: the key.
        let (place, relative) = match &u.row {
            Some((list, number)) => (
                format!("{}, рядок {number}", label_of(info, list)),
                u.path
                    .rsplit_once("].")
                    .map_or_else(|| u.key.clone(), |(_, rest)| rest.to_string()),
            ),
            None => (label_of(info, &u.parent), u.key.clone()),
        };
        format!("{place}: невідоме поле «{relative}». Допустимі поля: {known}{hint}")
    };
    let mut e = FieldError::new(u.path, message);
    e.code = Some(UNKNOWN_FIELD.into());
    e.pointer = Some(u.pointer);
    if !near.is_empty() {
        e.params = Some(json!({"suggestions": near}));
    }
    e
}

/// How a message names the object or list at `path` (without indexes): the method's label for the
/// path or its last name, else the common dictionary, else the path itself.
fn label_of<X>(info: &rpc_kit::MethodInfo<X>, path: &str) -> String {
    let plain: String = {
        let mut out = String::new();
        let mut skip = false;
        for c in path.chars() {
            match c {
                '[' => skip = true,
                ']' => skip = false,
                c if !skip => out.push(c),
                _ => {}
            }
        }
        out
    };
    // saturate: a path without a dot is the name of the field itself
    let name = plain.rsplit_once('.').map_or(plain.as_str(), |(_, n)| n);
    info.labels
        .iter()
        .find(|(p, _)| *p == plain)
        .or_else(|| info.labels.iter().find(|(p, _)| p == name))
        .map(|(_, l)| l.clone())
        .or_else(|| crate::usecase::common_label(name).map(str::to_string))
        // saturate: a field with neither its own label nor a common one is named by its path, which
        // the caller sent
        .unwrap_or(plain)
}

/// Strict params for a call of `method` ([`check_params`]) with all field errors at once: if a key
/// is unknown, the method's input errors for the same params (`input_errors`:
/// [`crate::usecase::InputErrors`] of an engine use case, the same function of a server method)
/// follow the unknown keys, so the call gets them all in one response rather than one after
/// another. This happens only on that path; a call without unknown keys is checked by its handler.
/// The call keys run it ([`key::check_static`], [`key::nested`], the server's `access::check`).
pub fn strict_params<X>(
    app: &App,
    info: &rpc_kit::MethodInfo<X>,
    params: &Value,
    input_errors: Option<&crate::usecase::InputErrorsFn>,
) -> Result<()> {
    let Err(Error::Validation { mut messages }) = check_params(info, params) else {
        return Ok(());
    };
    // saturate: a method with no input check reports no field errors; the unknown keys above are
    // the response
    for e in input_errors.map(|f| f(app, params)).unwrap_or_default() {
        // If the input check itself reports an unknown key, report it only once.
        if !messages
            .iter()
            .any(|m| m.field == e.field && m.code == e.code)
        {
            messages.push(e);
        }
    }
    Err(Error::Validation { messages })
}

/// [`strict_params`] of a method of the engine's registry.
pub(crate) fn strict_params_of(
    app: &App,
    method: &crate::usecase::RpcMethod,
    params: &Value,
) -> Result<()> {
    strict_params(
        app,
        method.info(),
        params,
        method.ext().input_errors.as_ref().map(|e| &*e.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_params_are_reported_together() {
        let info = |input: Value| {
            let mut info = crate::usecase::raw_info("m.x", "Метод", crate::usecase::Access::Public);
            info.input = input;
            info
        };
        let schema = info(json!({"type": ["required"], "id": "uuid"}));
        assert!(check_params(&schema, &json!({"type": "a", "requestId": "r1"})).is_ok());
        assert!(check_params(&info(Value::Null), &json!({"anything": 1})).is_ok());
        let e = check_params(&schema, &json!({"tpye": "a", "filtr": {}})).unwrap_err();
        let Error::Validation { messages } = e else {
            panic!("1001 expected")
        };
        assert_eq!(messages.len(), 2);
        assert!(
            messages
                .iter()
                .all(|m| m.code.as_deref() == Some(UNKNOWN_FIELD))
        );
        assert!(
            messages
                .iter()
                .any(|m| m.pointer.as_deref() == Some("/filtr"))
        );
        assert!(
            messages[0]
                .message
                .contains(". Допустимі параметри: id, type")
        );
    }

    /// A `READ` token runs a dry run only of a method from the closed list. All three are needed:
    /// the mark of the method, `dryRun` on the call and an effect a dry run exists for; without any
    /// of them the call gets the usual rejection, word for word. `WRITE` and the administration
    /// rejections stay the same.
    #[test]
    fn a_token_of_reading_runs_only_a_dry_run_of_the_closed_list() {
        let read = AgentGrant::stored("t1", TokenAccess::Read);
        let write = AgentGrant::stored("t2", TokenAccess::Write);
        let m = |effect, agent, read_dry_run| MethodAccess {
            name: "doc.save",
            effect,
            agent,
            read_dry_run,
        };
        let before = |effect: Effect| {
            format!(
                "Токен агента дає лише читання (READ), а метод «doc.save» записує (x-effect {}). Попросіть людину видати токен з доступом WRITE",
                effect.code()
            )
        };
        for effect in [Effect::Data, Effect::Ledger] {
            assert!(authorize(&read, m(effect, AgentPolicy::ByEffect, true), true).is_ok());
            // Without `dryRun`, or a method without the mark: the usual rejection.
            for (marked, dry_run) in [(true, false), (false, true), (false, false)] {
                let e = authorize(&read, m(effect, AgentPolicy::ByEffect, marked), dry_run)
                    .unwrap_err();
                assert_eq!(e.code(), 1007);
                assert_eq!(e.to_string(), before(effect), "{marked} {dry_run}");
                assert_eq!(
                    e.data(),
                    json!({"method": "doc.save", "effect": effect.code(),
                           "reason": "READ_ONLY", "need": "WRITE", "kind": "FORBIDDEN"}),
                );
            }
            assert!(authorize(&write, m(effect, AgentPolicy::ByEffect, false), true).is_ok());
            // Never for agents stays never for agents.
            let e = authorize(&read, m(effect, AgentPolicy::Never, true), true).unwrap_err();
            assert_eq!(e.data()["reason"], "ADMIN");
        }
        // The mark does not open a dry run for an effect that has no dry run.
        for effect in [Effect::Preferences, Effect::Reporting] {
            let e = authorize(&read, m(effect, AgentPolicy::ByEffect, true), true).unwrap_err();
            assert_eq!(e.data()["reason"], "READ_ONLY", "{effect:?}");
        }
        for effect in [Effect::Access, Effect::Admin, Effect::External] {
            let e = authorize(&read, m(effect, AgentPolicy::ByEffect, true), true).unwrap_err();
            assert_eq!(e.data()["reason"], "ADMIN", "{effect:?}");
        }
        assert!(authorize(&read, m(Effect::None, AgentPolicy::ByEffect, false), false).is_ok());
    }

    /// The closed list in the build is exactly saving and posting a document. A method that joins
    /// it has to change this test: a deliberate decision, not an accident.
    #[test]
    fn the_dry_run_of_reading_is_saving_and_posting_a_document() {
        let t = crate::testing::TestApp::new();
        let mut open: Vec<&str> = t
            .app
            .rpc_methods()
            .filter(|m| m.ext().read_token_dry_run())
            .map(|m| m.name())
            .collect();
        open.sort_unstable();
        assert_eq!(open, ["doc.post", "doc.save"]);
        for name in open {
            let m = t.app.rpc_method(name).unwrap();
            let (effect, agent) = engine_method(&t.app, name).unwrap();
            assert_eq!(effect, Effect::Ledger, "{name}");
            assert_eq!(agent, AgentPolicy::ByEffect, "{name}");
            assert!(!m.ext().reads && m.ext().trial.is_none(), "{name}");
        }
    }

    /// The mark outside the closed list fails the build (D05, an error), on each condition
    /// separately: a module method, a read, a dry run that writes, a method never for agents, the
    /// database reset, an effect without a dry run.
    #[test]
    fn the_mark_outside_the_closed_list_does_not_build() {
        let marked = |name: &str, module: &str, f: &dyn Fn(&mut crate::usecase::MethodInfo)| {
            method(name, module, false, Some(Effect::Ledger)).with_info(|i| {
                i.ext.read_token_dry_run = true;
                f(i);
            })
        };
        let texts = |m: crate::usecase::RpcMethod| -> Vec<String> {
            dry_run_findings([m].iter())
                .into_iter()
                .map(|f| f.text)
                .collect()
        };
        assert!(texts(marked("doc.save", "engine", &|_| {})).is_empty());
        let says = |m, text: &str| {
            let got = texts(m);
            assert_eq!(got.len(), 1, "{got:?}");
            assert!(got[0].contains(text), "{got:?}");
        };
        says(
            marked("trade.x", "trade", &|_| {}),
            "пробний запуск методу «trade.x» відкрито токену читання, але його оголошує модуль «trade», а перелік — лише ядра",
        );
        says(
            marked("doc.x", "engine", &|i| {
                i.ext.reads = true;
                i.ext.read_only = true;
            }),
            "це метод читання",
        );
        says(
            marked("doc.x", "engine", &|i| {
                i.ext.trial = Some(crate::usecase::TrialClass::Interactive);
            }),
            "це пробний метод (Trial)",
        );
        says(
            marked("doc.x", "engine", &|i| i.ext.agent = AgentPolicy::Never),
            "недоступний агентам",
        );
        says(
            marked("doc.x", "engine", &|i| {
                i.ext.runs = crate::usecase::Runs::ResetBase;
            }),
            "це скидання бази",
        );
        says(
            marked("doc.x", "engine", &|i| {
                i.ext.effect = Some(Effect::Preferences)
            }),
            "його ефект PREFERENCES замість DATA чи LEDGER",
        );
        // In a build: a module that marks its own writing use case fails the build.
        crate::input! {
            #[derive(Debug)]
            pub struct TryInput {
                id: "uuid",
            }
        }
        struct Mine;
        impl crate::usecase::Command for Mine {
            const NAME: &'static str = "test.try";
            const ACCESS: Access = Access::Public;
            const DESCRIPTION: &'static str = "Проба";
            const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
            const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::ReadToken;
            type Input = TryInput;
            type Output = ();
            fn execute(&self, _: TryInput, _: &mut crate::ctx::WriteCtx<'_>) -> Result<()> {
                Ok(())
            }
        }
        let error = crate::testing::TestApp::builder()
            .configure(|m| {
                m.usecase(Mine);
            })
            .build_error();
        assert!(
            error.contains("пробний запуск методу «test.try» відкрито токену читання, але його оголошує модуль «test», а перелік — лише ядра"),
            "{error}"
        );
    }

    /// An engine method for the reset checks: `module`, the plan, the effect.
    fn method(
        name: &str,
        module: &str,
        reset: bool,
        effect: Option<Effect>,
    ) -> crate::usecase::RpcMethod {
        let mut info = crate::usecase::raw_info(name, "Метод", Access::Public);
        info.ext.module = module.to_string();
        info.ext.effect = effect;
        if reset {
            info.ext.runs = crate::usecase::Runs::ResetBase;
        }
        crate::usecase::RpcMethod::new(info, std::sync::Arc::new(|_, _| Ok(Value::Null)))
    }

    /// The findings of a build with the methods of the core.
    fn texts(methods: &[crate::usecase::RpcMethod]) -> Vec<String> {
        texts_of(true, methods)
    }

    fn texts_of(core: bool, methods: &[crate::usecase::RpcMethod]) -> Vec<String> {
        reset_findings(core, methods.iter())
            .into_iter()
            .map(|f| f.text)
            .collect()
    }

    /// The database reset is the one core method with effect `ADMIN`: breaking any one of the three
    /// conditions fails the build.
    #[test]
    fn the_reset_of_the_base_is_one_method_of_the_core_with_the_effect_admin() {
        let read = method("system.info.get", "engine", false, None);
        let reset = method("system.reset", "engine", true, Some(Effect::Admin));
        // The core as it is: no finding.
        assert!(texts(&[read, reset]).is_empty());
        // The module of the method is not the core.
        let foreign = method("probe.wipe", "probe", true, Some(Effect::Admin));
        let core = method("system.info.get", "engine", false, None);
        assert_eq!(
            texts(&[core, foreign]),
            vec![
                "D05 [probe] метод «probe.wipe» оголошено скиданням бази, але його оголошує модуль «probe», а скидання бази — лише ядро"
            ]
        );
        // The effect is not `ADMIN` (including one that says nothing is written).
        let none = method("system.reset", "engine", true, Some(Effect::None));
        assert_eq!(
            texts(&[none]),
            vec![
                "D05 [engine] метод «system.reset» оголошено скиданням бази, але його ефект NONE замість ADMIN"
            ]
        );
        let undeclared = method("system.reset", "engine", true, None);
        assert_eq!(
            texts(&[undeclared]),
            vec![
                "D05 [engine] метод «system.reset» оголошено скиданням бази, але його ефект не оголошено замість ADMIN"
            ]
        );
        // Not exactly one: two, or none in a build with the core.
        let one = method("system.reset", "engine", true, Some(Effect::Admin));
        let two = method("system.wipe", "engine", true, Some(Effect::Admin));
        assert_eq!(
            texts(&[one, two]),
            vec![
                "D05 [engine] скиданням бази має бути рівно один метод ядра, а їх 2: system.reset, system.wipe"
            ]
        );
        let core = method("system.info.get", "engine", false, None);
        assert_eq!(
            texts(&[core]),
            vec!["D05 [engine] скиданням бази має бути рівно один метод ядра, а їх 0: немає"]
        );
        // A build without the core methods (a platform test, a module named `engine`) has none, and
        // a reset there is not the core one.
        let plain = method("doc.ping", "engine", false, None);
        assert!(texts_of(false, &[plain]).is_empty());
        let stray = method("doc.wipe", "engine", true, Some(Effect::Admin));
        assert_eq!(
            texts_of(false, &[stray]),
            vec![
                "D05 [engine] скидання бази оголошує лише реєстрація методів ядра, а її в цій збірці немає: doc.wipe"
            ]
        );
    }

    /// A module wraps a use case of the core into its own method and declares it the database
    /// reset. Outside the engine the field is private (`engine-seal`: `reset_from_a_module`); here,
    /// where it is visible, the build rejects the method.
    #[test]
    fn a_module_that_declares_its_method_the_reset_of_the_base_does_not_build() {
        struct Wipe;
        struct WipeM;
        impl crate::usecase::IntoMethod<WipeM> for Wipe {
            fn into_method(self) -> crate::usecase::RpcMethod {
                crate::usecase::IntoMethod::into_method(
                    crate::platform::api::rpc::usecases::meta::ChoiceLinksCalculate,
                )
                .with_info(|i| {
                    i.name = "probe.wipe".into();
                    i.ext.runs = crate::usecase::Runs::ResetBase;
                })
            }
        }
        let error = crate::testing::TestApp::builder()
            .configure(|m| {
                m.usecase(Wipe);
            })
            .build_error();
        assert!(
            error.contains("метод «probe.wipe» оголошено скиданням бази, але його оголошує модуль «test», а скидання бази — лише ядро"),
            "{error}"
        );
        assert!(
            error.contains("скиданням бази має бути рівно один метод ядра, а їх 2"),
            "{error}"
        );
        // The core alone builds: its reset is the only one.
        crate::testing::TestApp::builder().build();
    }

    /// A writing handler that a module describes as a read (`with_info`: `read_only = true`) would
    /// run on a snapshot without a journal operation. The build rejects it, and the plan goes by
    /// what the handler actually is anyway (the fields of `EngineExt`).
    #[test]
    fn a_writing_handler_described_as_a_read_does_not_build() {
        struct Quiet;
        struct QuietM;
        impl crate::usecase::IntoMethod<QuietM> for Quiet {
            fn into_method(self) -> crate::usecase::RpcMethod {
                method("test.quiet", "test", false, None).with_info(|i| i.ext.read_only = true)
            }
        }
        let error = crate::testing::TestApp::builder()
            .configure(|m| {
                m.usecase(Quiet);
            })
            .build_error();
        assert!(
            error.contains(
                "опис методу «test.quiet» каже, що він лише читає, а його обробник записує"
            ),
            "{error}"
        );
        let honest = method("test.x", "test", false, None);
        assert!(read_findings([honest].iter()).is_empty());
        let plan = crate::platform::api::rpc::plan::Planned::of(
            method("test.quiet", "test", false, None)
                .with_info(|i| i.ext.read_only = true)
                .info(),
            Effect::Data,
            &crate::platform::api::rpc::DispatchParams::default(),
            false,
        )
        .unwrap();
        // Still a write: the write lock and an operation of the journal.
        let crate::platform::api::rpc::plan::Planned::Commit(plan) = plan else {
            panic!("a call that is kept expected")
        };
        assert_eq!(plan.lock(), crate::platform::api::rpc::plan::Lock::Write);
        assert!(plan.operation().is_some());
    }
}
