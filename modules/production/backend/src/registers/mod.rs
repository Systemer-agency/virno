//! Registers of the module. The general ledger (accounts 23, 24, 91 with subconto) is the source of
//! truth about the amounts; the registers keep quantities, bases and the results of the closing
//! calculation for the reports.
//!
//! There is one file per register: its record (`RegisterRecord`, from which the definition is
//! generated) and (later) its mirror in the ledger and its rules.

pub mod prod_aux;
pub mod prod_bases;
pub mod prod_calc;
pub mod prod_capacity;
pub mod prod_division_settings;
pub mod prod_issues;
pub mod prod_orders;
pub mod prod_output;
pub mod prod_overhead;
pub mod prod_planned_cost;
pub mod prod_wip;

pub use prod_aux::{AUX, AuxRecord};
pub use prod_bases::{BASES, BaseRecord};
pub use prod_calc::{CALC, CalcRecord};
pub use prod_capacity::{CAPACITY, CapacityRecord};
pub use prod_division_settings::DIVISION_SETTINGS;
pub use prod_issues::{ISSUES, IssueRecord};
pub use prod_orders::{ORDERS, OrderRecord};
pub use prod_output::{OUTPUT, OutputRecord, ReleaseKind};
pub use prod_overhead::{OVERHEAD_CALC, OverheadRecord};
pub use prod_planned_cost::PLANNED_COST;
pub use prod_wip::{WIP, WipRecord};

use engine::ModuleBuilder;

/// Registers the accumulation and information registers of the module.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    for def in [
        prod_output::def(),
        prod_issues::def(),
        prod_aux::def(),
        prod_wip::def(),
        prod_bases::def(),
        prod_orders::def(),
        prod_calc::def(),
        prod_overhead::def(),
        prod_capacity::def(),
    ] {
        m.register(def);
    }
    m.register(prod_division_settings::def());
    m.register(prod_planned_cost::def());
}
