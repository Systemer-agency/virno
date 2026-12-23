//! How the engine calls a hook of an extension: it skips a hook the extension does not implement,
//! and keeps a hook that only reads from writing.
//!
//! * **A hook not implemented** (the default method of [`super::Extension`]) is called once: the
//!   default body marks itself ([`default_hook`]), the engine remembers it per extension and hook
//!   ([`HookState`]) and never calls it again — an extension with fields only costs nothing on the
//!   hot paths (the warnings and the values of every item of `catalog.list`, every posting).
//! * **A hook that only reads** gets `&dyn PostingReads` or, for `check` and `states`, the bounded
//!   reads: neither type has a write API. On the paths of a save ([`Window::ReadOnly`]: `fill`,
//!   `check(Commit)`, `check(Withdraw)` before the write) the connection is read-only for the call
//!   (`PRAGMA query_only`, as for `DocumentType::post`); `contribute` runs inside the read-only
//!   window of `post` itself. The windows of one save share one switch of the pragma
//!   (`crate::posting::ReadOnlyPhase`): every switch expires the prepared statements of the
//!   connection, so a window per hook made the statements of the save prepared again once per
//!   extension; each window still judges its own hook (the refusals and the changes of the
//!   connection around the call). On the paths that show an object ([`Window::Watched`]:
//!   `check(Edit)`, `states`, `values` — the last for every item of a list — and `check(Withdraw)`
//!   for `availableActions`: `doc.get`, every posted row of `doc.list`, `catalog.get`, the answer
//!   of a save, `platform::withdraw`) the window is the purpose of the call, not its phase:
//!   switching `query_only` would expire every prepared statement of the connection on every item
//!   (SQLite `OP_Expire`), so the engine only watches the connection: a write, or a write SQLite
//!   refused, is an internal error naming the extension and the call is rolled back.

use std::cell::Cell;
use std::sync::atomic::{AtomicU8, Ordering};

use crate::error::{Error, Result};

thread_local! {
    /// Set by the default body of a hook while it runs ([`default_hook`]).
    static DEFAULT: Cell<bool> = const { Cell::new(false) };
}

/// Marks that the default body of a hook of [`super::Extension`] ran, so the engine does not call
/// that hook of the extension again. Only the default methods of the trait call it.
#[doc(hidden)]
pub fn default_hook() {
    DEFAULT.with(|d| d.set(true));
}

/// What the engine knows about a hook of an extension.
const UNKNOWN: u8 = 0;
const PRESENT: u8 = 1;
const ABSENT: u8 = 2;

/// The hooks of [`super::Extension`].
#[derive(Debug, Clone, Copy)]
pub(crate) enum Hook {
    Fill,
    Check,
    CheckBooks,
    States,
    Values,
    Contribute,
    After,
}

/// Whether each hook of one extension is implemented (learned on its first call).
#[doc(hidden)]
#[derive(Debug, Default)]
pub struct HookState {
    fill: AtomicU8,
    check: AtomicU8,
    check_books: AtomicU8,
    states: AtomicU8,
    values: AtomicU8,
    contribute: AtomicU8,
    after: AtomicU8,
}

impl HookState {
    fn slot(&self, hook: Hook) -> &AtomicU8 {
        match hook {
            Hook::Fill => &self.fill,
            Hook::Check => &self.check,
            Hook::CheckBooks => &self.check_books,
            Hook::States => &self.states,
            Hook::Values => &self.values,
            Hook::Contribute => &self.contribute,
            Hook::After => &self.after,
        }
    }

    /// Runs the hook `f` (`None` if it was skipped as not implemented). The default body of the
    /// trait marks itself; the mark is kept per hook, so later calls skip it.
    pub(crate) fn run<R>(&self, hook: Hook, f: impl FnOnce() -> Result<R>) -> Result<Option<R>> {
        let slot = self.slot(hook);
        let known = slot.load(Ordering::Relaxed);
        if known == ABSENT {
            return Ok(None);
        }
        let outer = DEFAULT.with(|d| d.replace(false));
        let result = f();
        let default = DEFAULT.with(|d| d.replace(outer));
        if known == UNKNOWN {
            slot.store(if default { ABSENT } else { PRESENT }, Ordering::Relaxed);
        }
        if default {
            return Ok(None);
        }
        result.map(Some)
    }
}

/// How a hook that only reads is kept from writing (the module documentation).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Window {
    /// The connection is read-only for the call (`PRAGMA query_only`; inside a
    /// `crate::posting::ReadOnlyPhase` the switch is shared with the other windows of the save).
    ReadOnly,
    /// The connection is watched: a change of it is an error.
    Watched,
}

/// Runs a hook `f` of the extension `name` that only reads on `conn` (see [`Window`]).
pub(crate) fn reading<R>(
    conn: &rusqlite::Connection,
    window: Window,
    name: &str,
    f: impl FnOnce() -> Result<R>,
) -> Result<R> {
    // Flushing the fold buffer is the platform's write, not the hook's, so it goes before the
    // count.
    crate::platform::ledger::folds::flush(conn)?;
    let refusals = crate::error::readonly_refusals();
    let changes = conn.total_changes();
    let result = match window {
        Window::ReadOnly => {
            let _read_only = crate::posting::ReadOnlyWindow::enter(conn)?;
            f()
        }
        Window::Watched => f(),
    };
    let tried = crate::error::readonly_refusals() != refusals;
    let wrote = conn.total_changes() != changes;
    match result {
        Err(e) if tried || wrote || crate::posting::is_readonly_refusal(&e) => {
            Err(write_in_hook(name, Some(&e)))
        }
        Ok(_) if tried || wrote => Err(write_in_hook(name, None)),
        r => r,
    }
}

/// The error for a hook that wrote.
fn write_in_hook(name: &str, cause: Option<&Error>) -> Error {
    let cause = match cause {
        Some(e) => format!(" ({e})"),
        None => String::new(),
    };
    Error::internal(format!(
        "розширення «{name}» намагалося записати в базу даних: fill, check, states, values і \
         contribute розширення лише читають{cause}"
    ))
}

/// The error of an extension that used a field, a table or a register outside its declaration.
pub(crate) fn misuse(name: &str, problems: &[String]) -> Error {
    Error::internal(format!(
        "розширення «{name}» вийшло за свої оголошення: {}",
        problems.join("; ")
    ))
}
