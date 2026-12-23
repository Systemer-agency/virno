//! The closing step of the module: [`consignment.checks`].

pub mod consignment_checks;

use engine::ModuleBuilder;

/// Registers the closing step.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.closing_step(consignment_checks::ConsignmentChecks);
}
