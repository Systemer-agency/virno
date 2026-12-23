//! «Введення залишків відпусток» as a structure: the rows of the balances [`VacationOpeningRow`].

use chrono::NaiveDate;
use engine::kinds::Employee;
use engine::prelude::*;
use engine::typed::{DocFields, DocTables, NoFields, Ref};
use kernel::FractionalDays;

use super::VacationOpening;
use crate::hr::model::choice::worked_in_month;
use crate::hr::queries::vacation_rights::BALANCE_KINDS;

engine::typed_document!(VacationOpening => header = NoFields, tables = VacationOpeningTables);

/// A row of «Залишки»: the unused days of a kind of vacation of a working year.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct VacationOpeningRow {
    /// The employee whose balance the row holds, one of the people in the document.
    #[field(label = "Працівник", party(role = EMPLOYEE), choice(worked_in_month()))]
    pub employee: Ref<Employee>,
    /// A code of the balance kinds of the vacation rights (from `BALANCE_KINDS`, the list in
    /// `crate::hr::queries::vacation_rights`).
    #[field(
        label = "Вид відпустки",
        ctor = enumeration(BALANCE_KINDS),
        default_value(json!("ANNUAL"))
    )]
    pub kind: String,
    #[field(
        label = "Робочий рік з",
        hint = "Дата початку робочого року, за який залишок"
    )]
    pub work_year: NaiveDate,
    /// Calendar days with up to two decimals: positive is a balance, negative is days given ahead
    /// (a free decimal of the vacation rights).
    #[field(label = "Днів", hint = "Додатне — залишок, від'ємне — надано авансом")]
    pub days: FractionalDays,
    #[field(label = "Примітка")]
    pub note: Option<String>,
}

/// The table parts of «Введення залишків відпусток».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct VacationOpeningTables {
    #[table(label = "Залишки")]
    pub rows: Vec<VacationOpeningRow>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::FieldSet;

    #[test]
    fn the_fields_keep_their_names() {
        assert_eq!(
            VacationOpeningRow::key_list(),
            ["employee", "kind", "workYear", "days", "note"]
        );
        assert_eq!(VacationOpeningTables::F.rows.name(), "rows");
    }
}
