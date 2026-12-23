//! The key of one checked call, made only here. This is a leaf module (Rust privacy holds for a
//! module and its descendants, and this one has none), so neither a use case nor the rest of the
//! engine can make a key. Without a key there is no proof of access ([`crate::usecase::Granted`])
//! and no method handler.
//!
//! The dispatcher (`App::call_as`) goes through two steps, each giving the next its value:
//!
//! * [`check_static`]: the static part of `ACCESS` (what the method name and its params tell),
//!   before the transaction; the proof [`Static`] carries the method, the actor and the params it
//!   checked;
//! * [`checked`]: the object part (the stored objects the params name), only with that proof and
//!   only in the transaction of a call ([`CallTx`], which only `CallTx::scope` opens, with
//!   `&mut Connection`); the key carries exactly the method, actor and params that the two checks
//!   saw.
//!
//! A method call from program code inside the transaction of a call (`WriteCtx::call_method`:
//! documents «на підставі», demo templates, print samples) gets the named key [`nested`]. It comes
//! only from a context marked as being inside a checked call ([`Within`]), and is for the actor
//! **of that mark**, the one the access of the outer call was checked for, whatever context the
//! mark was put into. Access was checked on entry to that call.
//!
//! The constructors are visible only to `platform::api`; the root marks ([`root`], [`test_root`])
//! are made only from `&mut App` and in test code. The tests of `access/key_sites.rs` pin the
//! places that name this module. They read path segments, not text, so an import alias is a place
//! too.

use serde_json::Value;

use super::check;
use crate::app::App;
use crate::ctx::{Actor, ReadCtx};
use crate::error::Result;
use crate::platform::access::AccessView;
use crate::platform::api::rpc::tx::CallTx;
use crate::usecase::{Engine, RpcMethod};

/// Proof that the static part of the access check of one call passed: the method, its actor and the
/// params the check saw. Made only by [`check_static`]; it is not `Clone`, `Copy` or `Default`, and
/// its fields are private to this module.
pub struct Static<'m> {
    method: &'m RpcMethod,
    actor: &'m Actor,
    params: Value,
}

impl<'m> Static<'m> {
    /// The method of the call.
    pub fn method(&self) -> &'m RpcMethod {
        self.method
    }

    /// Who the call is for.
    pub fn actor(&self) -> &'m Actor {
        self.actor
    }

    /// The checked params (to read: the strict params of an agent token, the dates).
    pub fn params(&self) -> &Value {
        &self.params
    }

    /// The params, for a call that has no object part and no handler (`system.reset`).
    pub(in crate::platform::api) fn into_params(self) -> Value {
        self.params
    }
}

/// The key of one checked call of a method of the engine: the method, its actor and its checked
/// params. Neither `Clone`, `Copy` nor `Default`; the fields are private to this module.
pub struct Key<'m> {
    method: &'m RpcMethod,
    actor: &'m Actor,
    params: Value,
}

impl<'m> rpc_kit::Checked<'m, Engine> for Key<'m> {
    fn into_parts(self) -> (&'m RpcMethod, &'m Actor, Value) {
        (self.method, self.actor, self.params)
    }
}

/// The static part of `ACCESS` for a call of `method` by `actor` with `params`, run before the
/// transaction and before any branching of the call plan, followed by the strict params check
/// ([`super::strict_params`]: a key the method does not declare is 1001). The params go into the
/// proof.
pub(in crate::platform::api) fn check_static<'m>(
    app: &App,
    view: &AccessView,
    method: &'m RpcMethod,
    actor: &'m Actor,
    params: Value,
) -> Result<Static<'m>> {
    check::check_static(
        app,
        view,
        method.name(),
        &method.ext().access,
        &params,
        &actor.user_id,
    )?;
    // Strict params for every call: after the permission check, before the plan.
    super::strict_params_of(app, method, &params)?;
    Ok(Static {
        method,
        actor,
        params,
    })
}

/// The key of a dispatcher call: the object part of `ACCESS` (the stored objects the params name)
/// is checked after the static part (its proof), in the transaction of the call.
pub(in crate::platform::api) fn checked<'m>(
    passed: Static<'m>,
    view: &AccessView,
    tx: &CallTx<'_>,
    app: &App,
) -> Result<Key<'m>> {
    let Static {
        method,
        actor,
        params,
    } = passed;
    let ctx = ReadCtx::with_actor(app, tx, actor);
    check::check_object(
        view,
        method.name(),
        &method.ext().access,
        &method.ext().filtered_refs,
        &params,
        &ctx,
    )?;
    // Data of an over-ledger module missing from the build is read-only.
    check::refuse_absent(&method.ext().access, &params, &ctx)?;
    Ok(Key {
        method,
        actor,
        params,
    })
}

/// The key for a call of `method` from program code in the context `ctx`. Only a context inside a
/// checked call (or of the composition root) has the mark it needs, and the key is for the actor of
/// the mark: the one the access of the outer call was checked for (for the root, the actor of its
/// context, «Система»). The caller chooses neither the mark nor the actor. A context without the
/// mark (a seeder, a migration, a service write) gets an internal error; the params are as strict
/// as a client's ([`super::strict_params`]).
pub(in crate::platform::api) fn nested<'m>(
    ctx: &ReadCtx<'m>,
    method: &'m RpcMethod,
    params: Value,
) -> Result<Key<'m>> {
    let actor = match ctx.mark() {
        // The handler of the nested call runs in this context, with its actor and view. The key is
        // for the actor of the mark, so the two must be the same: a mark put into the context of
        // another actor calls nothing.
        Some(Within::Call(outer)) if !same(outer.actor, ctx.actor()) => {
            return Err(crate::error::Error::internal(format!(
                "метод «{}» викликано з коду в контексті іншого виконавця, ніж той, для кого перевірено зовнішній виклик",
                method.name()
            )));
        }
        Some(Within::Call(outer)) => outer.actor,
        Some(Within::Root(_)) => ctx.actor(),
        None => {
            return Err(crate::error::Error::internal(format!(
                "метод «{}» викликано з коду поза перевіреним викликом: такий контекст методів не викликає",
                method.name()
            )));
        }
    };
    // Code sends a method what a client would, so the same strict params apply.
    super::strict_params_of(ctx.app(), method, &params)?;
    Ok(Key {
        method,
        actor,
        params,
    })
}

/// Whether `a` and `b` are the same actor: in practice the same value (the dispatcher builds the
/// call context with the actor of the proof), otherwise compared in full.
fn same(a: &Actor, b: &Actor) -> bool {
    std::ptr::eq(a, b) || a == b
}

/// The mark of a context that may call a method from code: built inside a checked call, or by
/// the root of the composition. Neither `Clone`, `Copy` nor `Default`.
pub enum Within<'g> {
    /// Inside a call the dispatcher checked: the mark of its proof and its actor.
    Call(Outer<'g>),
    /// The root of the composition writes as a module (`App::write_as_module`: the print samples
    /// of the server), with `&mut App`, which module code never has.
    Root(Root),
}

/// The outer checked call of a context ([`Within::Call`]): the mark of its proof and the actor its
/// access was checked for. Made only by [`within`].
pub struct Outer<'g> {
    _inside: rpc_kit::Inside<'g, Engine>,
    actor: &'g Actor,
}

/// The context mark of the checked call whose proof mark is `inside`. Its actor goes with it, so a
/// call from code inside it is for that actor ([`nested`]).
pub(in crate::platform::api) fn within<'g>(
    inside: rpc_kit::Inside<'g, Engine>,
    actor: &'g Actor,
) -> Within<'g> {
    Within::Call(Outer {
        _inside: inside,
        actor,
    })
}

/// The root of the composition, made only by [`root`].
pub struct Root(());

/// The mark of the root of the composition: only with `&mut App` (`App::write_as_module`).
pub(in crate::platform) fn root(_root: &mut crate::app::App) -> &'static Within<'static> {
    static ROOT: Within<'static> = Within::Root(Root(()));
    &ROOT
}

/// The mark of test code (`engine::testing`, only with the test features, never in the product:
/// `cargo xtask check-deps`), which stands in for the composition root.
#[cfg(any(test, feature = "test-stubs"))]
pub(crate) fn test_root() -> &'static Within<'static> {
    static TEST: Within<'static> = Within::Root(Root(()));
    &TEST
}
