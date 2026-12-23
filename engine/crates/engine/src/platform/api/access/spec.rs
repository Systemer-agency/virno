//! What a method declares about its access: [`Access`], the permission a call needs, with the
//! target its object comes from ([`Target`]) and the rules of the object stage ([`Rule`]); and
//! [`AgentPolicy`], whether an agent token may call it at all. `Command::ACCESS`, `Query::ACCESS`,
//! `CoreBuilder::rpc` and `MethodSpec::new` take one; the server has its own kinds
//! (`server::usecases::ServerAccess`), one of which wraps an [`Access`] of a database.
//!
//! The dispatcher checks it in one place (`App::call_as`, [`super::check`]): the static part before
//! the transaction, the object part after `CallTx::begin`. `rpc.discover` publishes it as
//! `x-access` ([`Access::x_access`]).

use serde_json::Value;

use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::platform::access::{
    CatAction, DocAction, ObjectCode, ObjectKind, Perm, PermCode, ProcAction, Special,
};
use crate::typed::Kind;

/// The access a method needs.
#[derive(Debug, Clone, Copy)]
pub enum Access {
    /// Without a login: the schema (`meta.*`, `api.*`, `rpc.discover`, `system.info.get`).
    Anonymous,
    /// Anyone who has logged in (the method filters what it answers through `ctx.access()`).
    Public,
    /// One's own needs no permission; another user's needs this special permission
    /// (`user.setPassword`, `user.agentToken.list`). [`Subject`] tells whose it is.
    SelfOr(&'static Special, Subject),
    /// An action on a document type: the type comes from the target.
    Document(DocAction, Target, Option<Rule>),
    /// An action on a catalog type.
    Catalog(CatAction, Target, Option<Rule>),
    /// The document or catalog item of an identifier (the attachments): `READ` or `EDIT` of its
    /// type.
    Owner(OwnerAction, Target),
    /// Running a report.
    Report(Target),
    /// An action on an object of a platform kind (`regform`).
    Object(&'static ObjectKind, &'static str, Target),
    /// An action on a processor of the menu.
    Processor(&'static str, ProcAction),
    /// A cross-cutting permission.
    Special(&'static Special),
    /// The permission depends on the value of an enum parameter, through a table «value →
    /// permissions» (all of them are required together); `None` means the parameter is absent. The
    /// permissions are [`Perm`], so `build` checks them like any `ACCESS` (D05, D06).
    Switch(
        &'static str,
        &'static [(Option<&'static str>, &'static [Perm])],
    ),
    /// The permission is seen only from the data: the function returns the permissions needed
    /// (all of them together). Only the core builds one ([`CoreResolver`]).
    Resolve(CoreResolver),
}

/// Two accesses are equal if they publish the same `x-access` (tests compare the info of methods).
impl PartialEq for Access {
    fn eq(&self, other: &Self) -> bool {
        self.x_access() == other.x_access()
    }
}

/// Where the object of an [`Access`] comes from.
#[derive(Debug, Clone, Copy)]
pub enum Target {
    /// An object of the module itself or of the core, named by a marker type or a report code.
    Fixed(ObjectCode),
    /// The parameter (a dot-separated path) holds the code of the object (`type`, `code`, `form`).
    Param(&'static str),
    /// An optional code or list of codes that filters; without it the method filters itself.
    Codes(&'static str),
    /// The parameter is the identifier of a document or of a catalog item.
    Id(&'static str),
    /// The parameter is the body of an object with `type` and, for a stored one, `id`.
    Body(&'static str),
    /// The id of a dependent row (an attachment, a report variant); the [`Lookup`] gives its owner.
    Via(&'static str, Lookup),
}

/// The document or catalog item that a dependent row belongs to; `None` if there is no such row
/// (the method answers 1004 itself).
pub type Lookup = fn(&ReadCtx<'_>, &str) -> Result<Option<ObjectRef>>;

/// The permissions a [`Access::Resolve`] needs, from the data of the call.
pub type Resolver = fn(&ReadCtx<'_>, &Value) -> Result<Vec<PermCode>>;

/// The user that a row (an agent token, a session) belongs to; `None` if there is no such row.
pub type UserLookup = fn(&ReadCtx<'_>, &str) -> Result<Option<kernel::Id>>;

/// A stored object an identifier names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObjectRef {
    /// A document of the type.
    Document(String),
    /// A catalog item of the type.
    Catalog(String),
    /// The report of a dependent row (a saved variant of a report): the report code.
    Report(String),
    /// An object of a kind of a platform crate, by its code (the reporting form of a row in the
    /// submissions journal); only [`Access::Object`] takes it.
    Object(String),
}

/// A core [`Resolver`]: the field is private and the constructor is `pub(crate)`, so a module
/// cannot write an [`Access::Resolve`] (it uses [`Access::Switch`]).
#[derive(Debug, Clone, Copy)]
pub struct CoreResolver(pub(crate) Resolver);

impl CoreResolver {
    /// A resolver of the core.
    pub(crate) const fn new(f: Resolver) -> CoreResolver {
        CoreResolver(f)
    }
}

/// Whose row a [`Access::SelfOr`] protects.
#[derive(Debug, Clone, Copy)]
pub enum Subject {
    /// The parameter is a user id; without it, the caller (`user.agentToken.list {user?}`).
    User(&'static str),
    /// The parameter is the id of a row (an agent token, a session); the [`UserLookup`] reads the
    /// user of the row.
    Via(&'static str, UserLookup),
}

/// A rule of the object stage of a [`Access::Document`] or [`Access::Catalog`].
#[derive(Debug, Clone, Copy)]
pub enum Rule {
    /// A body without a stored `id` needs `CREATE` instead of `EDIT`.
    New(&'static str),
    /// [`Rule::New`], and `POST` when the stored document is posted or the parameter `post` is
    /// true.
    Save {
        body: &'static str,
        post: Option<&'static str>,
    },
    /// Also `POST` when the stored document (`Id`) is posted: the action reposts it.
    Repost,
    /// `READ` becomes `CHOOSE` when the parameter for the choice context is present.
    Choice(&'static str),
    /// Setting the deletion mark on a posted document needs `UNPOST` too.
    MarkPosted,
}

impl Rule {
    /// The code of the rule in `x-access`.
    pub const fn code(self) -> &'static str {
        match self {
            Rule::New(_) => "new",
            Rule::Save { .. } => "save",
            Rule::Repost => "repost",
            Rule::Choice(_) => "choice",
            Rule::MarkPosted => "marked",
        }
    }
}

/// The action of an [`Access::Owner`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnerAction {
    Read,
    Edit,
}

impl OwnerAction {
    /// `READ` / `EDIT`.
    pub const fn code(self) -> &'static str {
        match self {
            OwnerAction::Read => "READ",
            OwnerAction::Edit => "EDIT",
        }
    }
}

/// Whether an agent token may call a method at all. This is not a permission: a user with the
/// permission can call the method, an agent cannot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AgentPolicy {
    /// A `READ` token: only `x-effect: NONE`; `WRITE`: also `PREFERENCES`, `DATA`, `LEDGER`,
    /// `REPORTING`; `ADMIN` and `EXTERNAL`: never.
    #[default]
    ByEffect,
    /// Never with an agent token, whatever the method changes (agent tokens, problem report tokens,
    /// `server.agentSetup.get`).
    Never,
}

impl AgentPolicy {
    /// `x-agent`: `Some("NEVER")` for [`AgentPolicy::Never`], none otherwise.
    pub const fn x_agent(self) -> Option<&'static str> {
        match self {
            AgentPolicy::ByEffect => None,
            AgentPolicy::Never => Some("NEVER"),
        }
    }
}

impl Access {
    /// An action on the document type of the target.
    pub const fn document(a: DocAction, t: Target) -> Access {
        Access::Document(a, t, None)
    }

    /// An action on the document type marked by `K` (the module's own or a core one).
    pub const fn doc<K: Kind>(a: DocAction) -> Access {
        Access::Document(a, Target::Fixed(ObjectCode::of::<K>()), None)
    }

    /// An action on the catalog type of the target.
    pub const fn catalog(a: CatAction, t: Target) -> Access {
        Access::Catalog(a, t, None)
    }

    /// An action on the catalog type of the marker `K`.
    pub const fn cat<K: Kind>(a: CatAction) -> Access {
        Access::Catalog(a, Target::Fixed(ObjectCode::of::<K>()), None)
    }

    /// `READ` or `EDIT` on the owner of the target.
    pub const fn owner(a: OwnerAction, t: Target) -> Access {
        Access::Owner(a, t)
    }

    /// Running the report of the target.
    pub const fn report(t: Target) -> Access {
        Access::Report(t)
    }

    /// Running report `code`, the module's own or a core one (D05, D06).
    pub const fn report_of(code: &'static str) -> Access {
        Access::Report(Target::Fixed(ObjectCode::report(code)))
    }

    /// The action `action` of the kind `k` on the object of the target.
    pub const fn object(k: &'static ObjectKind, action: &'static str, t: Target) -> Access {
        Access::Object(k, action, t)
    }

    /// The action `a` on the processor `code`.
    pub const fn processor(code: &'static str, a: ProcAction) -> Access {
        Access::Processor(code, a)
    }

    /// The special permission `s`.
    pub const fn special(s: &'static Special) -> Access {
        Access::Special(s)
    }

    /// One's own needs no permission, another user's needs `s`.
    pub const fn self_or(s: &'static Special, who: Subject) -> Access {
        Access::SelfOr(s, who)
    }

    /// The permissions by the value of the enumeration parameter `param`.
    pub const fn switch(
        param: &'static str,
        cases: &'static [(Option<&'static str>, &'static [Perm])],
    ) -> Access {
        Access::Switch(param, cases)
    }

    /// The permissions the core reads from the data.
    pub(crate) const fn resolve(f: Resolver) -> Access {
        Access::Resolve(CoreResolver::new(f))
    }

    /// A rule of the object stage: only on [`Access::Document`] and [`Access::Catalog`],
    /// [`Rule::Repost`] only with [`Target::Id`]. Anything else does not compile: `ACCESS` is a
    /// constant, evaluated by the compiler.
    #[expect(
        clippy::panic,
        reason = "evaluated in the constant `ACCESS`: a misplaced rule is a compile error"
    )]
    pub const fn rule(self, r: Rule) -> Access {
        match self {
            Access::Document(a, t, _) => {
                if matches!(r, Rule::Repost) && !matches!(t, Target::Id(_)) {
                    panic!("Rule::Repost — лише з ціллю Target::Id");
                }
                Access::Document(a, t, Some(r))
            }
            Access::Catalog(a, t, _) => {
                if matches!(r, Rule::Repost | Rule::MarkPosted) {
                    panic!("Rule::Repost, MarkPosted — лише для документів");
                }
                Access::Catalog(a, t, Some(r))
            }
            Access::Anonymous
            | Access::Public
            | Access::SelfOr(..)
            | Access::Owner(..)
            | Access::Report(_)
            | Access::Object(..)
            | Access::Processor(..)
            | Access::Special(_)
            | Access::Switch(..)
            | Access::Resolve(_) => panic!("Rule — лише на Access::Document і Access::Catalog"),
        }
    }

    /// Whether the method needs no login.
    pub const fn is_anonymous(&self) -> bool {
        matches!(self, Access::Anonymous)
    }

    /// The access target, if any.
    pub const fn target(&self) -> Option<Target> {
        match self {
            Access::Document(_, t, _)
            | Access::Catalog(_, t, _)
            | Access::Owner(_, t)
            | Access::Report(t)
            | Access::Object(_, _, t) => Some(*t),
            Access::Anonymous
            | Access::Public
            | Access::SelfOr(..)
            | Access::Processor(..)
            | Access::Special(_)
            | Access::Switch(..)
            | Access::Resolve(_) => None,
        }
    }

    /// The access rule, if any.
    pub const fn rule_of(&self) -> Option<Rule> {
        match self {
            Access::Document(_, _, r) | Access::Catalog(_, _, r) => *r,
            Access::Anonymous
            | Access::Public
            | Access::SelfOr(..)
            | Access::Owner(..)
            | Access::Report(_)
            | Access::Object(..)
            | Access::Processor(..)
            | Access::Special(_)
            | Access::Switch(..)
            | Access::Resolve(_) => None,
        }
    }

    /// `x-access`: the permission code with a placeholder for the parameter, such as
    /// `document:{id}:POST`, `catalog:{type}:READ!choice`, `report:payroll.payslip:RUN`,
    /// `special:period_lock`, `anonymous`, `public`, `switch:{kind}`, `resolve`.
    pub fn x_access(&self) -> String {
        match self {
            Access::Anonymous => "anonymous".into(),
            Access::Public => "public".into(),
            Access::Resolve(_) => "resolve".into(),
            Access::Switch(p, _) => format!("switch:{{{p}}}"),
            Access::SelfOr(s, _) => format!("self_or special:{}", s.code()),
            Access::Document(a, t, r) => {
                with_rule(format!("document:{}:{}", place(t), a.code()), *r)
            }
            Access::Catalog(a, t, r) => with_rule(format!("catalog:{}:{}", place(t), a.code()), *r),
            Access::Owner(a, t) => format!("owner:{}:{}", place(t), a.code()),
            Access::Report(t) => format!("report:{}:RUN", place(t)),
            Access::Object(k, a, t) => format!("{}:{}:{a}", k.code(), place(t)),
            Access::Processor(c, a) => format!("processor:{c}:{}", a.code()),
            Access::Special(s) => format!("special:{}", s.code()),
        }
    }
}

/// The object part of `x-access`: the code, `{param}` or `{param[]}`.
fn place(t: &Target) -> String {
    match t {
        Target::Fixed(o) => o.code().to_string(),
        Target::Param(p) | Target::Id(p) | Target::Body(p) | Target::Via(p, _) => {
            format!("{{{p}}}")
        }
        Target::Codes(p) => format!("{{{p}[]}}"),
    }
}

fn with_rule(code: String, r: Option<Rule>) -> String {
    match r {
        Some(r) => format!("{code}!{}", r.code()),
        None => code,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounting::access::PERIOD_LOCK;

    #[test]
    fn x_access_follows_the_grammar_of_the_adr() {
        let cases: [(Access, &str); 9] = [
            (
                Access::document(DocAction::Post, Target::Id("id")),
                "document:{id}:POST",
            ),
            (
                Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::Save {
                    body: "doc",
                    post: Some("post"),
                }),
                "document:{doc}:EDIT!save",
            ),
            (
                Access::document(DocAction::Read, Target::Codes("types")),
                "document:{types[]}:READ",
            ),
            (
                Access::catalog(CatAction::Read, Target::Param("type"))
                    .rule(Rule::Choice("choice")),
                "catalog:{type}:READ!choice",
            ),
            (Access::report(Target::Param("code")), "report:{code}:RUN"),
            (
                Access::report_of("payroll.payslip"),
                "report:payroll.payslip:RUN",
            ),
            (
                Access::processor("cash.import", ProcAction::Run),
                "processor:cash.import:RUN",
            ),
            (Access::special(&PERIOD_LOCK), "special:period_lock"),
            (
                Access::owner(OwnerAction::Read, Target::Id("owner")),
                "owner:{owner}:READ",
            ),
        ];
        for (a, x) in cases {
            assert_eq!(a.x_access(), x);
        }
        assert_eq!(Access::switch("kind", &[]).x_access(), "switch:{kind}");
        assert_eq!(AgentPolicy::Never.x_agent(), Some("NEVER"));
        assert_eq!(AgentPolicy::default().x_agent(), None);
    }
}
