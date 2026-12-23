//! «Штатний розпис» as a structure: the header [`StaffScheduleHeader`], the staff units
//! [`StaffUnitRow`], the totals and the parameter of «Заповнити». It is the single source of the
//! form's fields, of their typed reading and of the field identifiers. The units of a row are
//! [`StaffUnits`] (`super::StaffUnits`).

use chrono::NaiveDate;
use engine::kinds::Division;
use engine::people::position::Position;
use engine::prelude::*;
use engine::typed::{DocFields, DocTables, DocTotals, FieldEnum, Ref};
use kernel::Percent;

use super::{StaffSchedule, StaffUnits};

engine::typed_document!(
    StaffSchedule => header = StaffScheduleHeader,
    tables = StaffScheduleTables,
    totals = StaffScheduleTotals
);

/// «Вид» of a staff schedule: the values of [`super::KINDS`], in its order.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StaffScheduleKind {
    #[value(code = "FULL", label = "Затвердження штатного розпису")]
    Full,
    #[value(code = "CHANGE", label = "Зміни до штатного розпису")]
    Change,
}

/// The header of «Штатний розпис».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct StaffScheduleHeader {
    #[field(label = "Вид", default_value(json!(StaffScheduleKind::Full.code())))]
    pub kind: StaffScheduleKind,
    #[field(label = "Вводиться в дію з", derived(crate::documents::follow::DOCUMENT_DATE_RULE, &["date"]))]
    pub effective_date: NaiveDate,
    #[field(label = "Підстава", hint = "Наказ, рішення власника")]
    pub basis: Option<String>,
}

/// The table parts of «Штатний розпис».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct StaffScheduleTables {
    #[table(label = "Штатні одиниці")]
    pub units: Vec<StaffUnitRow>,
}

/// A row of «Штатні одиниці».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct StaffUnitRow {
    #[field(label = "Підрозділ")]
    pub division: Ref<Division>,
    #[field(label = "Посада")]
    pub position: Ref<Position>,
    /// Of the position card (`fill`).
    #[field(label = "Код КП", read_only, skip_on_tab)]
    pub classifier_code: Option<String>,
    #[field(label = "Штатних одиниць", hint = "Крок 0,25: 1, 1,5, 0,75")]
    pub units: StaffUnits,
    #[field(label = "Посадовий оклад")]
    pub salary: Amount,
    #[field(label = "Надбавки, грн")]
    pub allowance: Option<Amount>,
    /// A percent of the salary (no range: an allowance may exceed the salary).
    #[field(label = "Надбавки, %", ctor = decimal)]
    pub allowance_percent: Option<Percent>,
    #[field(label = "Фонд на місяць", read_only, skip_on_tab)]
    pub monthly_fund: Option<Amount>,
    #[field(label = "Примітка")]
    pub note: Option<String>,
}

/// The table totals: the units (a label of the form) and the monthly fund.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct StaffScheduleTotals {
    #[field(label = "Штатних одиниць")]
    pub units: Option<StaffUnits>,
    #[field(no_meta)]
    pub total: Option<Amount>,
}

/// Where «Заповнити» takes the rows from: the values of [`super::SOURCES`].
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FillSource {
    #[value(
        code = "EMPLOYEES",
        label = "За розстановкою працівників",
        hint = "Посади працюючих на дату введення: сума ставок, найбільший оклад"
    )]
    Employees,
    #[value(
        code = "PREVIOUS",
        label = "Копія чинного штатного розпису",
        hint = "Рядки розпису, чинного напередодні дати введення"
    )]
    Previous,
}

/// The parameters of «Заповнити» (the form sends the source).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct FillParams {
    #[field(label = "Джерело", default_value(json!(FillSource::Employees.code())))]
    pub source: FillSource,
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::FieldSet;

    #[test]
    fn the_fields_keep_their_names() {
        assert_eq!(
            StaffScheduleHeader::key_list(),
            ["kind", "effectiveDate", "basis"]
        );
        assert_eq!(StaffScheduleTables::F.units.name(), super::super::T_UNITS);
        assert_eq!(
            StaffUnitRow::key_list(),
            [
                "division",
                "position",
                "classifierCode",
                "units",
                "salary",
                "allowance",
                "allowancePercent",
                "monthlyFund",
                "note"
            ]
        );
    }
}
