//! `auth.status.get {}`: returns whether the caller is logged in, the server mode and the database
//! last logged into. For a call with an agent token it also returns what the token may do (`agent`:
//! the access, `READ` / `WRITE`, and the roles its user has in the database); an agent channel
//! reads this to offer the writing tool only to a token that can write. `serverAdmin` tells whether
//! the server administrator password is set, where it comes from, and whether this caller may set
//! the first one (the first start). `bugReportWithoutLogin` tells whether a problem report is
//! accepted before login. `extensions` is what the started server extensions tell the client about
//! themselves (`crate::extension::ExtensionHooks::status`), by extension code.

use engine::Error;
use engine::usecase::NoInput;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::usecases::{Ctx, ServerUseCase};

/// Whether the server is open to the local network and whether the caller is local.
#[derive(Debug, Serialize, JsonSchema)]
pub struct NetworkState {
    pub enabled: bool,
    pub local: bool,
}

/// A role of the agent token's user.
#[derive(Debug, Serialize, JsonSchema)]
pub struct AgentRole {
    pub code: String,
    pub label: String,
}

/// What the agent token of the request may do.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AgentAccess {
    /// `READ` allows only methods with `x-effect: NONE`; `WRITE` also allows writing to the data
    /// and the books.
    pub access: engine::users::TokenAccess,
    /// The roles of the token's user in the database, in the order they were assigned. The agent
    /// never has more than its user.
    pub roles: Vec<AgentRole>,
    /// A delegated token of a login session: its label and when it stops;
    /// absent for a stored token.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delegation: Option<Delegation>,
}

/// The delegation of a delegated agent token.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Delegation {
    pub label: String,
    /// UTC time when the token expires; an agent run cannot last longer.
    pub expires_at: String,
}

/// The state of the login.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AuthStatus {
    /// `optional`: the users of a database log in only if it has passwords; `required`: they always
    /// log in.
    #[schemars(extend("enum" = <crate::auth::AuthMode as engine::codes::CodeEnum>::CODES))]
    pub mode: &'static str,
    pub authenticated: bool,
    /// The session of the request's token.
    pub session: Option<crate::auth::SessionView>,
    /// The grant of the request's agent token; absent for a person and for a request without a
    /// token.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentAccess>,
    /// The database logged into last on this server (the latest `lastOpenedAt`, `ledgerd app`), or
    /// the only database of `ledgerd serve`. It is a hint for a client that remembers nothing yet;
    /// the client keeps its own last database. Always `null` with `loginByName`.
    pub last_base: Option<String>,
    /// The server shows neither its databases nor their users before the login
    /// (`OBLIK_LOGIN_BY_NAME`): the login screen asks for their names, and `auth.name.login` signs
    /// in with them.
    pub login_by_name: bool,
    pub network: NetworkState,
    /// The administrator of the server.
    pub server_admin: crate::server_admin::Status,
    /// The server accepts a problem report (`bug.report`) from this caller without a login: this
    /// computer of `ledgerd app`, or a server without login. Only then does the login screen offer
    /// «Повідомити про проблему»; otherwise it says the report is sent after login.
    pub bug_report_without_login: bool,
    /// What the started server extensions tell the client about themselves, by extension code
    /// (`crate::extension`); absent if none says anything.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extensions: Option<serde_json::Map<String, Value>>,
}

#[derive(Default)]
pub struct AuthStatusGet;

impl ServerUseCase for AuthStatusGet {
    const NAME: &'static str = "auth.status.get";
    const ACCESS: crate::usecases::ServerAccess = crate::usecases::ServerAccess::Anonymous;
    const DESCRIPTION: &'static str =
        "Стан входу: режим сервера, сеанс за токеном, остання база, мережевий доступ";
    const APP_MODE_ONLY: bool = false;
    const READ_ONLY: bool = true;
    type Input = NoInput;
    type Output = AuthStatus;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, _input: NoInput, ctx: &mut Ctx<'_>) -> Result<AuthStatus, Error> {
        let session = ctx.who().map(|s| super::session_view(ctx, s));
        let login_by_name = super::lists_hidden(ctx.services())?;
        let last_base = match ctx.services().bases() {
            _ if login_by_name => None,
            Ok(dir) => dir
                .registry()?
                .bases
                .into_iter()
                .filter_map(|e| e.last_opened_at.map(|at| (at, e.id)))
                .max()
                .map(|(_, id)| id),
            Err(_) => Some(crate::auth::SINGLE_BASE.to_string()),
        };
        let agent = match ctx.who().cloned() {
            Some(s) => match &s.grant {
                Some(g) => {
                    let app = ctx.app();
                    let actor = s.actor();
                    let roles = ctx.with_base(&s.base, |conn| {
                        Ok(app
                            .access_view(conn, &actor)?
                            .roles()
                            .iter()
                            .map(|r| AgentRole {
                                code: r.code.clone(),
                                label: r.label.clone(),
                            })
                            .collect())
                    })?;
                    let delegation = match &g.source {
                        engine::users::GrantSource::Delegated {
                            label, expires_at, ..
                        } => Some(Delegation {
                            label: label.clone(),
                            expires_at: crate::auth_delegated::stamp(*expires_at),
                        }),
                        engine::users::GrantSource::Stored { .. } => None,
                    };
                    Some(AgentAccess {
                        access: g.access,
                        roles,
                        delegation,
                    })
                }
                None => None,
            },
            None => None,
        };
        Ok(AuthStatus {
            mode: ctx.services().auth.mode().code(),
            authenticated: session.is_some(),
            session,
            agent,
            last_base,
            login_by_name,
            network: NetworkState {
                enabled: ctx.services().server().lan_active,
                local: ctx.caller().is_local(),
            },
            server_admin: crate::server_admin::status(ctx.services(), ctx.is_this_computer())?,
            bug_report_without_login: crate::usecases::bug::reports_without_login(ctx),
            extensions: extensions(ctx.services()),
        })
    }
}

/// What the started extensions tell about themselves (`ExtensionHooks::status`), by extension code;
/// `None` if nothing.
fn extensions(sv: &crate::Services) -> Option<serde_json::Map<String, Value>> {
    let told: serde_json::Map<String, Value> = sv
        .extensions()
        .iter()
        .filter_map(|e| e.hooks.status().map(|v| (e.code.to_string(), v)))
        .collect();
    (!told.is_empty()).then_some(told)
}
