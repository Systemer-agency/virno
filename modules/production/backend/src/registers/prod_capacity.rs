//! Register `production.capacity` «Потужність підрозділів».

use engine::kinds::Division;
use engine::prelude::*;
use engine::typed::{Ref, RegisterRecord};

use crate::model::divisions::CapacityMeasure;

/// Actual and normal capacity of the month (written by the level steps).
pub const CAPACITY: &str = CapacityRecord::CODE;

/// A record of `production.capacity`: the actual and the normal capacity of a division in the month,
/// in units of its measure (two decimals, `domain::calc::Capacity::stored`).
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "production.capacity",
    label = "Потужність підрозділів",
    turnover
)]
pub struct CapacityRecord {
    #[dim(label = "Підрозділ")]
    pub division: Option<Ref<Division>>,
    #[dim(label = "Вимірник потужності")]
    pub measure: Option<CapacityMeasure>,
    #[resource(label = "Фактична потужність")]
    pub actual: Amount,
    #[resource(label = "Нормальна потужність")]
    pub normal: Amount,
}

pub fn def() -> RegisterDef {
    CapacityRecord::register_def()
}
