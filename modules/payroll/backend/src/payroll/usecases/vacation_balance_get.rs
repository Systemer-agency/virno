//! `payroll.vacationBalance.get {org, employee, date}`: an employee's annual main vacation balance
//! on a date: days counted for the vacation, entitled, used and unused days (ст. 6, 9 Закону «Про
//! відпустки»). The dismissal form proposes the unused days for the compensation.

use engine::prelude::*;
use engine::usecase::Access;
use schemars::JsonSchema;
use serde::Serialize;

use crate::hr::Employee;
use crate::hr::Timeline;
use crate::payroll::calc::Env;
use crate::payroll::closing::payroll_vacation_reserve::vacation_balance;

engine::input! {
    #[derive(Debug)]
    pub struct VacationBalanceInput {
        org: ["required", "uuid"],
        employee: ["required", "uuid"],
        date: ["required", "date"],
    }
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "PayrollVacationBalance")]
pub struct VacationBalanceOut {
    pub counted_days: i64,
    pub entitled: i64,
    pub used: i64,
    pub unused: i64,
}

pub struct VacationBalanceGet;

impl Query for VacationBalanceGet {
    const NAME: &'static str = "payroll.vacationBalance.get";
    /// The data of the report «Залишки відпусток».
    const ACCESS: Access = Access::report_of("payroll.vacation_balances");
    const DESCRIPTION: &'static str = "Залишок щорічної основної відпустки працівника на дату: днів стажу для відпустки, належить, використано, не використано";
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("employee", "Працівник"), ("date", "Дата")];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = VacationBalanceInput;
    type Output = VacationBalanceOut;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: VacationBalanceInput,
        ctx: &engine::ReadCtx<'_>,
    ) -> Result<VacationBalanceOut> {
        let emp = Employee::load(ctx, &input.employee)
            .map_err(|_| Error::field("employee", "Працівника не знайдено"))?;
        if emp.org != Some(*input.org) {
            return Err(Error::field(
                "employee",
                "Працівник належить іншій організації",
            ));
        }
        // The Закон «Про відпустки» is of employees; the report leaves out the contractors too.
        if emp.employment.is_contractor() {
            return Ok(VacationBalanceOut {
                counted_days: 0,
                entitled: 0,
                used: 0,
                unused: 0,
            });
        }
        let env = Env::load(ctx, *input.org)?;
        let tl = Timeline::load(ctx, &input.org, &emp)?;
        let b = vacation_balance(&env, &emp, &tl, *input.date)?;
        Ok(VacationBalanceOut {
            counted_days: b.counted_days,
            entitled: b.entitled,
            used: b.used,
            unused: b.unused,
        })
    }
}
