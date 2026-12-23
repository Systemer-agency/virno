//! `engine.*` / `integrity.*` — the engine's own services: the full check of the book rules, the
//! reconciliation of registers with their accounts and the posting purity check.

mod reconciliation_get;
mod repost_start;
mod start;

pub use reconciliation_get::{
    IntegrityReconciliationGet, ReconcileInput, ReconcileOutput, ReconcileRow,
    reconcile as reconcile_mirrors,
};
pub(crate) use repost_start::repost_check;
pub use repost_start::{
    IntegrityRepostStart, RepostCheckInput, RepostCheckOutput, RepostCursor, RepostDifference,
    RepostRefusal,
};
pub use start::{CheckIntegrityInput, CheckIntegrityOutput, IntegrityCursor, IntegrityStart};

use crate::app::CoreBuilder;

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.computation(IntegrityStart);
    app.usecase(IntegrityReconciliationGet);
    app.computation(IntegrityRepostStart);
}
