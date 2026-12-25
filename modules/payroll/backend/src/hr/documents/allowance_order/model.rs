//! «Призначення / припинення доплати» as a structure: the rows («Працівники») [`AllowanceLine`]
//! and what a row does [`AllowanceOperation`]. «Вид нарахування» of a row is a kind of the payroll
//! calculated from the orders (`method = ALLOWANCE`): «Доплата (надбавка) за наказом» or the own
//! kinds of the enterprise («Надбавка за класність», «Доплата за суміщення»).

use chrono::NaiveDate;
use engine::kinds::Employee;
use engine::meta::Condition;
use engine::prelude::*;
use engine::typed::{DocFields, DocTables, FieldEnum, Ref};
use kernel::Percent;

use super::AllowanceOrder;
use crate::hr::documents::incentive_order::AccrualKindRef;
use crate::hr::model::choice::works_on;

engine::typed_document!(AllowanceOrder => header = AllowanceOrderHeader, tables = AllowanceTables);

/// The attribute of the card of «Вид нарахування» the choice of a row filters by.
const METHOD_PARAM: &str = "method";

/// What a row does with the allowance from its date.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AllowanceOperation {
    /// Sets it, or changes the terms of the one in force.
    #[value(code = "ASSIGN", label = "Встановити")]
    Assign,
    #[value(code = "STOP", label = "Припинити")]
    Stop,
}

/// The header of «Призначення / припинення доплати».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct AllowanceOrderHeader {
    #[field(
        label = "Підстава",
        hint = "Колективний договір, положення про оплату праці, подання керівника підрозділу (ст. 97 КЗпП)"
    )]
    pub basis: Option<String>,
}

/// A row of «Працівники»: an allowance of an employee from a date.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct AllowanceLine {
    /// The employee of the row: a person of the order.
    #[field(
        label = "Працівник",
        party(role = EMPLOYEE),
        choice(works_on(Self::F.date_from.name(), "на дату, з якої діє доплата"))
    )]
    pub employee: Ref<Employee>,
    #[field(label = "Операція", default_value(json!(AllowanceOperation::Assign.code())))]
    pub operation: AllowanceOperation,
    #[field(
        label = "Вид нарахування",
        choice(ChoiceParam::values(METHOD_PARAM, &["ALLOWANCE"]).message(
            "Вид «{value}» не нараховується за наказом про доплату — оберіть вид зі способом «Постійна доплата чи надбавка за наказом»"
        ))
    )]
    pub accrual_kind: AccrualKindRef,
    #[field(
        label = "Відсоток",
        visible_when(Condition::field_in(Self::F.operation.name(), &["ASSIGN"])),
        hint = "Відсоток посадового окладу. Зазначте або відсоток, або суму на місяць"
    )]
    pub percent: Option<Percent>,
    #[field(
        label = "Сума на місяць",
        visible_when(Condition::field_in(Self::F.operation.name(), &["ASSIGN"]))
    )]
    pub amount: Option<Amount>,
    /// The first day of the allowance; of a stop — the first day without it.
    #[field(label = "З", hint = "Припинення: перший день без доплати")]
    pub date_from: NaiveDate,
    #[field(
        label = "По",
        visible_when(Condition::field_in(Self::F.operation.name(), &["ASSIGN"])),
        hint = "Останній день; порожньо — до припинення чи зміни іншим наказом"
    )]
    pub date_to: Option<NaiveDate>,
    #[field(
        label = "Повна сума за неповний місяць",
        default_value(json!(false)),
        visible_when(Condition::field_in(Self::F.operation.name(), &["ASSIGN"])),
        hint = "Типово доплата за неповний місяць — пропорційно відпрацьованим дням; повна сума — лише якщо так сказано в наказі"
    )]
    pub full_month: bool,
}

/// The table parts of «Призначення / припинення доплати».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct AllowanceTables {
    #[table(label = "Працівники")]
    pub rows: Vec<AllowanceLine>,
}
