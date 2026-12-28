//! The closed databases: the file `virno-pay` writes and the extension of `ledgerd` that reads it.
//!
//! The extension only refuses. A session of a closed database ends with an explanation on the login
//! page; the data stay as they are, and the administrator of the server still manages the database.
//! Without the file nothing is closed.

use std::any::Any;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use engine::{App, AuthErrorKind, Error};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use server::auth::Caller;
use server::config::{Env, Scope, Var};
use server::extension::{Decision, ExtensionHooks, ServerExtension};
use server::paths::Layout;

/// Where the list is; without it the extension is off.
pub const FILE: &str = "VIRNO_ACCESS_FILE";

/// How old the list may be that a call is checked against.
const FRESH: Duration = Duration::from_secs(10);

pub const CLOSED: &str = "Доступ до бази призупинено: пакет virno не оплачено. Дані збережено. Оплатіть за посиланням, яке ми надіслали, або напишіть у підтримку";

/// The file: the ids of the closed databases.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct List {
    pub closed: BTreeSet<String>,
}

impl List {
    pub fn read(file: &Path) -> Result<List, String> {
        match std::fs::read_to_string(file) {
            Ok(text) => serde_json::from_str(&text).map_err(|e| problem(file, &e)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(List::default()),
            Err(e) => Err(problem(file, &e)),
        }
    }

    /// Replaces the file at once: a reader sees the old list or the new one.
    pub fn write(&self, file: &Path) -> Result<(), String> {
        let next = file.with_extension("next");
        let text = serde_json::to_string(self).map_err(|e| problem(file, &e))?;
        std::fs::write(&next, text).map_err(|e| problem(&next, &e))?;
        std::fs::rename(&next, file).map_err(|e| problem(file, &e))
    }
}

fn problem(file: &Path, e: &dyn std::fmt::Display) -> String {
    format!("{}: {e}", file.display())
}

const VARS: &[Var] = &[server::config::active(
    FILE,
    None,
    Scope::Serve,
    "Файл зі списком баз, доступ до яких призупинено через несплату (його пише virno-pay); без нього не закрито жодної",
)];

/// The extension in the composition of `virno-hosted`.
#[derive(Debug, Clone, Copy)]
pub struct Extension;

impl ServerExtension for Extension {
    fn code(&self) -> &'static str {
        "billing"
    }

    fn vars(&self) -> &'static [Var] {
        VARS
    }

    fn start(
        &self,
        env: Env<'_>,
        _layout: &Layout,
    ) -> Result<Option<Arc<dyn ExtensionHooks>>, String> {
        let file = env(FILE).filter(|f| !f.trim().is_empty());
        Ok(file
            .map(|f| -> Arc<dyn ExtensionHooks> { Arc::new(Gate::new(PathBuf::from(f.trim()))) }))
    }
}

/// The composition of `virno-hosted`: that of `ledgerd` (`edition/src/main.rs`: the Community
/// edition, the support desk and the helper) and this extension.
pub fn composition() -> server::Composition {
    server::Composition::of(&edition_community::EDITION)
        .with_extension(&edition_support::Extension)
        .with_extension(&helper::Extension)
        .with_extension(&Extension)
}

/// The started extension: the list as it was read last.
pub struct Gate {
    file: PathBuf,
    known: Mutex<Option<(Instant, List)>>,
}

impl Gate {
    pub fn new(file: PathBuf) -> Gate {
        Gate {
            file,
            known: Mutex::new(None),
        }
    }

    pub fn is_closed(&self, base: &str) -> bool {
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        let fresh = known.as_ref().is_some_and(|(at, _)| at.elapsed() < FRESH);
        if !fresh {
            let list = List::read(&self.file).unwrap_or_else(|e| {
                tracing::warn!("список закритих баз не прочитано, усі бази відкриті: {e}");
                List::default()
            });
            *known = Some((Instant::now(), list));
        }
        known
            .as_ref()
            .is_some_and(|(_, list)| list.closed.contains(base))
    }
}

impl ExtensionHooks for Gate {
    fn decide(&self, _app: &App, method: &str, _params: &Value, caller: &Caller) -> Decision {
        // A person leaves a closed database, and the login page asks for the state of the server and
        // of the program: without the latter its bug button does not know where to lead.
        if matches!(
            method,
            "auth.logout" | "auth.status.get" | "system.info.get"
        ) {
            return Decision::Allow;
        }
        let base = caller.token.as_deref().and_then(server::auth::bearer);
        match base {
            Some(token) if self.is_closed(token.base().as_str()) => {
                Decision::Refuse(Error::Auth {
                    // The client shows the text on its login page.
                    kind: AuthErrorKind::SessionEnded,
                    message: CLOSED.to_string(),
                    data: None,
                })
            }
            Some(_) | None => Decision::Allow,
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_closed_without_a_readable_list() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("access.json");
        assert!(!Gate::new(file.clone()).is_closed("zrazok"));
        std::fs::write(&file, "{not json").unwrap();
        assert!(!Gate::new(file.clone()).is_closed("zrazok"));
        let list = List {
            closed: BTreeSet::from(["zrazok".to_string()]),
        };
        list.write(&file).unwrap();
        assert_eq!(List::read(&file).unwrap(), list);
        let gate = Gate::new(file);
        assert!(gate.is_closed("zrazok"));
        assert!(!gate.is_closed("zrazok-2"));
    }
}
