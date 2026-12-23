//! The old path of the financial contracts port, now [`crate::accounting::ports::debt_settlement`]
//! (`ctx.port::<dyn DebtSettlement>()`), kept as an alias until every user has switched.

use std::sync::Arc;

pub use crate::accounting::ports::debt_settlement::*;

use crate::ctx::ReadCtx;

/// The registered service: `ctx.port::<dyn DebtSettlement>()`.
#[deprecated(note = "use `ctx.port::<dyn DebtSettlement>()`")]
pub fn finance_service(ctx: &ReadCtx<'_>) -> Option<Arc<dyn DebtSettlement>> {
    ctx.app().port_arc::<dyn DebtSettlement>().cloned()
}
