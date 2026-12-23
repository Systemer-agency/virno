//! Attributes of the movements of a costing pass: `{key: value}`, and where the goods of a transfer
//! went and came from (a warehouse of `stock`, or a place in another valued register).

use engine::prelude::*;
use engine::stock::TRANSFER_TO;

use crate::domain::costing::{StockKey, TRANSFER_FROM, place_of};

/// The attributes `{key: value}` of a movement.
pub(super) fn attr(key: &str, value: Value) -> Value {
    let mut a = Row::new();
    a.insert(key.to_string(), value);
    Value::Object(a)
}

/// The place of a key in the attributes of a transfer: the warehouse of `stock` between two
/// warehouses, else the place of the valued register (`{"register", "location"}`).
fn place_attr(from: &StockKey, to: &StockKey, key: &StockKey) -> Value {
    if from.is_stock() && to.is_stock() {
        // saturate: a location of ids always serializes; a key without a location attribute is null
        serde_json::to_value(key.location.values().first()).unwrap_or(Value::Null)
    } else {
        place_of(key)
    }
}

/// Attributes of a transfer's expense: where the goods went (a warehouse of `stock`, or a place in
/// another valued register).
pub(super) fn transfer_mark(from: &StockKey, to: &StockKey) -> Value {
    attr(TRANSFER_TO, place_attr(from, to, to))
}

/// Attributes of a transfer's receipt: where the goods came from.
pub(super) fn transfer_origin(from: &StockKey, to: &StockKey) -> Value {
    attr(TRANSFER_FROM, place_attr(from, to, from))
}
