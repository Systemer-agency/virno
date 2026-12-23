//! The employees of a timesheet and what «Заповнити» changed among them.
//!
//! A timesheet's employees are those of its body: the rows, then the employees that have only
//! cells. The «працівники × дні» grid (`hr.timeSheetGrid.get`) shows them, so the grid and the
//! saved document never disagree about whom the timesheet is about. «Заповнити» rebuilds them from
//! the schedule of the month and the division; its response names whom it added and whom it
//! removed, and why, instead of changing the timesheet silently.

use engine::prelude::*;
use engine::typed::TypedRow;
use serde::Serialize;

use crate::hr::documents::time_sheet::cells::read_cells;
use crate::hr::documents::time_sheet::{T_ROWS, TimesheetHeader, TimesheetRow};
use crate::hr::queries::employment::Timeline;

/// The timesheet's employees in document order: its rows, then those that have only cells.
pub fn employees(doc: &Document) -> Result<Vec<Id>> {
    let mut ids: Vec<Id> = Vec::new();
    for r in doc.rows(T_ROWS) {
        if let Some(e) = r.read(TimesheetRow::F.employee)? {
            ids.push(e.id());
        }
    }
    for c in read_cells(doc)? {
        ids.push(c.employee);
    }
    let mut seen = std::collections::HashSet::new();
    ids.retain(|id| seen.insert(*id));
    Ok(ids)
}

/// An employee «Заповнити» added to the timesheet by the schedule.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Added {
    pub employee: Id,
    pub name: String,
}

/// An employee «Заповнити» removed from the timesheet, with the reason.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Removed {
    pub employee: Id,
    pub name: String,
    pub reason: String,
}

/// What «Заповнити» changed among a timesheet's employees (the `fill` field of the
/// `hr.timeSheet.fill` response). `message` is the line the client shows. `kept` lists the
/// employees added by hand that the fill keeps although the schedule of the header has no place for
/// them, with the reason («не в підрозділі на період»).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FillSummary {
    pub added: Vec<Added>,
    pub removed: Vec<Removed>,
    pub kept: Vec<Removed>,
    pub message: String,
}

fn name_of(ctx: &ReadCtx<'_>, id: &Id) -> Result<String> {
    ctx.repr(&id.to_string())
}

/// Why the fill of [`TimesheetHeader`] `period` / `division` has no place for the employee: a
/// civil-law contractor, not employed in the month, of another division.
fn reason(ctx: &ReadCtx<'_>, doc: &Document, id: &Id) -> Result<String> {
    let h = TimesheetHeader::F;
    let Some(emp) = super::cells::employee_opt(ctx, id)? else {
        return Ok("працівника не знайдено".into());
    };
    if emp.employment.is_contractor() {
        return Ok("працює за цивільно-правовим договором — не входить до табеля".into());
    }
    let Some(p) = doc.header.read(h.period)? else {
        return Ok("не входить до складу за графіком".into());
    };
    let tl = Timeline::load(ctx, &doc.org, &emp)?;
    if tl.clip(p.first_day(), p.last_day()).is_empty() {
        return Ok(format!("не працює в місяці табеля ({})", p.label_ua()));
    }
    if let Some(division) = doc.header.read(h.division)?.map(|r| r.id()) {
        let name = ctx.repr(&division.to_string())?;
        return Ok(format!("не працює в підрозділі «{name}»"));
    }
    Ok("не входить до складу за графіком".into())
}

/// The summary of «Заповнити»: the employees of `filled` against those of `before` (the body as
/// sent). An employee removed keeps none of their cells (the cells «Змінено вручну» keep them).
pub fn fill_summary(
    ctx: &ReadCtx<'_>,
    before: &Document,
    filled: &Document,
) -> Result<FillSummary> {
    let was = employees(before)?;
    let now = employees(filled)?;
    let mut added = Vec::new();
    for id in now.iter().filter(|id| !was.contains(id)) {
        added.push(Added {
            employee: *id,
            name: name_of(ctx, id)?,
        });
    }
    let mut removed = Vec::new();
    for id in was.iter().filter(|id| !now.contains(id)) {
        removed.push(Removed {
            employee: *id,
            name: name_of(ctx, id)?,
            reason: reason(ctx, before, id)?,
        });
    }
    // Collects the employees added by hand for whom the schedule of the header has no place.
    let mut kept = Vec::new();
    if let Some(p) = filled.header.read(TimesheetHeader::F.period)? {
        let division = filled
            .header
            .read(TimesheetHeader::F.division)?
            .map(|r| r.id());
        let planner = crate::hr::documents::time_sheet::cells::Planner::load(ctx, &filled.org, p)?;
        let by_schedule: Vec<Id> = planner
            .employees(p, division)?
            .into_iter()
            .map(|(e, _)| e.id)
            .collect();
        for r in filled.rows(T_ROWS) {
            let Some(id) = r.read(TimesheetRow::F.employee)?.map(|e| e.id()) else {
                continue;
            };
            if r.read(TimesheetRow::F.manual)? == Some(true) && !by_schedule.contains(&id) {
                kept.push(Removed {
                    employee: id,
                    name: name_of(ctx, &id)?,
                    reason: reason(ctx, filled, &id)?,
                });
            }
        }
    }
    let mut message = format!("додано за графіком: {}", added.len());
    if !removed.is_empty() {
        let who: Vec<String> = removed
            .iter()
            .map(|r| format!("{} — {}", r.name, r.reason))
            .collect();
        message.push_str(&format!("; прибрано: {}", who.join("; ")));
    }
    if !kept.is_empty() {
        let who: Vec<String> = kept
            .iter()
            .map(|r| format!("{} — {}", r.name, r.reason))
            .collect();
        message.push_str(&format!("; лишено доданих вручну: {}", who.join("; ")));
    }
    Ok(FillSummary {
        added,
        removed,
        kept,
        message,
    })
}
