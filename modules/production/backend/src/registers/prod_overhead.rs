//! Register `production.overhead` «Розподіл загальновиробничих витрат».

use engine::kinds::{Division, ExpenseItem, Item};
use engine::prelude::*;
use engine::typed::{Ref, RegisterRecord};

use crate::model::articles::Behavior;

/// Overhead allocation of the month by items of 91 (written by the level steps).
pub const OVERHEAD_CALC: &str = OverheadRecord::CODE;

/// A record of `production.overhead`: a division's item of 91 with its behaviour (НП(С)БО 16 п. 16:
/// variable and fixed overheads). It holds either the item's amount with its allocated and
/// unallocated parts, or the part allocated to a product with that product's base.
#[derive(RegisterRecord, Debug, Clone, PartialEq, Default)]
#[register(
    code = "production.overhead",
    label = "Розподіл загальновиробничих витрат",
    turnover
)]
pub struct OverheadRecord {
    #[dim(label = "Підрозділ")]
    pub division: Option<Ref<Division>>,
    #[dim(label = "Стаття ЗВВ")]
    pub article: Option<Ref<ExpenseItem>>,
    #[dim(label = "Поведінка")]
    pub behavior: Option<Behavior>,
    #[dim(label = "Продукт")]
    pub product: Option<Ref<Item>>,
    #[resource(label = "Сума ЗВВ")]
    pub amount: Amount,
    #[resource(label = "Розподілено")]
    pub allocated: Amount,
    #[resource(label = "Не розподілено (на собівартість реалізації)")]
    pub unallocated: Amount,
    #[resource(label = "База розподілу продукту")]
    pub base: Amount,
}

pub fn def() -> RegisterDef {
    OverheadRecord::register_def()
}
