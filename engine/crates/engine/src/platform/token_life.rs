//! «A token may stop being live»: the event announced by the writers of a database's users, agent
//! tokens and roles. The writer's code does this, not a trigger: a write that may end a token (a
//! user disabled or given another password, an agent token revoked, a role, its grants or the roles
//! of a user changed) calls [`note`] in the writer, and whoever watches the scope of the write
//! ([`watch`]) learns of it when the scope ends.
//!
//! The composition root opens the scope (the server's lease of a database connection, its
//! `TokenLifeTx`): every transaction of the connection begins and ends inside it, so the scope ends
//! after the commit of everything noted. Scopes nest (a `TokenLifeTx` inside a lease): an inner
//! scope that saw the event passes it to the outer one, so the outermost scope also learns of it
//! after the outermost commit. A write rolled back later still counts: the watcher forgets more
//! than it had to, never less.
//!
//! The writers: `access::store` (every write of roles and of a user's roles),
//! `WriteCtx::access_changed` (every write of users), `WriteCtx::revoke_agent_token`, and on the
//! server side the writer of sessions (`server::auth::life`). Writes that cannot end a live token
//! note nothing: a new user or agent token (`users::import_users` too) and the columns written on
//! every use (`last_seen_at`, `last_used_at`, `last_login_at`). Outside any scope a note is lost
//! where nothing remembers a token (a tool, an engine test, an in-memory database). On the file of
//! a database that a process serves ([`require_scope`]: the server's pool, for every database it
//! serves), a write outside a scope is an error and is rejected, because the scope that would
//! notify the memory after the commit is missing.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use rusqlite::Connection;

use crate::error::{Error, Result};

thread_local! {
    /// The scopes of [`watch`] open on this thread, innermost last: whether each saw [`note`].
    static SCOPES: RefCell<Vec<bool>> = const { RefCell::new(Vec::new()) };
}

/// The database files whose writes must be in a scope ([`require_scope`]), keyed by
/// `writers::base_file`, with the number of their live [`Required`] guards.
static REQUIRED: Mutex<BTreeMap<PathBuf, usize>> = Mutex::new(BTreeMap::new());

/// While the guard lives, every write to the database file of `conn` that may end a token must be
/// inside a scope of [`watch`]. The composition root that remembers tokens (the server's pool)
/// keeps a guard for every database it serves and drops it when it stops serving it. A connection
/// to an in-memory database has no file, so there is no guard.
pub fn require_scope(conn: &Connection) -> Option<Required> {
    let file = crate::platform::writers::base_file(conn)?;
    *REQUIRED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .entry(file.clone())
        .or_insert(0) += 1;
    Some(Required(file))
}

/// The requirement of [`require_scope`] on one file, in force while this value lives.
#[derive(Debug)]
#[must_use = "the writes of the base must be in a scope only while the guard lives"]
pub struct Required(PathBuf);

impl Required {
    /// The database file (`writers::base_file`).
    pub fn file(&self) -> &Path {
        &self.0
    }
}

impl Drop for Required {
    fn drop(&mut self) {
        let mut required = REQUIRED.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(n) = required.get_mut(&self.0) {
            *n -= 1;
            if *n == 0 {
                required.remove(&self.0);
            }
        }
    }
}

/// Whether the file `file` is required by a [`Required`] alive.
fn required(file: &Path) -> bool {
    REQUIRED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .contains_key(file)
}

/// Notes that a write on `conn` may end a token; the innermost scope of [`watch`] on this thread
/// learns of it. Only the writers call this (module docs), before the write. Outside a scope, on
/// the file of a database that the process serves ([`require_scope`]), it is an error: the write is
/// rejected, because nothing would notify the memory of live tokens after its commit.
pub fn note(conn: &Connection) -> Result<()> {
    let in_scope = SCOPES.with(|s| match s.borrow_mut().last_mut() {
        Some(last) => {
            *last = true;
            true
        }
        None => false,
    });
    if in_scope {
        return Ok(());
    }
    match crate::platform::writers::base_file(conn) {
        Some(file) if required(&file) => {
            tracing::error!(
                file = %file.display(),
                "запис, що може завершити токен, поза межею оренди з'єднання: відмовлено"
            );
            Err(Error::internal(
                "запис людей, ролей, токенів чи сеансів поза межею оренди з'єднання бази: пам'ять живих токенів не дізналася б про нього",
            ))
        }
        _ => Ok(()),
    }
}

/// Whether a scope of [`watch`] is open on this thread.
pub fn watched() -> bool {
    SCOPES.with(|s| !s.borrow().is_empty())
}

/// Runs `f` in a new scope and reports whether a write in it may have ended a token ([`note`]); a
/// nested scope passes the event to the outer one. A panic also ends the scope.
pub fn watch<R>(f: impl FnOnce() -> R) -> (R, Ended) {
    SCOPES.with(|s| s.borrow_mut().push(false));
    let scope = Scope;
    let value = f();
    let ended = scope.close();
    (value, ended)
}

/// What a scope of [`watch`] saw: `true` if a write in it may have ended a token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
#[must_use = "a write that may have ended a token is told to the memory of the live tokens"]
pub struct Ended(pub bool);

/// The open scope of [`watch`]: closed by [`Scope::close`], or by a panic through `Drop`.
struct Scope;

impl Scope {
    fn close(self) -> Ended {
        std::mem::forget(self);
        Ended(pop())
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        pop();
    }
}

/// Closes the innermost scope and passes what it saw to the enclosing one.
fn pop() -> bool {
    SCOPES.with(|s| {
        let mut s = s.borrow_mut();
        // The scope pushed by `watch` is there: it is popped once.
        let saw = s.pop() == Some(true);
        if saw && let Some(outer) = s.last_mut() {
            *outer = true;
        }
        saw
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_reaches_its_scope_and_every_scope_around_it() {
        let conn = Connection::open_in_memory().unwrap();
        let ((inner, ()), outer) = watch(|| {
            let (noted, inner) = watch(|| note(&conn));
            noted.unwrap();
            (inner, ())
        });
        assert_eq!((inner, outer), (Ended(true), Ended(true)));
        let ((), quiet) = watch(|| ());
        assert_eq!(quiet, Ended(false));
        assert!(!watched());
    }

    #[test]
    fn a_note_outside_a_scope_is_lost_and_a_panic_closes_its_scope() {
        note(&Connection::open_in_memory().unwrap()).unwrap();
        let caught = std::panic::catch_unwind(|| watch(|| panic!("a write failed")));
        assert!(caught.is_err());
        assert!(!watched(), "the scope closed with the panic");
    }

    /// On the file of a database that the process serves, a note outside a scope rejects the write;
    /// in a scope, or on another file, it passes.
    #[test]
    fn a_note_outside_a_scope_on_a_served_base_is_refused() {
        let file = |name: &str| {
            std::env::temp_dir().join(format!("token-life-{}-{name}.db", std::process::id()))
        };
        let served = Connection::open(file("served")).unwrap();
        let other = Connection::open(file("other")).unwrap();
        let guard = require_scope(&served).expect("a file");
        assert!(note(&served).is_err(), "outside a scope");
        let (noted, ended) = watch(|| note(&served));
        assert!(noted.is_ok());
        assert_eq!(ended, Ended(true));
        assert!(note(&other).is_ok(), "a base the process does not serve");
        drop(guard);
        assert!(note(&served).is_ok(), "no longer served");
        drop((served, other));
        for name in ["served", "other"] {
            let _ = std::fs::remove_file(file(name));
        }
    }
}
