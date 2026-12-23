//! Whose code is running now: the module whose object, method or seeder the platform is executing
//! on this thread. With it the table guard ([`crate::platform::write_guard`]) rejects a statement
//! of module A on a table of module B (a module reads and writes only its own tables and reaches
//! another module's data through its port, `Cap` or the core API).
//!
//! **Where the platform sets who is running** (a stack of scopes on the thread):
//! * every object that a module registers runs as that module: the builder wraps it in [`Scoped`]
//!   (`#[engine_macros::scoped]` on the trait generates the delegating impl). This covers document
//!   and catalog types, reports, print forms, rules, calculators, closing and setup steps, and
//!   contributions to the points whose item is a trait (the ports: [`crate::app::Point::scoped`]).
//!   A port of module B called by module A runs as B;
//! * an RPC method, a seeder, `after` of a document or an extension run as their module
//!   ([`crate::ctx::WriteCtx::as_module`]); a method of the core runs as the platform;
//! * extension hooks run as the module of the extension (`extension/runtime.rs`);
//! * a migration runs as the module that registered it (`App::init`);
//! * a platform crate with its own tables (`regforms`: the journal of filed declarations) enters
//!   its own scope with the key it got at registration ([`crate::app::CoreBuilder::table_scope`]),
//!   no matter who calls its functions;
//! * the functions inside a contribution to a data extension point (a form of `regforms`) run as
//!   the contributing module when the owner of the point wraps them
//!   ([`crate::app::Point::scoped`]).
//!
//! With nothing on the stack (or a platform scope on top), the code is the platform's: the server,
//! the tests, the core methods, the core migrations. The stack is per thread: SQLite calls the
//! authorizer on the thread that prepares the statement.

use std::cell::RefCell;
use std::sync::Arc;

use crate::platform::manifest::ModuleId;

/// Who runs in a scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Acting {
    /// The code of a module ([`ModuleId::NONE`] is a module unknown to the build: it owns no
    /// tables).
    Module(ModuleId),
    /// Platform code (a core method called from a module, the core's own objects).
    Platform,
}

thread_local! {
    static ACTING: RefCell<Vec<Acting>> = const { RefCell::new(Vec::new()) };
}

/// Pops the scope when it ends, also by a panic.
struct Pop;

impl Drop for Pop {
    fn drop(&mut self) {
        ACTING.with(|a| {
            a.borrow_mut().pop();
        });
    }
}

/// Runs `f` as `who`.
pub(crate) fn enter<R>(who: Acting, f: impl FnOnce() -> R) -> R {
    ACTING.with(|a| a.borrow_mut().push(who));
    let _pop = Pop;
    f()
}

/// Runs `f` as the module `module`.
pub(crate) fn as_module<R>(module: ModuleId, f: impl FnOnce() -> R) -> R {
    enter(Acting::Module(module), f)
}

/// The module whose code is running now; `None` for the platform.
pub(crate) fn current() -> Option<ModuleId> {
    ACTING.with(|a| match a.borrow().last() {
        Some(Acting::Module(m)) => Some(*m),
        Some(Acting::Platform) | None => None,
    })
}

/// The innermost module whose code is anywhere on this thread's stack: the application's root API
/// refuses to run under it ([`refuse_in_module_code`]).
pub(crate) fn module_on_stack() -> Option<ModuleId> {
    ACTING.with(|a| {
        a.borrow().iter().rev().find_map(|s| match s {
            Acting::Module(m) => Some(*m),
            Acting::Platform => None,
        })
    })
}

/// Rejects a call of the application's root API (`App::call`, `handle_*`, `init`, `reset`, `open`,
/// `prepare_connection`, the change feed) from module code. The composition root (the server, the
/// harness) calls this API, never a module: with its own connection (`App::open` with
/// `Connection::path`), a module would act as «Система», bypassing its context and the table guard.
pub(crate) fn refuse_in_module_code(what: &str) -> crate::error::Result<()> {
    match module_on_stack() {
        None => Ok(()),
        Some(m) => Err(crate::error::Error::internal(format!(
            "{what} — кореневий API застосунку (сервер, тести); код модуля «{m}» його не викликає: \
             модуль працює лише через свій контекст"
        ))),
    }
}

impl crate::app::App {
    /// Who runs the code of `module` (the module of an RPC method or a seeder): the platform for
    /// the core (`""`, `engine`), that module for a module of the build, and a module that owns no
    /// tables for any other name.
    pub(crate) fn acting_of(&self, module: &str) -> Acting {
        if module.is_empty() || module == ModuleId::ENGINE.as_str() {
            return Acting::Platform;
        }
        match self.manifests.iter().find(|m| m.code == module) {
            Some(m) => Acting::Module(m.id()),
            None => Acting::Module(ModuleId::NONE),
        }
    }
}

/// An object a module registered, run as that module: every method of its trait goes through
/// [`Scoped::run`] (`#[engine_macros::scoped]` generates the impl). Only the builder makes one.
#[doc(hidden)]
pub struct Scoped<T: ?Sized> {
    module: ModuleId,
    inner: Arc<T>,
}

impl<T: ?Sized> Scoped<T> {
    pub(crate) fn new(module: ModuleId, inner: Arc<T>) -> Self {
        Scoped { module, inner }
    }

    /// Runs `f` on the wrapped object as its module.
    #[inline]
    pub(crate) fn run<'s, R>(&'s self, f: impl FnOnce(&'s T) -> R) -> R {
        as_module(self.module, || f(&self.inner))
    }
}

/// A module's scope, which only the builder hands out: to the owner of a point together with a
/// module's contribution ([`crate::app::Point::scoped`]: the functions inside the item run as the
/// module that contributed them), and to a platform crate for its own tables
/// ([`crate::app::CoreBuilder::table_scope`]: `regforms` runs the functions of the journal of filed
/// declarations as itself, no matter who calls them: `payroll`, `localtax`, `vat`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct ModuleScope(ModuleId);

impl ModuleScope {
    pub(crate) fn of(module: ModuleId) -> Self {
        ModuleScope(module)
    }

    /// The module of the scope.
    pub fn module(&self) -> ModuleId {
        self.0
    }

    /// Runs `f` as the module of the scope.
    pub fn run<R>(&self, f: impl FnOnce() -> R) -> R {
        as_module(self.0, f)
    }

    /// `item` (an object of a trait with `#[engine_macros::scoped]`) run as the module.
    pub(crate) fn wrap<T: ?Sized>(self, item: Arc<T>) -> Scoped<T> {
        Scoped::new(self.0, item)
    }
}

thread_local! {
    /// The nesting depth of «Система» scopes on this thread ([`as_system`]).
    static SYSTEM: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Leaves the «Система» scope when it ends, including by a panic.
struct Leave;

impl Drop for Leave {
    fn drop(&mut self) {
        SYSTEM.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

/// Runs `f` in the **«Система» scope**. Derived code (calculators, closing steps, ledger rules,
/// `after` of a document or an extension, seeders, setup steps) behaves the same no matter who made
/// the call, so inside it `ctx.access()` grants every permission and no read filter applies
/// (principle 6). Module code still runs as its module ([`as_module`]): the scope changes the
/// permissions, not the owner of the writes. For `PostingReads` / `PostingCtx` the type guarantees
/// this (they have no `access()`); here it is this runtime rule and the test that the books are the
/// same under different roles.
pub(crate) fn as_system<R>(f: impl FnOnce() -> R) -> R {
    SYSTEM.with(|d| d.set(d.get().saturating_add(1)));
    let _leave = Leave;
    f()
}

/// Whether the code on this thread runs in the scope of «Система» ([`as_system`]).
pub(crate) fn in_system() -> bool {
    SYSTEM.with(|d| d.get() > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scope_of_the_system_nests_and_ends_also_by_a_panic() {
        assert!(!in_system());
        as_system(|| {
            assert!(in_system());
            as_system(|| assert!(in_system()));
            assert!(in_system());
            let r = std::panic::catch_unwind(|| as_system(|| panic!("boom")));
            assert!(r.is_err());
            assert!(in_system());
        });
        assert!(!in_system());
    }

    #[test]
    fn the_scopes_nest_and_end_also_by_a_panic() {
        assert_eq!(current(), None);
        as_module(ModuleId::ENGINE, || {
            assert_eq!(current(), Some(ModuleId::ENGINE));
            enter(Acting::Platform, || {
                assert_eq!(current(), None);
                assert_eq!(module_on_stack(), Some(ModuleId::ENGINE));
            });
            let r = std::panic::catch_unwind(|| as_module(ModuleId::NONE, || panic!("boom")));
            assert!(r.is_err());
            assert_eq!(current(), Some(ModuleId::ENGINE));
        });
        assert_eq!(current(), None);
        assert_eq!(module_on_stack(), None);
    }
}
