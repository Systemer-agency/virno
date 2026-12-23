//! Tables of the module, the base schema of epoch 9 (`inventory_e9_001`, generated from the declarations).

use engine::Migration;

pub const MIGRATIONS: &[Migration] = &[Migration::base(
    "inventory_e9_001",
    engine::platform::schema::SNAPSHOT,
    TABLES,
    "",
)];

/// The module's tables: every table that its migrations create.
pub const TABLES: &[engine::storage::Table] = &[COST_CHECKPOINTS];
/// A table of the module `inventory`: the costing state of a key just before a moment (`date`,
/// `seq`), saved at the start of every month with movements and every few hundred events. It holds
/// the FIFO layers or the average, the shortage and the reference unit cost as JSON. It is a cache
/// that a full recalculation rebuilds.
pub const COST_CHECKPOINTS: engine::storage::Table = engine::table! {
    tier: Derived, owner: inventory, entity: cost_checkpoints,
    columns: {
        org_id: Text [references(pri_core_catalog_items(id))],
        warehouse: Text,
        item: Text,
        date: Text,
        seq: Integer,
        state: Text,
    },
    primary_key: [org_id, warehouse, item, date, seq],
};

/// Costing checkpoints are derived data of the kind `Checkpoint` (`engine::storage::tiers`): points
/// from which `inventory.costing` may continue replaying the movements of a key, because the state
/// at a moment is the same whether replayed from the last checkpoint or from the start
/// (`calculators/costing/verify.rs`). Only this module writes them, through its derived
/// transaction. After `ledgerd bases derived clear` the table is empty, which is a valid state: the
/// costing replays a key from its first event and saves the checkpoints again as it goes. So the
/// rebuild writes nothing (opening a large database does not replay every key).
pub static COST_CHECKPOINTS_DERIVED: engine::storage::Derived = engine::storage::Derived {
    tables: &[COST_CHECKPOINTS],
    version: 1,
    title: "Контрольні точки собівартості запасів",
    kind: engine::storage::DerivedKind::Checkpoint(engine::storage::Checkpoint { check: None }),
};
