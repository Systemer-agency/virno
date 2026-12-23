//! An app mode client for the database tests: the server has no current database, so a client that
//! works in one database at a time logs into the database it creates or enters and sends that
//! token, like the program does.

use serde_json::{Value, json};
use server::{AppState, WebSource};

/// The server administrator password in the tests (`OBLIK_SERVER_ADMIN_PASSWORD` of a test server,
/// [`with_admin`]); server actions require it.
pub const ADMIN_PASSWORD: &str = "пароль-адміністратора-сервера";
/// The password of the users the tests create (a login always requires one).
pub const PASSWORD: &str = "пароль-тестувальника";

/// `state` with the server administrator password set as the environment would set it
/// (`OBLIK_SERVER_ADMIN_PASSWORD`, `ServerInfo::admin_password`): the state of a test server.
pub fn with_admin(state: AppState) -> AppState {
    state
        .services()
        .update_server(|s| s.admin_password = server::config::Secret::new(ADMIN_PASSWORD));
    state
}

/// The application of the open build with the role set and the role writes of the test database
/// (`engine::testing::RoleFixture`): a narrow custom role, as an Enterprise database brings one
/// (the open program itself writes no role).
pub fn build_app_with_roles() -> engine::App {
    server::Composition::of(&edition_community::EDITION)
        .with_module("engine", &engine::testing::RoleFixture)
        .build_app(None)
        .expect("app")
}

#[track_caller]
fn result(v: Value) -> Value {
    assert!(v.get("error").is_none(), "unexpected error: {v:#}");
    v["result"].clone()
}

/// An app mode client: the server and the token of the database it works in.
pub struct Client {
    state: AppState,
    token: std::sync::Mutex<Option<String>>,
}

impl std::ops::Deref for Client {
    type Target = AppState;
    fn deref(&self) -> &AppState {
        &self.state
    }
}

impl Client {
    pub fn new(state: AppState) -> Client {
        Client {
            state: with_admin(state),
            token: std::sync::Mutex::new(None),
        }
    }

    pub fn token(&self) -> Option<String> {
        self.token.lock().unwrap().clone()
    }

    pub fn with_web_source(self, web: WebSource) -> Client {
        Client {
            state: self.state.with_web_source(web),
            token: self.token,
        }
    }

    /// Switches to database `id`: logs out of the previous database (leaving no session behind) and
    /// logs into `id` as its first user (created if the database has none).
    pub async fn enter(&self, id: &str) {
        if self.token().is_some() {
            call(self, "auth.logout", json!({})).await;
            *self.token.lock().unwrap() = None;
        }
        let users = result(call(self, "auth.user.list", json!({"baseId": id})).await);
        let login = if users["needsFirstUser"] == true {
            call(
                self,
                "auth.firstUser.create",
                json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "baseId": id, "name": "Тестувальник", "password": crate::app_client::PASSWORD}),
            )
            .await
        } else {
            let user = users["users"][0]["id"].clone();
            call(
                self,
                "auth.login",
                json!({"baseId": id, "userId": user, "password": crate::app_client::PASSWORD}),
            )
            .await
        };
        let token = result(login)["token"].as_str().unwrap().to_string();
        *self.token.lock().unwrap() = Some(token);
    }
}

/// Restarts the server: the client keeps its token, because the session is stored in the database.
pub fn restart(client: Client, start: impl FnOnce() -> Client) -> Client {
    let token = client.token();
    drop(client);
    let client = start();
    *client.token.lock().unwrap() = token;
    client
}

/// One call with the token of the client.
pub async fn call(c: &Client, method: &str, params: Value) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let caller = server::Caller {
        token: c.token(),
        ..server::Caller::local()
    };
    let out = c.state.dispatch_as(body.to_string(), caller).await;
    out.response.expect("a response")
}

/// Makes a call; if the client creates a database, it works in it next (it logs in there).
pub async fn rpc(c: &Client, method: &str, params: Value) -> Value {
    let v = call(c, method, params).await;
    if method == "infobase.create"
        && let Some(id) = v["result"]["id"].as_str()
    {
        c.enter(id).await;
    }
    v
}
