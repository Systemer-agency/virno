//! The module's registers, one file each: the code, the definition, the movement it is written
//! with, the ledger mirror and the rules.
//!
//! * [`template.balance`] (balance): the values on safekeeping by owner and item, moved by the acts
//!   and mirrored on the sub-account 023;
//! * [`template.place_balance`] (balance): the same values by place, written only by the calculator
//!   `template.place_balance` (`crate::calculators`).

pub mod template_balance;
pub mod template_place_balance;

pub use template_balance::{TEMPLATE_BALANCE, TemplateBalanceRecord, movement};
pub use template_place_balance::TemplatePlaceRecord;

use engine::ModuleBuilder;
use engine::typed::RegisterRecord;

/// Registers the registers. The handle of `m.register` declares that register's mirror: the mirror
/// rules are derived from the declaration, and the core's month-end rule reads every declaration of
/// the application.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.register(template_balance::def())
        .mirror(template_balance::mirror());
    m.register(TemplatePlaceRecord::register_def());
}
