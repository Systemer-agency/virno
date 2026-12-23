//! «Зміна окладів» as a structure: the header [`SalaryChangeHeader`], the rows of the employees
//! [`SalaryChangeRow`], the totals [`SalaryChangeTotals`], and the parameters of «Заповнити»
//! [`SalaryChangeFillParams`] with their codes ([`FillScope`], [`FillMethod`], [`FillRounding`]).

use chrono::NaiveDate;
use engine::kinds::{Division, Employee};
use engine::meta::Condition;
use engine::people::position::Position;
use engine::prelude::*;
use engine::typed::{DocFields, DocTables, DocTotals, FieldEnum, Ref};
use kernel::Exact;
use kernel::Rounding;

use super::SalaryChange;
use crate::hr::model::choice::works_on;
use crate::hr::model::work_rate::WorkRate;

engine::typed_document!(SalaryChange => header = SalaryChangeHeader, tables = SalaryChangeTables, totals = SalaryChangeTotals);

/// The header of «Зміна окладів».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct SalaryChangeHeader {
    #[field(
        label = "Діє з",
        hint = "Може бути в минулому: різниця нарахується перерахунком",
        derived(crate::documents::follow::DOCUMENT_DATE_RULE, &["date"])
    )]
    pub effective_date: NaiveDate,
    #[field(
        label = "Підвищення окладів: місяць стає базовим для індексації",
        default_value(json!(false)),
        hint = "п. 5 Порядку № 1078"
    )]
    pub indexation_raise: bool,
    #[field(label = "Підстава", hint = "Рішення, колективний договір")]
    pub basis: Option<String>,
    /// ст. 103, ч. 3 ст. 32 КЗпП; ч. 2 ст. 3 Закону № 2136-IX: the day the employees were told of
    /// the change of the pay for the worse (the norm `hr.working_conditions_notice`).
    #[field(
        label = "Працівника повідомлено",
        hint = "Про зменшення окладу повідомляють не пізніш як за два місяці до запровадження (ст. 103, ч. 3 ст. 32 КЗпП); під час воєнного стану — не пізніше дня запровадження (ч. 2 ст. 3 Закону № 2136-IX)"
    )]
    pub notice_date: Option<NaiveDate>,
}

/// A row of «Працівники»: the new salary and rate of an employee.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct SalaryChangeRow {
    /// The employee of the row: a person of the order.
    #[field(
        label = "Працівник",
        party(role = EMPLOYEE),
        choice(works_on(
            SalaryChangeHeader::F.effective_date.name(),
            "на дату зміни окладу"
        ))
    )]
    pub employee: Ref<Employee>,
    #[field(label = "Оклад був", read_only, skip_on_tab)]
    pub old_salary: Option<Amount>,
    #[field(label = "Ставка була", read_only, skip_on_tab)]
    pub old_rate: Option<WorkRate>,
    #[field(label = "Новий оклад")]
    pub new_salary: Amount,
    #[field(label = "Нова ставка", hint = "Порожньо — без змін")]
    pub new_rate: Option<WorkRate>,
    #[field(label = "Зміна", read_only, skip_on_tab)]
    pub delta: Option<Amount>,
}

/// The table parts of «Зміна окладів».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct SalaryChangeTables {
    #[table(label = "Працівники")]
    pub rows: Vec<SalaryChangeRow>,
}

/// The totals of «Зміна окладів» (`fill`): the total change of the salaries in all rows.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct SalaryChangeTotals {
    #[field(no_meta, default)]
    pub total: Amount,
}

/// Whom «Заповнити» takes: the values of [`super::SCOPES`], in its order.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FillScope {
    #[value(code = "ALL", label = "Усі працівники")]
    All,
    #[value(code = "DIVISION", label = "Працівники підрозділу")]
    Division,
    #[value(code = "POSITION", label = "Працівники на посаді")]
    Position,
}

/// How the new salary is found: the values of [`super::METHODS`], in its order.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FillMethod {
    #[value(code = "PERCENT", label = "Підвищити на відсоток")]
    Percent,
    #[value(code = "AMOUNT", label = "Підвищити на суму")]
    Amount,
    #[value(code = "SET", label = "Встановити новий оклад")]
    Set,
}

/// The rounding of the new salary: the values of [`super::ROUNDINGS`], in its order.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FillRounding {
    #[value(code = "KOP", label = "До копійки")]
    Kopeck,
    #[value(code = "UAH", label = "До гривні")]
    Hryvnia,
    #[value(code = "TEN", label = "До 10 гривень")]
    TenHryvnias,
}

impl FillRounding {
    /// The rounding rule (half away from zero), one of the rules of [`kernel::Rounding`].
    pub fn rule(self) -> Rounding {
        match self {
            FillRounding::Kopeck => Rounding::Kopeck,
            FillRounding::Hryvnia => Rounding::Hryvnia,
            FillRounding::TenHryvnias => Rounding::TenHryvnias,
        }
    }
}

/// What «Заповнити» asks (the form sends the required `scope`, `method`,
/// `value`).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct SalaryChangeFillParams {
    #[field(label = "Охоплення", default_value(json!(FillScope::All.code())))]
    pub scope: FillScope,
    #[field(
        label = "Підрозділ",
        visible_when(Condition::field_in(Self::F.scope, &[FillScope::Division.code()])),
        required_when(Condition::field_in(Self::F.scope, &[FillScope::Division.code()]))
    )]
    pub division: Option<Ref<Division>>,
    #[field(
        label = "Посада",
        visible_when(Condition::field_in(Self::F.scope, &[FillScope::Position.code()])),
        required_when(Condition::field_in(Self::F.scope, &[FillScope::Position.code()]))
    )]
    pub position: Option<Ref<Position>>,
    #[field(label = "Спосіб", default_value(json!(FillMethod::Percent.code())))]
    pub method: FillMethod,
    /// A percent, an amount or a salary by the method: a free decimal of the command.
    #[field(
        label = "Значення",
        hint = "Відсоток (10 — на 10 %), сума підвищення або новий оклад, грн"
    )]
    pub value: Exact,
    #[field(label = "Округлення", default_value(json!(FillRounding::Kopeck.code())))]
    pub rounding: Option<FillRounding>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::FieldSet;

    #[test]
    fn the_fields_keep_their_names_and_the_codes() {
        assert_eq!(
            SalaryChangeHeader::key_list(),
            ["effectiveDate", "indexationRaise", "basis", "noticeDate"]
        );
        assert_eq!(
            SalaryChangeRow::key_list(),
            [
                "employee",
                "oldSalary",
                "oldRate",
                "newSalary",
                "newRate",
                "delta"
            ]
        );
        assert_eq!(
            SalaryChangeFillParams::key_list(),
            [
                "scope", "division", "position", "method", "value", "rounding"
            ]
        );
        assert_eq!(SalaryChangeTables::F.rows.name(), "rows");
        assert_eq!(FillScope::options(), super::super::SCOPES.to_vec());
        assert_eq!(FillMethod::options(), super::super::METHODS.to_vec());
        assert_eq!(FillRounding::options(), super::super::ROUNDINGS.to_vec());
    }
}
