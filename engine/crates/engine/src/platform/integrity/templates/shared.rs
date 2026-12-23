//! A value computed once per check and shared by the rules that need it: the statements of a
//! reporting date for the rules of the reporting (Т9 `FormLine`: one computation of the forms for
//! every control X1–X9), the dry run of a closed month for the rules of the recomputation (Т10
//! `Recompute`: one re-closing for the rules of all steps). A rule asks for the value by a key it
//! names itself (`statements:<org>:<date>`); the first rule computes it, the others read it.

use std::any::Any;
use std::rc::Rc;

use serde_json::Value;

use super::super::CheckCtx;
use crate::error::Result;

impl CheckCtx<'_> {
    /// The value of `key` in this check: `f` runs for the first rule that asks for it, and later
    /// rules get the stored value. An error is not stored, so the next rule computes it again.
    pub fn shared(&self, key: &str, f: impl FnOnce() -> Result<Value>) -> Result<Value> {
        let key = format!("shared:{key}");
        if let Some(v) = self.memo.borrow().get(&key) {
            return Ok(v.clone());
        }
        // The borrow is released: `f` may run rules' helpers that use the memo themselves.
        let value = f()?;
        self.memo.borrow_mut().insert(key, value.clone());
        Ok(value)
    }
}

impl CheckCtx<'_> {
    /// A typed value of `key` in this check, made by `f` on the first request. It holds state a
    /// rule keeps between the recorders of one check (the running balances of a batch for
    /// `engine.batch_nonnegative`) without a round trip through JSON. The rules of a check only
    /// read the database, so the value stays valid for the whole check. A value of another type
    /// under the same key is replaced.
    pub fn shared_typed<T: 'static>(&self, key: &str, f: impl FnOnce() -> T) -> Rc<T> {
        if let Some(v) = self.typed.borrow().get(key)
            && let Ok(v) = Rc::clone(v).downcast::<T>()
        {
            return v;
        }
        let value = Rc::new(f());
        let any: Rc<dyn Any> = value.clone();
        self.typed.borrow_mut().insert(key.to_string(), any);
        value
    }
}
