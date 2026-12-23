//! The module's documents: one folder per document type with everything about it (the metadata, the
//! recalculation, the checks, the posting, its fill commands and its print forms in `print/`);
//! `common` holds the rules that several documents share.
//!
//! Every primary document carries the mandatory details of Art. 9 of Law 996-XIV (name, date, the
//! enterprise, the content and extent of the operation with units, and the responsible persons and
//! their signatures in the print form). The forms are free since the standard forms М-8, М-11 lost
//! force on 22.10.2021 (наказ Держстату від 22.10.2021 № 266, п. 2).

pub mod allocation_base_input;
pub mod aux_service_report;
pub(crate) mod common;
pub(crate) mod conditional;
pub mod defect_act;
pub(crate) mod derived;
pub mod material_issue;
pub mod planned_cost_setting;
pub mod prod_division_setup;
pub mod production_order;
pub mod production_output;
pub mod wip_count;

pub use allocation_base_input::{ALLOCATION_BASE_INPUT, AllocationBaseInput};
pub use aux_service_report::{AUX_SERVICE_REPORT, AuxServiceReport};
pub use defect_act::{DEFECT_ACT, DefectAct};
pub use material_issue::{MATERIAL_ISSUE, MaterialIssue};
pub use planned_cost_setting::{PLANNED_COST_SETTING, PlannedCostSetting};
pub use prod_division_setup::{DIVISION_SETUP, DivisionSetup};
pub use production_order::{PRODUCTION_ORDER, ProductionOrder};
pub use production_output::{PRODUCTION_OUTPUT, ProductionOutput};
pub use wip_count::{WIP_COUNT, WipCount};

use engine::prelude::*;

/// Document types of the module, in the order of the section page.
pub const TYPES: &[&str] = &[
    MATERIAL_ISSUE,
    PRODUCTION_OUTPUT,
    AUX_SERVICE_REPORT,
    DEFECT_ACT,
    WIP_COUNT,
    ALLOCATION_BASE_INPUT,
    PLANNED_COST_SETTING,
    PRODUCTION_ORDER,
    DIVISION_SETUP,
];

/// Registers the document types with their print forms, in the order of [`TYPES`].
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    derived::register(m);
    material_issue::register(m);
    production_output::register(m);
    aux_service_report::register(m);
    defect_act::register(m);
    wip_count::register(m);
    allocation_base_input::register(m);
    planned_cost_setting::register(m);
    production_order::register(m);
    prod_division_setup::register(m);
}

// Issuing materials into production (`MATERIAL_ISSUE`), the output of products and semi-finished
// products (`PRODUCTION_OUTPUT`) and defects returned to the warehouse (`DEFECT_ACT`) all move the
// core's stock (МР № 2 п. 5.3; НП(С)БО 9 п. 6). Each declares this on its handle,
// `engine::stock::MovesStock::moves_stock`, in the order of their registration.
