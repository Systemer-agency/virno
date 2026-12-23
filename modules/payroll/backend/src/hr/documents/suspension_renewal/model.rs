//! «Відновлення дії трудового договору» as a structure:
//! the header [`SuspensionRenewalHeader`].

use chrono::NaiveDate;
use engine::kinds::Employee;
use engine::links::Continues;
use engine::prelude::*;
use engine::typed::{DocFields, Link, Ref};

use super::SuspensionRenewal;
use crate::hr::documents::common::{PersonFields, STATUS_PARAM, employed_on_doc_date};
use crate::hr::documents::suspension::Suspension;

engine::typed_document!(SuspensionRenewal => header = SuspensionRenewalHeader);

/// The header of «Відновлення дії трудового договору».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct SuspensionRenewalHeader {
    /// The employee whose contract resumes: the main person of the order.
    #[field(
        label = "Працівник",
        party(role = EMPLOYEE),
        choice(employed_on_doc_date(
            "Працівник «{value}» не працює в організації на дату наказу"
        ))
    )]
    pub employee: Ref<Employee>,
    /// The suspension order whose term the resumption cuts short.
    #[field(
        label = "Наказ про призупинення",
        choice(
            ChoiceParam::field(PersonFields::F.employee.name(), Self::F.employee)
                .message("{value} стосується іншого працівника")
        ),
        choice(ChoiceParam::values(STATUS_PARAM, &[DocStatus::Posted.code()]).message("{value} не проведено"))
    )]
    pub suspension: Link<Continues, Suspension>,
    /// The first day of the work: the suspension ends the day before.
    #[field(
        label = "Дата відновлення",
        hint = "Перший день роботи: з цього дня дія трудового договору відновлюється в повному обсязі (абз. 8 ч. 1 ст. 13 Закону № 2136-IX), призупинення закінчується напередодні"
    )]
    pub resume_date: NaiveDate,
    /// The day the employee was notified to return to work (абз. 5 ч. 1 ст. 13 Закону № 2136-IX).
    #[field(
        label = "Працівника повідомлено",
        hint = "Коли працівника повідомлено про необхідність стати до роботи. Не пізніше ніж за 14 календарних днів до відновлення (абз. 5 ч. 1 ст. 13 Закону № 2136-IX у ред. Закону № 4412-IX; з 19.07.2022 до 13.06.2025 — за 10 днів)"
    )]
    pub notice_date: Option<NaiveDate>,
    #[field(
        label = "Спосіб повідомлення",
        ctor = text,
        hint = "Як повідомлено працівника: спосіб обміну інформацією з наказу про призупинення (ч. 2 ст. 13 Закону № 2136-IX)"
    )]
    pub notice_way: Option<String>,
    #[field(label = "Документ-підстава")]
    pub basis: Option<String>,
    /// The suspension order's number, date and term, for the form.
    #[field(
        label = "Призупинення",
        ctor = text,
        read_only,
        computed,
        hint = "Заповнюється з наказу про призупинення: номер, дата і строк"
    )]
    pub suspension_info: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::FieldSet;

    #[test]
    fn the_fields_keep_their_names() {
        assert_eq!(
            SuspensionRenewalHeader::key_list(),
            [
                "employee",
                "suspension",
                "resumeDate",
                "noticeDate",
                "noticeWay",
                "basis",
                "suspensionInfo"
            ]
        );
    }
}
