//! The key of stock at cost: a place in a valued register × an item of an organization. The place
//! is the warehouse of `stock` (the analytics of the stock accounts by names and storage places,
//! Інструкція № 291, рах. 20, 22, 25–28), the counterparty × contract × kind of the goods at a
//! commission agent or a processor (субрах. 283, 206), or any location a module declares
//! ([`super::valued::ValuedRegister`]). The costing methods of НП(С)БО 9 п. 16 are applied per key.

use kernel::Id;

use super::register::STOCK;
use super::valued::{ValuedLayout, valued_register};
use crate::platform::app::App;
use crate::platform::document::{CostingRequest, Loc};
use crate::platform::ledger::calc::DimKey;

/// A costing key: the register, its location and the item (the organization is fixed per run). Keys
/// are ordered by register (the core's `stock` first, then the valued registers of the modules by
/// code), then by location, then by item: for `stock`, the warehouse and then the item. `stock`
/// goes first because the registers of the modules are valued from it (a transfer to an agent or a
/// processor issues from `stock` into `consignment.stock_at_agents`), so the order of the keys at
/// one moment is the same whatever the codes of the modules are.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct StockKey {
    /// The valued register (`stock`, `consignment.stock_at_agents`, …).
    pub register: &'static str,
    /// The values of its location dimensions.
    pub location: Loc,
    pub item: Id,
}

impl Ord for StockKey {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (
            self.register != STOCK,
            self.register,
            &self.location,
            &self.item,
        )
            .cmp(&(
                other.register != STOCK,
                other.register,
                &other.location,
                &other.item,
            ))
    }
}

impl PartialOrd for StockKey {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl StockKey {
    /// A key of `stock`: warehouse × item.
    pub fn new(
        warehouse: crate::typed::Ref<crate::kinds::Warehouse>,
        item: crate::typed::Ref<crate::kinds::Item>,
    ) -> Self {
        StockKey {
            register: STOCK,
            location: Loc::one(warehouse.id()),
            item: item.id(),
        }
    }

    /// A key of any valued register.
    pub fn at(register: &'static str, location: Loc, item: Id) -> Self {
        StockKey {
            register,
            location,
            item,
        }
    }

    /// The warehouse of a `stock` key.
    pub fn warehouse(&self) -> crate::error::Result<Option<Id>> {
        if self.register == STOCK {
            self.location.id()
        } else {
            Ok(None)
        }
    }

    /// Whether the key belongs to `stock`.
    pub fn is_stock(&self) -> bool {
        self.register == STOCK
    }

    /// The key of a dirty entry of a valued register (`[location…, item, batch]`); `None` for
    /// registers that are not valued and for incomplete keys.
    pub fn from_dims(app: &App, key: &DimKey) -> crate::error::Result<Option<StockKey>> {
        let Some(valued) = valued_register(app, &key.register) else {
            return Ok(None);
        };
        ValuedLayout::of(app, valued.register)?.key_of_dims(&key.dims)
    }

    /// The key a costing request writes off from (`None` when its register is not valued).
    pub fn of_request(app: &App, req: &CostingRequest) -> Option<StockKey> {
        let valued = valued_register(app, &req.register)?;
        Some(StockKey {
            register: valued.register,
            location: req.location.clone(),
            item: req.item,
        })
    }
}
