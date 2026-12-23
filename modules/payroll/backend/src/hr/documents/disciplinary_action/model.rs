//! «Дисциплінарне стягнення» as a structure: the header
//! [`DisciplinaryActionHeader`], the kind of the action [`DisciplinaryKind`] (ст. 147 КЗпП) and
//! the basis of a dismissal as an action [`DisciplinaryBasis`].

use chrono::NaiveDate;
use engine::kinds::Employee;
use engine::meta::Condition;
use engine::prelude::*;
use engine::typed::{DocFields, FieldEnum, Ref};
use kernel::Days;

use super::{DisciplinaryAction, employee_on_doc_date};
use crate::hr::documents::dismissal::DismissalBasis;

engine::typed_document!(DisciplinaryAction => header = DisciplinaryActionHeader);

/// The kind of a disciplinary action (ст. 147 КЗпП): the values of
/// `crate::hr::queries::discipline::KINDS`, in its order.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DisciplinaryKind {
    #[value(code = "REPRIMAND", label = "Догана")]
    Reprimand,
    #[value(code = "DISMISSAL", label = "Звільнення")]
    Dismissal,
}

/// The grounds of a dismissal as a disciplinary action (ст. 147 КЗпП): пп. 3, 4, 7, 8 ч. 1 ст. 40
/// and the culpable acts under ст. 41, пп. 1, 1-1, 2, 3 ч. 1 (ст. 41 has a value per point; its
/// пп. 1-2, 4, 4-1, 5, 6 are not misconduct of the employee punished by an action), with the codes
/// and the labels of `dismissal.basisCode` ([`DisciplinaryBasis::basis`]).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DisciplinaryBasis {
    #[value(
        code = "ART40_P3",
        label = "п. 3 ст. 40 КЗпП — систематичне невиконання обов'язків, якщо раніше застосовувалися стягнення"
    )]
    Art40P3,
    #[value(code = "ART40_P4", label = "п. 4 ст. 40 КЗпП — прогул")]
    Art40P4,
    #[value(
        code = "ART40_P7",
        label = "п. 7 ст. 40 КЗпП — поява на роботі в нетверезому стані, у стані наркотичного або токсичного сп'яніння"
    )]
    Art40P7,
    #[value(
        code = "ART40_P8",
        label = "п. 8 ст. 40 КЗпП — викрадення майна роботодавця за місцем роботи"
    )]
    Art40P8,
    #[value(
        code = "ART41_P1",
        label = "п. 1 ч. 1 ст. 41 КЗпП — одноразове грубе порушення трудових обов'язків керівником, заступником, головним бухгалтером"
    )]
    Art41P1,
    #[value(
        code = "ART41_P1_1",
        label = "п. 1-1 ч. 1 ст. 41 КЗпП — винні дії керівника, через які заробітна плата виплачувалася несвоєчасно або менше мінімальної"
    )]
    Art41P1_1,
    #[value(
        code = "ART41_P2",
        label = "п. 2 ч. 1 ст. 41 КЗпП — винні дії працівника, який обслуговує грошові, товарні або культурні цінності"
    )]
    Art41P2,
    #[value(
        code = "ART41_P3",
        label = "п. 3 ч. 1 ст. 41 КЗпП — аморальний проступок працівника, який виконує виховні функції"
    )]
    Art41P3,
}

impl DisciplinaryBasis {
    /// The dismissal basis with the same code.
    pub fn basis(self) -> DismissalBasis {
        match self {
            DisciplinaryBasis::Art40P3 => DismissalBasis::Art40P3,
            DisciplinaryBasis::Art40P4 => DismissalBasis::Art40P4,
            DisciplinaryBasis::Art40P7 => DismissalBasis::Art40P7,
            DisciplinaryBasis::Art40P8 => DismissalBasis::Art40P8,
            DisciplinaryBasis::Art41P1 => DismissalBasis::Art41P1,
            DisciplinaryBasis::Art41P1_1 => DismissalBasis::Art41P1_1,
            DisciplinaryBasis::Art41P2 => DismissalBasis::Art41P2,
            DisciplinaryBasis::Art41P3 => DismissalBasis::Art41P3,
        }
    }
}

/// The header of «Дисциплінарне стягнення».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct DisciplinaryActionHeader {
    /// The employee the action is imposed on: the main person of the order.
    #[field(key, label = "Працівник", party(role = EMPLOYEE), choice(employee_on_doc_date()))]
    pub employee: Ref<Employee>,
    #[field(
        label = "Вид стягнення",
        default_value(json!(DisciplinaryKind::Reprimand.code())),
        hint = "ст. 147 КЗпП: лише догана або звільнення"
    )]
    pub kind: DisciplinaryKind,
    #[field(
        label = "Підстава звільнення",
        visible_when(Condition::field_in(Self::F.kind, &[DisciplinaryKind::Dismissal.code()])),
        facet = "Підстава"
    )]
    pub dismissal_basis: Option<DisciplinaryBasis>,
    #[field(
        label = "Проступок (порушення трудової дисципліни)",
        ctor = text,
        facet = "Проступок"
    )]
    pub violation: String,
    #[field(label = "Дата вчинення проступку", facet = "Проступок")]
    pub violation_date: NaiveDate,
    #[field(label = "Дата виявлення проступку", facet = "Проступок")]
    pub discovery_date: NaiveDate,
    #[field(
        label = "Письмові пояснення отримано",
        hint = "ч. 1 ст. 149 КЗпП: до стягнення роботодавець вимагає письмові пояснення",
        facet = "Проступок"
    )]
    pub explanation_date: Option<NaiveDate>,
    #[field(
        label = "Акт про відмову дати пояснення",
        hint = "Якщо працівник відмовився дати пояснення",
        facet = "Проступок"
    )]
    pub refusal_act_date: Option<NaiveDate>,
    #[field(
        label = "Згода профспілки",
        visible_when(Condition::field_in(Self::F.kind, &[DisciplinaryKind::Dismissal.code()])),
        hint = "Для члена профспілки — попередня згода (ст. 43 КЗпП); під час воєнного стану — лише для працівників, обраних до профспілкових органів (ч. 2 ст. 5 Закону № 2136-IX)",
        facet = "Підстава"
    )]
    pub union_consent: Option<String>,
    #[field(
        label = "Ознайомлено під розписку",
        hint = "ст. 149 КЗпП: стягнення повідомляється працівникові під розписку",
        facet = "Строки"
    )]
    pub announced_on: Option<NaiveDate>,
    /// Calendar days of sickness and vacations that extend the month of ст. 148 КЗпП.
    #[field(
        label = "Днів ТН і відпусток у місячному строку",
        read_only,
        computed,
        hint = "Рахується з лікарняних і відпусток працівника після дня виявлення проступку: на них подовжується місячний строк (ст. 148 КЗпП)",
        facet = "Строки"
    )]
    pub excluded_days: Option<Days>,
    #[field(
        label = "Застосувати не пізніше",
        read_only,
        computed,
        hint = "Рахується: місяць від дня виявлення без днів непрацездатності й відпустки, але не пізніше шести місяців від дня вчинення (ст. 148 КЗпП)",
        facet = "Строки"
    )]
    pub apply_deadline: Option<NaiveDate>,
    #[field(
        label = "Діє до",
        read_only,
        computed,
        hint = "Рахується: рік від дати наказу (ст. 151 КЗпП)",
        facet = "Строки"
    )]
    pub valid_to: Option<NaiveDate>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::FieldSet;

    #[test]
    fn the_fields_keep_their_names_and_the_enums_their_codes() {
        assert_eq!(
            DisciplinaryActionHeader::key_list(),
            [
                "employee",
                "kind",
                "dismissalBasis",
                "violation",
                "violationDate",
                "discoveryDate",
                "explanationDate",
                "refusalActDate",
                "unionConsent",
                "announcedOn",
                "excludedDays",
                "applyDeadline",
                "validTo",
            ]
        );
        assert_eq!(
            DisciplinaryKind::options(),
            crate::hr::queries::discipline::KINDS.to_vec()
        );
        for b in DisciplinaryBasis::ALL {
            assert_eq!(b.code(), b.basis().code());
            assert_eq!(b.label(), b.basis().label());
        }
    }
}
