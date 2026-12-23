//! «Заохочення» as a structure: the header [`IncentiveOrderHeader`], the totals
//! [`IncentiveTotals`], the kind of an incentive [`IncentiveKind`] and the rows («Працівники»)
//! [`IncentiveLine`]. «Вид нарахування» of a row references `payroll.accrual_kind` of the payroll.
//! Its marker is for the payroll to declare (a second marker of one type is an error of
//! `App::build`); until then the field uses the typed id [`AccrualKindRef`].

use chrono::NaiveDate;
use engine::kinds::Employee;
use engine::meta::{FieldKind, FieldMeta};
use engine::prelude::*;
use engine::typed::{DocFields, DocTables, DocTotals, FieldEnum, FieldValue, Ref};

use super::IncentiveOrder;
use crate::hr::documents::common::employed_on_doc_date;
use crate::payroll::ACCRUAL_KIND;

engine::typed_document!(IncentiveOrder => header = IncentiveOrderHeader, tables = IncentiveTables, totals = IncentiveTotals);

/// A reference to «Вид нарахування» (`payroll.accrual_kind`, a catalog of the payroll): its id, apart
/// from the other ids; `Ref<AccrualKind>` once the payroll declares the marker of its catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct AccrualKindRef(pub Id);

impl FieldValue for AccrualKindRef {
    const KINDS: &'static [FieldKind] = &[FieldKind::Ref];
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::reference(name, label, ACCRUAL_KIND)
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        Ok(engine::fields::value::get_id(key, v)?.map(AccrualKindRef))
    }
    fn write_value(&self) -> Value {
        Value::String(self.0.to_string())
    }
}

/// The attribute of the «Вид нарахування» card that the choice of a row filters by: how the kind is
/// calculated (`MANUAL` means the amount is typed).
const METHOD_PARAM: &str = "method";

/// A row of «Працівники».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct IncentiveLine {
    /// The employee of the row: the person of the order.
    #[field(
        label = "Працівник",
        party(role = EMPLOYEE),
        choice(employed_on_doc_date(
            "Працівник «{value}» не працює в організації на дату наказу"
        ))
    )]
    pub employee: Ref<Employee>,
    #[field(
        label = "Вид заохочення",
        default_value(json!(IncentiveKind::Bonus.code()))
    )]
    pub kind: IncentiveKind,
    #[field(label = "За що", ctor = text)]
    pub reason: Option<String>,
    #[field(label = "Сума премії")]
    pub amount: Option<Amount>,
    #[field(
        label = "Вид нарахування",
        choice(ChoiceParam::values(METHOD_PARAM, &["MANUAL"]).message(
            "Вид «{value}» розраховується програмою — оберіть вид з ручним введенням суми"
        )),
        hint = "Типово — «Премія»",
        derived("payroll.incentiveBonus", &["kind"])
    )]
    pub accrual_kind: Option<AccrualKindRef>,
    #[field(
        label = "Місяць нарахування",
        hint = "Типово — місяць наказу",
        derived("payroll.incentiveBonus", &["kind", "date"])
    )]
    pub pay_period: Option<Period>,
    #[field(
        label = "Премія за період з",
        hint = "Період, за який нараховано премію: у середній заробіток вона входить частками з місяця нарахування на стільки місяців, скільки триває період (Порядок № 100, п. 3)"
    )]
    pub bonus_from: Option<NaiveDate>,
    #[field(label = "по")]
    pub bonus_to: Option<NaiveDate>,
}

/// The tables of «Заохочення».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct IncentiveTables {
    #[table(label = "Працівники")]
    pub rows: Vec<IncentiveLine>,
}

/// The kind of an incentive (ст. 143 КЗпП): the values of [`super::KINDS`], in its order.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IncentiveKind {
    #[value(code = "GRATITUDE", label = "Оголошення подяки")]
    Gratitude,
    #[value(code = "BONUS", label = "Премія")]
    Bonus,
    #[value(code = "DIPLOMA", label = "Нагородження почесною грамотою")]
    Diploma,
    #[value(code = "GIFT", label = "Нагородження цінним подарунком")]
    Gift,
    #[value(code = "OTHER", label = "Інше заохочення")]
    Other,
}

/// The header of «Заохочення».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct IncentiveOrderHeader {
    #[field(
        label = "Погодження профспілки",
        hint = "ст. 144 КЗпП: заохочення застосовуються разом або за погодженням з виборним органом профспілки (за наявності)"
    )]
    pub union_agreement: Option<String>,
}

/// The totals of «Заохочення» (`fill`): the bonuses of the rows.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct IncentiveTotals {
    #[field(no_meta, default)]
    pub total: Amount,
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::FieldSet;

    #[test]
    fn the_fields_keep_their_names_and_the_kinds_their_codes() {
        assert_eq!(IncentiveOrderHeader::key_list(), ["unionAgreement"]);
        assert_eq!(IncentiveTables::F.rows.name(), super::super::T_ROWS);
        assert_eq!(
            IncentiveLine::key_list(),
            [
                "employee",
                "kind",
                "reason",
                "amount",
                "accrualKind",
                "payPeriod",
                "bonusFrom",
                "bonusTo"
            ]
        );
        assert_eq!(IncentiveKind::options(), super::super::KINDS.to_vec());
    }
}
