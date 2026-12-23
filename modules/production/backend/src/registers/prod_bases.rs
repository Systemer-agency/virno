//! Register `production.bases` «Бази розподілу витрат».

use engine::kinds::{Division, Item};
use engine::prelude::*;
use engine::typed::{Ref, RegisterRecord};

use crate::documents::allocation_base_input::BasePurpose;

/// Manual allocation bases.
pub const BASES: &str = BaseRecord::CODE;

/// A record of `production.bases`: a manual allocation base of a division (and its product) for a
/// purpose («Дані для розподілу витрат»).
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(code = "production.bases", label = "Бази розподілу витрат", turnover)]
pub struct BaseRecord {
    #[dim(label = "Підрозділ")]
    pub division: Option<Ref<Division>>,
    #[dim(label = "Продукт")]
    pub product: Option<Ref<Item>>,
    #[dim(label = "Призначення")]
    pub purpose: Option<BasePurpose>,
    #[resource(label = "Значення бази")]
    pub value: Qty,
}

pub fn def() -> RegisterDef {
    BaseRecord::register_def()
}
