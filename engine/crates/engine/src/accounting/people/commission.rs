//! «Склад комісії»: the commission of every act and inventory count has one type. It is a table of
//! the document whose rows are employee records of the organization (`Ref<Employee>`) with a
//! chairman flag, never a text, and it is read one way for the signatures of the forms: the name
//! from the person card and the position on the date of the document (as for the materially
//! responsible person, [`super::mvo`]).
//!
//! **Why a table of references.** The type of a stored field does not change after the launch: a
//! text «Склад комісії» would stay a text forever, and the forms would keep guessing the positions
//! from its wording. The members are the persons named in the order of the head (Положення про
//! інвентаризацію, наказ Мінфіну від 02.09.2014 № 879, розд. II п. 1: the commission is formed by
//! order of the head and chaired by the head or the head's deputy; п. 2.4: materially responsible
//! persons are not in the working commission); the act gives their positions and names (Закон
//! № 996-XIV ст. 9 ч. 2). A member from outside the organization (an auditor, Положення № 879
//! розд. II п. 1 (unverified)) is entered by an employee record of their contract (a civil-law
//! contract creates a record too).
//!
//! **Row rules** ([`check_commission`], applied when the document is written): a member is an
//! employee working on the date of the document ([`member`], the condition of the field, as for the
//! materially responsible person); every employee appears once; there is at most one chairman; the
//! materially responsible person of the document is never a member (Положення № 879 розд. II
//! п. 2.4: that person gives the receipt and signs separately; they are compared by employee
//! record, not by the words of a name). Without a flag the first member chairs (the forms print
//! that member first).
//!
//! The documents declare the table
//! `#[table(label = COMMISSION_LABEL)] pub commission: Vec<CommissionMember>` and call
//! [`check_commission`] from their invariants: a commission of any other shape would escape the
//! check.

use serde_json::json;

use kernel::{Date, Id};

use super::EMPLOYED_ON;
use crate::ctx::ReadCtx;
use crate::error::{FieldError, Result};
use crate::kinds::Employee;
use crate::meta::{ChoiceContextKey, FieldMeta, PartyMeta, PartyRole};
use crate::typed::{DocFields, FieldSet, Ref, TableId};

/// The label of the commission table in every document.
pub const COMMISSION_LABEL: &str = "Склад комісії";
/// The name of the commission table in every document.
pub const COMMISSION_TABLE: &str = "commission";

/// A commission member: the employee record and whether this member is the chairman.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct CommissionMember {
    #[field(label = "Працівник", meta = member)]
    pub employee: Ref<Employee>,
    #[field(label = "Голова комісії", default_value(json!(false)))]
    pub chairman: bool,
}

/// A row of the commission as stored, before the rules ([`check_commission`]).
pub type CommissionDraft = <CommissionMember as FieldSet>::Draft;

/// The hint of the member field.
const MEMBER_HINT: &str = "Працівник організації, який працює на дату документа; друк бере прізвище, ініціали й посаду з його картки";

/// Declares the member field: the employees working on the date of the document (a strict
/// condition: the write rejects anyone else).
pub fn member(f: FieldMeta) -> FieldMeta {
    f.hint(MEMBER_HINT)
        .party(PartyMeta::of(PartyRole::COMMISSION_MEMBER).extra())
        .choice(
            EMPLOYED_ON
                .by_context(ChoiceContextKey::Date)
                .message("Член комісії «{value}» не працює в організації на дату документа"),
        )
}

/// Checks the rows of a commission: every employee appears once, there is at most one chairman, and
/// `mvo`, the materially responsible person of the document, is not a member (Положення про
/// інвентаризацію, наказ Мінфіну від 02.09.2014 № 879, розд. II п. 2.4 абз. 2: «Матеріально
/// відповідальні особи не включаються до складу робочої інвентаризаційної комісії для перевірки
/// активів, що знаходяться у них на відповідальному зберіганні»: the person in charge of the assets
/// that the document counts or values gives the receipt and signs separately; for an act that
/// values assets without a count (a write-down, a revaluation) this applies by analogy,
/// **(unverified)**; the match is by employee record, whatever the words of the names). `mvo` is
/// `None` if the document names no such person. The errors go to the paths of the rows
/// (`commission[1].employee`), all of them together.
pub fn check_commission(
    table: TableId<CommissionMember, impl Sized>,
    rows: &[CommissionDraft],
    mvo: Option<Ref<Employee>>,
    errors: &mut Vec<FieldError>,
) {
    let f = CommissionMember::F;
    let path = |i: usize, field: &str| format!("{}[{i}].{field}", table.name());
    let mut chair: Option<usize> = None;
    for (i, row) in rows.iter().enumerate() {
        if row.employee.is_some() && row.employee == mvo {
            errors.push(FieldError::new(
                path(i, f.employee.name()),
                format!(
                    "{COMMISSION_LABEL}, рядок {}: це матеріально відповідальна особа — вона дає розписку й підписує окремо, членом комісії не буде",
                    i + 1
                ),
            ));
        } else if let Some(e) = row.employee
            && let Some(first) = rows[..i].iter().position(|r| r.employee == Some(e))
        {
            errors.push(FieldError::new(
                path(i, f.employee.name()),
                format!(
                    "{COMMISSION_LABEL}, рядок {}: цей працівник уже є в рядку {}",
                    i + 1,
                    first + 1
                ),
            ));
        }
        if row.chairman == Some(true) {
            match chair {
                Some(first) => errors.push(FieldError::new(
                    path(i, f.chairman.name()),
                    format!(
                        "{COMMISSION_LABEL}, рядок {}: голова комісії вже позначений у рядку {}",
                        i + 1,
                        first + 1
                    ),
                )),
                None => chair = Some(i),
            }
        }
    }
}

/// The members in the order of the forms: the chairman first (the member marked, else the first
/// one), then the others in their order.
pub fn in_order(rows: &[CommissionMember]) -> Vec<CommissionMember> {
    // saturate: a commission without a marked chairman takes its first member as the chair
    let chair = rows.iter().position(|m| m.chairman).unwrap_or(0);
    let mut out: Vec<CommissionMember> = Vec::with_capacity(rows.len());
    if let Some(c) = rows.get(chair) {
        out.push(CommissionMember {
            chairman: true,
            ..c.clone()
        });
    }
    out.extend(
        rows.iter()
            .enumerate()
            .filter(|(i, _)| *i != chair)
            .map(|(_, m)| CommissionMember {
                chairman: false,
                ..m.clone()
            }),
    );
    out
}

/// Picks the commission of a document the program creates itself (the demo, the samples of the
/// forms): up to `size` employee records of `org` working on `on` (the condition of [`member`]),
/// those in `preferred` first, in their order, then the others by name. It leaves out the
/// materially responsible person `mvo`, who gives the receipts and is checked by the commission.
/// The first member chairs. If the build has no personnel records, every record counts as working.
pub fn working_commission(
    ctx: &ReadCtx<'_>,
    org: &Id,
    preferred: &[Id],
    mvo: Option<Ref<Employee>>,
    on: Date,
    size: usize,
) -> Result<Vec<CommissionMember>> {
    let all: Vec<Id> = super::employees(ctx, Some(org))?
        .into_iter()
        .map(|e| e.id)
        .collect();
    let mut out: Vec<CommissionMember> = Vec::new();
    for id in preferred.iter().chain(all.iter()) {
        if out.len() == size {
            break;
        }
        let r = Ref::new(*id);
        if Some(r) == mvo || out.iter().any(|m| m.employee == r) {
            continue;
        }
        // If the build has no personnel records (`None`), every record counts as working.
        if super::mvo::holds_on(ctx, &EMPLOYED_ON, r, on)? != Some(false) {
            out.push(CommissionMember {
                employee: r,
                chairman: out.is_empty(),
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::typed::TableId;

    const T: TableId<CommissionMember> = TableId::new(COMMISSION_TABLE, || COMMISSION_LABEL);

    fn r(n: u128) -> Ref<Employee> {
        Ref::new(kernel::Id::from_u128(n))
    }

    fn draft(e: Option<u128>, chairman: Option<bool>) -> CommissionDraft {
        CommissionDraft {
            employee: e.map(r),
            chairman,
        }
    }

    #[test]
    fn a_member_once_and_one_chairman() {
        let mut errors = Vec::new();
        check_commission(
            T,
            &[
                draft(Some(1), Some(true)),
                draft(Some(2), None),
                draft(Some(1), Some(false)),
                draft(Some(3), Some(true)),
            ],
            None,
            &mut errors,
        );
        let paths: Vec<&str> = errors.iter().map(|e| e.field.as_str()).collect();
        assert_eq!(paths, ["commission[2].employee", "commission[3].chairman"]);
        assert!(errors[0].message.contains("уже є в рядку 1"));
        assert!(errors[1].message.contains("вже позначений у рядку 1"));

        let mut errors = Vec::new();
        check_commission(
            T,
            &[
                draft(Some(1), None),
                draft(Some(2), Some(true)),
                draft(None, None),
            ],
            Some(r(3)),
            &mut errors,
        );
        assert!(errors.is_empty(), "{errors:?}");
    }

    /// Положення № 879 розд. II п. 2.4: the materially responsible person is not a member. The
    /// match is by employee record, and an empty row is not that person.
    #[test]
    fn the_materially_responsible_person_is_not_a_member() {
        let mut errors = Vec::new();
        check_commission(
            T,
            &[
                draft(Some(1), Some(true)),
                draft(Some(2), None),
                draft(None, None),
            ],
            Some(r(2)),
            &mut errors,
        );
        let paths: Vec<&str> = errors.iter().map(|e| e.field.as_str()).collect();
        assert_eq!(paths, ["commission[1].employee"]);
        assert!(
            errors[0]
                .message
                .contains("рядок 2: це матеріально відповідальна особа"),
            "{errors:?}"
        );
    }

    #[test]
    fn the_chairman_goes_first() {
        let m = |n, chairman| CommissionMember {
            employee: r(n),
            chairman,
        };
        assert_eq!(
            in_order(&[m(1, false), m(2, true), m(3, false)]),
            [m(2, true), m(1, false), m(3, false)]
        );
        // Without a flag the first member chairs.
        assert_eq!(
            in_order(&[m(1, false), m(2, false)]),
            [m(1, true), m(2, false)]
        );
        assert!(in_order(&[]).is_empty());
    }
}
