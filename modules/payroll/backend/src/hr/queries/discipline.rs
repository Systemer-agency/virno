//! The state of an organization's disciplinary actions on a date: the actions with their removal
//! and the end of their year (ст. 151 КЗпП). It is read by `hr.disciplinaryAction.list`, the
//! discipline journal and the incentive order (ч. 3 ст. 151: no incentives while an action is in
//! force).

use chrono::NaiveDate;
use engine::prelude::*;
use engine::typed::{AnyDocRef, Ref, TypedRow};

use crate::hr::documents::disciplinary_action::{
    DISCIPLINARY_ACTION, DisciplinaryActionHeader, DisciplinaryKind,
};
use crate::hr::documents::disciplinary_removal::{DISCIPLINARY_REMOVAL, DisciplinaryRemovalHeader};
use crate::hr::model::norms;

pub const DISCIPLINARY_REGISTER: &str = "hr.disciplinary";

/// ст. 147 КЗпП: the values of [`DisciplinaryKind`].
pub const KINDS: &[(&str, &str)] = DisciplinaryKind::OPTIONS;

/// The label for a kind code («» for an unknown code).
pub fn kind_label(kind: &str) -> &'static str {
    // saturate: text for the user: a missing value shows as empty text
    DisciplinaryKind::parse(kind).map_or("", DisciplinaryKind::label)
}

/// `d` plus `months`: the corresponding date, or the last day of the month (ст. 241-1 КЗпП).
pub fn add_months(d: NaiveDate, months: i64) -> NaiveDate {
    // A negative term, or one beyond the calendar, keeps `d`
    // saturate: an open end (no date «по») is the date it is compared with.
    kernel::Months::of_count(months).after(d).unwrap_or(d)
}

/// The action's own end date for an action imposed on `date`: a year later (ст. 151, 241-1 КЗпП).
pub fn valid_to(ctx: &dyn engine::BoundedReads, date: NaiveDate) -> Result<NaiveDate> {
    let months = i64::from(norms::keys::DISCIPLINARY_VALIDITY_MONTHS.on(ctx, date)?);
    Ok(add_months(date, months))
}

/// A posted action with its state.
#[derive(Debug, Clone, PartialEq)]
pub struct ActionState {
    pub doc: Id,
    pub number: String,
    pub date: NaiveDate,
    pub employee: Id,
    pub kind: String,
    pub violation: String,
    /// A year from the action itself.
    pub own_to: NaiveDate,
    /// Extended by new actions imposed while it was in force (ст. 151 ч. 1).
    pub valid_to: NaiveDate,
    /// The removal: document, number, date.
    pub removed: Option<(Id, String, NaiveDate)>,
}

impl ActionState {
    /// The kind of the action, or `None` for an unknown code.
    pub fn kind_of(&self) -> Option<DisciplinaryKind> {
        DisciplinaryKind::parse(&self.kind)
    }

    /// In force on `d`: imposed, not removed and not expired.
    pub fn active_on(&self, d: NaiveDate) -> bool {
        self.date <= d && d <= self.valid_to && self.removed.as_ref().is_none_or(|r| r.2 > d)
    }
}

pub(crate) fn posted(
    ctx: &dyn PostingReads,
    org: &Id,
    doc_type: &str,
    exclude: Option<AnyDocRef>,
) -> Result<Vec<Document>> {
    if ctx.app().document_meta(doc_type).is_none() {
        return Ok(Vec::new());
    }
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![doc_type.to_string()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    Ok(docs
        .into_iter()
        .filter(|d| exclude.is_none_or(|x| x.id() != d.id))
        .collect())
}

/// Posted actions of an organization (optionally of one employee, without one document), by
/// date, with removals and the extension by later actions.
pub fn actions(
    ctx: &dyn PostingReads,
    org: &Id,
    employee: Option<Ref<engine::kinds::Employee>>,
    exclude: Option<AnyDocRef>,
) -> Result<Vec<ActionState>> {
    let removals: Vec<Document> = posted(ctx, org, DISCIPLINARY_REMOVAL, exclude)?;
    let mut out = Vec::new();
    let (f, removal) = (DisciplinaryActionHeader::F, DisciplinaryRemovalHeader::F);
    for d in posted(ctx, org, DISCIPLINARY_ACTION, exclude)? {
        let Some(emp) = d.header.read(f.employee)?.map(|e| e.id()) else {
            continue;
        };
        if employee.is_some_and(|e| e.id() != emp) {
            continue;
        }
        let own_to = valid_to(ctx, d.date)?;
        let mut removed = None;
        for r in &removals {
            if r.header.read(removal.action)?.map(|a| a.id()) == Some(d.id) {
                removed = Some((r.id, r.number.clone(), r.date));
                break;
            }
        }
        out.push(ActionState {
            doc: d.id,
            number: d.number.clone(),
            date: d.date,
            employee: emp,
            // The code (empty if blank).
            kind: d.header.read_code(f.kind)?,
            // saturate: a blank value means it was not entered (none / 0 / empty), as the form
            // shows it
            violation: d.header.read(f.violation)?.unwrap_or_default(),
            own_to,
            valid_to: own_to,
            removed,
        });
    }
    out.sort_by(|a, b| a.date.cmp(&b.date).then(a.number.cmp(&b.number)));
    // A new action imposed while the previous one is in force keeps the previous one in force until
    // the new one ends (ст. 151 ч. 1 КЗпП; the interpretation is unverified).
    loop {
        let mut changed = false;
        for i in 0..out.len() {
            for j in 0..out.len() {
                if i == j || out[j].employee != out[i].employee || out[j].date <= out[i].date {
                    continue;
                }
                let a = &out[i];
                let removed_before = a.removed.as_ref().is_some_and(|r| r.2 <= out[j].date);
                if out[j].date <= a.valid_to && !removed_before && out[j].valid_to > a.valid_to {
                    out[i].valid_to = out[j].valid_to;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    Ok(out)
}

/// Actions of an employee in force on a date.
pub fn active(
    ctx: &dyn PostingReads,
    org: &Id,
    employee: Ref<engine::kinds::Employee>,
    date: NaiveDate,
    exclude: Option<AnyDocRef>,
) -> Result<Vec<ActionState>> {
    Ok(actions(ctx, org, Some(employee), exclude)?
        .into_iter()
        .filter(|a| a.active_on(date))
        .collect())
}
