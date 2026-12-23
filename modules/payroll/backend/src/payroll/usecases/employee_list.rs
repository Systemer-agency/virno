//! `payroll.employee.list {org, date?}`: an organization's employees with their employment state on
//! a date, according to HR orders (hire, transfer, dismissal).

use engine::access::CatAction;
use engine::prelude::*;
use engine::usecase::Access;

use crate::payroll::queries::employees::{EmployeeState, employees};

engine::input! {
    #[derive(Debug)]
    pub struct EmployeesInput {
        org: ["required", "uuid"],
        date: "date",
    }
}

pub struct EmployeeList;

impl Query for EmployeeList {
    const NAME: &'static str = "payroll.employee.list";
    /// Employees' personal data: access to the card comes from «Кадри» and «Зарплата», not from
    /// «Довідники».
    const ACCESS: Access = Access::cat::<engine::kinds::Employee>(CatAction::Read);
    const DESCRIPTION: &'static str =
        "Працівники організації зі станом на дату (за кадровими наказами)";
    const LABELS: &'static [(&'static str, &'static str)] = &[("date", "Дата стану")];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = EmployeesInput;
    type Output = Vec<EmployeeState>;
    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: EmployeesInput,
        ctx: &engine::ReadCtx<'_>,
    ) -> Result<Vec<EmployeeState>> {
        employees(ctx, &input.org, input.date.map(Valid::into_inner))
    }
}
