//! The unused vacation days of the dismissal
//! ([`crate::hr::queries::vacation_rights`]):
//! proposed by the working years and written off from `hr.vacation_days`.

use engine::notice::Notice;
use engine::prelude::*;

use crate::hr::rules::notices::HrDocNotice as N;
use engine::typed::{AnyDocRef, Ref, RegisterRecord, TypedRow};
use kernel::FractionalDays;

use super::DismissalHeader;
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::queries::employment::Timeline;
use crate::hr::queries::vacation_rights::*;
use crate::hr::registers::hr_vacation_days::{VACATION_DAYS, VacationDaysMove};

/// `hr.dismissal`: the proposed unused days on the dismissal date (ст. 24 Закону «Про відпустки»)
/// and the days granted in advance.
pub fn propose_dismissal_days(ctx: &dyn engine::BoundedReads, doc: &mut Document) -> Result<()> {
    let f = DismissalHeader::F;
    doc.header.unset(f.unused_vacation_days_proposed);
    doc.header.unset(f.advance_vacation_days);
    let (Some(eid), Some(date)) = (
        doc.header.read(f.employee)?,
        doc.header.read(f.dismissal_date)?,
    ) else {
        return Ok(());
    };
    let Ok(emp) = Employee::load(ctx, &eid.id()) else {
        return Ok(());
    };
    let tl = Timeline::load_excluding(ctx, &doc.org, &emp, Some(AnyDocRef(doc.id)))?;
    if !tl.is_employed_on(date) {
        return Ok(());
    }
    let r = rights(ctx, &doc.org, &emp, &tl, date, Some(AnyDocRef(doc.id)))?;
    // The days as the decimal text they were written as: «12.5».
    doc.header
        .write(f.unused_vacation_days_proposed, r.unused().normalized());
    if r.advance().is_positive() {
        doc.header
            .write(f.advance_vacation_days, r.advance().normalized());
    }
    Ok(())
}

/// Movements of a posted dismissal: the compensated days (−) by kind and working year, FIFO.
pub fn post_dismissal(ctx: &dyn PostingReads, doc: &Document, set: &mut MovementSet) -> Result<()> {
    if ctx.app().register_def(VACATION_DAYS).is_err() {
        return Ok(());
    }
    let f = DismissalHeader::F;
    let days = doc
        .header
        .read(f.unused_vacation_days)?
        // saturate: blank days are none (0), as the form shows them
        .map_or(FractionalDays::ZERO, FractionalDays::from);
    let mut left = days;
    let (Some(eid), Some(date)) = (
        doc.header.read(f.employee)?,
        doc.header.read(f.dismissal_date)?,
    ) else {
        return Ok(());
    };
    let eid = eid.id();
    if !left.is_positive() {
        return Ok(());
    }
    let emp = Employee::load(ctx, &eid)?;
    let tl = Timeline::load_excluding(ctx, &doc.org, &emp, Some(AnyDocRef(doc.id)))?;
    let r = rights(ctx, &doc.org, &emp, &tl, date, Some(AnyDocRef(doc.id)))?;
    // The compensated days are the balance rounded by the policy, and the whole balance is written
    // off: 12,4 paid as 12 leaves no 0,4, and paid as 13 leaves no −0,6.
    let unused = r.unused();
    if unused.is_positive() && round_days(unused, super::days_rounding(ctx, doc)?) == days {
        left = unused;
    }
    let mut last = None;
    for y in &r.work_years {
        // The Chornobyl leave is not compensated (ст. 24 ч. 1 Закону «Про відпустки»).
        for k in y.kinds.iter().filter(|k| kind_accumulates(&k.kind)) {
            last = Some((y.from, k.kind.clone()));
            let take = left.min_of(k.balance.positive_part());
            if take.is_positive() {
                set.movement(
                    VacationDaysMove {
                        employee: Ref::new(eid),
                        kind: k.kind.clone(),
                        work_year: y.from,
                        days: take,
                    }
                    .expense(),
                );
                left -= take;
            }
        }
    }
    if left.is_positive()
        && let Some((from, kind)) = last
    {
        set.movement(
            VacationDaysMove {
                employee: Ref::new(eid),
                kind,
                work_year: from,
                days: left,
            }
            .expense(),
        );
    }
    Ok(())
}

/// Hints for a dismissal about the vacations that the compensation (ч. 1 ст. 24 Закону «Про
/// відпустки», ч. 1 ст. 83 КЗпП) counts by a choice of the program or does not count at all:
/// * the annual additional vacation with several alternative grounds on the card (ст. 7, п. 1 і
///   п. 2 ч. 1 ст. 8) and unused days: the compensation uses the largest ground, but the employee
///   chooses it (ч. 1 ст. 10);
/// * the unused leave of ст. 16-2 of the calendar year: not compensated (ч. 3 ст. 2, ч. 1 ст. 24),
///   and the employee may use it before the dismissal.
pub fn dismissal_rights_warnings(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<Notice>> {
    let f = DismissalHeader::F;
    let mut out = Vec::new();
    let (Some(eid), Some(date)) = (
        doc.header.read(f.employee)?,
        doc.header.read(f.dismissal_date)?,
    ) else {
        return Ok(out);
    };
    let Ok(emp) = Employee::load(ctx, &eid.id()) else {
        return Ok(out);
    };
    let tl = Timeline::load_excluding(ctx, &doc.org, &emp, Some(AnyDocRef(doc.id)))?;
    if !tl.is_employed_on(date) {
        return Ok(out);
    }
    let r = rights(ctx, &doc.org, &emp, &tl, date, Some(AnyDocRef(doc.id)))?;
    let additional = BalanceKind::Additional.code();
    if r.total(additional).is_some_and(|t| t.balance.is_positive())
        && let Some(item) = ctx.catalog_item_opt(&emp.id)?
    {
        use crate::hr::model::catalogs::employee::{
            AlternativeRight, VacationRightKind, additional_year_days, several_grounds,
            vacation_right_rows,
        };
        let several = several_grounds(&item)?;
        let rights: Vec<AlternativeRight> = vacation_right_rows(&item)?
            .into_iter()
            .filter(|row| row.from.is_none_or(|d| d <= date) && row.to.is_none_or(|d| d >= date))
            .filter_map(|row| {
                let (kind, days) = (row.kind?, row.days?.get());
                (kind.is_alternative_ground() && days > 0).then_some(AlternativeRight {
                    kind,
                    days,
                    weight: days,
                })
            })
            .collect();
        let irregular = |k: VacationRightKind| k == VacationRightKind::AdditionalIrregular;
        let groups = if several {
            // ст. 7 and п. 1 ч. 1 ст. 8 add up: one group, the irregular working day another
            usize::from(rights.iter().any(|r| !irregular(r.kind)))
                + usize::from(rights.iter().any(|r| irregular(r.kind)))
        } else {
            let mut kinds: Vec<&'static str> = rights.iter().map(|r| r.kind.code()).collect();
            kinds.sort_unstable();
            kinds.dedup();
            kinds.len()
        };
        if groups > 1 {
            out.push(Notice::on(N::DismissalAdditionalGroundChosen, FieldError::new(
                f.unused_vacation_days.name(),
                format!(
                    "Компенсацію щорічної додаткової відпустки пораховано за найбільшою підставою ({} к. дн. за робочий рік): підставу обирає працівник (ч. 1 ст. 10 Закону «Про відпустки»). Якщо працівник обрав іншу, виправте дні компенсації",
                    additional_year_days(&rights, several)
                ),
            )));
        }
    }
    if let Some(t) = r
        .total(BalanceKind::Veteran.code())
        .filter(|t| t.balance.is_positive())
    {
        out.push(Notice::on(N::DismissalVeteranLeaveNotCompensated, FieldError::new(
            f.unused_vacation_days.name(),
            format!(
                "Відпустка за ст. 16-2 Закону «Про відпустки» ({} к. дн.) при звільненні не компенсується (ч. 3 ст. 2, ч. 1 ст. 24 Закону «Про відпустки»); працівник може використати її до звільнення",
                t.balance.normalized()
            ),
        )));
    }
    Ok(out)
}
