//! Register `production.orders` «Виробничі замовлення».

use engine::kinds::{Division, Item};
use engine::prelude::*;
use engine::typed::{Ref, RegisterRecord};

use super::prod_issues::ORDER_DIM;
use crate::documents::production_order::ProductionOrder;

/// Production orders (planned quantity).
pub const ORDERS: &str = OrderRecord::CODE;

/// A record of `production.orders`: the planned quantity of a product of an order.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(code = "production.orders", label = "Виробничі замовлення", turnover)]
pub struct OrderRecord {
    #[dim(label = "Замовлення", ctor = new(ORDER_DIM))]
    pub order: Option<Ref<ProductionOrder>>,
    #[dim(label = "Підрозділ")]
    pub division: Option<Ref<Division>>,
    #[dim(label = "Продукт")]
    pub product: Option<Ref<Item>>,
    #[resource(label = "Кількість за планом")]
    pub qty: Qty,
}

pub fn def() -> RegisterDef {
    OrderRecord::register_def()
}
