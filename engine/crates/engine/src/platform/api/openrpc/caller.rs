//! The API description for its caller: an agent learns beforehand, from the description rather than
//! from a rejection, which functions are open to it.
//!
//! `rpc.discover` and `apiHash` are the same for everybody, also without a login (the schema). The
//! `api.*` levels called with a session or an agent token answer **for the caller**; without a
//! login (and for «Система») they are byte for byte the projections of [`super::discovery`]. The
//! rule is the same as in the interface:
//!
//! * **what the caller may not see is left out**: a module, area or namespace where no right names
//!   any of its objects (or, for one without objects, no method is open); a document type, catalog,
//!   report, processor or regulated report without its viewing action (`READ`, `RUN`, `VIEW`); a
//!   method on such an object; a recipe with a step the user may not call;
//! * **what the caller sees but may not do is marked**: `available: false` with the reason (the
//!   text of the 1007 rejection the call would get) and what is missing: a permission and the roles
//!   that grant it (`NO_PERMISSION`: ask the database administrator), `WRITE` access for the token
//!   (`READ_ONLY`: ask the user for another token) or a person (`ADMIN`: never an agent).
//!
//! A method's verdict is computed from what the document publishes (`x-access` in the access
//! grammar, `x-effect`, `x-agent`), so server-level methods are judged like those of the engine;
//! the table of a `switch:{…}` comes from the registry. The order is the dispatcher's own: first
//! the user's permission, then the token level. A target named by the data (`document:{id}:POST`)
//! is open if the caller has the action for at least one object of its kind. `objects` of
//! `api.method` lists which ones, `api.schema {ref: "doc:<type>"}.actions` says what one type
//! allows, and a document's `availableActions` covers a single document.
//!
//! `accessHash` identifies the view: the database generation, the version of its permissions, the
//! user, the token level and the effective permissions. A level for a caller is an artifact of the
//! build and the rights (`platform::artifacts`), keyed by `accessHash`: its `etag` differs for
//! other rights, so `ifNoneMatch` alone is enough to answer «not modified».

use crate::platform::api::openrpc::extensions::Ext;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::{Value, json};

use super::ApiDocument;
use super::discovery::{
    self, CallerAccess, CallerRole, CallerUser, GuideRef, ModuleKind, Overview, SearchKind,
    SearchResult,
};
use super::guides::{Guide, GuideStep};
use crate::app::App;
use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::platform::access::{
    AccessView, CatAction, DocAction, PermCode, PermInfo, ProcAction, RoleRef,
};
use crate::platform::api::access::check::{check_object, check_static};
use crate::platform::api::access::refusal;
use crate::platform::api::access::{Access, AgentPolicy, ForbiddenReason, MethodAccess, authorize};
use crate::platform::api::target::Target;
use crate::platform::api::target::screens::Seen;
use crate::usecase::Effect;
use crate::users::AgentGrant;

/// What a method needs of the caller, read from its `x-access`.
#[derive(Debug, Clone, PartialEq)]
enum Need {
    /// Not decided by roles: `anonymous`, `public`, one's own (`self_or`) and the server's own
    /// guards (`local`, `server_admin`: the server administrator's password).
    Free,
    /// `resolve`: the permission is seen only from the data of the call.
    Resolved,
    /// An `x-access` the grammar cannot parse: only a role with every permission may call it (the
    /// safe side).
    Everything,
    /// One of these permissions (on a fixed object; `!new` adds `CREATE`, `!choice` adds `CHOOSE`).
    Codes(Vec<PermCode>),
    /// The action on some object of these kinds: the target is a parameter (`{id}`, `{type}`).
    Place {
        place: String,
        kinds: Vec<String>,
        actions: Vec<String>,
    },
    /// `switch:{param}`: by the value of the parameter, the table of the method.
    Switch,
}

/// `x-access` → [`Need`].
fn need_of(x: &str) -> Need {
    let x = x.trim();
    match x {
        "anonymous" | "public" | "local" => return Need::Free,
        "resolve" => return Need::Resolved,
        _ => {}
    }
    // The server administrator's password, not a role (`server_admin`, and
    // `in_base special:…|server_admin`: a session in the database, or the password instead of it).
    if x.starts_with("server_admin") || x.ends_with("|server_admin") || x.starts_with("self_or ") {
        return Need::Free;
    }
    if x.starts_with("switch:") {
        return Need::Switch;
    }
    // `in_base`: a server method's right in the session's database is the same right
    let x = match x.strip_prefix("in_base ") {
        Some(rest) => rest,
        None => x,
    };
    let x = match x.strip_suffix("+local") {
        Some(rest) => rest,
        None => x,
    };
    let (code, rule) = match x.split_once('!') {
        Some((c, r)) => (c, Some(r)),
        None => (x, None),
    };
    let Some((kind, rest)) = code.split_once(':') else {
        return Need::Everything;
    };
    if kind == "special" {
        return match PermCode::parse(code) {
            Ok(p) => Need::Codes(vec![p]),
            Err(_) => Need::Everything,
        };
    }
    let Some((object, action)) = rest.rsplit_once(':') else {
        return Need::Everything;
    };
    let mut actions = vec![action.to_string()];
    match rule {
        // A choice reads the code and the name: `CHOOSE` is enough (`Rule::Choice`) (the codes of
        // the actions are those of their owners: `READ`, `EDIT` of a document and of a catalog
        // alike).
        Some("choice") if action == DocAction::Read.code() => {
            actions.push(CatAction::Choose.code().into());
        }
        // A body without a stored id is created: `CREATE` instead of `EDIT`.
        Some("new" | "save") if action == DocAction::Edit.code() => {
            actions.push(DocAction::Create.code().into());
        }
        _ => {}
    }
    if object.starts_with('{') {
        let kinds = if kind == "owner" {
            vec!["document".to_string(), "catalog".to_string()]
        } else {
            vec![kind.to_string()]
        };
        return Need::Place {
            place: code.to_string(),
            kinds,
            actions,
        };
    }
    let mut codes: Vec<PermCode> = Vec::new();
    for a in &actions {
        if let Ok(p) = PermCode::parse(&format!("{kind}:{object}:{a}")) {
            codes.push(p);
        }
    }
    if codes.is_empty() {
        Need::Everything
    } else {
        Need::Codes(codes)
    }
}

/// The action that shows an object of this kind («перегляд»); `None` for a kind without one
/// (`special`).
fn viewing(kind: &str) -> Option<&'static str> {
    match kind {
        "document" | "catalog" => Some("READ"),
        "report" => Some("RUN"),
        "processor" | "regform" => Some("VIEW"),
        _ => None,
    }
}

/// What rejects a method: the user's permission or the token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    Person,
    /// The access of the token (`READ_ONLY`) or a method that is never for agents (`ADMIN`).
    Token,
}

/// What the caller may do with one method.
#[derive(Debug, Clone, PartialEq)]
pub struct Verdict {
    pub available: bool,
    by: Option<By>,
    /// For a target named by the data: the objects the caller has the action for.
    objects: Option<Vec<String>>,
    /// The rows of a `switch:{…}`.
    cases: Option<Vec<Value>>,
}

/// The roles as JSON.
fn refs(roles: &[RoleRef]) -> Value {
    Value::Array(
        roles
            .iter()
            .map(|r| json!({"code": r.code, "label": r.label}))
            .collect(),
    )
}

/// The message and the data of a refusal.
fn parts(e: Error) -> (String, Value) {
    if let Error::Auth { message, data, .. } = e {
        let data = match data {
            Some(d) => d,
            None => Value::Null,
        };
        return (message, data);
    }
    (e.to_string(), Value::Null)
}

/// The caller of a discovery level: a user of the database, or the agent acting with a user's
/// token.
pub struct Caller<'a> {
    /// The call context, used when a recipe step is checked against the objects its params name.
    ctx: &'a ReadCtx<'a>,
    app: &'a App,
    view: &'a AccessView,
    /// The user of the call (the static check of a step of a recipe needs it for `self_or`).
    me: kernel::Id,
    user_id: String,
    user_name: String,
    token: Option<&'a AgentGrant>,
    access_hash: String,
}

impl<'a> Caller<'a> {
    /// The caller of the call in `ctx`; `None` for «Система» (no login: the description of the
    /// build as it is).
    pub fn of(ctx: &'a (dyn crate::InteractiveReads + 'a)) -> Result<Option<Caller<'a>>> {
        let ctx = crate::platform::api::interactive::platform_reads(ctx);
        let actor = ctx.actor();
        if actor.is_system() {
            return Ok(None);
        }
        let view = ctx.access();
        let token = actor.agent.as_ref();
        let access_hash = crate::platform::artifacts::access_hash(ctx)?;
        Ok(Some(Caller {
            ctx,
            app: ctx.app(),
            view,
            me: actor.user_id,
            user_id: actor.user_id.to_string(),
            user_name: actor.user_name.clone(),
            token,
            access_hash,
        }))
    }

    /// `accessHash` of the view.
    pub fn access_hash(&self) -> &str {
        &self.access_hash
    }

    fn can(&self, p: &PermCode) -> bool {
        self.view.can_code(p)
    }

    /// The user's part of the verdict: whether the method is open, the objects of a target from the
    /// data, the rows of a switch.
    fn person(&self, name: &str, need: &Need) -> (bool, Option<Vec<String>>, Option<Vec<Value>>) {
        match need {
            Need::Free | Need::Resolved => (true, None, None),
            _ if self.view.is_all() => (true, None, None),
            Need::Everything => (false, None, None),
            Need::Codes(alts) => (alts.iter().any(|p| self.can(p)), None, None),
            Need::Place { kinds, actions, .. } => {
                let mut objects: Vec<String> = Vec::new();
                for p in self.view.catalog().perms() {
                    if kinds.contains(&p.kind)
                        && p.action.as_ref().is_some_and(|a| actions.contains(a))
                        && self.can(&p.code)
                        && !objects.contains(&p.object)
                    {
                        objects.push(p.object.clone());
                    }
                }
                (!objects.is_empty(), Some(objects), None)
            }
            Need::Switch => {
                let Some(Access::Switch(_, rows)) =
                    self.app.rpc_method(name).map(|m| m.ext().access)
                else {
                    return (true, None, None);
                };
                let cases: Vec<Value> = rows
                    .iter()
                    .map(|(value, perms)| {
                        let open = perms.iter().all(|p| self.can(&p.code()));
                        json!({"value": value, "available": open})
                    })
                    .collect();
                let open = cases.iter().any(|c| c["available"] == true);
                (open, None, Some(cases))
            }
        }
    }

    /// The verdict for `m`, a Method Object of the document.
    pub fn verdict(&self, m: &Value) -> Verdict {
        let name = text(&m["name"]);
        let need = need_of(text(&m[Ext::Access.key()]));
        let (open, objects, cases) = self.person(name, &need);
        let mut v = Verdict {
            available: open,
            by: (!open).then_some(By::Person),
            objects,
            cases,
        };
        if open && let Some(grant) = self.token {
            let refused = authorize(grant, method_access(m), false).is_err();
            if refused {
                v.available = false;
                v.by = Some(By::Token);
            }
        }
        v
    }

    /// Why a method is not open and what is missing: `{permission, grantedBy}`, `{token: "WRITE"}`
    /// or `{person: true}`. `named: false` gives a text shared by all methods that lack the same
    /// thing (`api.module`).
    fn explain(&self, m: &Value, v: &Verdict, named: bool) -> (String, Value) {
        let name = text(&m["name"]);
        // A text shared by several methods (`api.module`) names none of them.
        let method = named.then_some(name);
        let x = text(&m[Ext::Access.key()]);
        if v.by == Some(By::Token)
            && let Some(grant) = self.token
            && let Err(e) = authorize(grant, method_access(m), false)
        {
            let (message, data) = parts(e);
            return if data["reason"] == ForbiddenReason::ReadOnly.code() {
                (message, json!({"token": "WRITE"}))
            } else {
                (message, json!({"person": true}))
            };
        }
        let refused = |p: Option<&PermCode>| {
            let (message, data) = parts(refusal::no_permission(self.view, method, p));
            let need = json!({
                "permission": data["permission"],
                "grantedBy": data["grantedBy"],
            });
            (message, need)
        };
        match need_of(x) {
            Need::Everything => refused(None),
            Need::Codes(alts) => refused(alts.first()),
            Need::Place {
                place,
                kinds,
                actions,
            } => {
                let wanted = |p: &PermInfo| {
                    kinds.contains(&p.kind)
                        && p.action.as_ref().is_some_and(|a| actions.contains(a))
                };
                let granted = self.view.granted_by_any(wanted);
                let label = match self.view.catalog().perms().find(|p| {
                    kinds.contains(&p.kind)
                        && p.action.as_deref() == actions.first().map(String::as_str)
                }) {
                    Some(p) => p.action_label.clone(),
                    None => actions.join(", "),
                };
                let kind = if kinds.len() > 1 {
                    "owner"
                } else {
                    kinds[0].as_str()
                };
                let message = refusal::no_permission_on_any(self.view, kind, &label, &granted);
                (
                    message,
                    json!({"permission": place, "grantedBy": refs(&granted)}),
                )
            }
            Need::Switch => {
                let missing = match self.app.rpc_method(name).map(|m| m.ext().access) {
                    Some(Access::Switch(_, rows)) => rows
                        .iter()
                        .flat_map(|(_, perms)| perms.iter().map(|p| p.code()))
                        .find(|p| !self.can(p)),
                    _ => None,
                };
                refused(missing.as_ref())
            }
            Need::Free | Need::Resolved => (String::new(), Value::Null),
        }
    }

    /// The key of the reason a method is not open: `token:WRITE`, `agent:NEVER` or its `x-access`.
    /// Methods that lack the same thing share the reason.
    fn refusal_key(&self, m: &Value, v: &Verdict) -> String {
        if v.by == Some(By::Token)
            && let Some(grant) = self.token
            && let Err(e) = authorize(grant, method_access(m), false)
        {
            return if parts(e).1["reason"] == ForbiddenReason::ReadOnly.code() {
                "token:WRITE".into()
            } else {
                "agent:NEVER".into()
            };
        }
        text(&m[Ext::Access.key()]).to_string()
    }

    /// Whether the object the method names (a fixed target) is one the caller may not see.
    fn hides(&self, m: &Value) -> bool {
        let Need::Codes(alts) = need_of(text(&m[Ext::Access.key()])) else {
            return false;
        };
        alts.first()
            .and_then(PermCode::parts)
            .is_some_and(|(kind, object, _)| !self.sees(kind, object))
    }

    /// Whether the caller sees the object `code` of this kind, which takes its viewing action. An
    /// object the permission catalog does not name (a register, a kind not yet in the catalog) is
    /// visible.
    fn sees(&self, kind: &str, code: &str) -> bool {
        let Some(action) = viewing(kind) else {
            return true;
        };
        let Ok(p) = PermCode::parse(&format!("{kind}:{code}:{action}")) else {
            return true;
        };
        self.view.is_all() || self.view.catalog().index(&p).is_none() || self.can(&p)
    }

    /// Whether a right of the caller names the object: any action but the choice of a catalog
    /// (`CHOOSE` shows the value of a field, not the catalog).
    fn names(&self, p: &PermInfo) -> bool {
        p.action.as_deref() != Some("CHOOSE") && self.can(&p.code)
    }

    /// Whether any of the caller's rights names an object in area `area` of module `owner`
    /// (`hr.hire` in area `hr` of `payroll`). An area without its own objects is visible.
    fn area_named(&self, owner: &str, area: &str) -> bool {
        if self.view.is_all() {
            return true;
        }
        let prefix = format!("{area}.");
        let mut owns = false;
        for p in self
            .view
            .catalog()
            .perms()
            .filter(|p| p.module == owner && p.object.starts_with(&prefix))
        {
            owns = true;
            if self.names(p) {
                return true;
            }
        }
        !owns
    }

    /// The block `access` of `api.overview`.
    fn block(&self, hidden_sections: Vec<String>) -> CallerAccess {
        CallerAccess {
            user: CallerUser {
                id: self.user_id.clone(),
                name: self.user_name.clone(),
            },
            roles: self
                .view
                .roles()
                .iter()
                .map(|r| CallerRole {
                    code: r.code.clone(),
                    label: r.label.clone(),
                })
                .collect(),
            token: self.token.map(|g| g.access.code().to_string()),
            access_hash: self.access_hash.clone(),
            hidden_sections,
        }
    }
}

/// What the check of an agent token needs of a Method Object.
fn method_access(m: &Value) -> MethodAccess<'_> {
    // A method without an effect writes as far as a token is concerned (the strictest reading).
    let effect = match serde_json::from_value::<Effect>(m[Ext::Effect.key()].clone()) {
        Ok(e) => e,
        Err(_) => Effect::Data,
    };
    MethodAccess {
        name: text(&m["name"]),
        effect,
        agent: if m[Ext::Agent.key()] == "NEVER" {
            AgentPolicy::Never
        } else {
            AgentPolicy::ByEffect
        },
        read_dry_run: m[Ext::DryRun.key()] == "READ",
    }
}

/// One caller's view of the document: the verdict of every method, computed once per call.
pub struct Sight<'a> {
    doc: &'a ApiDocument,
    caller: Caller<'a>,
    verdicts: HashMap<String, Verdict>,
    /// The areas of modules (`hr` of `payroll`) the caller does not see: their methods are not
    /// shown either.
    unseen_areas: BTreeSet<String>,
}

impl<'a> Sight<'a> {
    pub fn new(doc: &'a ApiDocument, caller: Caller<'a>) -> Sight<'a> {
        let verdicts = methods(doc)
            .iter()
            .filter_map(|m| {
                m["name"]
                    .as_str()
                    .map(|n| (n.to_string(), caller.verdict(m)))
            })
            .collect();
        let unseen_areas = doc.openrpc[Ext::Namespaces.key()]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|n| Some((n["code"].as_str()?, n["areaOf"].as_str()?)))
            .filter(|(area, owner)| !caller.area_named(owner, area))
            .map(|(area, _)| area.to_string())
            .collect();
        Sight {
            doc,
            caller,
            verdicts,
            unseen_areas,
        }
    }

    /// `accessHash` of the caller.
    pub fn access_hash(&self) -> &str {
        self.caller.access_hash()
    }

    fn method_object(&self, name: &str) -> Option<&'a Value> {
        methods(self.doc).iter().find(|m| m["name"] == name)
    }

    /// The verdict for method `name`; a name that is not in the document is not open.
    fn verdict(&self, name: &str) -> Option<&Verdict> {
        self.verdicts.get(name)
    }

    fn open(&self, name: &str) -> bool {
        self.verdict(name).is_some_and(|v| v.available)
    }

    /// A method is shown: its object is one the caller sees, and its area too.
    fn shown(&self, m: &Value) -> bool {
        !self.caller.hides(m)
            && m[Ext::Namespace.key()]
                .as_str()
                .is_none_or(|ns| !self.unseen_areas.contains(ns))
    }

    /// The number of shown and open methods in the document that pass a filter.
    fn open_count(&self, keep: impl Fn(&Value) -> bool) -> u64 {
        kernel::count::len_u64(
            methods(self.doc)
                .iter()
                .filter(|m| keep(m) && self.shown(m))
                .filter(|m| m["name"].as_str().is_some_and(|n| self.open(n)))
                .count(),
        )
    }

    /// Whether module `code` is visible: one of the caller's rights names one of its objects or
    /// special permissions. A module that has none (the server level, a platform crate) is visible
    /// if one of its methods is open. Public methods alone do not make a module with objects
    /// visible.
    fn module_seen(&self, code: &str) -> bool {
        let caller = &self.caller;
        if caller.view.is_all() {
            return true;
        }
        let mut owns = false;
        for p in caller.view.catalog().perms().filter(|p| p.module == code) {
            owns = true;
            if caller.names(p) {
                return true;
            }
        }
        !owns
            && self
                .open_count(|m| m[Ext::Module.key()] == code && m[Ext::Audience.key()] != "CLIENT")
                > 0
    }

    /// Whether the area `area` of the module `owner` is seen.
    fn area_seen(&self, area: &str) -> bool {
        !self.unseen_areas.contains(area)
    }

    /// Whether the namespace `code` (a prefix of names) is seen: it has an open method and, if it
    /// is an area, the area is seen.
    fn namespace_seen(&self, code: &str) -> bool {
        self.area_seen(code) && self.open_count(|m| m[Ext::Namespace.key()] == code) > 0
    }

    /// Whether the section of the menu `code` is seen: the caller views something placed there
    /// (a viewing permission of its brick `<section>_view`, or a processor of the section).
    fn section_seen(&self, code: &str) -> bool {
        let caller = &self.caller;
        if caller.view.is_all() {
            return true;
        }
        let catalog = caller.view.catalog();
        // A screen of the `base` brick, which every user has (the rates in «Банк і каса», the norms
        // in «Довідники»), does not keep a section visible outside its home sections: the same rule
        // as in the menu.
        let home = crate::platform::meta::sections::is_base_home(code);
        let holds = |p: &PermCode| {
            caller.can(p) && (home || !crate::platform::meta::sections::of_base(catalog, p))
        };
        if let Some(b) = catalog.brick(&format!("{code}_view"))
            && catalog.brick_perms(b).any(|p| {
                viewing(&p.kind).is_some_and(|a| p.action.as_deref() == Some(a)) && holds(&p.code)
            })
        {
            return true;
        }
        // A `base` screen that keeps its section (`ProcessorMeta::holds_section`, «План рахунків»
        // in «Довідники») counts for that section, as in the menu.
        caller
            .app
            .processors()
            .filter(|p| p.section == code)
            .any(|p| {
                let perm = PermCode::processor(&p.code, ProcAction::View);
                if p.keeps_its_section() {
                    caller.can(&perm)
                } else {
                    holds(&perm)
                }
            })
    }

    /// The labels of the menu sections the caller does not see, so that the answer is «у мене немає
    /// доступу», not «у програмі цього немає».
    fn hidden_sections(&self) -> Vec<String> {
        self.doc.openrpc[Ext::Model.key()]["sections"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|s| s["code"].as_str().is_some_and(|c| !self.section_seen(c)))
            .filter_map(|s| s["label"].as_str().map(str::to_string))
            .collect()
    }

    /// The rejection of a step because of the objects its params name. The dispatcher's two checks
    /// run over the step's params, without its templates, and give the answer the call would get.
    /// `report.run` is open to the treasurer, but `report.run {code: payroll.sheet}` is not;
    /// `doc.new {type}` needs `CREATE` for that type. A target named by the data (`{id}`, `$draft`)
    /// causes no rejection here: the step gets it from an earlier one.
    fn step_refusal(&self, s: &GuideStep) -> Option<Error> {
        let caller = &self.caller;
        let m = caller.app.rpc_method(&s.call)?;
        let params = literal(&s.params);
        check_static(
            caller.app,
            caller.view,
            &s.call,
            &m.ext().access,
            &params,
            &caller.me,
        )
        .and_then(|()| {
            check_object(
                caller.view,
                &s.call,
                &m.ext().access,
                &m.ext().filtered_refs,
                &params,
                caller.ctx,
            )
        })
        .err()
    }

    /// Whether the user may run a recipe: the user's permissions reject no step, neither by its
    /// method nor by the object its params name.
    fn guide_seen(&self, g: &Guide) -> bool {
        g.steps.iter().all(|s| match self.verdict(&s.call) {
            Some(v) => v.by != Some(By::Person) && self.step_refusal(s).is_none(),
            None => false,
        })
    }

    /// A recipe the caller may run whole (the token too).
    fn guide_open(&self, g: &Guide) -> bool {
        g.steps
            .iter()
            .all(|s| self.open(&s.call) && self.step_refusal(s).is_none())
    }

    /// For the first step of a recipe that the caller may not call: the reason and what is missing
    /// (`need` as in `api.method`: `{permission, grantedBy}`, `{token: "WRITE"}` or
    /// `{person: true}`).
    fn guide_reason(&self, g: &Guide) -> Option<(String, Value)> {
        g.steps.iter().find_map(|s| {
            let (reason, need) = match (self.method_object(&s.call), self.verdict(&s.call)) {
                (Some(m), Some(v)) if !v.available => self.caller.explain(m, v, true),
                (Some(_), Some(_)) => {
                    let (message, data) = parts(self.step_refusal(s)?);
                    let need = json!({
                        "permission": data["permission"],
                        "grantedBy": data["grantedBy"],
                    });
                    (message, need)
                }
                _ => (
                    format!("методу «{}» у цій збірці немає", s.call),
                    Value::Null,
                ),
            };
            Some((format!("Крок «{}» ({}): {reason}", s.title, s.call), need))
        })
    }

    /// `api.overview` for the caller.
    pub fn overview(&self) -> Overview {
        let doc = self.doc;
        let mut o = discovery::overview(doc);
        o.modules.retain(|m| self.module_seen(&m.code));
        for m in &mut o.modules {
            let code = m.code.clone();
            // Counted as `api.module {code}` lists them: a namespace with its own level counts its
            // own methods.
            m.methods = self.open_count(|x| {
                x[Ext::Module.key()] == code
                    && x[Ext::Audience.key()] != "CLIENT"
                    && !discovery::in_own_level(doc, x)
            });
        }
        o.namespaces.retain(|n| self.namespace_seen(&n.code));
        for n in &mut o.namespaces {
            let code = n.code.clone();
            // The public methods, as the description counts them (`ui`: `ui.target.resolve`, not
            // the preferences of the client).
            n.methods = self.open_count(|x| {
                x[Ext::Namespace.key()] == code && x[Ext::Audience.key()] != "CLIENT"
            });
        }
        o.guides = discovery::overview_guides_of(doc, |g| self.guide_open(g))
            .into_iter()
            .collect::<Vec<GuideRef>>();
        let total = self.open_count(|_| true);
        let client = self.open_count(|m| m[Ext::Audience.key()] == "CLIENT");
        o.methods = discovery::method_counts_of(total, client);
        o.access = Some(self.caller.block(self.hidden_sections()));
        // The caller is already logged in and does not need to be told how (this keeps the overview
        // of the whole build, with its `access` block, within budget).
        o.system.transport.auth = "Authorization: Bearer <token>".into();
        o
    }

    /// The message for a module, area or namespace the caller does not see.
    fn unseen(&self, label: &str, module: Option<&str>) -> String {
        let view = self.caller.view;
        if view.roles().is_empty() {
            return "Вам ще не надано прав у цій базі. Зверніться до адміністратора бази.".into();
        }
        let mine: Vec<&str> = view.roles().iter().map(|r| r.label.as_str()).collect();
        let granted = match module {
            Some(code) => {
                view.granted_by_any(|p| p.module == code && p.action.as_deref() != Some("CHOOSE"))
            }
            None => Vec::new(),
        };
        let gives = if granted.is_empty() {
            String::new()
        } else {
            let names: Vec<String> = granted.iter().map(|r| format!("«{}»", r.label)).collect();
            format!(" Доступ дають ролі {}.", names.join(", "))
        };
        format!(
            "«{label}» вам недоступний: ваші ролі не дають жодного права на його документи, довідники, звіти чи обробки. Ваші ролі: {}.{gives} Зверніться до адміністратора бази.",
            mine.join(", ")
        )
    }

    /// `api.module {code, detail}` for the caller.
    pub fn module(&self, code: &str, full: bool) -> Result<Value> {
        let doc = self.doc;
        let mut out = discovery::module(doc, code, full)?;
        // The description's response names its kind with a [`ModuleKind`] code.
        let kind = ModuleKind::parse(text(&out["kind"]));
        let own = text(&out["code"]).to_string();
        let label = text(&out["label"]).to_string();
        let owner = area_owner(doc, &own);
        let seen = match kind {
            Some(ModuleKind::Module) => self.module_seen(&own),
            Some(ModuleKind::Area) => self.area_seen(&own),
            Some(ModuleKind::Namespace) | None => self.namespace_seen(&own),
        };
        if !seen {
            let module = match kind {
                Some(ModuleKind::Module) => Some(own.as_str()),
                Some(ModuleKind::Area | ModuleKind::Namespace) | None => owner.as_deref(),
            };
            return Ok(json!({
                "apiHash": doc.hash,
                "accessHash": self.access_hash(),
                "code": own,
                "kind": kind.map(ModuleKind::code),
                "label": label,
                "summary": out["summary"],
                "available": false,
                "reason": self.unseen(&label, module),
            }));
        }
        // Methods over an object that the caller does not see are left out; those it sees but may
        // not call are named under their reason (`refusals: {key: {reason, need, methods}}`). A
        // name instead of a line for each keeps the answer within its size limit: a narrow role may
        // have dozens of methods with the same reason.
        let mut refusals: BTreeMap<String, Value> = BTreeMap::new();
        let mut kept: BTreeSet<String> = BTreeSet::new();
        let listed: Vec<Value> = match out["methods"].as_array() {
            Some(list) => list.clone(),
            None => Vec::new(),
        };
        let mut shown: Vec<Value> = Vec::new();
        for b in listed {
            let name = text(&b["name"]).to_string();
            let (Some(m), Some(v)) = (self.method_object(&name), self.verdict(&name)) else {
                continue;
            };
            if !self.shown(m) {
                continue;
            }
            if !v.available {
                let key = self.caller.refusal_key(m, v);
                let entry = refusals.entry(key).or_insert_with(|| {
                    let (reason, mut need) = self.caller.explain(m, v, false);
                    // The roles that grant the right, by code only: their names are in the reason
                    // text, and `api.method` gives `{code, label}` (a view-only role in a full
                    // build is rejected for dozens of writes, each naming most of the database's
                    // roles).
                    if let Some(roles) = need.get_mut("grantedBy").and_then(Value::as_array_mut) {
                        for r in roles.iter_mut() {
                            *r = r["code"].clone();
                        }
                    }
                    json!({"reason": reason, "need": need, "methods": []})
                });
                if let Some(names) = entry["methods"].as_array_mut() {
                    names.push(json!(name));
                }
                continue;
            }
            kept.insert(name);
            shown.push(b);
        }
        out["methods"] = Value::Array(shown);
        if let Some(list) = out.get_mut("namespaces").and_then(Value::as_array_mut) {
            for n in list.iter_mut() {
                let ns = n["code"].clone();
                // A namespace with its own level lists its methods there; they are counted with the
                // same verdict as the listed ones.
                let apart = n.get("level").is_some();
                let count = methods(doc)
                    .iter()
                    .filter(|m| {
                        m[Ext::Namespace.key()] == ns && m[Ext::Module.key()] == own.as_str()
                    })
                    .filter(|m| m[Ext::Audience.key()] != "CLIENT")
                    .filter(|m| {
                        let name = text(&m["name"]);
                        if apart {
                            self.shown(m) && self.verdict(name).is_some_and(|v| v.available)
                        } else {
                            kept.contains(name)
                        }
                    })
                    .count();
                n["methods"] = json!(count);
            }
            list.retain(|n| n["methods"] != 0);
        }
        if let Some(list) = out.get_mut("clientMethods").and_then(Value::as_array_mut) {
            list.retain(|n| n.as_str().is_some_and(|x| self.open(x)));
        }
        if out["clientMethods"].as_array().is_some_and(Vec::is_empty)
            && let Some(o) = out.as_object_mut()
        {
            o.remove("clientMethods");
        }
        // The model: what the caller views.
        let model = &mut out["model"];
        for (key, kind) in [
            ("documentTypes", "document"),
            ("catalogTypes", "catalog"),
            ("reports", "report"),
            ("regforms", "regform"),
            ("processors", "processor"),
        ] {
            if let Some(list) = model.get_mut(key).and_then(Value::as_array_mut) {
                list.retain(|x| x["code"].as_str().is_none_or(|c| self.caller.sees(kind, c)));
            }
        }
        if let Some(list) = model.get_mut("sections").and_then(Value::as_array_mut) {
            list.retain(|s| s["code"].as_str().is_none_or(|c| self.section_seen(c)));
        }
        // recipes: those with a step the user may not call are dropped, and those the token cannot
        // run completely are marked
        let all_guides = discovery::guides(doc);
        if let Some(list) = out.get_mut("guides").and_then(Value::as_array_mut) {
            list.retain_mut(|g| {
                let Some(guide) = all_guides.iter().find(|x| x.topic == g["topic"]) else {
                    return false;
                };
                if !self.guide_seen(guide) {
                    return false;
                }
                if !self.guide_open(guide) {
                    g["available"] = json!(false);
                }
                true
            });
        }
        if let Some(list) = out
            .pointer_mut("/openrpc/methods")
            .and_then(Value::as_array_mut)
        {
            list.retain(|m| m["name"].as_str().is_some_and(|n| kept.contains(n)));
        }
        out["accessHash"] = json!(self.access_hash());
        if !refusals.is_empty() {
            out["refusals"] = json!(refusals);
        }
        Ok(out)
    }

    /// `api.method {name}` for the caller: `available` and, if not, `reason` and `need`; `objects`
    /// for a target named by the data, `cases` for a switch.
    pub fn method(&self, name: &str, example_from: Option<usize>) -> Result<Value> {
        let mut out = discovery::method_from(self.doc, name, example_from)?;
        if let (Some(m), Some(v)) = (self.method_object(name), self.verdict(name)) {
            out["available"] = json!(v.available);
            if !v.available {
                let (reason, need) = self.caller.explain(m, v, true);
                out["reason"] = json!(reason);
                out["need"] = need;
            }
            if let Some(objects) = &v.objects {
                out["objects"] = json!(objects);
            }
            if let Some(cases) = &v.cases {
                out["cases"] = json!(cases);
            }
        }
        out["accessHash"] = json!(self.access_hash());
        Ok(out)
    }

    /// `api.schema {ref}` for the caller: the actions of a document type, a catalog, a report or
    /// a regulated report for the caller (`actions: [{id, label, available, reason?}]`).
    pub fn schema(&self, reference: &str, purpose: Option<&str>) -> Result<Value> {
        let mut out = discovery::schema(self.doc, reference, purpose)?;
        let kind = match reference.split_once(':') {
            Some(("doc", code)) => Some(("document", code)),
            Some(("catalog", code)) => Some(("catalog", code)),
            Some(("report", code)) => Some(("report", code)),
            Some(("regform", code)) => Some(("regform", code)),
            _ => None,
        };
        if let Some((kind, code)) = kind {
            let view = self.caller.view;
            let actions: Vec<Value> = view
                .catalog()
                .perms()
                .filter(|p| p.kind == kind && p.object == code)
                .map(|p| {
                    let open = self.caller.can(&p.code);
                    let mut a = json!({"id": p.action, "label": p.action_label, "available": open});
                    if !open {
                        a["reason"] =
                            json!(parts(refusal::no_permission(view, None, Some(&p.code))).0);
                    }
                    a
                })
                .collect();
            if !actions.is_empty() {
                out["actions"] = Value::Array(actions);
            }
        }
        out["accessHash"] = json!(self.access_hash());
        Ok(out)
    }

    /// `api.search` for the caller: what the caller does not see is removed before the limit
    /// applies; a method that is not open is marked.
    pub fn search(
        &self,
        query: &str,
        limit: usize,
        kinds: &[SearchKind],
        module: Option<&str>,
    ) -> SearchResult {
        let mut found = discovery::search(self.doc, query, usize::MAX, kinds, module);
        let guides = discovery::guides(self.doc);
        let mut modules: HashMap<String, bool> = HashMap::new();
        let mut module_seen = |code: &str| -> bool {
            *modules
                .entry(code.to_string())
                .or_insert_with(|| self.module_seen(code))
        };
        found.items.retain_mut(|i| {
            // A screen follows the menu rule, regardless of its module (everyone has the help).
            if let Some(e) = self.doc.screens.entry(i.kind, &i.reference) {
                return match &e.seen {
                    Seen::Section(code) => self.section_seen(code),
                    Seen::Processor(code) => self.caller.sees("processor", code),
                    Seen::Everyone => true,
                };
            }
            if !module_seen(&i.module) {
                return false;
            }
            let code = match i.reference.split_once(':') {
                Some((_, c)) => c.to_string(),
                None => i.reference.clone(),
            };
            match i.kind {
                SearchKind::Method => {
                    let Some(m) = self.method_object(&i.reference) else {
                        return false;
                    };
                    if !self.shown(m) {
                        return false;
                    }
                    if !self.open(&i.reference) {
                        i.available = Some(false);
                    }
                    // The method's screen is the first of its processors that the caller sees, or
                    // none (a target the caller could not open is no answer).
                    i.target = self
                        .doc
                        .screens
                        .processors_of(&i.reference)
                        .iter()
                        .find(|p| self.caller.sees("processor", p))
                        .map(|p| {
                            Target::Processor {
                                code: p.clone(),
                                period: None,
                            }
                            .to_json()
                        });
                    true
                }
                SearchKind::DocumentType => self.caller.sees("document", &code),
                SearchKind::CatalogType => self.caller.sees("catalog", &code),
                SearchKind::Report => self.caller.sees("report", &code),
                SearchKind::Regform => self.caller.sees("regform", &code),
                SearchKind::Guide => match guides.iter().find(|g| g.topic == i.reference) {
                    Some(g) if self.guide_seen(g) => {
                        if !self.guide_open(g) {
                            i.available = Some(false);
                        }
                        true
                    }
                    _ => false,
                },
                // A calculation rule is seen with its module; a screen is decided above.
                SearchKind::CalcRule
                | SearchKind::Section
                | SearchKind::Processor
                | SearchKind::Setting
                | SearchKind::HelpPage => true,
            }
        });
        found.total = found.items.len();
        found.items.truncate(limit);
        found.access_hash = Some(self.access_hash().to_string());
        found
    }

    /// `api.guide {topic?}` for the caller: recipes the user may not run are dropped from the list,
    /// and those the token cannot run completely are marked. A recipe requested by topic that the
    /// caller may not run says why.
    pub fn guide(&self, topic: Option<&str>) -> Result<Value> {
        let mut out = discovery::guide(self.doc, topic)?;
        let all = discovery::guides(self.doc);
        match topic {
            None => {
                if let Some(items) = out.get_mut("items").and_then(Value::as_array_mut) {
                    items.retain_mut(|i| {
                        let Some(g) = all.iter().find(|g| g.topic == i["topic"]) else {
                            return false;
                        };
                        if !self.guide_seen(g) {
                            return false;
                        }
                        if !self.guide_open(g) {
                            i["available"] = json!(false);
                        }
                        true
                    });
                }
            }
            Some(topic) => {
                if let Some(g) = all.iter().find(|g| g.topic == topic)
                    && let Some((reason, need)) = self.guide_reason(g)
                {
                    out["available"] = json!(false);
                    out["reason"] = json!(reason);
                    if !need.is_null() {
                        out["need"] = need;
                    }
                }
            }
        }
        out["accessHash"] = json!(self.access_hash());
        Ok(out)
    }
}

/// The params of a step of a recipe without its templates (`"$org"`, `"${year}-01-01"`, `{"$merge":
/// …}`): what is left names the objects of the step as it is written (`code`, `type`, `types`).
fn literal(v: &Value) -> Value {
    match v {
        Value::String(s) if s.contains('$') => Value::Null,
        Value::Array(items) => {
            Value::Array(items.iter().map(literal).filter(|x| !x.is_null()).collect())
        }
        Value::Object(map) if map.keys().any(|k| k.starts_with('$')) => Value::Null,
        Value::Object(map) => {
            Value::Object(map.iter().map(|(k, x)| (k.clone(), literal(x))).collect())
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => v.clone(),
    }
}

fn methods(doc: &ApiDocument) -> &[Value] {
    match doc.openrpc["methods"].as_array() {
        Some(list) => list,
        None => &[],
    }
}

/// The string of a JSON value, or empty for any other value (for fields the document always has as
/// strings: `name`, `x-access`, `kind`).
fn text(v: &Value) -> &str {
    // saturate: `name`, `x-access` and `kind` are strings in every Method Object the generator
    // writes; no method could declare access with any other value
    v.as_str().unwrap_or_default()
}

/// The module that has namespace `code` as an area (`hr` → `payroll`).
fn area_owner(doc: &ApiDocument, code: &str) -> Option<String> {
    doc.openrpc[Ext::Namespaces.key()]
        .as_array()?
        .iter()
        .find(|n| n["code"] == code)
        .and_then(|n| n["areaOf"].as_str())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grammar_of_x_access_gives_what_a_method_needs() {
        assert_eq!(need_of("anonymous"), Need::Free);
        assert_eq!(need_of("public"), Need::Free);
        assert_eq!(need_of("self_or special:admin_users"), Need::Free);
        assert_eq!(need_of("server_admin+local"), Need::Free);
        assert_eq!(
            need_of("in_base special:admin_bases|server_admin"),
            Need::Free
        );
        assert_eq!(need_of("server_admin|first_run+local"), Need::Free);
        assert_eq!(need_of("resolve"), Need::Resolved);
        assert_eq!(need_of("switch:{kind}"), Need::Switch);
        let code = |s: &str| PermCode::parse(s).unwrap();
        assert_eq!(
            need_of("in_base special:admin_bases+local"),
            Need::Codes(vec![code("special:admin_bases")])
        );
        assert_eq!(
            need_of("processor:cash.import:RUN"),
            Need::Codes(vec![code("processor:cash.import:RUN")])
        );
        assert_eq!(
            need_of("catalog:employee:READ!choice"),
            Need::Codes(vec![
                code("catalog:employee:READ"),
                code("catalog:employee:CHOOSE")
            ])
        );
        assert_eq!(
            need_of("document:{doc}:EDIT!save"),
            Need::Place {
                place: "document:{doc}:EDIT".into(),
                kinds: vec!["document".into()],
                actions: vec!["EDIT".into(), "CREATE".into()],
            }
        );
        assert_eq!(
            need_of("owner:{owner}:READ"),
            Need::Place {
                place: "owner:{owner}:READ".into(),
                kinds: vec!["document".into(), "catalog".into()],
                actions: vec!["READ".into()],
            }
        );
        assert_eq!(
            need_of("report:{code}:RUN"),
            Need::Place {
                place: "report:{code}:RUN".into(),
                kinds: vec!["report".into()],
                actions: vec!["RUN".into()],
            }
        );
        // Outside the grammar: only a role with every permission.
        assert_eq!(need_of("what"), Need::Everything);
    }
}
