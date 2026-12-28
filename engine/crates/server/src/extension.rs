//! Server extensions: a part of a build that lives outside the program and is added to the
//! composition of its `ledgerd` ([`crate::Composition::with_extension`]). It brings its own
//! server-level methods, its own environment variables and, when its variables switch it on, the
//! hooks of the dispatcher ([`ExtensionHooks`]). The program itself has none and knows none: the
//! composition of a build adds them (the crates of `hosting/`: the support desk of `ledgerd`, the
//! closed databases of the server image, the try-out of the website).
//!
//! **What an extension may do.** Add server-level methods ([`ServerExtension::methods`], use cases
//! like the program's own, `crate::usecases::ServerUseCase`); read its variables
//! ([`ServerExtension::vars`], checked like the program's); and, at the start of
//! `ledgerd serve --data-dir` ([`ServerExtension::start`]), provide hooks. These can decide every
//! call before it runs ([`ExtensionHooks::decide`]: allowed, refused, not on this server), reject a
//! token on `/rpc` before the body is read ([`ExtensionHooks::admit_rpc`]), hide from every caller
//! the fields an agent never gets ([`ExtensionHooks::hides_from_everybody`]), replace the password
//! of the server administrator ([`ExtensionHooks::admin_password`]), tell the client about the
//! extension (`auth.status.get` → `extensions.<code>`, [`ExtensionHooks::status`]), add to the log
//! of a request based on its headers ([`ExtensionHooks::request_log`]: fields on every line, what
//! its own use cases noted, `crate::logging::note`) and run its work on the process queue
//! ([`ExtensionHooks::run`], `crate::jobs::JobKind::Extension`).
//!
//! **What it may not do.** A hook narrows what the program allows and never widens it: the program
//! checks the access of every method, the session and the user's rights as always, and a method of
//! an extension is a server use case with its declared access. The only way in without a password
//! is a use case of the extension that opens a session for a user it names, with its own check
//! inside the session transaction (`crate::usecases::auth::login_trusted`).

use std::any::Any;
use std::sync::Arc;

use engine::{App, Error};
use serde_json::Value;

use crate::AppState;
use crate::auth::Caller;
use crate::config::{Env, Secret, Var};
use crate::paths::Layout;
use crate::usecases::Method;

/// A server extension in the composition of a build ([`crate::Composition::with_extension`]): what
/// it adds whether it is on or not, and its startup.
pub trait ServerExtension: Send + Sync + 'static {
    /// Its code: `[a-z][a-z0-9_]*`, unique in the composition — the key of what it tells the
    /// client (`auth.status.get` → `extensions.<code>`) and its name in the log.
    fn code(&self) -> &'static str;

    /// Its server-level methods (`crate::usecases::method`). Every server of the composition has
    /// them; a method of an extension that is off responds as its use case says. A name already
    /// used by the program or by a module of the build stops startup with «Склад програми: …».
    fn methods(&self) -> &'static [Method] {
        &[]
    }

    /// The variables of the environment it reads, besides those of the program
    /// (`crate::config::VARS`): checked and listed as theirs.
    fn vars(&self) -> &'static [Var] {
        &[]
    }

    /// Its startup on `ledgerd serve --data-dir` (the profile `server`), before the server listens.
    /// `None`: its variables leave it off. `Err`: a variable it cannot accept, and the server does
    /// not start (the message names the variable and what it expects).
    fn start(
        &self,
        env: Env<'_>,
        layout: &Layout,
    ) -> Result<Option<Arc<dyn ExtensionHooks>>, String>;
}

/// What the hooks of a started extension decide of a call ([`ExtensionHooks::decide`]).
#[derive(Debug)]
pub enum Decision {
    /// As on any server.
    Allow,
    /// Refused with this error before anything runs.
    Refuse(Error),
    /// Not on this server: −32601 with this text.
    Unavailable(&'static str),
}

/// The hooks of a started extension ([`ServerExtension::start`]). Every hook has a default that
/// changes nothing.
pub trait ExtensionHooks: Send + Sync + 'static {
    /// The password of the server administrator for this process, instead of
    /// `OBLIK_SERVER_ADMIN_PASSWORD` (for an extension that creates and deletes databases itself,
    /// with a password nobody else knows); `None` keeps the program's own.
    fn admin_password(&self) -> Option<Secret> {
        None
    }

    /// Whether `/rpc` accepts the token of `caller` at all, checked before the body is read: `Err`
    /// gives 403 with this error.
    fn admit_rpc(&self, caller: &Caller) -> Result<(), Error> {
        let _ = caller;
        Ok(())
    }

    /// What happens to the call of `method` with `params` by `caller`, before the session, the
    /// access and the handler (after the envelope found the method).
    fn decide(&self, app: &App, method: &str, params: &Value, caller: &Caller) -> Decision {
        let _ = (app, method, params, caller);
        Decision::Allow
    }

    /// Whether the fields an agent never gets (`Feature::HiddenFromAgents`, the addresses and
    /// browsers of users) are hidden from every caller, users too.
    fn hides_from_everybody(&self) -> bool {
        false
    }

    /// What the client is told about the extension (`auth.status.get` → `extensions.<code>`);
    /// `None` if it is told nothing.
    fn status(&self) -> Option<Value> {
        None
    }

    /// What it adds to the log of a request with `headers` and the database of its token, `base`
    /// (`crate::logging::RequestLog::extended`; a server that logs its requests); `None` if it adds
    /// nothing.
    fn request_log(
        &self,
        headers: &axum::http::HeaderMap,
        base: Option<&str>,
    ) -> Option<Arc<dyn RequestLogExtension>> {
        let _ = (headers, base);
        None
    }

    /// Starts its work once the server state is created, before the server listens (a job of the
    /// process queue, `crate::jobs::JobKind::Extension`).
    fn run(self: Arc<Self>, state: &AppState) {
        let _ = state;
    }

    /// The extension itself, for its own use cases (`Services::extension`).
    fn as_any(&self) -> &dyn Any;
}

/// What an extension adds to the log of one request ([`ExtensionHooks::request_log`]).
pub trait RequestLogExtension: Send + Sync + std::fmt::Debug {
    /// The fields of every line of the request, `(name, text)`: the JSON log puts them into the
    /// line itself (if the line already has a field of that name, the line's value stays).
    fn fields(&self) -> Vec<(&'static str, String)>;

    /// Writes what one call of the request noted for it (`crate::logging::note`, in the order of
    /// the notes); `call` holds the ids of its token.
    fn write(&self, notes: &[Value], call: CallIds<'_>);
}

/// The ids of a call's token ([`RequestLogExtension::write`]).
#[derive(Debug, Clone, Copy)]
pub struct CallIds<'a> {
    pub base: Option<&'a str>,
    pub session: Option<&'a str>,
    pub user: Option<&'a str>,
}

/// A started extension of a server: its code and its hooks.
#[derive(Clone)]
pub struct Started {
    pub code: &'static str,
    pub hooks: Arc<dyn ExtensionHooks>,
}

impl std::fmt::Debug for Started {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Started")
            .field("code", &self.code)
            .finish_non_exhaustive()
    }
}

/// Whether `code` is a code of an extension: `[a-z][a-z0-9_]*`.
pub fn is_code(code: &str) -> bool {
    let mut chars = code.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_code_of_an_extension() {
        for good in ["site", "a1", "public_site"] {
            assert!(is_code(good), "{good}");
        }
        for bad in ["", "Site", "1a", "a-b", "a.b", "сайт"] {
            assert!(!is_code(bad), "{bad}");
        }
    }
}
