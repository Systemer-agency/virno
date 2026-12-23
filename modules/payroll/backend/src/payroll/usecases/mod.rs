//! The JSON-RPC methods of the payroll area as use cases: `payroll.*`, the Дія Сіті requirements
//! `payroll.diiaCityCompliance.get` / `.set` / `.preview` and the tax debt mark
//! `payroll.diiaCityTaxDebt.set`.

mod bank_register_export;
mod calculate;
mod diia_city_compliance_get;
mod diia_city_compliance_preview;
mod diia_city_compliance_set;
mod diia_city_tax_debt_set;
mod employee_list;
mod headcount_get;
mod payroll_accrual_fill;
mod payslip_get;
mod preview;
mod salary_payment_fill;
pub(crate) mod vacation_balance_get;

pub use bank_register_export::{BankRegisterExport, BankRegisterExportInput};
pub use calculate::{Calculate, CalculateInput};
pub use diia_city_compliance_get::{ComplianceGetInput, DiiaCityComplianceGet};
pub use diia_city_compliance_preview::{CompliancePreviewInput, DiiaCityCompliancePreview};
pub use diia_city_compliance_set::{ComplianceSetInput, DiiaCityComplianceSet};
pub use diia_city_tax_debt_set::{DiiaCityTaxDebtSet, TaxDebtRecord, TaxDebtSetInput};
pub use employee_list::{EmployeeList, EmployeesInput};
pub use headcount_get::{HeadcountGet, HeadcountInput};
pub use payroll_accrual_fill::{PayrollAccrualFill, PayrollAccrualFillInput};
pub use payslip_get::{PayslipGet, PayslipInput};
pub use preview::{Preview, PreviewInput};
pub use salary_payment_fill::{SalaryPaymentFill, SalaryPaymentFillInput};
pub use vacation_balance_get::{VacationBalanceGet, VacationBalanceInput};

use engine::ModuleBuilder;

/// Registers `payroll.calculate`, `payroll.preview`, `payroll.employee.list`, `payroll.payslip.get`,
/// `payroll.headcount.get`, `payroll.vacationBalance.get`.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.usecase(Calculate);
    m.usecase(Preview);
    m.usecase(EmployeeList);
    m.usecase(PayslipGet);
    m.usecase(HeadcountGet);
    m.usecase(VacationBalanceGet);
}

/// Registers `payroll.diiaCityCompliance.get`, `payroll.diiaCityCompliance.set`, `payroll.salaryPayment.fill`
/// and `payroll.payrollAccrual.fill`:
/// after the methods `hr.*`, the order of `rpc.discover` the client and the snapshot know; then
/// `payroll.bankRegister.export`, `payroll.diiaCityCompliance.preview` and
/// `payroll.diiaCityTaxDebt.set`.
pub fn register_after_hr(m: &mut ModuleBuilder<'_>) {
    m.usecase(DiiaCityComplianceGet);
    m.usecase(DiiaCityComplianceSet);
    m.usecase(SalaryPaymentFill);
    m.usecase(PayrollAccrualFill);
    m.usecase(BankRegisterExport);
    m.usecase(DiiaCityCompliancePreview);
    m.usecase(DiiaCityTaxDebtSet);
}

#[cfg(test)]
mod tests {
    //! The typed outputs serialize to the JSON their schemas describe: the same keys in the same
    //! order.

    use engine::prelude::*;
    use schemars::generate::SchemaSettings;

    fn schema<T: schemars::JsonSchema>() -> Value {
        let schema = SchemaSettings::draft07()
            .into_generator()
            .into_root_schema_for::<T>();
        serde_json::to_value(schema).unwrap()
    }

    fn property_names<T: schemars::JsonSchema>() -> Vec<String> {
        schema::<T>()["properties"]
            .as_object()
            .expect("an object schema")
            .keys()
            .cloned()
            .collect()
    }

    fn keys(v: &impl serde::Serialize) -> Vec<String> {
        serde_json::to_value(v)
            .unwrap()
            .as_object()
            .expect("an object")
            .keys()
            .cloned()
            .collect()
    }

    use super::vacation_balance_get::VacationBalanceOut;
    use crate::hr::Headcount;
    use crate::payroll::queries::employees::EmployeeState;

    #[test]
    fn outputs_serialize_to_their_schemas() {
        let d = kernel::parse_date("2026-11-01").unwrap();
        let emp = EmployeeState {
            id: Id::new(),
            code: "0001".into(),
            name: "Іваненко І. І.".into(),
            rnokpp: "1234567890".into(),
            employed: true,
            hire_date: Some(d),
            dismissal_date: None,
            salary: Some(Amount::ZERO),
            work_rate: Some("1".into()),
            position: None,
            position_name: None,
        };
        assert_eq!(keys(&emp), property_names::<EmployeeState>());
        let headcount = Headcount {
            period: Period::of(d),
            average: kernel::AvgHeadcount::of(30, kernel::Days::new(30)).unwrap(),
            average_rounded: 1,
            on_last_day: 1,
            disabled: 0,
            employees: 1,
            gph: 0,
            staff_days: 30,
        };
        assert_eq!(keys(&headcount), property_names::<Headcount>());
        let balance = VacationBalanceOut {
            counted_days: 365,
            entitled: 24,
            used: 0,
            unused: 24,
        };
        assert_eq!(keys(&balance), property_names::<VacationBalanceOut>());
    }
}
