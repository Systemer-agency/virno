//! The description of a method, the method with its handler hidden, and the proof of access.
//!
//! * [`MethodInfo`]: everything a method declares about itself: its name, its texts, who it is for,
//!   its input and result, the errors it declares, and what the service adds ([`MethodInfo::ext`]:
//!   access, effect, journal…, which the kit knows nothing about).
//! * [`Described`]: the contract of a description, without default values. A service implements it
//!   for the markers of its use cases, and the only builder, [`info`], makes the description. If
//!   the bridge forgets a constant, the code does not compile (E0046).
//! * [`Method`]: a description with its handler. The handler is private: [`Method`] gives no access
//!   to it, and the only way to call it is through [`Granted::run`].
//! * [`Granted`]: the proof that access was checked for **this** call. It is made only from the
//!   service's key ([`Host::Key`]), which carries the method, the actor and the checked params. The
//!   key's constructor is private to the leaf access module of the service: no key, no proof, no
//!   handler. One proof is one call ([`Granted::run`] consumes it), and the handler's params come
//!   from the proof, so it gets exactly what the access check saw.
//! * [`Inside`]: the marker of a context built inside a granted call, alive only during that call.
//!   Only with it can a service make the key for a method call from its own code (a method calling
//!   another in its transaction).

use std::fmt;

use serde_json::Value;

use crate::describe::{Audience, Paging, Stability, Workflow};
use crate::error::{BUSY, CONFLICT, Code, NOT_FOUND, REFUSED, VALIDATION};

/// An error a method declares besides the general ones (the OpenRPC `errors`): the number of its
/// code and, for a refusal of 1006, its `data.kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Declared {
    code: Code,
    kind: Option<&'static str>,
}

impl Declared {
    /// 1001: a field of the params is invalid.
    pub const fn validation() -> Declared {
        Declared {
            code: VALIDATION,
            kind: None,
        }
    }

    /// 1004: no object with the identifier.
    pub const fn not_found() -> Declared {
        Declared {
            code: NOT_FOUND,
            kind: None,
        }
    }

    /// 1005: the object was changed by someone else.
    pub const fn conflict() -> Declared {
        Declared {
            code: CONFLICT,
            kind: None,
        }
    }

    /// 1005 with `data.kind`, which names the conflict case (`STEP_MOVED` of the assistant's
    /// lessons), declared like rejection kinds.
    pub const fn conflict_of(kind: &'static str) -> Declared {
        Declared {
            code: CONFLICT,
            kind: Some(kind),
        }
    }

    /// 1006: a rule of the service forbids the action.
    pub const fn business() -> Declared {
        Declared {
            code: REFUSED,
            kind: None,
        }
    }

    /// 1006 with `data.kind`: the case of the refusal (`OTHER_SESSIONS`).
    pub const fn refused(kind: &'static str) -> Declared {
        Declared {
            code: REFUSED,
            kind: Some(kind),
        }
    }

    /// 1009 with `data.kind`: something the call needs is not available now and nothing was changed
    /// (a busy process, a service not set up). In the API it is
    /// [`WireError::busy`](crate::WireError::busy) or
    /// [`WireError::unavailable`](crate::WireError::unavailable).
    pub const fn busy(kind: &'static str) -> Declared {
        Declared {
            code: BUSY,
            kind: Some(kind),
        }
    }

    /// A code of the application ([`Code::application`]).
    pub const fn application(code: Code) -> Declared {
        Declared { code, kind: None }
    }

    pub const fn code(self) -> Code {
        self.code
    }

    /// `data.kind` of a refusal.
    pub const fn kind(self) -> Option<&'static str> {
        self.kind
    }
}

/// An error that a service declares in its own terms (its enum of error cases), and its form in the
/// API.
pub trait DeclaredError: Copy + 'static {
    fn declared(self) -> Declared;
}

impl DeclaredError for Declared {
    fn declared(self) -> Declared {
        self
    }
}

/// A method's description: what it declares about itself. `X` is what the service adds
/// ([`MethodInfo::ext`]). The type makes it complete: a field is optional only if a method may
/// really lack it, and there is no default description.
#[derive(Clone, PartialEq)]
pub struct MethodInfo<X: ?Sized> {
    /// The JSON-RPC method: `<prefix>[.<entity>].<verb>` ([`crate::name_problem`]).
    pub name: String,
    /// One sentence of what the method does (OpenRPC `summary`).
    pub description: String,
    /// Markdown details (OpenRPC `description`); empty if there are none.
    pub details: String,
    /// The labels of the input fields for the messages and the descriptors: `(path, label)`.
    pub labels: Vec<(String, String)>,
    /// Param hints for when the label is not enough: `(field, text)`.
    pub hints: Vec<(String, String)>,
    /// Who the method is for (`x-audience`).
    pub audience: Audience,
    /// How settled the method is (`x-stability`).
    pub stability: Stability,
    /// The version since which the method has this name (`x-since`).
    pub since: String,
    /// The method's place in a workflow (`x-workflow`).
    pub workflow: Workflow,
    /// How the method pages its result (`x-paging`); `None` for a single response.
    pub paging: Option<Paging>,
    /// The title template of a long call; `None` uses the description.
    pub title: Option<String>,
    /// The errors the method declares besides the general ones.
    pub errors: Vec<Declared>,
    /// The LIVR schema of the input; `null` for free-form params (no fixed schema).
    pub input: Value,
    /// The object fields of the input and the types that describe them ([`crate::ObjectParam`]).
    pub objects: Vec<crate::ObjectParam>,
    /// The JSON Schema of the result; `None` if not typed.
    pub result: Option<Value>,
    /// What the service adds to the description.
    pub ext: X,
}

impl<X: fmt::Debug + ?Sized> fmt::Debug for MethodInfo<X> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MethodInfo")
            .field("name", &self.name)
            .field("ext", &&self.ext)
            .finish_non_exhaustive()
    }
}

/// The contract of a description: everything [`info`] needs, without default values. A service
/// implements it for the markers of its use cases (its own traits keep their defaults and
/// explanations); a constant the bridge forgets is error E0046, not a silent default.
pub trait Described {
    /// What the service adds to the description.
    type Ext;
    /// The errors in the words of the service.
    type Error: DeclaredError;
    const NAME: &'static str;
    const DESCRIPTION: &'static str;
    const DETAILS: &'static str;
    const LABELS: &'static [(&'static str, &'static str)];
    const HINTS: &'static [(&'static str, &'static str)];
    const AUDIENCE: Audience;
    const STABILITY: Stability;
    const SINCE: &'static str;
    const WORKFLOW: Workflow;
    const PAGING: Option<Paging>;
    const TITLE: Option<&'static str>;
    const ERRORS: &'static [Self::Error];
    /// The LIVR schema of the input (`null` for free-form params).
    fn input() -> Value;
    /// The object fields of the input and their types ([`crate::Objects`]).
    fn objects() -> &'static [crate::ObjectParam];
    /// The JSON Schema of the result (`None` if not typed).
    fn result() -> Option<Value>;
    /// What the service adds.
    fn ext() -> Self::Ext;
}

fn owned(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

/// The only builder of a description: every field comes from the contract.
pub fn info<D: Described>() -> MethodInfo<D::Ext> {
    MethodInfo {
        name: D::NAME.to_string(),
        description: D::DESCRIPTION.to_string(),
        details: D::DETAILS.to_string(),
        labels: owned(D::LABELS),
        hints: owned(D::HINTS),
        audience: D::AUDIENCE,
        stability: D::STABILITY,
        since: D::SINCE.to_string(),
        workflow: D::WORKFLOW,
        paging: D::PAGING,
        title: D::TITLE.map(str::to_string),
        errors: D::ERRORS.iter().map(|e| e.declared()).collect(),
        input: D::input(),
        objects: D::objects().to_vec(),
        result: D::result(),
        ext: D::ext(),
    }
}

/// A service built on the kit: what it adds to a description, its handler, who calls, and the key
/// that its access check gives for one call.
pub trait Host: Sized + 'static {
    /// What the service adds to a description (the access, the effect…).
    type Ext;
    /// The handler of a method.
    type Handler;
    /// Who a checked call is for.
    type Actor<'m>;
    /// The key of one checked call: a type of the service whose constructor only its access module
    /// can use (a leaf module, because in Rust privacy covers a module and its descendants).
    type Key<'m>: Checked<'m, Self>;
    /// What the handler of a method runs in (the transaction of the call, the context of the
    /// server).
    type Ctx<'c>;
    /// What a handler answers.
    type Out;

    /// Runs `handler` in `ctx` with `params`. The kit calls it only from [`Call::invoke`], with the
    /// params of the proof: nothing else has a handler to pass to it ([`Method`] keeps it private).
    fn invoke(handler: &Self::Handler, ctx: &mut Self::Ctx<'_>, params: Value) -> Self::Out;
}

/// What the kit reads of a key: the method, the actor and the checked params.
pub trait Checked<'m, H: Host>: Sized {
    fn into_parts(self) -> (&'m Method<H>, H::Actor<'m>, Value);
}

/// A method of a service: its description and its handler. The handler is private: the only way to
/// call it is through [`Granted::run`].
pub struct Method<H: Host> {
    info: MethodInfo<H::Ext>,
    handler: H::Handler,
}

impl<H: Host> Method<H> {
    /// A method with its description and handler.
    pub fn new(info: MethodInfo<H::Ext>, handler: H::Handler) -> Self {
        Method { info, handler }
    }

    /// The method name.
    pub fn name(&self) -> &str {
        &self.info.name
    }

    /// The description.
    pub fn info(&self) -> &MethodInfo<H::Ext> {
        &self.info
    }

    /// What the service adds to the description.
    pub fn ext(&self) -> &H::Ext {
        &self.info.ext
    }

    /// What the service adds to the description, to change in the registry
    /// ([`crate::Registry::change_ext`]).
    pub(crate) fn ext_mut(&mut self) -> &mut H::Ext {
        &mut self.info.ext
    }

    /// The same method with its description changed before registration (what the registering
    /// module adds, the errors of a method named at run time); the handler stays.
    pub fn with_info(mut self, change: impl FnOnce(&mut MethodInfo<H::Ext>)) -> Self {
        change(&mut self.info);
        self
    }
}

impl<H: Host> Clone for Method<H>
where
    H::Ext: Clone,
    H::Handler: Clone,
{
    fn clone(&self) -> Self {
        Method {
            info: self.info.clone(),
            handler: self.handler.clone(),
        }
    }
}

impl<H: Host> fmt::Debug for Method<H>
where
    H::Ext: fmt::Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Method")
            .field("info", &self.info)
            .finish_non_exhaustive()
    }
}

/// The proof that access was checked for one call: the method, the actor and the params the check
/// saw, taken from the service's key ([`Granted::from_key`]). One proof is one call:
/// [`Granted::run`] consumes it, and the handler gets exactly the params of the proof. It is
/// neither `Clone`, `Copy` nor `Default`, and its fields are private.
pub struct Granted<'m, H: Host> {
    method: &'m Method<H>,
    actor: H::Actor<'m>,
    params: Value,
}

impl<'m, H: Host> Granted<'m, H> {
    /// The proof for the call that the key was given for. There are no other arguments: the method
    /// and the params are those of the key.
    pub fn from_key(key: H::Key<'m>) -> Self {
        let (method, actor, params) = key.into_parts();
        Granted {
            method,
            actor,
            params,
        }
    }

    /// The method of the call.
    pub fn method(&self) -> &'m Method<H> {
        self.method
    }

    /// Who the call is for.
    pub fn actor(&self) -> &H::Actor<'m> {
        &self.actor
    }

    /// The checked params (to read: a repeat of the call looks up its stored answer by them).
    pub fn params(&self) -> &Value {
        &self.params
    }

    /// Makes the call, once: `body` gets the marker of a context inside this call ([`Inside`]) and
    /// the single call of the handler with the params of the proof ([`Call`]). Both live only
    /// inside `body` (it is generic over their lifetime `'g`, so nothing it returns or keeps
    /// outside can hold them). The proof is consumed: a second call needs a second check.
    pub fn run<R>(self, body: impl for<'g> FnOnce(Inside<'g, H>, Call<'g, H>) -> R) -> R {
        let Granted { method, params, .. } = self;
        body(
            Inside { outer: method },
            Call {
                handler: &method.handler,
                params,
            },
        )
    }
}

/// The single handler call of a checked call ([`Granted::run`]): it runs with the params of the
/// proof and is consumed by running. The handler cannot be reached without these params.
pub struct Call<'g, H: Host> {
    handler: &'g H::Handler,
    params: Value,
}

impl<H: Host> Call<'_, H> {
    /// Runs the handler in `ctx` ([`Host::invoke`]).
    pub fn invoke(self, ctx: &mut H::Ctx<'_>) -> H::Out {
        H::invoke(self.handler, ctx, self.params)
    }
}

/// The marker of a context built inside a granted call: only [`Granted::run`] makes it, for the
/// duration of the call. A service requires it where its own code calls a method in the call's
/// transaction (access was checked on entry to the outer call). It is neither `Clone`, `Copy` nor
/// `Default`.
pub struct Inside<'g, H: Host> {
    outer: &'g Method<H>,
}

impl<'g, H: Host> Inside<'g, H> {
    /// The method of the outer call.
    pub fn outer(&self) -> &'g Method<H> {
        self.outer
    }
}

impl<H: Host> fmt::Debug for Inside<'_, H> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Inside")
            .field("outer", &self.outer.info.name)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use serde_json::json;

    use super::*;
    use crate::testing::service::{ECHO, Echo, Key, Service, check};

    #[test]
    fn the_builder_takes_every_field_of_the_contract() {
        let info = info::<Echo>();
        assert_eq!(info.name, "test.echo");
        assert_eq!(info.description, "Повертає параметри");
        assert_eq!(info.labels, vec![("text".to_string(), "Текст".to_string())]);
        assert_eq!(info.errors, vec![Declared::refused("TOO_LOUD")]);
        assert_eq!(info.input, json!({"text": ["required", "string"]}));
        assert!(!info.ext.public);
        assert_eq!(info.audience, Audience::Public);
        assert!(info.workflow.is_empty());
    }

    #[test]
    fn the_handler_of_a_method_is_reached_only_through_the_proof_of_its_key() {
        let method = Method::<Service>::new(info::<Echo>(), ECHO);
        let key: Key<'_> = check(&method, "anna", json!({"text": "так"})).unwrap();
        let granted = Granted::<Service>::from_key(key);
        assert_eq!(granted.method().name(), "test.echo");
        assert_eq!(*granted.actor(), "anna");
        assert_eq!(granted.params(), &json!({"text": "так"}));
        let answer = granted.run(|inside, call| {
            assert_eq!(inside.outer().name(), "test.echo");
            call.invoke(&mut ())
        });
        assert_eq!(answer, json!({"text": "так"}));
        assert!(check(&method, "", json!({})).is_none());
    }

    #[test]
    fn a_declared_error_says_its_code_and_kind() {
        assert_eq!(Declared::validation().code().number(), 1001);
        assert_eq!(Declared::not_found().code().number(), 1004);
        assert_eq!(Declared::conflict().code().number(), 1005);
        assert_eq!(Declared::business().code().number(), 1006);
        assert_eq!(Declared::business().kind(), None);
        assert_eq!(Declared::refused("X").kind(), Some("X"));
        assert_eq!(Declared::conflict_of("Z").kind(), Some("Z"));
        assert_eq!(
            Declared::conflict_of("Z").code(),
            Declared::conflict().code()
        );
        assert_eq!(Declared::busy("Y").code().number(), 1009);
        assert_eq!(Declared::busy("Y").kind(), Some("Y"));
        assert_eq!(
            Declared::application(Code::application::<1002>())
                .code()
                .number(),
            1002
        );
    }
}
