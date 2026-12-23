//! Register `payroll.planned` (turnovers) — the planned accruals of the incentive orders that the
//! monthly payroll accrues («наказ → планове нарахування»).

use engine::kinds::Employee;
use engine::prelude::*;
use engine::typed::{Ref, RegisterRecord};

use super::DocId;
use crate::payroll::ACCRUAL_KIND;

pub const PLANNED_REGISTER: &str = "payroll.planned";

/// Turnover register `payroll.planned`: accruals planned by orders for a month.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = PLANNED_REGISTER,
    label = "Зарплата: планові нарахування за наказами",
    turnover
)]
pub struct PlannedMove {
    #[dim(label = "Працівник")]
    pub employee: Ref<Employee>,
    /// The accrual kind (the catalog `payroll.accrual_kind` of the payroll: its id).
    #[dim(label = "Вид нарахування", ctor = new(Some(ACCRUAL_KIND)))]
    pub kind: String,
    /// The field is `order`, not `source`, because a movement already has its `source` (primary /
    /// costing) in the report builder and in the movements of a document.
    #[dim(label = "Наказ")]
    pub order: DocId,
    #[resource(label = "Сума")]
    pub amount: Amount,
}

/// The definition of the register ([`PlannedMove`]).
pub fn def() -> RegisterDef {
    PlannedMove::register_def()
}
