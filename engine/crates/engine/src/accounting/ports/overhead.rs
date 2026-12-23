//! The port for overhead distribution (рахунок 91 «Загальновиробничі витрати», П(С)БО 16 «Витрати»
//! п. 15–16): whether a production module distributes the overhead of an organization itself.
//!
//! The step `closing.overhead_allocation` (40) of mod-closing is the fallback for an organization
//! without cost accounting: it allocates 91 to the direct costs of 23 or writes it off to 901. When
//! the production module works for the organization, its own steps (34–38) distribute 91 by
//! divisions with the normal capacity (п. 16), and this step does nothing. The production module
//! provides the port (`app.provide::<dyn OverheadDistributor>(…)`); the closing module calls
//! `ctx.port::<dyn OverheadDistributor>()` without naming that module. Without a provider the
//! lookup returns `None`: nobody else distributes the overhead, so the step allocates it.

use kernel::{Date, Id};

use crate::error::Result;
use crate::posting::PostingReads;

/// A module that distributes the overhead of 91 through its own closing steps.
#[engine_macros::scoped]
pub trait OverheadDistributor: Send + Sync {
    /// Whether the provider distributes the overhead of `org` for the month of `at` (the last
    /// day of the month being closed) itself.
    fn distributes_overhead(&self, ctx: &dyn PostingReads, org: &Id, at: Date) -> Result<bool>;
}
