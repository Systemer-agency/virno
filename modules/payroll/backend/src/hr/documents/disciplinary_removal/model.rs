//! «Зняття дисциплінарного стягнення» as a structure:
//! the header [`DisciplinaryRemovalHeader`].

use engine::kinds::Employee;
use engine::links::Corrects;
use engine::prelude::*;
use engine::typed::{DocFields, Link, Ref};

use super::DisciplinaryRemoval;
use crate::hr::documents::common::{PersonFields, STATUS_PARAM};
use crate::hr::documents::disciplinary_action::{DisciplinaryAction, employee_on_doc_date};

engine::typed_document!(DisciplinaryRemoval => header = DisciplinaryRemovalHeader);

/// The header of «Зняття дисциплінарного стягнення».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct DisciplinaryRemovalHeader {
    /// The employee whose action is removed: the main person of the order.
    #[field(label = "Працівник", party(role = EMPLOYEE), choice(employee_on_doc_date()))]
    pub employee: Ref<Employee>,
    #[field(
        label = "Стягнення",
        choice(
            ChoiceParam::field(PersonFields::F.employee.name(), Self::F.employee)
                .message("{value} застосовано до іншого працівника")
        ),
        choice(ChoiceParam::values(STATUS_PARAM, &[DocStatus::Posted.code()]).message("{value} не проведено"))
    )]
    pub action: Link<Corrects, DisciplinaryAction>,
    #[field(
        label = "Підстава (клопотання, подання)",
        ctor = text,
        hint = "ч. 2 ст. 151 КЗпП: працівник не допустив нового порушення і проявив себе як сумлінний"
    )]
    pub basis: String,
    #[field(
        label = "Стягнення",
        ctor = text,
        read_only,
        computed,
        hint = "Заповнюється з наказу про стягнення: номер, дата, вид і проступок"
    )]
    pub action_info: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::FieldSet;

    #[test]
    fn the_fields_keep_their_names() {
        assert_eq!(
            DisciplinaryRemovalHeader::key_list(),
            ["employee", "action", "basis", "actionInfo"]
        );
    }
}
