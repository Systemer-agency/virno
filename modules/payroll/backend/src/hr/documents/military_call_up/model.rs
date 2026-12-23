//! «Призов на військову службу» as a structure: the header [`MilitaryCallUpHeader`] and its event
//! [`CallUpEvent`].

use chrono::NaiveDate;
use engine::kinds::Employee;
use engine::meta::Condition;
use engine::prelude::*;
use engine::typed::{DocFields, FieldEnum, Ref};

use super::MilitaryCallUp;
use crate::hr::model::choice::works_on;

engine::typed_document!(MilitaryCallUp => header = MilitaryCallUpHeader);

/// The event of the order: the call-up keeps the job (ч. 3 ст. 119 КЗпП), the return ends an
/// open call-up.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CallUpEvent {
    #[value(
        code = "CALL_UP",
        label = "Призов на військову службу (збереження місця роботи і посади)"
    )]
    CallUp,
    #[value(
        code = "RETURN",
        label = "Повернення до роботи після військової служби"
    )]
    Return,
}

/// The kind of military service (ч. 3 ст. 119 КЗпП, ч. 2 ст. 24 Закону «Про відпустки»), which the
/// order names. Every kind keeps the job and gives the compensation of ч. 2 ст. 24.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ServiceKind {
    #[value(
        code = "MOBILIZATION",
        label = "Військова служба за призовом під час мобілізації, на особливий період"
    )]
    Mobilization,
    #[value(code = "CONSCRIPT", label = "Строкова військова служба")]
    Conscript,
    #[value(
        code = "OFFICER",
        label = "Військова служба за призовом осіб офіцерського складу"
    )]
    Officer,
    #[value(
        code = "RESERVIST",
        label = "Військова служба за призовом осіб із числа резервістів в особливий період"
    )]
    Reservist,
    #[value(code = "CONTRACT", label = "Військова служба за контрактом")]
    Contract,
}

/// The header of «Призов на військову службу».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct MilitaryCallUpHeader {
    /// The employee: the main person of the order.
    #[field(
        key,
        label = "Працівник",
        party(role = EMPLOYEE),
        choice(works_on(Self::F.start_date.name(), "на дату початку"))
    )]
    pub employee: Ref<Employee>,
    #[field(
        label = "Подія",
        default_value(json!(CallUpEvent::CallUp.code()))
    )]
    pub event: CallUpEvent,
    #[field(
        label = "Вид військової служби",
        visible_when(Condition::field_in(Self::F.event, &[CallUpEvent::CallUp.code()])),
        hint = "Вид служби за ч. 3 ст. 119 КЗпП і ч. 2 ст. 24 Закону «Про відпустки»; для кожного зберігаються місце роботи і посада, і за заявою виплачується компенсація невикористаної відпустки (документ «Компенсація відпустки»)"
    )]
    pub service_kind: Option<ServiceKind>,
    #[field(
        label = "Дата початку",
        hint = "Для призову — перший день військової служби; для повернення — перший робочий день після неї",
        derived(crate::documents::follow::DOCUMENT_DATE_RULE, &["date"])
    )]
    pub start_date: NaiveDate,
    #[field(
        label = "Дата закінчення",
        key,
        visible_when(Condition::field_in(Self::F.event, &[CallUpEvent::CallUp.code()])),
        hint = "Зазвичай порожньо: місце роботи і посада зберігаються до закінчення особливого періоду або до звільнення з військової служби (ч. 3 ст. 119 КЗпП). Повернення оформіть цим самим документом з подією «Повернення до роботи після військової служби»"
    )]
    pub end_date: Option<NaiveDate>,
    #[field(label = "Документ-підстава (повістка ТЦК, військовий квиток)")]
    pub basis: Option<String>,
    #[field(
        label = "ТЦК та СП",
        visible_when(Condition::field_in(Self::F.event, &[CallUpEvent::CallUp.code()]))
    )]
    pub tck: Option<String>,
    /// The last day the average earnings are kept (ч. 3 ст. 119 КЗпП before Закон № 2352-IX):
    /// filled from the norm `hr.military_service_keeps_average`, empty when the norm keeps none
    /// on the start date.
    #[field(
        label = "Середній заробіток зберігається по",
        read_only,
        visible_when(Condition::field_in(Self::F.event, &[CallUpEvent::CallUp.code()])),
        hint = "Рахується за нормою «Призваному на військову службу зберігається середній заробіток»: до Закону № 2352-IX за призваним зберігався й середній заробіток (ч. 3 ст. 119 КЗпП), відтоді — лише місце роботи і посада, і поле порожнє"
    )]
    pub average_kept_until: Option<NaiveDate>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::FieldSet;

    #[test]
    fn the_fields_keep_their_names_and_the_events_their_codes() {
        assert_eq!(
            MilitaryCallUpHeader::key_list(),
            [
                "employee",
                "event",
                "serviceKind",
                "startDate",
                "endDate",
                "basis",
                "tck",
                "averageKeptUntil"
            ]
        );
        // The staffing port reads the call-ups by this code (`crate::hr::ports::staffing`).
        assert_eq!(CallUpEvent::CallUp.code(), "CALL_UP");
        assert_eq!(CallUpEvent::Return.code(), "RETURN");
    }
}
