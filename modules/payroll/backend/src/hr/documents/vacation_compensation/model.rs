//! «Компенсація відпустки» as a structure: the header
//! [`VacationCompensationHeader`] (the tables of the accruals and the withholdings are those of
//! `crate::payroll::interim`), its basis [`CompensationBasis`] and the kind of the replaced
//! vacation [`ReplacedKind`].

use chrono::NaiveDate;
use engine::kinds::Employee;
use engine::links::Executes;
use engine::meta::Condition;
use engine::prelude::*;
use engine::typed::{DocFields, FieldEnum, Link, Ref};
use kernel::{Days, FractionalDays};

use super::VacationCompensation;
use crate::hr::documents::common::{PersonFields, STATUS_PARAM};
use crate::hr::documents::military_call_up::MilitaryCallUp;
use crate::hr::model::choice::works_on;

engine::typed_document!(VacationCompensation => header = VacationCompensationHeader);

/// Why the unused vacation is compensated without a dismissal (Закон «Про відпустки», ст. 24).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CompensationBasis {
    /// ч. 2 ст. 24 (з 24.12.2023, Закон № 3494-IX), ч. 2 ст. 83 КЗпП: all the unused days of
    /// the annual vacations and of ст. 19, at the request of an employee called up for the
    /// military service.
    #[value(
        code = "CONSCRIPTION",
        label = "Призов на військову службу (ч. 2 ст. 24 Закону «Про відпустки»)"
    )]
    Conscription,
    /// ч. 5 ст. 24 (до 24.12.2023 — ч. 4), ч. 5 ст. 83 КЗпП: a part of the annual vacation,
    /// provided that the vacations granted in the working year stay at least 24 calendar days.
    #[value(
        code = "PART_REPLACEMENT",
        label = "Заміна частини щорічної відпустки (ч. 5 ст. 24 Закону «Про відпустки»)"
    )]
    PartReplacement,
}

/// The kind of the annual vacation that is partly replaced (ч. 5 ст. 24, «частина щорічної
/// відпустки»: the main one and the additional ones of ст. 7, 8; not ст. 19, 16-2).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReplacedKind {
    #[value(code = "ANNUAL", label = "Щорічна основна")]
    Annual,
    #[value(code = "ADDITIONAL", label = "Щорічна додаткова")]
    Additional,
}

/// The header of «Компенсація відпустки».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct VacationCompensationHeader {
    /// The employee: the main person of the order.
    #[field(
        label = "Працівник",
        party(role = EMPLOYEE),
        choice(works_on(Self::F.request_date.name(), "на дату заяви").soft())
    )]
    pub employee: Ref<Employee>,
    #[field(
        label = "Підстава",
        default_value(json!(CompensationBasis::Conscription.code())),
        facet = "Підстава"
    )]
    pub basis: CompensationBasis,
    /// The employee's call-up order (`hr.military_call_up`): the month of the release from work
    /// limits when the application can be filed.
    #[field(
        label = "Наказ про призов на військову службу",
        visible_when(Condition::field_in(Self::F.basis, &[CompensationBasis::Conscription.code()])),
        hint = "Заяву подають не пізніше останнього дня місяця, в якому працівника увільнено від роботи у зв'язку з призовом (ч. 2 ст. 24 Закону «Про відпустки»)",
        choice(
            ChoiceParam::field(PersonFields::F.employee.name(), Self::F.employee)
                .message("{value} оформлено на іншого працівника")
        ),
        choice(ChoiceParam::values(STATUS_PARAM, &[DocStatus::Posted.code()]).message("{value} не проведено")),
        facet = "Підстава"
    )]
    pub base_document: Option<Link<Executes, MilitaryCallUp>>,
    #[field(label = "Дата заяви працівника", facet = "Підстава")]
    pub request_date: NaiveDate,
    #[field(
        label = "Робочий рік з",
        visible_when(Condition::field_in(Self::F.basis, &[CompensationBasis::PartReplacement.code()])),
        hint = "Перший день робочого року, частину відпустки за який замінюють компенсацією",
        facet = "Підстава"
    )]
    pub work_year_from: Option<NaiveDate>,
    #[field(
        label = "Вид права",
        visible_when(Condition::field_in(Self::F.basis, &[CompensationBasis::PartReplacement.code()])),
        hint = "Щорічна основна чи додаткова відпустка, частину якої замінюють компенсацією",
        facet = "Підстава"
    )]
    pub right_kind: Option<ReplacedKind>,
    #[field(
        label = "Календарних днів",
        hint = "Календарні дні, за які нараховується компенсація. Заповнюється залишком «Невикористані дні за залишком»; можна змінити",
        facet = "Компенсація відпустки"
    )]
    pub days: Option<Days>,
    /// Calendar days with their fraction (the balance of the vacation rights).
    #[field(
        label = "Невикористані дні за залишком",
        read_only,
        hint = "Призов — залишок усіх щорічних відпусток і відпустки на дітей на день перед увільненням від роботи; заміна — залишок обраного виду за обраний робочий рік",
        facet = "Компенсація відпустки"
    )]
    pub unused_vacation_days_proposed: Option<FractionalDays>,
    #[field(
        label = "Середньоденна заробітна плата",
        read_only,
        hint = "Рахується із заробітку за 12 місяців перед місяцем виплати (Порядок № 100, п. 2, 7); за дні, право на які набуто до 31.12.2023, — з виплат 2023 року (абз. 2 п. 2)",
        facet = "Компенсація відпустки"
    )]
    pub avg_daily: Option<Amount>,
    #[field(
        label = "Компенсація відпустки",
        read_only,
        hint = "Рахується: середньоденна заробітна плата × дні компенсації",
        facet = "Компенсація відпустки"
    )]
    pub compensation: Option<Amount>,
    #[field(
        label = "ПДФО",
        read_only,
        hint = "Рахується з нарахованої суми за ставкою ПДФО",
        facet = "Сума"
    )]
    pub pdfo: Option<Amount>,
    #[field(
        label = "Військовий збір",
        read_only,
        hint = "Рахується з нарахованої суми за ставкою військового збору",
        facet = "Сума"
    )]
    pub military_levy: Option<Amount>,
    #[field(
        label = "До виплати",
        read_only,
        hint = "Рахується: компенсація мінус ПДФО і військовий збір",
        facet = "Сума"
    )]
    pub to_pay: Option<Amount>,
    #[field(
        label = "Розрахунок",
        ctor = text,
        read_only,
        computed,
        hint = "Заповнюється під час розрахунку документа: формули, середній заробіток і розрахунковий період",
        facet = "Сума"
    )]
    pub calculation: Option<String>,
    /// What to do about an overpayment already paid, once the base period is accrued
    /// ([`crate::hr::documents::average_check::OverpaymentDecision`]).
    #[field(
        label = "Переплата після перерахунку середнього",
        hint = "Заповнюється, коли після нарахування зарплати за останній місяць розрахункового періоду належна сума виявилася меншою за виплачену: виплачену переплату без згоди працівника не утримують (п. 1 ч. 2 ст. 127 КЗпП). «Залишено працівникові» — нарахування й податки лишаються; «Утримується за згодою працівника» — сторно в нарахуванні зарплати місяця згоди"
    )]
    pub overpayment_decision: Option<crate::hr::documents::average_check::OverpaymentDecision>,
    /// Stamp of the fill calculation: fingerprints of the base it read, and its warnings
    /// ([`crate::domain::average_stamp`]). Not a field of the form.
    #[field(no_meta)]
    pub average_stamp: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::FieldSet;

    #[test]
    fn the_fields_keep_their_names_and_the_bases_their_codes() {
        assert_eq!(
            VacationCompensationHeader::key_list(),
            [
                "employee",
                "basis",
                "baseDocument",
                "requestDate",
                "workYearFrom",
                "rightKind",
                "days",
                "unusedVacationDaysProposed",
                "avgDaily",
                "compensation",
                "pdfo",
                "militaryLevy",
                "toPay",
                "calculation",
                "overpaymentDecision",
                "averageStamp",
            ]
        );
        assert_eq!(CompensationBasis::Conscription.code(), "CONSCRIPTION");
        assert_eq!(
            CompensationBasis::PartReplacement.code(),
            "PART_REPLACEMENT"
        );
        // The codes are those of the balance kinds of `hr.vacation_days`.
        assert_eq!(ReplacedKind::Annual.code(), "ANNUAL");
        assert_eq!(ReplacedKind::Additional.code(), "ADDITIONAL");
    }
}
