//! Control reports: `vat.control` (control ratios by contract) and `vat.first_event` (the timeline
//! of a contract's first event). Amounts drill down to the documents or to the engine's GL reports.

pub mod vat_control;
pub mod vat_first_event;

use engine::ModuleBuilder;

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.report(vat_control::ControlReport);
    m.report(vat_first_event::FirstEventReport);
}
