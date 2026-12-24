//! Server-level JSON-RPC methods, one use case per file.
//!
//! These methods work above any single database: the database registry, backups and app mode
//! shutdown. The server dispatches them before passing a request to `engine::App`, so they run
//! outside any database transaction and without any lock; a use case locks the database it works
//! with (`Services::with_base`, the pool) only for that work.
//!
//! Each use case is thin: the input is a `livr::schema!` struct (all field errors together, mapped
//! to error 1001 with field paths and Ukrainian messages), the output is a `Serialize` type, and
//! [`UseCase::execute`] only orchestrates the domain code of `registry`, `backups`, `directory`,
//! `pool` and `templates`.

pub mod auth;
pub mod bug;
pub mod demo;
pub mod help;
pub mod infobase;
pub mod presence;
pub mod server;
pub mod session;
pub mod system;

use std::marker::PhantomData;
use std::sync::LazyLock;

use engine::access::Special;
use engine::usecase::{
    Access, AgentPolicy, Audience, Consent, Effect, ErrorCode, Paging, Stability, Validate,
    Workflow,
};
use engine::{App, Error};

use crate::rpc::features;
use serde::Serialize;
use serde_json::Value;

/// The key of a server method call and what it admits. Only the leaf access module outside
/// `usecases` (`crate::access`) creates it, and only the dispatcher calls that module's checks.
use crate::access::{Admitted, Key};

/// The context of a server use case call and its deferred work. It lives in a leaf module outside
/// `usecases` (`crate::ctx`), so its private fields are private to every use case.
pub use crate::ctx::{Ctx, Deferred};

/// The error for setting a user's first password from the network
/// ([`Ctx::may_set_first_password`]).
pub const ADMIN_SETS_PASSWORD: &str = "Пароль цій людині задає адміністратор бази: попросіть його задати вам пароль в «Адміністрування → Користувачі»";

/// Where a server action may come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Any computer.
    Any,
    /// Only this computer ([`Ctx::is_this_computer`]); elsewhere 1007 `LOCAL_ONLY`.
    Local,
}

/// The access of a server method: the server's own kinds (a database is never asked about the
/// server) and [`ServerAccess::Base`], an ordinary access in the session's database. Every method
/// must declare it: there is no default and no `Unset` (the dispatcher, [`check`]).
#[derive(Debug, Clone, Copy)]
pub enum ServerAccess {
    /// Without a login (`auth.login`, `infobase.list`, `bug.report`).
    Anonymous,
    /// Only this computer, in a profile where a loopback request is the user (`server.shutdown`).
    Local,
    /// A server action: requires the server administrator password in the call's `serverPassword`
    /// param (`crate::server_admin`), with no session needed; `Origin::Local` also restricts it to
    /// this computer.
    ServerAdmin(Origin),
    /// An action on one database `id` (a required parameter): requires a session in **that**
    /// database and the special permission in it (`admin_bases`).
    InBase(&'static Special, Origin),
    /// [`ServerAccess::InBase`], or the server administrator with `serverPassword` and no session
    /// in the database. This is how a database nobody can enter (an older epoch, a damaged file, no
    /// users) is deleted or reset (`infobase.delete`, `infobase.reset`).
    InBaseOrServerAdmin(&'static Special),
    /// The server administrator password itself (`server.adminPassword.set`): the first one can be
    /// set only from this computer (the first start), a change requires the current one, and a
    /// password set in the environment is not changed here.
    ServerSetup,
    /// The first password of a user who has none (`auth.password.set`): allowed only from this
    /// computer, with the server administrator password in `serverPassword`, or from a database
    /// session with `special` (`admin_users`). The use case decides
    /// ([`Ctx::may_set_first_password`]), since only the database knows whether the user has a
    /// password; an anonymous network caller gets 1007 `ADMIN_SETS_PASSWORD`. The dispatcher checks
    /// `serverPassword` when the call provides it.
    FirstPassword(&'static Special),
    /// A session in a database and the access in it (`session.end`, `bug.token.check`).
    Base(Access),
}

impl ServerAccess {
    /// `x-access`: `anonymous`, `local`, `server_admin[+local]`, `in_base special:<код>[+local]`,
    /// `in_base special:<код>|server_admin`, `server_admin|first_run+local`,
    /// `local|in_base special:<код>|server_admin` (for [`ServerAccess::FirstPassword`]), or the
    /// `x-access` of the access inside the database.
    pub fn x_access(&self) -> String {
        let local = |o: &Origin| if *o == Origin::Local { "+local" } else { "" };
        match self {
            ServerAccess::Anonymous => "anonymous".into(),
            ServerAccess::Local => "local".into(),
            ServerAccess::ServerAdmin(o) => format!("server_admin{}", local(o)),
            ServerAccess::InBase(s, o) => format!("in_base special:{}{}", s.code(), local(o)),
            ServerAccess::InBaseOrServerAdmin(s) => {
                format!("in_base special:{}|server_admin", s.code())
            }
            ServerAccess::ServerSetup => "server_admin|first_run+local".into(),
            ServerAccess::FirstPassword(s) => {
                format!("local|in_base special:{}|server_admin", s.code())
            }
            ServerAccess::Base(a) => a.x_access(),
        }
    }

    /// Whether a method with this access needs a login session (the methods' accesses make up the
    /// dispatcher's «без сеансу» list). The server administrator password takes the place of a
    /// session.
    pub fn needs_session(&self) -> bool {
        match self {
            ServerAccess::Anonymous
            | ServerAccess::Local
            | ServerAccess::ServerAdmin(_)
            | ServerAccess::InBaseOrServerAdmin(_)
            | ServerAccess::ServerSetup
            | ServerAccess::FirstPassword(_) => false,
            ServerAccess::InBase(..) => true,
            ServerAccess::Base(a) => !a.is_anonymous(),
        }
    }

    /// Whether the call is authorized by the server administrator password (`given` is the
    /// `serverPassword` of the call): always for [`ServerAccess::ServerAdmin`] and
    /// [`ServerAccess::ServerSetup`]; for [`ServerAccess::InBaseOrServerAdmin`] and
    /// [`ServerAccess::FirstPassword`] if the call gives one. An agent token is rejected before
    /// such a call checks a password (an agent never performs a server action:
    /// `AgentPolicy::Never`, `x-effect: ADMIN`).
    pub fn by_password(&self, given: Option<&str>) -> bool {
        match self {
            ServerAccess::ServerAdmin(_) | ServerAccess::ServerSetup => true,
            ServerAccess::InBaseOrServerAdmin(_) | ServerAccess::FirstPassword(_) => {
                given.is_some()
            }
            ServerAccess::Anonymous
            | ServerAccess::Local
            | ServerAccess::InBase(..)
            | ServerAccess::Base(_) => false,
        }
    }
}

/// Removes `serverPassword` from the call params (`crate::server_admin`), so neither the use case
/// nor a log sees it. `None` if it is absent or empty.
pub fn take_server_password(params: &mut Value) -> Option<String> {
    let Value::Object(map) = params else {
        return None;
    };
    match map.remove(crate::server_admin::PARAM) {
        Some(Value::String(p)) if !p.is_empty() => Some(p),
        _ => None,
    }
}

/// The non-empty `serverPassword` from the call params, leaving it in place.
pub(crate) fn server_password(params: &Value) -> Option<&str> {
    params
        .get(crate::server_admin::PARAM)
        .and_then(Value::as_str)
        .filter(|p| !p.is_empty())
}

/// The server journal row recorded when a call of `method` is rejected (`crate::server_admin`).
/// Every method that takes the server administrator password names its action: the
/// `Feature::Journal` row of the «method → feature» table (`crate::rpc::features`), which the
/// method description carries ([`ServerExt::journal`]).
pub fn journal_action(method: &str) -> Option<crate::catalog::journal::Action> {
    registry().get(method).and_then(|m| m.ext().journal)
}

/// The user who owns a session in the database (`session.end {id}`).
fn session_user(ctx: &engine::ReadCtx<'_>, id: &str) -> engine::Result<Option<engine::kernel::Id>> {
    ctx.session_user(id)
}

/// [`session_user`] for the access of `session.end`.
pub const SESSION_USER: engine::usecase::UserLookup = session_user;

/// The queue of turns a message with a method of the server waits in before it runs on a thread
/// (`crate::AppState::dispatch_as`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Queue {
    /// The server queue ([`crate::SERVER_JOBS`]): databases, login and sessions.
    Server,
    /// A small separate queue ([`crate::HELP_JOBS`]): reading the embedded help is CPU work (the
    /// first search builds its index) that must not hold up the login. A message waits here when
    /// any method in it belongs to this queue (`crate::rpc::queue_of`).
    Help,
}

/// A server-level JSON-RPC method: the conventions of `engine::usecase::UseCase` with a [`Ctx`] of
/// the server instead of a database transaction.
pub trait ServerUseCase: Default + Send + Sync + 'static {
    /// Method name, e.g. `infobase.create`.
    const NAME: &'static str;
    /// One Ukrainian sentence of what the method does (see `engine::usecase::UseCase::DESCRIPTION`).
    const DESCRIPTION: &'static str;
    /// Markdown details (OpenRPC `description`); empty if none.
    const DETAILS: &'static str = "";
    /// Labels of the input fields for validation messages (the common dictionary of the engine
    /// covers the usual names).
    const LABELS: &'static [(&'static str, &'static str)] = &[];
    /// Hints of the params (`description` of the Content Descriptors).
    const HINTS: &'static [(&'static str, &'static str)] = &[];
    /// Who the method is for (`x-audience`).
    const AUDIENCE: Audience = Audience::Public;
    /// How settled the method is (`x-stability`).
    const STABILITY: Stability = Stability::Stable;
    /// The version since which the method has this name (`x-since`).
    const SINCE: &'static str = engine::usecase::API_BASELINE;
    /// The method's place in a business flow (`x-workflow`).
    const WORKFLOW: Workflow = Workflow::NONE;
    /// The title template for a long call («Сервер виконує: …»,
    /// `engine::usecase::describe::title`); `None` means the description is used.
    const TITLE: Option<&'static str> = None;
    /// Available only in app mode (the database registry exists only there).
    const APP_MODE_ONLY: bool = true;
    /// The method changes nothing (`x-kind: QUERY`).
    const READ_ONLY: bool = false;
    /// The speed of a read-only method (`x-speed`).
    const SPEED: engine::usecase::Speed = engine::usecase::Speed::Fast;
    /// The errors besides the global ones (OpenRPC `errors`).
    const ERRORS: &'static [ErrorCode] = &[];
    /// What the method changes if it is not read-only (`x-effect`): by default the databases and
    /// the server as a whole (`x-kind: ADMIN`); methods on users, sessions and tokens declare
    /// [`Effect::Access`].
    const EFFECT: Effect = Effect::Admin;
    /// What the user is asked before the call (`x-confirmText`, `x-irreversible`; [`Consent`]).
    const CONSENT: Consent = Consent::None;
    /// What a call of a writing method gives besides its response (`x-receipt`): every writing
    /// method declares it and a read-only one never does (otherwise [`entry`] does not compile). A
    /// server method's response is its output itself: there is no `respond` after a database
    /// commit.
    const RECEIPT: Option<ServerReceipt> = None;
    /// The method has no screen, and why (`x-apiOnly`, as `engine::usecase::UseCase::API_ONLY`;
    /// the golden test `usecases_have_targets`).
    const API_ONLY: Option<&'static str> = None;
    /// The method's access; required, with no default.
    const ACCESS: ServerAccess;
    /// Whether an agent token may call the method. [`AgentPolicy::Never`] means only a person may,
    /// even if the method only reads (`x-agent: NEVER`).
    const AGENT: AgentPolicy = AgentPolicy::ByEffect;
    /// The queue a message of the method waits its turn in ([`Queue`]).
    const QUEUE: Queue = Queue::Server;
    /// The secret params (a password or token the caller provides), by path, with nested fields
    /// written like `firstUser.password` (as in `engine::usecase::UseCase::SECRET_PARAMS`). A
    /// response to a call with them is never compressed, and its error never shows their values.
    /// `serverPassword` need not be listed, because the access that takes it already declares it. A
    /// secret in the result is marked by its type (`engine::usecase::Secret`), not by a list.
    const SECRET_PARAMS: &'static [&'static str] = &[];
    type Input: Validate;
    type Output: Serialize;

    fn execute(&self, input: Self::Input, ctx: &mut Ctx<'_>) -> Result<Self::Output, Error>;

    /// The JSON Schema of the result (`engine::usecase::result_schema_of`); `None` if untyped.
    fn result_schema() -> Option<Value> {
        None
    }
}

/// A server method's handler: it runs the use case (`crate::ctx`; private there, so no use case can
/// run another without proving its access).
pub type Handler = fn(&mut Ctx<'_>, Value) -> Result<Value, Error>;

/// The level of the server as a service of `rpc-kit`: its methods are [`Method`]s
/// of its [`registry`].
#[derive(Debug, Clone, Copy)]
pub struct Server;

impl rpc_kit::Host for Server {
    type Ext = ServerExt;
    type Handler = Handler;
    type Actor<'m> = Admitted;
    type Key<'m> = Key<'m>;
    type Ctx<'c> = Ctx<'c>;
    type Out = Result<Value, Error>;

    fn invoke(handler: &Handler, ctx: &mut Ctx<'_>, params: Value) -> Result<Value, Error> {
        handler(ctx, params)
    }
}

/// A registered server method: its description and its handler, which only the proof of access
/// opens.
pub type Method = rpc_kit::Method<Server>;

/// The proof that the access of a call of a method of the server was checked.
pub type Granted<'m> = rpc_kit::Granted<'m, Server>;

/// What the server adds to the description of a method.
#[derive(Debug, Clone, Copy)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent properties of a method of the server declared by its use case (the modes and the screen it serves)"
)]
pub struct ServerExt {
    /// [`ServerUseCase::ACCESS`].
    pub access: ServerAccess,
    /// [`ServerUseCase::AGENT`].
    pub agent: AgentPolicy,
    /// [`ServerUseCase::APP_MODE_ONLY`].
    pub app_mode_only: bool,
    /// Only where the loopback is «this computer» (`x-serverModes: DESKTOP`; the row
    /// `Feature::DesktopOnly` of the table «method → feature», `crate::rpc::features`).
    pub desktop_only: bool,
    /// A method of the login screen: a message of them alone waits in the queue of the login
    /// (the row `Feature::LoginScreen` of the table).
    pub login_screen: bool,
    /// The server journal row for a call made with the server administrator password (the table's
    /// `Feature::Journal` row).
    pub journal: Option<crate::catalog::journal::Action>,
    /// The work of the server after a successful call (the row `Feature::After` of the table).
    pub after: Option<crate::rpc::features::After>,
    /// Response fields an agent token never receives (the `Feature::HiddenFromAgents` row).
    pub hidden_from_agents: &'static [&'static str],
    /// [`ServerUseCase::READ_ONLY`].
    pub read_only: bool,
    /// [`ServerUseCase::EFFECT`] ([`Effect::None`] for a read-only method).
    pub effect: Effect,
    /// [`ServerUseCase::CONSENT`].
    pub consent: Consent,
    /// [`ServerUseCase::SPEED`] of a read-only method; `None` if the method writes.
    pub speed: Option<engine::usecase::Speed>,
    /// [`ServerUseCase::API_ONLY`].
    pub api_only: Option<&'static str>,
    /// [`ServerUseCase::QUEUE`].
    pub queue: Queue,
    /// [`ServerUseCase::RECEIPT`] of a writing method; `None` if the method only reads.
    pub receipt: Option<ServerReceipt>,
    /// [`ServerUseCase::SECRET_PARAMS`]; `serverPassword` is a secret too if the access takes it
    /// ([`ServerExt::secret_params`]). Not published.
    pub secret_params: &'static [&'static str],
    /// Returns the input field errors for given params without running the use case
    /// (`crate::ctx::input_errors`). The call key adds them to its unknown params so that all field
    /// errors are reported together. Not published.
    pub input_errors: fn(&App, &Value) -> Vec<engine::FieldError>,
}

impl ServerExt {
    /// The method's secret params: those the use case declares, plus `serverPassword` if its access
    /// takes it (the dispatcher removes it before the use case, `crate::server_admin`).
    pub fn secret_params(&self) -> impl Iterator<Item = &'static str> {
        let password =
            crate::api::takes_server_password(self.access).map(|_| crate::server_admin::PARAM);
        self.secret_params.iter().copied().chain(password)
    }
}

/// The bridge of a [`ServerUseCase`] to the contract of a description of the kit.
pub struct Serves<U>(PhantomData<U>);

impl<U: ServerUseCase> rpc_kit::Described for Serves<U> {
    type Ext = ServerExt;
    type Error = ErrorCode;
    const NAME: &'static str = U::NAME;
    const DESCRIPTION: &'static str = U::DESCRIPTION;
    const DETAILS: &'static str = U::DETAILS;
    const LABELS: &'static [(&'static str, &'static str)] = U::LABELS;
    const HINTS: &'static [(&'static str, &'static str)] = U::HINTS;
    const AUDIENCE: Audience = U::AUDIENCE;
    const STABILITY: Stability = U::STABILITY;
    const SINCE: &'static str = U::SINCE;
    const WORKFLOW: Workflow = U::WORKFLOW;
    const PAGING: Option<Paging> = None;
    const TITLE: Option<&'static str> = U::TITLE;
    const ERRORS: &'static [ErrorCode] = U::ERRORS;

    fn input() -> Value {
        <U::Input as Validate>::schema()
    }

    fn objects() -> &'static [rpc_kit::ObjectParam] {
        <U::Input as Validate>::objects()
    }

    fn result() -> Option<Value> {
        U::result_schema()
    }

    fn ext() -> ServerExt {
        ServerExt {
            access: U::ACCESS,
            agent: U::AGENT,
            app_mode_only: U::APP_MODE_ONLY,
            desktop_only: features::has(U::NAME, features::Feature::DesktopOnly),
            login_screen: features::has(U::NAME, features::Feature::LoginScreen),
            journal: features::journal(U::NAME),
            after: features::after(U::NAME),
            hidden_from_agents: features::hidden_from_agents(U::NAME),
            read_only: U::READ_ONLY,
            effect: if U::READ_ONLY {
                Effect::None
            } else {
                U::EFFECT
            },
            consent: U::CONSENT,
            speed: U::READ_ONLY.then_some(U::SPEED),
            api_only: U::API_ONLY,
            queue: U::QUEUE,
            receipt: U::RECEIPT,
            secret_params: U::SECRET_PARAMS,
            input_errors: crate::ctx::input_errors::<U>,
        }
    }
}

/// A method of the server, made when the registry is built.
type Make = fn() -> Method;

const fn entry<U: ServerUseCase>() -> (&'static str, Make) {
    // The access `Local` says a method exists only where the loopback is «this computer», and the
    // table's `DesktopOnly` row publishes that (`x-serverModes: DESKTOP`); one without the other
    // does not compile.
    const {
        assert!(
            matches!(U::ACCESS, ServerAccess::Local)
                == features::declares(U::NAME, features::Feature::DesktopOnly),
            "a method of ServerAccess::Local needs the row DesktopOnly of crate::rpc::features, and only it"
        );
        // The method model: a writing method declares its receipt, a query declares none.
        assert!(
            U::READ_ONLY == U::RECEIPT.is_none(),
            "a ServerUseCase that writes declares RECEIPT, and only it"
        );
    }
    (U::NAME, crate::ctx::method::<U>)
}

/// Every server-level method, in the order of the registry.
const METHODS: &[(&str, Make)] = &[
    entry::<infobase::list::List>(),
    entry::<infobase::list_all::ListAll>(),
    entry::<infobase::create::Create>(),
    entry::<infobase::rename::Rename>(),
    entry::<infobase::copy::Copy>(),
    entry::<infobase::reset::Reset>(),
    entry::<infobase::delete::Delete>(),
    entry::<infobase::demo_extend::InfobaseDemoExtend>(),
    entry::<infobase::backup_list::InfobaseBackupList>(),
    entry::<infobase::backup_create::InfobaseBackupCreate>(),
    entry::<infobase::derived_check::InfobaseDerivedCheck>(),
    entry::<infobase::derived_rebuild::InfobaseDerivedRebuild>(),
    entry::<infobase::restore::Restore>(),
    entry::<infobase::reveal::Reveal>(),
    entry::<system::shutdown::Shutdown>(),
    entry::<demo::template_list::InfobaseTemplateList>(),
    entry::<auth::status_get::AuthStatusGet>(),
    entry::<auth::user_list::AuthUserList>(),
    entry::<auth::first_user_create::AuthFirstUserCreate>(),
    entry::<auth::login::Login>(),
    entry::<auth::name_login::NameLogin>(),
    entry::<auth::password_set::AuthPasswordSet>(),
    entry::<auth::logout::Logout>(),
    entry::<session::list::List>(),
    entry::<session::end::End>(),
    entry::<session::agent_token_create::SessionAgentTokenCreate>(),
    entry::<server::network_get::NetworkGet>(),
    entry::<server::network_set::NetworkSet>(),
    entry::<server::admin_password_set::AdminPasswordSet>(),
    entry::<server::journal_list::JournalList>(),
    entry::<server::agent_setup_get::AgentSetupGet>(),
    entry::<server::reference_data_upload::ReferenceDataUpload>(),
    entry::<server::reference_data_apply_all::ReferenceDataApplyAll>(),
    entry::<server::consent_get::ConsentGet>(),
    entry::<server::consent_set::ConsentSet>(),
    entry::<server::update_check_get::UpdateCheckGet>(),
    entry::<server::update_check_set::UpdateCheckSet>(),
    entry::<bug::report::Report>(),
    entry::<bug::token_get::BugTokenGet>(),
    entry::<bug::token_set::BugTokenSet>(),
    entry::<bug::token_check::BugTokenCheck>(),
    entry::<bug::token_reset::BugTokenReset>(),
    entry::<help::page_list::HelpPageList>(),
    entry::<help::page_get::HelpPageGet>(),
    entry::<help::search::HelpSearch>(),
];

/// The names of [`METHODS`].
const NAMES: [&str; METHODS.len()] = {
    let mut names = [""; METHODS.len()];
    let mut i = 0;
    while i < METHODS.len() {
        names[i] = METHODS[i].0;
        i += 1;
    }
    names
};

// A name of the server twice, or one not well formed, does not compile (rule 10).
const _: () = assert!(
    rpc_kit::first_bad_name(&NAMES).is_none(),
    "a method of the server is named twice or its name is not well formed (rpc_kit::name_problem)"
);

// The dispatcher's «method → feature» table agrees with the server registry, or the server does not
// compile: a server feature names one of its methods, an engine feature names none of them, and no
// row appears twice. The engine rows are checked when the application is assembled
// (`crate::build_app`).
const _: () = assert!(
    features::first_unknown(&NAMES).is_none(),
    "a row of the table of the features of the server (crate::rpc::features) disagrees with the registry of the server"
);

/// The server method registry, built on first use.
#[expect(
    clippy::expect_used,
    reason = "the names of METHODS are checked when the server compiles (NAMES above): the build of the registry has no finding left"
)]
pub fn registry() -> &'static rpc_kit::Registry<Server> {
    static REGISTRY: LazyLock<rpc_kit::Registry<Server>> = LazyLock::new(|| {
        rpc_kit::Registry::build(METHODS.iter().map(|(_, make)| make()))
            .expect("the names of the server are checked when it compiles")
    });
    &REGISTRY
}

/// All of the program's server-level methods, in registry order (extension methods belong to the
/// composition: [`get`]).
pub fn methods() -> impl Iterator<Item = &'static Method> {
    registry().iter()
}

/// Where a server looks up its server-level methods: first the program's ([`registry`]), then those
/// of the extensions in its composition (`crate::extension`, `Services::extension_methods`).
#[derive(Debug, Clone, Copy)]
pub struct Methods<'a> {
    extensions: &'a [&'static Method],
}

impl Methods<'static> {
    /// The methods of the program alone: a server without an extension, and the tests of the
    /// program.
    pub const PROGRAM: Methods<'static> = Methods { extensions: &[] };
}

impl<'a> Methods<'a> {
    /// The server methods for `sv`.
    pub fn of(sv: &'a crate::Services) -> Self {
        Methods {
            extensions: sv.extension_methods(),
        }
    }

    /// The method `name`, of the program or of an extension.
    pub fn get(self, name: &str) -> Option<&'static Method> {
        registry()
            .get(name)
            .or_else(|| self.extensions.iter().copied().find(|m| m.name() == name))
    }

    /// The method `name` ([`Methods::get`]), if it exists in this mode and no module registers a
    /// method with the same name. `infobase.template.list` answers before any database exists and
    /// calls the demo module's `demo.template.list` itself (two names, so no shadowing).
    pub fn find(self, app: &App, name: &str, app_mode: bool) -> Option<&'static Method> {
        let m = self.get(name)?;
        if m.ext().app_mode_only && !app_mode {
            return None;
        }
        if app.rpc_method(name).is_some() {
            return None;
        }
        Some(m)
    }
}

/// A method of the use case `U` for a server extension
/// (`crate::extension::ServerExtension::methods`), built like a program method, with the same
/// compile-time checks. Its features are those its use case declares. The dispatcher table names
/// only the program's methods, so a login screen method declares that with [`on_login_screen`].
pub fn method<U: ServerUseCase>() -> Method {
    let (_, make) = entry::<U>();
    make()
}

/// `method` as a method of the login screen (`Feature::LoginScreen` of a method of the program):
/// a message of such methods alone waits in the queue of the login.
pub fn on_login_screen(method: Method) -> Method {
    method.with_info(|info| info.ext.login_screen = true)
}

/// What a call of a writing server method gives (`x-receipt`): a code from the engine's closed set
/// ([`engine::usecase::RECEIPT_KINDS`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerReceipt {
    /// [`Done`]: the change is made.
    None,
    /// A few fields of the change (described in `result`).
    Record,
    /// A secret given only once (a session or agent token): repeating the call does not return it.
    Credential,
}

impl ServerReceipt {
    /// The `x-receipt` code.
    pub const fn code(self) -> &'static str {
        match self {
            ServerReceipt::None => "NONE",
            ServerReceipt::Record => "RECORD",
            ServerReceipt::Credential => "CREDENTIAL",
        }
    }
}

/// An empty output (`{"ok": true}`).
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct Done {
    pub ok: bool,
}

impl Done {
    pub fn ok() -> Self {
        Done { ok: true }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name of both registries would hide the method of the server behind the engine's
    /// (`find`): none is.
    #[test]
    fn no_name_is_in_both_registries() {
        let app = crate::build_app_of(&edition_community::EDITION, None).expect("app");
        let both: Vec<&str> = methods()
            .map(Method::name)
            .filter(|n| app.rpc_method(n).is_some())
            .collect();
        assert!(both.is_empty(), "{both:?}");
    }

    #[test]
    fn the_registry_has_every_method_once() {
        assert_eq!(registry().len(), METHODS.len());
        for (name, _) in METHODS {
            assert_eq!(registry().get(name).map(Method::name), Some(*name));
        }
    }
}
