//! «Прийняття на роботу» as a structure: the header [`HireHeader`] is the single source of the
//! form's fields (`meta.documentTypes`), of their typed reading in posting, checks and the print
//! form, and of the field identifiers (`HireHeader::F.start_date`).

use chrono::NaiveDate;
use engine::kinds::Employee;
use engine::prelude::*;
use engine::typed::{DocFields, Ref};

use super::Hire;
use crate::hr::documents::common::{SCHEDULE_HINT, TermsFields};
use crate::hr::model::catalogs::employee::ContractKind;
use crate::hr::model::catalogs::work_schedule::WorkSchedule;
use crate::hr::model::choice::{NOT_EMPLOYED_ON, by_field, works_on};

engine::typed_document!(Hire => header = HireHeader);

/// The hint of «Випробування, місяців» (ст. 26, 27 КЗпП).
const PROBATION_HINT: &str = "0 — без випробування; до 3 місяців, за погодженням з профспілкою — до 6, для робітників — до 1 (ст. 27 КЗпП). Не встановлюється (ст. 26 КЗпП): особам до 18 років, молодим робітникам і спеціалістам після закінчення закладів освіти, звільненим у запас, особам з інвалідністю за направленням, обраним на посаду, переможцям конкурсу, після стажування, вагітним, одиноким матерям дитини до 14 років або дитини з інвалідністю, за строковим договором до 12 місяців, на тимчасові та сезонні роботи, ВПО, при прийнятті в іншу місцевість і переведенні з іншого підприємства";

/// The hint of «Випробування до» (ч. 3, 5 ст. 241-1, ч. 3 ст. 27 КЗпП).
const PROBATION_END_HINT: &str = "Те саме число останнього місяця строку, що й день початку роботи: 02.11 + 1 місяць — 02.12; якщо такого числа в місяці немає — останній день місяця (ч. 3 ст. 241-1 КЗпП). Дата не переноситься з вихідного дня (ч. 5 ст. 241-1 — перевірте за потреби); дні, коли працівник фактично не працював, до строку не зараховуються (ч. 3 ст. 27 КЗпП): у наказі лишається ця дата, а контроль строків і особова картка зсувають її на календарні дні відсутностей з проведених документів (крім відрядження й підвищення кваліфікації з відривом від виробництва)";

/// The header of «Прийняття на роботу».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct HireHeader {
    /// The person hired: the main person of the order.
    #[field(
        label = "Працівник",
        party(role = EMPLOYEE),
        choice(by_field(&NOT_EMPLOYED_ON, Self::F.start_date)
            .soft()
            .message("Працівник «{value}» уже працює в організації на дату початку роботи; для зміни умов оформіть кадрове переведення"))
    )]
    pub employee: Ref<Employee>,
    #[field(label = "Дата початку роботи", derived(crate::documents::follow::DOCUMENT_DATE_RULE, &["date"]))]
    pub start_date: NaiveDate,
    #[field(flatten)]
    pub terms: TermsFields,
    #[field(label = "Графік роботи", hint = SCHEDULE_HINT, facet = "Умови")]
    pub work_schedule: Option<Ref<WorkSchedule>>,
    #[field(
        label = "Вид трудового договору",
        default_value(json!(ContractKind::Indefinite.code())),
        facet = "Умови"
    )]
    pub contract_kind: Option<ContractKind>,
    #[field(label = "Строк договору до", facet = "Строки")]
    pub contract_end: Option<NaiveDate>,
    #[field(label = "Випробування, місяців", hint = PROBATION_HINT, facet = "Строки")]
    pub probation_months: Option<i64>,
    #[field(
        label = "Випробування до",
        read_only,
        computed,
        hint = PROBATION_END_HINT,
        facet = "Строки"
    )]
    pub probation_end: Option<NaiveDate>,
    /// The absent employee being replaced (a fixed-term contract, ст. 23 КЗпП): an additional
    /// person.
    #[field(
        label = "На час відсутності працівника",
        party(role = crate::hr::model::roles::REPLACED_EMPLOYEE, extra),
        choice(works_on(Self::F.start_date.name(), "на дату початку роботи").soft()),
        hint = "Строковий договір на час відсутності основного працівника (ст. 23 КЗпП)",
        facet = "Умови"
    )]
    pub replaces_employee: Option<Ref<Employee>>,
    #[field(
        label = "Дата створення нового робочого місця (Д5, графа 18)",
        hint = "Лише для працевлаштування на нове робоче місце (нова штатна одиниця без скорочення чисельності за 12 місяців)",
        facet = "Умови"
    )]
    pub new_workplace_date: Option<NaiveDate>,
    #[field(
        label = "Дата перевірки ВОД",
        hint = "Е-ВОД, сформований не раніше ніж за 72 години до дня прийняття (п. 34 Порядку № 1487 у ред. постанови № 812)",
        facet = "Кадрові відомості"
    )]
    pub vod_checked_date: Option<NaiveDate>,
    #[field(
        label = "Працівник просить вести паперову трудову книжку",
        default_value(json!(false)),
        facet = "Кадрові відомості"
    )]
    pub labor_book_requested: bool,
}

impl HireHeader {
    /// The contract has an end date (ст. 23 КЗпП): fixed-term, seasonal, a contract.
    pub fn contract_has_end(&self) -> bool {
        self.contract_kind.is_some_and(ContractKind::has_end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::FieldSet;

    #[test]
    fn the_fields_keep_their_names() {
        let names: Vec<&str> = HireHeader::key_list();
        assert_eq!(
            names,
            [
                "employee",
                "startDate",
                "division",
                "position",
                "salary",
                "workRate",
                "workSchedule",
                "contractKind",
                "contractEnd",
                "probationMonths",
                "probationEnd",
                "replacesEmployee",
                "newWorkplaceDate",
                "vodCheckedDate",
                "laborBookRequested",
            ]
        );
    }
}
