//! What the module adds to objects it does not own: one file per target, with its fields and
//! behaviour together.
//!
//! * [`contract`]: the «Звітність» section of the core contracts catalog for Держстат form № 9-ЗЕЗ
//!   (`reports::stat_9zez`): the mode of supply of the services and the Держекспортконтроль permit;
//!   the «Імпорт товарів» mark for the currency supervision of an advance
//!   (`queries::fx_supervision`);
//! * [`item`]: the unit mass of an item for the consignment note (`trade.transport_note`).

pub mod contract;
pub mod item;

use engine::ModuleBuilder;

/// Registers the extensions.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.extend::<contract::ContractStats>();
    m.extend::<item::TransportOnItem>();
}
