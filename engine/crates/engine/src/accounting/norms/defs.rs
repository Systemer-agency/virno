//! The parameters known to the engine: codes, labels, kinds and scales.

use crate::platform::ledger::norms::{NormDef, NormKind};

pub use super::keys::NORM_DEFS;

/// The kind of a numeric parameter that is not an amount (a rate, a share, a multiple, a rate of
/// a currency): what a module declares its numbers with (`engine::norms::NUMBER`).
pub const NUMBER: NormKind = NormKind::Decimal;

/// The description of a norm that the engine declares (for a module's norm, use `App::norm_def`).
pub fn norm_def(code: &str) -> Option<NormDef> {
    NORM_DEFS.iter().find(|d| d.code == code).copied()
}
