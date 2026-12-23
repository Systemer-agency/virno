//! Dismissal as a disciplinary action: an order created «на підставі» the action gets the ground
//! and the article from it. The action must be in force and of the kind «Звільнення», and the
//! dismissal is checked against the terms of ст. 148 КЗпП.

use chrono::NaiveDate;
use engine::document::BasedOnCheck;
use engine::notice::Notice;
use engine::prelude::*;

use crate::hr::rules::notices::HrDocNotice as N;
use engine::typed::{DocDraft, FromBasis, Remainder, Taken, TypedRow, draft_of};

use super::{Dismissal, DismissalBasis, DismissalHeader};
use crate::domain::text::fmt_date;
use crate::hr::documents::disciplinary_action::{
    DISCIPLINARY_ACTION, DisciplinaryAction, DisciplinaryActionHeader, DisciplinaryBasis,
    DisciplinaryKind,
};
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::queries::discipline::active;

/// «Звільнення» entered on the basis of a dismissal action: the employee, the basis and the
/// reference. The action is read as a draft: a malformed value is not carried.
impl FromBasis<DisciplinaryAction> for Dismissal {
    fn from_basis(
        basis: &DocDraft<DisciplinaryAction>,
        taken: &Taken,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let f = DismissalHeader::F;
        if let Some(e) = basis.header.employee {
            doc.header.write(f.employee, e);
        }
        // The action's code is also the dismissal's.
        if let Some(b) = basis.header.dismissal_basis {
            doc.header.write(f.basis_code, b.basis());
        }
        doc.header.write(
            f.disciplinary_action,
            engine::typed::Link::new(basis.doc.id),
        );
        doc.header.write(
            f.reason,
            format!(
                "наказ про застосування дисциплінарного стягнення {} від {}",
                basis.doc.number,
                fmt_date(basis.doc.date)
            ),
        );
        Ok(taken.whole())
    }
}

/// «Звільнення» on the basis of a disciplinary action: only of a posted action of the kind
/// «звільнення» (a reprimand is a separate action, ч. 2 ст. 149 КЗпП).
pub fn dismissal_based_on_check(src: &Document) -> Result<BasedOnCheck> {
    if src.doc_type == DISCIPLINARY_ACTION
        && src.header.read(DisciplinaryActionHeader::F.kind)? != Some(DisciplinaryKind::Dismissal)
    {
        Ok(BasedOnCheck::unavailable(
            "Звільнення вводиться на підставі стягнення у вигляді звільнення, а не догани",
        ))
    } else {
        Ok(BasedOnCheck::available().needs_post())
    }
}

/// Validates the reference of a dismissal to its disciplinary action: the action must be posted, of
/// the same employee, a dismissal and not later than the last working day.
pub fn validate_dismissal(
    ctx: &dyn engine::BoundedReads,
    doc: &DocDraft<Dismissal>,
    emp: &Employee,
    date: NaiveDate,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let field = DismissalHeader::F.disciplinary_action;
    let Some(a) = doc.header.disciplinary_action else {
        return Ok(());
    };
    let Ok(src) = ctx.document(&a.id()) else {
        errors.push(field.error("Стягнення не знайдено"));
        return Ok(());
    };
    if src.doc_type != DISCIPLINARY_ACTION || src.status != DocStatus::Posted {
        errors.push(field.error(format!(
            "{} не є проведеним дисциплінарним стягненням",
            src.number
        )));
        return Ok(());
    }
    // The action is a document of this module, read by its structure (a malformed value is blank).
    let action = draft_of::<DisciplinaryAction>(src);
    let (number, src_date) = (&action.doc.number, action.doc.date);
    if action.header.employee.map(|r| r.id()) != Some(emp.id) {
        errors.push(field.error(format!(
            "Стягнення {number} застосовано до іншого працівника"
        )));
    } else if action.header.kind != Some(DisciplinaryKind::Dismissal) {
        errors.push(field.error(format!(
            "Стягнення {number} — догана, а не звільнення: за одне порушення — лише одне стягнення (ч. 2 ст. 149 КЗпП)"
        )));
    } else if src_date > date {
        errors.push(field.error(format!(
            "Наказ про стягнення {number} від {} пізніший за останній робочий день",
            fmt_date(src_date)
        )));
    }
    Ok(())
}

/// Reminds about ст. 147–149 for disciplinary grounds entered without the order of the action (for
/// the earlier action of п. 3 ч. 1 ст. 40 КЗпП, see [`earlier_action_warnings`]).
pub fn dismissal_warnings(doc: &Document) -> Result<Vec<Notice>> {
    let f = DismissalHeader::F;
    let mut out = Vec::new();
    let basis = doc.header.read(f.basis_code)?;
    let (Some(_), Some(_)) = (
        doc.header.read(f.employee)?,
        doc.header.read(f.dismissal_date)?,
    ) else {
        return Ok(out);
    };
    let disciplinary = basis.is_some_and(|b| DisciplinaryBasis::ALL.iter().any(|d| d.basis() == b));
    if disciplinary && doc.header.blank_at(f.disciplinary_action) {
        out.push(Notice::on(N::DismissalDisciplinaryActionMissing, FieldError::new(
            f.disciplinary_action.name(),
            "Звільнення за цією підставою — дисциплінарне стягнення: оформіть «Дисциплінарне стягнення» (пояснення, строки ст. 148, 149 КЗпП) і введіть звільнення на його підставі",
        )));
    }
    Ok(out)
}

/// п. 3 ч. 1 ст. 40 КЗпП: warns if no disciplinary action is in force before the dismissal. It
/// reads other orders, so it is a warning of the posting, not of the form.
pub fn earlier_action_warnings(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<Notice>> {
    let f = DismissalHeader::F;
    let mut out = Vec::new();
    // Only the basis п. 3 ч. 1 ст. 40 needs an earlier action.
    if doc.header.read(f.basis_code)? != Some(DismissalBasis::Art40P3) {
        return Ok(out);
    }
    let (Some(e), Some(date)) = (
        doc.header.read(f.employee)?,
        doc.header.read(f.dismissal_date)?,
    ) else {
        return Ok(out);
    };
    let own = doc.header.read(f.disciplinary_action)?.map(|r| r.id());
    let earlier = active(ctx, &doc.org, e, date, None)?
        .into_iter()
        .any(|a| Some(a.doc) != own);
    if !earlier {
        out.push(Notice::on(N::DismissalNoEarlierAction, FieldError::new(
            f.basis_code.name(),
            format!(
                "Немає чинного на {} дисциплінарного стягнення: звільнення за п. 3 ч. 1 ст. 40 КЗпП можливе, лише якщо до працівника раніше застосовувалися заходи дисциплінарного стягнення",
                fmt_date(date)
            ),
        )));
    }
    Ok(out)
}
