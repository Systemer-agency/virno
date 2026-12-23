//! Calls a registered RPC method in-process, inside the transaction of a [`WriteCtx`]: the sample
//! builders of print forms, the demo templates and the closing impact preview reach the methods of
//! other modules this way.
//!
//! * [`WriteCtx::call_method`]: the handler, then the calculators, as the dispatcher does at the
//!   end of a call ([`crate::rpc`]);
//! * [`WriteCtx::call_handler`]: the handler only (the caller runs the calculators when it needs
//!   them, e.g. once after a batch of calls);
//! * [`WriteCtx::dry_call_method`]: the handler inside a dry run, with whatever it writes rolled
//!   back; `None` if no module registered the method. `ReadCtx::call_read` is the same for
//!   read-only code, internal and in the tests only (`engine::testing::call_read`, the feature
//!   `test-stubs`).

//!
//! A method is called here only from a context inside a checked call (or of the composition root):
//! the key of the call is the named key of the access module
//! ([`crate::platform::api::access::key::nested`]), made only with the mark of that context, and
//! the handler is reached only through the proof of that key ([`crate::usecase::Granted`]). A
//! context that the platform made itself (a seeder, a migration) cannot call a method.

use serde_json::Value;

use crate::ctx::WriteCtx;
use crate::error::{Error, Result};
use crate::platform::api::access::key;
use crate::usecase::Granted;

impl<'a> WriteCtx<'a> {
    /// The proof for a call of `method` from code in this context: its key is the named key of a
    /// call inside a checked call ([`key::nested`]). [`Error::MethodNotFound`] if no module
    /// registered the method; an internal error if the context is not inside a checked call.
    fn granted(&self, method: &str, params: Value) -> Result<Granted<'a>> {
        let m = self
            .app()
            .rpc_method(method)
            .ok_or_else(|| Error::MethodNotFound(method.to_string()))?;
        Ok(Granted::from_key(key::nested(&self.read(), m, params)?))
    }

    /// Runs the one call of a proof as the module of its method, which is then the writer of what
    /// the handler writes directly (`engine.info_written_by_owner`). The context keeps the mark of
    /// the outer call.
    fn run_granted(&mut self, granted: Granted<'a>) -> Result<Value> {
        // A task step that calls a method of a long class holds the writer that long.
        crate::platform::steps::note_nested(granted.method().ext().hold());
        let module = granted.method().ext().module.as_str();
        // Code reads the response immediately (only the dispatcher gets a document's response after
        // the commit).
        let _now = crate::usecase::AnswerAfterCommit::set(false);
        granted.run(|_inside, call| self.as_module(module, |c| call.invoke(c)))
    }

    /// Calls a registered RPC method inside this transaction and runs the calculators, as the
    /// dispatcher does at the end of a call. [`Error::MethodNotFound`] when no module
    /// registered the method.
    pub fn call_method(&mut self, method: &str, params: Value) -> Result<Value> {
        let granted = self.granted(method, params)?;
        let v = in_code(|| self.run_granted(granted))?;
        self.run_calculators()?;
        // A job called from code: its steps are savepoints of this transaction.
        match crate::platform::steps::pending(&v) {
            Some(job) => crate::platform::steps::run_nested(self, &job),
            None => Ok(v),
        }
    }

    /// Calls a registered RPC method inside this transaction without running the calculators
    /// afterwards. [`Error::MethodNotFound`] when no module registered the method.
    pub fn call_handler(&mut self, method: &str, params: Value) -> Result<Value> {
        let _perf = store::perf::sample("rpc", method, || perf_label(&params));
        let granted = self.granted(method, params)?;
        let v = in_code(|| self.run_granted(granted))?;
        match crate::platform::steps::pending(&v) {
            Some(job) => crate::platform::steps::run_nested(self, &job),
            None => Ok(v),
        }
    }

    /// Calls a registered RPC method inside a dry run of this transaction: its writes are
    /// always rolled back. `None` when no module registered the method (the module is not part
    /// of the application); errors of the handler are returned as is.
    pub fn dry_call_method(&mut self, method: &str, params: Value) -> Result<Option<Value>> {
        if self.app().rpc_method(method).is_none() {
            return Ok(None);
        }
        let granted = self.granted(method, params)?;
        self.probe(|c| c.run_granted(granted)).map(Some)
    }
}

thread_local! {
    /// The depth of method calls from code ([`WriteCtx::call_method`], [`WriteCtx::call_handler`])
    /// on this thread.
    static IN_CODE: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Leaves the scope of [`in_code`], including on panic.
struct Leave;

impl Drop for Leave {
    fn drop(&mut self) {
        IN_CODE.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

/// Runs `f` as a call of a method from code.
fn in_code<R>(f: impl FnOnce() -> R) -> R {
    IN_CODE.with(|d| d.set(d.get().saturating_add(1)));
    let _leave = Leave;
    f()
}

/// Whether a method called from code is now running on this thread ([`WriteCtx::call_method`],
/// [`WriteCtx::call_handler`]: the demo templates, the print samples). Its response is read by
/// code, not shown in a form, so neither the warnings of a document (`ReadCtx::document_json`) nor
/// the form state (`availableActions`, `refAccess`, `fieldStates`:
/// [`crate::actions::decorate_document`], `decorate_catalog_item`) is computed. Nothing stored
/// depends on them, but for a document saved by demo seeding they would cost more than its posting,
/// because the checks of the edit phase read the history of the party (the first event of the
/// purchases of an incoming tax invoice). A dry run from code outside these calls
/// ([`WriteCtx::dry_call_method`]) keeps the whole response.
pub(crate) fn in_code_call() -> bool {
    IN_CODE.with(|d| d.get() > 0)
}

/// The label of a sampled call (`store::perf`): the type and date of the document a `doc.*`
/// call saves, otherwise empty.
pub(crate) fn perf_label(params: &Value) -> String {
    // saturate: the params of a call without «doc» are the document itself (the label of a perf line)
    let doc = params.get("doc").unwrap_or(params);
    // saturate: a perf label without the field shows it empty
    let field = |k: &str| doc.get(k).and_then(Value::as_str).unwrap_or_default();
    format!("{} {}", field("type"), field("date"))
}
