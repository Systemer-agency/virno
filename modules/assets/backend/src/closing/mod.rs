//! The module's closing step: `assets.depreciation` (order 20), the monthly accounting and tax
//! depreciation of the assets in use.

pub mod depreciation;

pub use depreciation::{DepreciationStep, STEP_CODE};

use engine::ModuleBuilder;

/// Registers the closing step.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.closing_step(DepreciationStep);
}
