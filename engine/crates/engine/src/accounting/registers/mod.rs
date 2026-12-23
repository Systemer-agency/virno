//! The shared registers of the accounting core. The modules post to them; the rules
//! «register = ledger» of [`crate::accounting::invariants`] and the sides of
//! [`crate::accounting::docs::register_side`] mirror them on the accounts. A register of a core
//! service lives in the folder of its service (`settlements`, `cash`, `accountable`);
//! the others have a file here. This list keeps their order.

pub mod vat_events;

// The registers of the core services live with the services.
use crate::accounting::stock::register as stock;
use crate::accounting::{accountable, cash, settlements};

use crate::platform::app::CoreBuilder;
use crate::platform::ledger::registers::RegisterDef;

/// The shared registers, in the order of their registration.
pub fn core_registers() -> Vec<RegisterDef> {
    vec![
        stock::def(),
        settlements::register::def(),
        cash::register::def(),
        cash::nature::def(),
        vat_events::def(),
        accountable::register::def(),
    ]
}

/// Registers the shared registers in their order.
pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    for def in core_registers() {
        app.register(def);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::ledger::registers::{RegisterKind, ResourceKind};

    #[test]
    fn core_register_layout() {
        let regs = core_registers();
        let stock = &regs[0];
        assert_eq!(stock.code, "stock");
        assert_eq!(stock.dim_index("batch").unwrap(), 2);
        assert_eq!(stock.resource_index("amount").unwrap(), 1);
        assert!(stock.dim_index("color").is_err());
        assert_eq!(stock.control_dims, vec!["warehouse", "item"]);
        assert_eq!(
            stock.negative_policy_flag.as_deref(),
            Some("allowNegativeStock")
        );
        let cash = regs.iter().find(|r| r.code == "cash").unwrap();
        assert_eq!(cash.control_resources, vec!["curAmount"]);
        assert!(cash.negative_policy_flag.is_none());
        let vat = regs.iter().find(|r| r.code == "vat_events").unwrap();
        assert_eq!(vat.kind, RegisterKind::Turnover);
        assert_eq!(vat.resources[2].kind, ResourceKind::Int);
    }
}
