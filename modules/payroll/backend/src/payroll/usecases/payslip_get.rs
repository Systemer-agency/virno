//! `payroll.payslip.get {org, period, employee}`: an employee's payslip for a month (ст. 30 Закону
//! «Про оплату праці»: the pay components and the deductions).

use engine::prelude::*;
use engine::typed::Ref;
use engine::usecase::Access;

use crate::payroll::queries::payslip::payslip;

engine::input! {
    #[derive(Debug)]
    pub struct PayslipInput {
        org: ["required", "uuid"],
        period: ["required", "period"],
        employee: ["required", "uuid"],
    }
}

pub struct PayslipGet;

impl Query for PayslipGet {
    const NAME: &'static str = "payroll.payslip.get";
    /// The data of the report «Розрахунковий листок».
    const ACCESS: Access = Access::report_of("payroll.payslip");
    const DESCRIPTION: &'static str = "Розрахунковий листок працівника";
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = PayslipInput;
    type Output = ReportResult;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: PayslipInput, ctx: &engine::ReadCtx<'_>) -> Result<ReportResult> {
        payslip(ctx, &input.org, *input.period, Ref::new(*input.employee))
    }
}
