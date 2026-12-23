//! The key of an object of costs on 23 is made by the three
//! functions of the key only (`engine::ports::cost_object_key`, `revenue_object_key`,
//! `counted_object_key`) — the order «об'єкт витрат → номенклатура → пул» lives in them, not in
//! the callers. Its field is private.
use engine::ports::CostObjectKey;

fn forge() -> CostObjectKey {
    CostObjectKey { of: todo!() }
}

fn main() {
    let _ = forge;
}
