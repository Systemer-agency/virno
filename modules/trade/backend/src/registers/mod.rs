//! The module's registers, one per file: its code, its `RegisterDef` and (later) its mirror in the
//! ledger and its rules. The settlements, stock and VAT events that the documents also move are
//! core registers (`engine::settlements`, `engine::stock`, `engine::vat`).

pub mod customs_vat;
pub mod trade_services;

pub use customs_vat::CUSTOMS_REGISTER;
pub use trade_services::SERVICES_REGISTER;

use engine::ModuleBuilder;

/// Registers the module's registers and the rule of `trade.customs_vat`. The trade documents
/// declare on their handles (`crate::documents`) the core rules for which they are the legal
/// operations.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.register(customs_vat::def());
    m.register(trade_services::def());
    m.rule(customs_vat::CustomsVatMatchesLedger);
}
