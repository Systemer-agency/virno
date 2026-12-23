//! «Кадрове переведення» as a structure: the header [`HrTransferHeader`] is the single source of
//! the form's fields, of their typed reading in posting, checks and the print form, and of the
//! field identifiers. The kind of the transfer is [`TransferKind`].

use chrono::NaiveDate;
use engine::analytics::CostAddress;
use engine::kinds::Employee;
use engine::prelude::*;
use engine::typed::{DocFields, FieldEnum, Ref};

use super::HrTransfer;
use crate::hr::documents::common::{SCHEDULE_HINT, TermsFields};
use crate::hr::model::catalogs::employee::wage_address;
use crate::hr::model::catalogs::work_schedule::WorkSchedule;
use crate::hr::model::choice::works_on;

engine::typed_document!(HrTransfer => header = HrTransferHeader);

/// The transfer kind: the values of [`super::TRANSFER_KINDS`], in the same order. A blank kind is a
/// transfer ([`TransferKind::or_default`]).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransferKind {
    #[value(
        code = "TRANSFER",
        label = "Переведення на іншу посаду (ч. 1 ст. 32 КЗпП)"
    )]
    Transfer,
    #[value(
        code = "MOVE",
        label = "Переміщення без зміни трудової функції (ч. 2 ст. 32 КЗпП)"
    )]
    Move,
    #[value(code = "TEMP", label = "Тимчасове переведення (ст. 33, 34 КЗпП)")]
    Temp,
    #[value(
        code = "CONDITIONS",
        label = "Зміна істотних умов праці (ч. 3 ст. 32 КЗпП)"
    )]
    Conditions,
    #[value(code = "SALARY_CHANGE", label = "Зміна окладу або ставки")]
    SalaryChange,
}

impl TransferKind {
    /// The kind of a stored transfer: a blank one is a transfer to another position.
    pub fn or_default(kind: Option<TransferKind>) -> TransferKind {
        // saturate: the default choice of the field when it is not set (the default of its declaration)
        kind.unwrap_or(TransferKind::Transfer)
    }

    /// A transfer to another work (temporary too): the staffing table is checked and the
    /// consent of the employee is needed (ч. 1 ст. 32, ст. 33 КЗпП).
    pub fn changes_work(self) -> bool {
        match self {
            TransferKind::Transfer | TransferKind::Temp => true,
            TransferKind::Move | TransferKind::Conditions | TransferKind::SalaryChange => false,
        }
    }
}

/// The hint of «Підвищення окладу» (п. 5 Порядку № 1078).
const INDEXATION_RAISE_HINT: &str = "п. 5 Порядку № 1078: підвищення окладу на тій самій посаді робить місяць базовим і без позначки; позначка потрібна для переведення на іншу посаду. Якщо підвищення менше суми індексації — нараховується фіксована величина";

/// «Рахунок витрат зарплати» of the transfer: the cost address of the employee's wages from «Діє
/// з». П(С)БО 16 п. 18 (адміністративні витрати — утримання загальногосподарського персоналу),
/// п. 19 (витрати на збут — оплата праці працівників підрозділів, що забезпечують збут); Інструкція
/// № 291, рах. 23, 91, 92, 93. The account is filled with the one in force (from the previous
/// transfer, else the card); a division with «Рахунок витрат за замовчуванням» proposes its own.
/// The values it leaves blank are the card's.
fn transfer_wage_address(f: FieldMeta) -> FieldMeta {
    wage_address(
        f,
        "З дати «Діє з» зарплата і ЄСВ працівника йдуть на цей рахунок; порожньо — рахунок, що діє (попереднє переведення або картка працівника)",
    )
}

/// The header of «Кадрове переведення».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct HrTransferHeader {
    /// The person transferred: the main person of the order.
    #[field(
        label = "Працівник",
        party(role = EMPLOYEE),
        choice(works_on(
            Self::F.effective_date.name(),
            "на дату переведення: спершу оформіть прийняття на роботу"
        ))
    )]
    pub employee: Ref<Employee>,
    #[field(
        label = "Діє з",
        hint = "Може бути в минулому: різниця нарахується перерахунком",
        derived(crate::documents::follow::DOCUMENT_DATE_RULE, &["date"])
    )]
    pub effective_date: NaiveDate,
    #[field(flatten)]
    pub terms: TermsFields,
    #[field(
        label = "Підвищення окладу: місяць стає базовим для індексації",
        default_value(json!(false)),
        hint = INDEXATION_RAISE_HINT,
        facet = "Оплата праці"
    )]
    pub indexation_raise: bool,
    #[field(
        label = "Вид переведення",
        default_value(json!(TransferKind::Transfer.code()))
    )]
    pub kind: Option<TransferKind>,
    #[field(
        label = "Тимчасово по",
        hint = "Для тимчасового переведення: з наступного дня діють попередні умови",
        facet = "Умови"
    )]
    pub end_date: Option<NaiveDate>,
    #[field(
        label = "Працівника повідомлено",
        hint = "Зміна істотних умов праці: не пізніше ніж за два місяці (ч. 3 ст. 32 КЗпП; під час воєнного стану не застосовується)",
        facet = "Умови"
    )]
    pub notice_date: Option<NaiveDate>,
    #[field(
        label = "Згода працівника отримана",
        default_value(json!(false)),
        facet = "Умови"
    )]
    pub consent: bool,
    #[field(label = "Графік роботи", hint = SCHEDULE_HINT, facet = "Умови")]
    pub work_schedule: Option<Ref<WorkSchedule>>,
    #[field(
        label = "Рахунок витрат зарплати",
        meta = transfer_wage_address,
        facet = "Оплата праці"
    )]
    pub expense: Option<CostAddress>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::FieldSet;

    #[test]
    fn the_fields_keep_their_names_and_the_kinds_their_codes() {
        assert_eq!(
            HrTransferHeader::key_list(),
            [
                "employee",
                "effectiveDate",
                "division",
                "position",
                "salary",
                "workRate",
                "indexationRaise",
                "kind",
                "endDate",
                "noticeDate",
                "consent",
                "workSchedule",
                "expense",
            ]
        );
        assert_eq!(
            TransferKind::options(),
            super::super::TRANSFER_KINDS.to_vec()
        );
    }
}
