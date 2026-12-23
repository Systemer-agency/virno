//! Register `production.wip` «Незавершене виробництво за описами».

use engine::kinds::{Division, Item};
use engine::prelude::*;
use engine::typed::{Ref, RegisterRecord};

/// Work in progress of the counts.
pub const WIP: &str = WipRecord::CODE;

/// A record of `production.wip`: a division's product in progress as recorded by a count: the
/// quantity, the degree of completion and the cost of the raw materials in it.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "production.wip",
    label = "Незавершене виробництво за описами",
    turnover
)]
pub struct WipRecord {
    #[dim(label = "Підрозділ")]
    pub division: Option<Ref<Division>>,
    #[dim(label = "Продукт")]
    pub product: Option<Ref<Item>>,
    #[resource(label = "Кількість")]
    pub qty: Qty,
    /// Stored in basis points (5 000 = 50 %), shown as a percent (once the movements showed
    /// «Ступінь готовності, % × 100» 5000).
    #[resource(label = "Ступінь готовності", basis_points)]
    pub completion_bp: i64,
    #[resource(label = "Вартість сировини в обробці")]
    pub materials_amount: Amount,
}

pub fn def() -> RegisterDef {
    WipRecord::register_def()
}
