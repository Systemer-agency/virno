//! The server dispatcher's «method → feature» table: what the server does for a method besides
//! finding it, checking its access and running it. It is the only place in the dispatcher, the
//! access checks and the server registry that names a method: any branch on a method name is a row
//! here.
//!
//! The build checks the table against the registries: a server method row must name a method in its
//! registry for the server to compile (`usecases::NAMES`, [`first_unknown`]), and an engine method
//! row must name an engine method when the application is assembled (`crate::build_app`,
//! [`findings`]). A feature belongs to one registry ([`Feature::of`]): a row for the other one is a
//! finding too.
//!
//! Methods that need a feature but lack a row are caught in different ways: `DesktopOnly` by the
//! build (a `ServerAccess::Local` method without the row, or the row without that access, does not
//! compile, `usecases::entry`); `LoginScreen`, `Journal` and `ForgetLiveTokens` by tests that
//! classify every method of their kind (a deliberate list: a method's description shows no sign of
//! the login screen); engine method features by the dispatcher's tests.
//!
//! Server extension methods (`crate::extension`) have no rows here: the program names none of them.
//! An extension decides its own calls with its hooks, and its own method that serves the login
//! screen declares that when built (`crate::usecases::on_login_screen`).

use crate::catalog::journal::Action;

/// What the server adds to the answer of a method of the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Completion {
    /// `system.info.get`: the program (`appVersion`, `build`, `formatEpoch`, `releasesUrl`,
    /// `bugReports`, `issuesUrl`), `mode` and, in app mode, the session's database.
    SystemInfo,
    /// `user.agentToken.create`: the token prefixed with its database, as the
    /// `Authorization: Bearer` value (the engine does not know the database).
    AgentTokenBase,
    /// Response fields an agent token never gets, for an engine method (like
    /// [`Feature::HiddenFromAgents`] for a server method): the addresses of people in the change
    /// journal.
    HiddenFromAgents(&'static [&'static str]),
}

/// Work of the server after a successful call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum After {
    /// A user the call disables loses their sessions in the same database acquisition.
    EndSessionsOfUser,
    /// The user whose password the call set loses their sessions in the same transaction as the
    /// password (`usecases::session::changing_password`): all of them, or all but the one that
    /// changed its own password.
    EndSessionsOnPasswordChange,
    /// The call rewrites or removes a database file, and with it its sessions and agent tokens,
    /// bypassing the token writers (a file copied over another), so no token counts as live in the
    /// process memory after it. Every other end of a token (a write of a token, session, user or
    /// role) signals it in its writer and clears the memory after its commit (`crate::auth::life`).
    ForgetLiveTokens,
}

/// A dispatcher feature of a method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feature {
    /// Not user activity: change polling and the presence heartbeat renew neither the session's
    /// activity nor its `last_seen_at`, so a tab that only polls still ends after `idleHours`.
    NotActivity,
    /// The server completes the answer ([`Completion`]).
    Completes(Completion),
    /// Work after a successful call ([`After`]).
    After(After),
    /// The method exists only on the single database of `ledgerd serve --db`
    /// (`x-serverModes: SERVE`): in app mode it is absent, giving −32601 `METHOD_NOT_FOUND` with
    /// this text.
    ServeOnly(&'static str),
    /// Only where the loopback is «this computer» (`x-serverModes: DESKTOP`): elsewhere the use
    /// case answers −32601 itself (`ServerAccess::Local`).
    DesktopOnly,
    /// A login screen method, which a user calls without a session to log in: the databases, a
    /// database's users, the login itself and the password at first login
    /// (`engine/app/lib/features/auth/`). A message made only of these waits in the login queue
    /// (`rpc::QueueWithoutSession::Login`).
    LoginScreen,
    /// The server journal row for a call authenticated by the server administrator password
    /// (`crate::server_admin`): every method that takes the password names its action.
    Journal(Action),
    /// Response fields an agent token (stored or delegated) never gets: whatever reveals the
    /// operator's machine and network, or the people on it (addresses, browsers, files), since an
    /// agent's responses go to a model provider. A field is a key of the response, and `a.b` is the
    /// key `b` of `a` (an array at any step means each of its elements). A person gets the response
    /// unchanged.
    HiddenFromAgents(&'static [&'static str]),
}

/// The registry a feature is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Of {
    /// The server registry (`usecases::registry`).
    Server,
    /// The engine registry (`App::rpc_method`).
    Engine,
}

/// A feature without its value, for the lists of one feature ([`names`]).
#[derive(Debug, Clone, Copy)]
enum Kind {
    NotActivity,
    Completes,
    EndSessionsOfUser,
    EndSessionsOnPasswordChange,
    ForgetLiveTokens,
    ServeOnly,
    DesktopOnly,
    LoginScreen,
    Journal,
    HiddenFromAgents,
}

impl Kind {
    /// Whether two kinds are equal (`==` on an enum is not `const`).
    const fn is(self, other: Kind) -> bool {
        self.number() == other.number()
    }

    const fn number(self) -> u8 {
        match self {
            Kind::NotActivity => 0,
            Kind::Completes => 2,
            Kind::EndSessionsOfUser => 3,
            Kind::ForgetLiveTokens => 4,
            Kind::ServeOnly => 5,
            Kind::DesktopOnly => 6,
            Kind::LoginScreen => 7,
            Kind::Journal => 8,
            Kind::HiddenFromAgents => 9,
            Kind::EndSessionsOnPasswordChange => 10,
        }
    }
}

impl Feature {
    /// The registry whose methods the feature applies to.
    pub const fn of(self) -> Of {
        match self {
            Feature::NotActivity
            | Feature::Completes(_)
            | Feature::After(After::EndSessionsOfUser)
            | Feature::After(After::EndSessionsOnPasswordChange)
            | Feature::ServeOnly(_) => Of::Engine,
            Feature::After(After::ForgetLiveTokens)
            | Feature::DesktopOnly
            | Feature::LoginScreen
            | Feature::Journal(_)
            | Feature::HiddenFromAgents(_) => Of::Server,
        }
    }

    const fn kind(self) -> Kind {
        match self {
            Feature::NotActivity => Kind::NotActivity,
            Feature::Completes(_) => Kind::Completes,
            Feature::After(After::EndSessionsOfUser) => Kind::EndSessionsOfUser,
            Feature::After(After::EndSessionsOnPasswordChange) => Kind::EndSessionsOnPasswordChange,
            Feature::After(After::ForgetLiveTokens) => Kind::ForgetLiveTokens,
            Feature::ServeOnly(_) => Kind::ServeOnly,
            Feature::DesktopOnly => Kind::DesktopOnly,
            Feature::LoginScreen => Kind::LoginScreen,
            Feature::Journal(_) => Kind::Journal,
            Feature::HiddenFromAgents(_) => Kind::HiddenFromAgents,
        }
    }
}

/// The rejection text for `system.reset` in app mode.
const RESET_UNAVAILABLE: &str = "Метод «system.reset» недоступний у режимі app: базу скидають лише з інтерфейсу («Адміністрування → Ця база» або екран входу → «Керування базами…») з підтвердженням назвою і резервною копією";

/// Every method feature in the server dispatcher, as `(method, feature)`; a method has as many rows
/// as it has features.
pub const TABLE: &[(&str, Feature)] = &[
    // engine methods
    ("changes.since", Feature::NotActivity),
    ("presence.set", Feature::NotActivity),
    (
        "system.info.get",
        Feature::Completes(Completion::SystemInfo),
    ),
    (
        "user.agentToken.create",
        Feature::Completes(Completion::AgentTokenBase),
    ),
    ("user.disable", Feature::After(After::EndSessionsOfUser)),
    (
        "user.setPassword",
        Feature::After(After::EndSessionsOnPasswordChange),
    ),
    // The caller's address for each operation (`client`: `pri_core_audit_operations.client`, the
    // session's peer) never goes to an agent.
    (
        "audit.operation.list",
        Feature::Completes(Completion::HiddenFromAgents(&["items.client"])),
    ),
    (
        "audit.operation.get",
        Feature::Completes(Completion::HiddenFromAgents(&["client"])),
    ),
    // In app mode only `infobase.reset` wipes a database, after confirmation by its name and with a
    // backup.
    ("system.reset", Feature::ServeOnly(RESET_UNAVAILABLE)),
    // server methods
    ("infobase.reset", Feature::After(After::ForgetLiveTokens)),
    ("infobase.restore", Feature::After(After::ForgetLiveTokens)),
    ("infobase.delete", Feature::After(After::ForgetLiveTokens)),
    ("server.shutdown", Feature::DesktopOnly),
    // First-start consent and the new version check setting: for the person at the `ledgerd app`
    // computer (`crate::consent`, `crate::update_check`).
    ("server.consent.set", Feature::DesktopOnly),
    ("server.updateCheck.set", Feature::DesktopOnly),
    ("auth.status.get", Feature::LoginScreen),
    ("infobase.list", Feature::LoginScreen),
    ("auth.user.list", Feature::LoginScreen),
    ("auth.login", Feature::LoginScreen),
    ("auth.name.login", Feature::LoginScreen),
    ("auth.password.set", Feature::LoginScreen),
    // Consent comes before the first screen, and the new version notice appears on the login
    // screen.
    ("server.consent.get", Feature::LoginScreen),
    ("server.consent.set", Feature::LoginScreen),
    ("server.updateCheck.get", Feature::LoginScreen),
    ("server.updateCheck.set", Feature::LoginScreen),
    ("infobase.create", Feature::Journal(Action::BaseCreated)),
    ("infobase.delete", Feature::Journal(Action::BaseDeleted)),
    ("infobase.reset", Feature::Journal(Action::BaseReset)),
    (
        "auth.firstUser.create",
        Feature::Journal(Action::FirstUserCreated),
    ),
    (
        "server.network.set",
        Feature::Journal(Action::NetworkChanged),
    ),
    (
        "server.adminPassword.set",
        Feature::Journal(Action::AdminPasswordSet),
    ),
    ("server.journal.list", Feature::Journal(Action::JournalRead)),
    ("infobase.listAll", Feature::Journal(Action::BasesListed)),
    (
        "server.referenceData.upload",
        Feature::Journal(Action::ReferenceDataChanged),
    ),
    (
        "server.referenceData.applyAll",
        Feature::Journal(Action::ReferenceDataChanged),
    ),
    ("bug.token.set", Feature::Journal(Action::BugTokensChanged)),
    (
        "bug.token.reset",
        Feature::Journal(Action::BugTokensChanged),
    ),
    (
        "auth.password.set",
        Feature::Journal(Action::UserPasswordSet),
    ),
    // What an agent never gets: the addresses and browsers of the people at work; the data
    // directory and database files (shown to «this computer», which a local agent over loopback
    // counts as).
    (
        "session.list",
        Feature::HiddenFromAgents(&["peer", "agent"]),
    ),
    (
        "infobase.list",
        Feature::HiddenFromAgents(&["dataDir", "bases.file"]),
    ),
];

/// The response fields of `method` that an agent never gets ([`Feature::HiddenFromAgents`]).
pub fn hidden_from_agents(method: &str) -> &'static [&'static str] {
    for f in of(method) {
        if let Feature::HiddenFromAgents(fields) = f {
            return fields;
        }
    }
    &[]
}

/// Removes the `fields` from `value` ([`Feature::HiddenFromAgents`]): `a.b` is the key `b` of the
/// value under `a`; an array at any step (the response itself included) means each of its elements.
pub fn hide(value: &mut serde_json::Value, fields: &[&str]) {
    for field in fields {
        let path: Vec<&str> = field.split('.').collect();
        hide_path(value, &path);
    }
}

fn hide_path(value: &mut serde_json::Value, path: &[&str]) {
    use serde_json::Value;
    match value {
        Value::Array(items) => items.iter_mut().for_each(|v| hide_path(v, path)),
        Value::Object(map) => match path {
            [] => {}
            [last] => {
                map.remove(*last);
            }
            [first, rest @ ..] => {
                if let Some(inner) = map.get_mut(*first) {
                    hide_path(inner, rest);
                }
            }
        },
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

/// The features of `method`.
pub fn of(method: &str) -> impl Iterator<Item = Feature> + '_ {
    TABLE
        .iter()
        .filter(move |(name, _)| *name == method)
        .map(|(_, f)| *f)
}

/// What the server adds to the answer of `method`.
pub fn completion(method: &str) -> Option<Completion> {
    of(method).find_map(|f| {
        if let Feature::Completes(c) = f {
            Some(c)
        } else {
            None
        }
    })
}

/// The work after a successful call of `method`.
pub fn after(method: &str) -> Option<After> {
    of(method).find_map(|f| {
        if let Feature::After(a) = f {
            Some(a)
        } else {
            None
        }
    })
}

/// The refusal of `method` in the app mode when it exists only in `ledgerd serve --db`.
pub fn serve_only(method: &str) -> Option<&'static str> {
    of(method).find_map(|f| {
        if let Feature::ServeOnly(r) = f {
            Some(r)
        } else {
            None
        }
    })
}

/// The methods of the rows [`Feature::ServeOnly`] (`x-serverModes: SERVE`, `crate::api`).
pub fn serve_only_methods() -> impl Iterator<Item = &'static str> {
    TABLE
        .iter()
        .filter(|(_, f)| matches!(f, Feature::ServeOnly(_)))
        .map(|(name, _)| *name)
}

/// The server journal row of `method`.
pub fn journal(method: &str) -> Option<Action> {
    of(method).find_map(|f| {
        if let Feature::Journal(a) = f {
            Some(a)
        } else {
            None
        }
    })
}

/// Whether `method` has `feature` (a feature without a value).
pub fn has(method: &str, feature: Feature) -> bool {
    of(method).any(|f| f == feature)
}

/// How many rows of the table are of `kind`.
const fn count(kind: Kind) -> usize {
    let mut n = 0;
    let mut i = 0;
    while i < TABLE.len() {
        if TABLE[i].1.kind().is(kind) {
            n += 1;
        }
        i += 1;
    }
    n
}

/// The methods of the `kind` rows, in table order.
const fn names<const N: usize>(kind: Kind) -> [&'static str; N] {
    let mut out = [""; N];
    let mut n = 0;
    let mut i = 0;
    while i < TABLE.len() {
        if TABLE[i].1.kind().is(kind) {
            out[n] = TABLE[i].0;
            n += 1;
        }
        i += 1;
    }
    out
}

/// The methods that are not an activity of the user ([`Feature::NotActivity`]).
pub const NOT_ACTIVITY: &[&str] = &names::<{ count(Kind::NotActivity) }>(Kind::NotActivity);

// The lists the tests of the dispatcher read by name (the code reads the rows: `has`, `after`,
// the description of a method of the server).

/// The login screen methods ([`Feature::LoginScreen`]).
#[cfg(test)]
pub const LOGIN_SCREEN: &[&str] = &names::<{ count(Kind::LoginScreen) }>(Kind::LoginScreen);

/// Server methods that rewrite or remove a database file ([`After::ForgetLiveTokens`]). A test
/// classifies every writing server method against this list
/// (`every_writing_method_of_the_server_is_classified_for_the_live_tokens`).
#[cfg(test)]
pub const REWRITE_A_BASE: &[&str] =
    &names::<{ count(Kind::ForgetLiveTokens) }>(Kind::ForgetLiveTokens);

/// Whether two names are equal (`==` on `str` is not `const`).
const fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Whether `name` is one of `names`.
const fn among(name: &str, names: &[&str]) -> bool {
    let mut i = 0;
    while i < names.len() {
        if same(name, names[i]) {
            return true;
        }
        i += 1;
    }
    false
}

/// Whether the table gives `method` the kind of `feature`, ignoring its value; evaluated while the
/// server compiles (`usecases::entry`: a `ServerAccess::Local` method is one with
/// [`Feature::DesktopOnly`]).
pub const fn declares(method: &str, feature: Feature) -> bool {
    let mut i = 0;
    while i < TABLE.len() {
        if same(method, TABLE[i].0) && TABLE[i].1.kind().is(feature.kind()) {
            return true;
        }
        i += 1;
    }
    false
}

/// The method of the first row that disagrees with the server registry `server` (its names): a
/// server feature for a method the server lacks, an engine feature on a server method, or a
/// duplicate row. Checked when the server compiles (`usecases::NAMES`).
pub const fn first_unknown(server: &[&str]) -> Option<&'static str> {
    let mut i = 0;
    while i < TABLE.len() {
        let (name, feature) = TABLE[i];
        let of_server = among(name, server);
        let wrong = match feature.of() {
            Of::Server => !of_server,
            Of::Engine => of_server,
        };
        if wrong {
            return Some(name);
        }
        let mut j = i + 1;
        while j < TABLE.len() {
            if same(name, TABLE[j].0) && TABLE[j].1.kind().is(feature.kind()) {
                return Some(name);
            }
            j += 1;
        }
        i += 1;
    }
    None
}

/// What disagrees with the engine registry of `app`: rows with an engine feature whose method the
/// engine lacks. Checked when the application is assembled (`crate::build_app`).
pub fn findings(app: &engine::App) -> Vec<String> {
    TABLE
        .iter()
        .filter(|(name, feature)| feature.of() == Of::Engine && app.rpc_method(name).is_none())
        .map(|(name, feature)| {
            format!("методу «{name}» таблиці особливостей сервера ({feature:?}) не має рушій")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table agrees with both registries of the full application (the same check as at
    /// assembly, `crate::build_app`; the server registry is checked at compile time).
    #[test]
    fn the_table_agrees_with_the_registries() {
        let app = crate::build_app_of(&edition_community::EDITION, None).expect("app");
        assert!(findings(&app).is_empty(), "{:?}", findings(&app));
        for (name, feature) in TABLE {
            let server = crate::usecases::registry().get(name).is_some();
            let engine = app.rpc_method(name).is_some();
            match feature.of() {
                Of::Server => assert!(server && !engine, "{name}"),
                Of::Engine => assert!(engine && !server, "{name}"),
            }
        }
        let names: Vec<&str> = crate::usecases::methods()
            .map(crate::usecases::Method::name)
            .collect();
        assert_eq!(first_unknown(&names), None);
        // A row for a method the server lacks, and an engine feature row on a server method.
        assert_eq!(first_unknown(&[]), Some("infobase.reset"));
        let with_engine: Vec<&str> = names.iter().copied().chain(["changes.since"]).collect();
        assert_eq!(first_unknown(&with_engine), Some("changes.since"));
    }

    /// Whether a server method without a session belongs to the login screen is a deliberate
    /// choice: a method's description shows no sign of it (the login screen is a set on the client,
    /// `engine/app/lib/features/auth/`). So this list is the lock: a new method without a session
    /// fails here until it is in the table or listed below with the reason why not. The other kinds
    /// have their own checks: `DesktopOnly` is `ServerAccess::Local` (the `usecases::entry` build),
    /// `Journal` covers the password methods
    /// (`server_admin::every_action_of_the_server_names_its_journal_row`) and `ForgetLiveTokens`
    /// the writing methods
    /// (`rpc::tests::every_writing_method_of_the_server_is_classified_for_the_live_tokens`).
    #[test]
    fn every_method_of_the_server_without_a_session_is_classified_for_the_login_screen() {
        const NOT_LOGIN_SCREEN: &[&str] = &[
            // Creating, deleting or resetting a database: the user is not logging in.
            "infobase.create",
            "infobase.delete",
            "infobase.reset",
            "infobase.template.list",
            "auth.firstUser.create",
            // Server administrator actions authenticated by password.
            "server.network.set",
            "server.adminPassword.set",
            "server.journal.list",
            "infobase.listAll",
            "bug.token.set",
            "bug.token.reset",
            // The server's reference data packs.
            "server.referenceData.upload",
            "server.referenceData.applyAll",
            // A problem report (its delivery holds a turn), its tokens, shutting down the program.
            "bug.report",
            "bug.token.get",
            "server.shutdown",
        ];
        let without: Vec<&str> = crate::usecases::methods()
            .filter(|m| !m.ext().access.needs_session())
            .map(crate::usecases::Method::name)
            .collect();
        let unclassified: Vec<&&str> = without
            .iter()
            .filter(|m| !LOGIN_SCREEN.contains(m) && !NOT_LOGIN_SCREEN.contains(m))
            .collect();
        assert!(unclassified.is_empty(), "{unclassified:?}");
        for m in LOGIN_SCREEN.iter().chain(NOT_LOGIN_SCREEN) {
            assert!(
                without.contains(m),
                "{m} is a method of the server without a session"
            );
        }
        for m in NOT_LOGIN_SCREEN {
            assert!(!LOGIN_SCREEN.contains(m), "{m}");
        }
    }

    /// Each per-feature list matches the table rows: the same names in the same order.
    #[test]
    fn the_lists_of_one_feature_are_the_rows_of_the_table() {
        assert_eq!(NOT_ACTIVITY, ["changes.since", "presence.set"]);
        assert_eq!(
            LOGIN_SCREEN,
            [
                "auth.status.get",
                "infobase.list",
                "auth.user.list",
                "auth.login",
                "auth.name.login",
                "auth.password.set",
                "server.consent.get",
                "server.consent.set",
                "server.updateCheck.get",
                "server.updateCheck.set"
            ]
        );
        assert_eq!(
            REWRITE_A_BASE,
            ["infobase.reset", "infobase.restore", "infobase.delete"]
        );
        assert_eq!(completion("system.info.get"), Some(Completion::SystemInfo));
        assert_eq!(after("user.disable"), Some(After::EndSessionsOfUser));
        assert_eq!(
            after("user.setPassword"),
            Some(After::EndSessionsOnPasswordChange)
        );
        assert_eq!(serve_only("system.reset"), Some(RESET_UNAVAILABLE));
        assert_eq!(serve_only("system.info.get"), None);
        assert_eq!(journal("bug.token.reset"), Some(Action::BugTokensChanged));
        assert!(has("server.shutdown", Feature::DesktopOnly));
    }
}
