//! «Бронювання працівника» as a structure: the header [`ReservationHeader`] and the state of the
//! reservation [`ReservationStatus`].

use chrono::NaiveDate;
use engine::kinds::Employee;
use engine::meta::Condition;
use engine::prelude::*;
use engine::typed::{DocFields, FieldEnum, Ref};

use super::Reservation;
use crate::hr::documents::common::employed_on_doc_date;
use crate::hr::model::catalogs::critical_decision::CriticalDecision;
use crate::hr::model::catalogs::employee::{EmployeeJob, RESERVABLE_EMPLOYMENT};

engine::typed_document!(Reservation => header = ReservationHeader);

/// The message for a person who may not be reserved ([`RESERVABLE_EMPLOYMENT`]).
const RESERVABLE_MESSAGE: &str = "«{value}» працює за цивільно-правовим договором: бронюють військовозобов'язаних працівників підприємства (Порядок бронювання, постанова КМУ № 76)";

/// The state of a reservation: the values of [`super::RESERVATION_STATUSES`], in its order.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReservationStatus {
    #[value(code = "SUBMITTED", label = "Подано")]
    Submitted,
    #[value(code = "GRANTED", label = "Заброньовано")]
    Granted,
    #[value(code = "CANCELLED", label = "Анульовано")]
    Cancelled,
}

/// What the term of the deferment is based on (п. 3 Порядку бронювання № 76): the decision on the
/// criticality, or 45 days from the labour contract for an employee of абз. 2 п. 4 ч. 1 ст. 25
/// Закону «Про мобілізаційну підготовку та мобілізацію».
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReservationTermBasis {
    #[value(code = "DECISION", label = "За видом рішення про критичність")]
    Decision,
    #[value(
        code = "NEW_HIRE",
        label = "45 днів з дня трудового договору (абз. 2 п. 4 ч. 1 ст. 25 Закону про мобілізацію)"
    )]
    NewHire,
}

/// The header of «Бронювання працівника».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ReservationHeader {
    /// The reserved employee: the main person of the document.
    #[field(
        label = "Працівник",
        party(role = EMPLOYEE),
        // A civil-law contractor is not reserved. This is said first, because whether such a person
        // «works» on the date does not matter.
        choice(
            ChoiceParam::values(EmployeeJob::F.employment_type.name(), RESERVABLE_EMPLOYMENT)
                .message(RESERVABLE_MESSAGE)
        ),
        choice(employed_on_doc_date(
            "Працівник «{value}» не працює в організації на дату документа"
        ))
    )]
    pub employee: Ref<Employee>,
    #[field(
        label = "Рішення про критичність",
        hint = "Рішення органу про визнання підприємства критично важливим"
    )]
    pub decision: Option<Ref<CriticalDecision>>,
    #[field(label = "Номер запиту / рішення про бронювання (Дія)")]
    pub request_number: Option<String>,
    #[field(
        label = "Стан",
        default_value(json!(ReservationStatus::Granted.code())),
        outcomes(&[
            (ReservationStatus::Submitted.code(), ValueOutcome::Pending),
            (ReservationStatus::Granted.code(), ValueOutcome::Done),
            (ReservationStatus::Cancelled.code(), ValueOutcome::Neutral),
        ])
    )]
    pub status: ReservationStatus,
    #[field(
        label = "Відстрочка до",
        visible_when(
            Condition::field_in(Self::F.status,
            &[ReservationStatus::Submitted.code(), ReservationStatus::Granted.code()])
        )
    )]
    pub valid_to: Option<NaiveDate>,
    /// Blank in older documents, which means by the decision.
    #[field(
        label = "Підстава строку",
        default_value(json!(ReservationTermBasis::Decision.code())),
        hint = "45 днів з дня укладення трудового договору — для працівника критично важливого підприємства оборонно-промислового комплексу, у якого немає чи неналежно оформлено військово-облікові документи, який не на обліку, не уточнив персональні дані або перебуває в розшуку (абз. 2 п. 4 ч. 1 ст. 25 Закону про мобілізацію, абз. 10 п. 3 Порядку бронювання; з 09.12.2025); таке бронювання — не більше одного разу на календарний рік",
        visible_when(
            Condition::field_in(Self::F.status,
            &[ReservationStatus::Submitted.code(), ReservationStatus::Granted.code()])
        )
    )]
    pub term_basis: Option<ReservationTermBasis>,
    #[field(
        label = "Причина анулювання",
        visible_when(Condition::field_in(Self::F.status, &[ReservationStatus::Cancelled.code()]))
    )]
    pub cancel_reason: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::FieldSet;

    #[test]
    fn the_fields_keep_their_names_and_the_states_their_codes() {
        assert_eq!(
            ReservationHeader::key_list(),
            [
                "employee",
                "decision",
                "requestNumber",
                "status",
                "validTo",
                "termBasis",
                "cancelReason"
            ]
        );
        assert_eq!(
            ReservationStatus::options(),
            super::super::RESERVATION_STATUSES.to_vec()
        );
    }
}
