//! «Призупинення дії трудового договору» as a structure: the header [`SuspensionHeader`] and the
//! initiative [`SuspensionInitiative`]. The kind of the event is the type itself (the call-up for
//! the military service is `hr.military_call_up`).

use chrono::NaiveDate;
use engine::kinds::Employee;
use engine::typed::{DocFields, FieldEnum, Ref};
use kernel::Days;

use super::Suspension;
use crate::hr::model::choice::works_on;

engine::typed_document!(Suspension => header = SuspensionHeader);

/// Who initiates the suspension (абз. 3 ч. 1 ст. 13 Закону № 2136-IX: «за ініціативи однієї із
/// сторін»).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SuspensionInitiative {
    #[value(code = "EMPLOYER", label = "Роботодавець")]
    Employer,
    #[value(code = "EMPLOYEE", label = "Працівник")]
    Employee,
}

/// The header of «Призупинення дії трудового договору».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct SuspensionHeader {
    /// The employee: the main person of the order.
    #[field(
        key,
        label = "Працівник",
        party(role = EMPLOYEE),
        choice(works_on(Self::F.start_date.name(), "на дату початку"))
    )]
    pub employee: Ref<Employee>,
    #[field(label = "Дата початку", derived(crate::documents::follow::DOCUMENT_DATE_RULE, &["date"]))]
    pub start_date: NaiveDate,
    /// The term of the suspension the order names (ч. 2 ст. 13 Закону № 2136-IX).
    #[field(
        label = "Дата закінчення",
        key,
        hint = "Строк призупинення, зазначений у наказі. Не пізніше останнього дня воєнного стану (абз. 4 ч. 1 ст. 13 Закону № 2136-IX)"
    )]
    pub end_date: NaiveDate,
    #[field(
        label = "Ініціатива",
        facet = "Строки",
        hint = "З чиєї ініціативи призупинено дію договору. Призупинення з ініціативи однієї сторони обмежено сукупним строком під час воєнного стану (абз. 3 ч. 1 ст. 13 Закону № 2136-IX у ред. Закону № 4412-IX); поле обов'язкове, коли межа діє"
    )]
    pub initiative: Option<SuspensionInitiative>,
    #[field(
        label = "Продовжено за згодою сторін",
        facet = "Строки",
        hint = "Сторони погодили строк понад межу днів з ініціативи однієї сторони, але не довше ніж до дня припинення воєнного стану (абз. 4 ч. 1 ст. 13 Закону № 2136-IX): межа до наказу не застосовується"
    )]
    pub agreement_extended: bool,
    #[field(label = "Документ угоди сторін", facet = "Строки")]
    pub agreement_basis: Option<String>,
    #[field(
        label = "Причини призупинення",
        facet = "Підстава",
        ctor = text,
        hint = "Зокрема, чому обидві сторони не можуть виконувати свої обов'язки (ч. 2 ст. 13 Закону № 2136-IX; обов'язково в наказах за редакцією Закону № 2352-IX)"
    )]
    pub reasons: Option<String>,
    #[field(
        label = "Спосіб обміну інформацією",
        facet = "Підстава",
        ctor = text,
        hint = "Як роботодавець і працівник обмінюються інформацією під час призупинення (ч. 2 ст. 13 Закону № 2136-IX; обов'язково в наказах за редакцією Закону № 2352-IX)"
    )]
    pub communication: Option<String>,
    #[field(
        label = "Умови відновлення дії договору",
        facet = "Підстава",
        ctor = text,
        hint = "Обов'язково в наказах за редакцією Закону № 2352-IX (ч. 2 ст. 13 Закону № 2136-IX)"
    )]
    pub resume_conditions: Option<String>,
    #[field(label = "Документ-підстава", facet = "Підстава")]
    pub basis: Option<String>,
    /// Days used by the employee's earlier orders on the initiative of one party
    /// ([`super::term::Term::used`]).
    #[field(
        label = "Використано днів з ініціативи однієї сторони",
        facet = "Строки",
        read_only,
        hint = "Рахується: календарні дні попередніх наказів працівника з ініціативи однієї сторони без згоди сторін"
    )]
    pub used_days: Option<Days>,
    /// The last day of the suspension under the law ([`super::term::Term::end`]).
    #[field(
        label = "Діє по (за законом)",
        facet = "Строки",
        read_only,
        hint = "Рахується: наказ із довшим строком, ніж дозволяє межа днів з ініціативи однієї сторони, утрачає чинність наступного дня після її останнього дня (абз. 2 ч. 2 ст. 13 Закону № 2136-IX), з цього дня дія договору відновлюється"
    )]
    pub effective_end: Option<NaiveDate>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::FieldSet;

    #[test]
    fn the_fields_keep_their_names_and_the_initiatives_their_codes() {
        assert_eq!(
            SuspensionHeader::key_list(),
            [
                "employee",
                "startDate",
                "endDate",
                "initiative",
                "agreementExtended",
                "agreementBasis",
                "reasons",
                "communication",
                "resumeConditions",
                "basis",
                "usedDays",
                "effectiveEnd"
            ]
        );
        assert_eq!(
            SuspensionInitiative::options(),
            [("EMPLOYER", "Роботодавець"), ("EMPLOYEE", "Працівник")].to_vec()
        );
    }
}
