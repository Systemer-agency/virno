//! The port for the method of the cash flow statement (НП(С)БО 1 «Загальні вимоги до фінансової
//! звітності»: форма № 3 «Звіт про рух грошових коштів (за прямим методом)» or форма № 3-н «… (за
//! непрямим методом)»), that is, which of the two forms an organization's annual financial
//! statements include.
//!
//! The method is an option of the accounting policy, in its financial statements section
//! (`cashFlowMethod`). The profit tax return (J0100130 of mod-closing) lists the statement forms
//! filed with it and asks `ctx.port::<dyn CashFlowMethod>()` which of the two it is, without naming
//! the statements module or its policy section. The financial statements module provides the port
//! (`m.contribute::<dyn CashFlowMethod>(…)`). Without a provider the lookup returns `None`: there
//! is no method option and the form is the direct one (№ 3), the same as with a policy without the
//! option.

use kernel::{Date, Id};

use crate::error::Result;
use crate::posting::PostingReads;

/// The cash flow statement method of the annual financial statements.
#[engine_macros::scoped]
pub trait CashFlowMethod: Send + Sync {
    /// Whether the statements of `org` on `date` report the cash flow by the indirect method (форма
    /// № 3-н); `false` means the direct method (форма № 3).
    fn indirect(&self, ctx: &dyn PostingReads, org: &Id, date: Date) -> Result<bool>;
}
