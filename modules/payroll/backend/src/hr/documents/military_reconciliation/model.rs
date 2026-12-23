//! «Звіряння військового обліку» as a structure: the header [`MilitaryReconciliationHeader`] with
//! the kind of the check [`ReconciliationKind`] and the rows of the discrepancies
//! [`DiscrepancyRow`].

use chrono::NaiveDate;
use engine::kinds::Employee;
use engine::meta::Condition;
use engine::people::person::Person;
use engine::prelude::*;
use engine::typed::{DocFields, DocTables, FieldEnum, Ref};

use super::MilitaryReconciliation;
use crate::hr::documents::common::employed_on_doc_date;
use crate::hr::model::catalogs::tck::Tck;

engine::typed_document!(MilitaryReconciliation => header = MilitaryReconciliationHeader, tables = MilitaryReconciliationTables);

/// The kind of the check (пп. 34, 45, 46 Порядку № 1487): the values of
/// [`super::RECONCILIATION_KINDS`], in its order.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReconciliationKind {
    #[value(
        code = "INTERNAL",
        label = "Перевірка за військово-обліковими документами (внутрішня)"
    )]
    Internal,
    #[value(code = "TCK", label = "Звіряння з ТЦК та СП")]
    Tck,
    #[value(
        code = "ELECTRONIC",
        label = "Електронне звіряння через Дію (додаток 28-1)"
    )]
    Electronic,
}

impl ReconciliationKind {
    /// Whether it is a reconciliation with a ТЦК (in person or through Дія), which names the ТЦК.
    pub fn with_tck(self) -> bool {
        match self {
            ReconciliationKind::Tck | ReconciliationKind::Electronic => true,
            ReconciliationKind::Internal => false,
        }
    }
}

/// The header of «Звіряння військового обліку».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct MilitaryReconciliationHeader {
    #[field(
        label = "Вид перевірки",
        default_value(json!(ReconciliationKind::Tck.code()))
    )]
    pub kind: ReconciliationKind,
    #[field(
        label = "ТЦК та СП",
        visible_when(
            Condition::field_in(Self::F.kind,
            &[ReconciliationKind::Tck.code(), ReconciliationKind::Electronic.code()])
        )
    )]
    pub tck: Option<Ref<Tck>>,
    /// The person who checked the lists: a natural person working in the organization on the date
    /// of the check or, in a ФОП, the entrepreneur himself (a ФОП without an official for the
    /// military registration keeps it himself). The journal (додаток 9 до Порядку № 1487) prints
    /// the person's position on that date («Фізична особа — підприємець» for the entrepreneur) and
    /// the initial of the first name with the surname.
    #[field(
        label = "Хто провів перевірку",
        hint = "Фізична особа — працівник на дату звіряння, а у ФОП — і сам підприємець; журнал перевірок бере посаду й ім'я з картки",
        meta = engine::people::person_signer
    )]
    pub checked_by: Ref<Person>,
    #[field(
        label = "Витяг з позначкою «звірено» отримано",
        visible_when(Condition::field_in(Self::F.kind, &[ReconciliationKind::Tck.code()])),
        hint = "п. 46 Порядку № 1487: примірник витягу повертається наступного дня"
    )]
    pub stamped_on: Option<NaiveDate>,
    #[field(label = "Результати, недоліки, висновки та пропозиції", ctor = text)]
    pub result: Option<String>,
    #[field(label = "Рішення керівника", ctor = text)]
    pub decision: Option<String>,
    #[field(label = "Недоліки усунуто")]
    pub fixed_on: Option<NaiveDate>,
}

/// A row of «Розбіжності»: what the list (the card) and the source say about one item of a person's
/// data.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct DiscrepancyRow {
    /// The employee of the row: a person of the reconciliation.
    #[field(
        label = "Працівник",
        party(role = EMPLOYEE),
        choice(
            employed_on_doc_date("Працівник «{value}» не працює в організації на дату звіряння")
                .soft()
        )
    )]
    pub employee: Ref<Employee>,
    #[field(label = "Графа (облікові дані)")]
    pub field: String,
    #[field(label = "У списку (картці)")]
    pub in_list: Option<String>,
    #[field(label = "У ВОД / даних ТЦК")]
    pub in_source: Option<String>,
    #[field(label = "Виправлено", default_value(json!(false)))]
    pub fixed: bool,
}

/// The table parts of «Звіряння військового обліку».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct MilitaryReconciliationTables {
    #[table(label = "Розбіжності")]
    pub discrepancies: Vec<DiscrepancyRow>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::FieldSet;

    #[test]
    fn the_fields_keep_their_names_and_the_kinds_their_codes() {
        assert_eq!(
            MilitaryReconciliationHeader::key_list(),
            [
                "kind",
                "tck",
                "checkedBy",
                "stampedOn",
                "result",
                "decision",
                "fixedOn"
            ]
        );
        assert_eq!(
            DiscrepancyRow::key_list(),
            ["employee", "field", "inList", "inSource", "fixed"]
        );
        assert_eq!(
            ReconciliationKind::options(),
            super::super::RECONCILIATION_KINDS.to_vec()
        );
    }
}
