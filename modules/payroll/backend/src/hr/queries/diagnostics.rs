//! HR diagnostics of the closing step `payroll.check`: the staffing table exceeded; employees on
//! shift or summarized schedules without a timesheet; overdue vacation notices; expired fixed-term
//! contracts whose employee keeps working (ст. 39-1 КЗпП: the contract becomes indefinite);
//! probation ending soon; documents paid by the average that were posted with a preliminary average
//! before the payroll of the month. Without a staffing table, schedules or a vacation schedule the
//! checks are silent: an enterprise that keeps none of them is not blamed for what it does not
//! keep.

use chrono::Days;
use engine::prelude::*;
use engine::typed::TypedRow;

use crate::hr::documents::disciplinary_action::DisciplinaryActionHeader;
use crate::hr::documents::hire::HireHeader;
use crate::hr::registers::payroll_hr::HrTermsRecord;
use crate::hr::rules::notices::HrClosingNotice as N;
use engine::notice::Notice;

use crate::domain::text::fmt_date;
use crate::hr::documents::vacation_schedule;
use crate::hr::model::catalogs::employee::{Employee, EmployeeTerms};
use crate::hr::model::catalogs::work_schedule::{ScheduleKind, Schedules};
use crate::hr::queries::employment::Timeline;
use crate::hr::reports::common::recorded;
use crate::model::settings::DIAGNOSTICS_HORIZON_DAYS;

/// The diagnostics of an organization for a month. `paid_in_full` tells whether a document paid by
/// an average has been paid to the employee in full by the end of a day (the settlements of the
/// payroll, `payroll.average_up_to_date`).
pub fn collect(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
    paid_in_full: &dyn Fn(&Id, chrono::NaiveDate) -> Result<bool>,
) -> Result<Vec<Diagnostic>> {
    let mut out = Vec::new();
    let end = period.last_day();
    let probation_ahead = DIAGNOSTICS_HORIZON_DAYS.get(ctx)?;
    // Positions occupied above the staffing table on the end of the month.
    let (doc, rows) = crate::hr::queries::staffing::vacancies(ctx, org, end)?;
    if doc.is_some() {
        for r in rows.iter().filter(|r| r.occupied > r.units) {
            let name = |id: Option<Id>| {
                // saturate: text for the user: a missing value shows as empty text
                id.map(|i| ctx.repr(&i.to_string()).unwrap_or_default())
                    // saturate: text for the user: a missing value shows as empty text
                    .unwrap_or_default()
            };
            out.push(
                Notice::new(
                    N::StaffOver,
                    format!(
                        "Посада «{}» у підрозділі «{}» на {}: зайнято {}, штатних одиниць {}",
                        name(r.position),
                        name(r.division),
                        fmt_date(end),
                        r.occupied.value().normalize(),
                        r.units.value().normalize()
                    ),
                )
                .into(),
            );
        }
    }
    let schedules = Schedules::load(ctx, org)?;
    let sheets = crate::hr::documents::time_sheet::Timesheets::load(ctx, org, None)?;
    let today = ctx.today();
    let absences = crate::hr::queries::employment::Absences::load(ctx, org, None)?;
    for emp in Employee::list(ctx, org)? {
        if emp.employment.is_contractor() {
            continue;
        }
        let tl = Timeline::load(ctx, org, &emp)?;
        if !tl.employed_any(period.first_day(), end) {
            continue;
        }
        let s = schedules.of(&emp, &tl, end);
        if (matches!(s.kind, ScheduleKind::Roster | ScheduleKind::Cycle) || s.summarized)
            && sheets.worked(&emp.id, period).is_none()
        {
            out.push(
                Notice::new(
                    N::TimesheetMissing,
                    format!(
                        "«{}» працює за графіком «{}», а табеля за {} немає",
                        emp.name,
                        s.name,
                        period.label_ua()
                    ),
                )
                .into(),
            );
        }
        let item = ctx.catalog_item_opt(&emp.id)?;
        let records = ctx.info_history(
            crate::hr::registers::payroll_hr::HR_REGISTER,
            Some(org),
            &[&emp.id.to_string()],
        )?;
        // The latest record that holds the date, else the card (a damaged value is an error of its
        // field).
        let latest = |(in_record, on_card): (
            engine::typed::FieldId<chrono::NaiveDate>,
            engine::typed::FieldId<chrono::NaiveDate>,
        )|
         -> Result<Option<chrono::NaiveDate>> {
            if let Some(v) = recorded(records.iter(), in_record)? {
                return Ok(Some(v));
            }
            match &item {
                Some(i) => i.data.read(on_card),
                None => Ok(None),
            }
        };
        let (rec, card) = (HrTermsRecord::F, EmployeeTerms::F);
        if let Some(e) = latest((rec.contract_end.any(), card.contract_end.any()))?
            && e < end
            && tl.is_employed_on(e + Days::new(1))
            && tl.employment_end(e).is_none_or(|x| x > e)
        {
            out.push(
                Notice::new(
                    N::ContractExpiredWorking,
                    format!("Строковий договір «{}» закінчився {}, а працівник працює далі", emp.name, fmt_date(e)),
                )
                .cause("ч. 1 ст. 39-1 КЗпП: якщо після закінчення строку трудові відносини фактично тривають і жодна із сторін не вимагає їх припинення, дія договору вважається продовженою на невизначений строк")
                .into(),
            );
        }
        // ч. 3 ст. 27 КЗпП: the days the employee did not work are not in the term
        let probation = match latest((rec.probation_end.any(), card.probation_end.any()))? {
            Some(order_end) => {
                let start = tl.employment_start(today);
                Some(
                    crate::hr::queries::probation::probation_end(
                        ctx, &absences, &emp.id, start, order_end,
                    )?
                    .0,
                )
            }
            None => None,
        };
        if let Some(p) = probation
            && p >= today
            && p <= kernel::dates::add_days(today, probation_ahead.get())
        {
            out.push(
                Notice::new(
                    N::ProbationEnding,
                    format!("Випробування «{}» закінчується {}", emp.name, fmt_date(p)),
                )
                .into(),
            );
        }
    }
    // Notices to the ТЦК give a warning before the deadline (п. 34 Порядку № 1487) and an error
    // after it (the engine escalates it on «today»).
    for p in crate::hr::documents::tck_notice::pending(ctx, org, None)? {
        if p.date > end {
            continue;
        }
        // A hire or dismissal is reported within 7 days (абз. 5 п. 34). A transfer to another
        // position or a change of the name, the passport or an address is reported «щомісяця до 5
        // числа» (абз. 14 п. 34), so the last day is the 4th of the next month.
        let Some(deadline) = p.deadline else {
            continue;
        };
        let what = p.what();
        let sep = if p.order.is_some() { " " } else { ": " };
        let n = Notice::new(
            N::TckNoticeOverdue,
            format!(
                "Не подано повідомлення ТЦК про «{}»{sep}{what}: строк до {}",
                p.employee.name,
                fmt_date(deadline)
            ),
        );
        let n = match &p.order {
            Some(o) => n.link(Link::Document { id: o.id }),
            None => n.link(Link::Catalog {
                catalog_type: "employee".into(),
                id: p.employee.id,
            }),
        };
        out.push(Diagnostic::from(n).until(deadline));
    }
    // A hire in the month without military registration data: no notice to the ТЦК is generated for
    // it (абз. 5 п. 34 Порядку № 1487).
    let hires = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![crate::hr::queries::employment::doc_types::HIRE.into()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    for d in hires {
        let f = HireHeader::F;
        let (Some(e), Some(start)) = (d.header.read(f.employee)?, d.header.read(f.start_date)?)
        else {
            continue;
        };
        let e = e.id();
        if Period::of(start) != period {
            continue;
        }
        let Ok(emp) = Employee::load(ctx, &e) else {
            continue;
        };
        if let Some(n) = crate::hr::queries::military::military_data_missing(ctx, &emp, start)? {
            out.push(
                n.cause("абз. 2, 5 п. 34 Порядку військового обліку (постанова КМУ № 1487): під час прийняття перевіряють військово-обліковий документ і в семиденний строк з дня наказу подають до ТЦК повідомлення про зміну облікових даних")
                    .link(Link::Document { id: d.id })
                    .into(),
            );
        }
    }
    // Notices of the vacation schedule that were not given in time.
    for r in vacation_schedule::posted_rows(ctx, org, period.year())? {
        if r.notified_on.is_none()
            && r.notify_by <= end
            && r.start > r.notify_by
            && today > r.notify_by
            && today < r.start
        {
            out.push(
                Notice::new(
                    N::VacationNoticeOverdue,
                    format!(
                        "Про відпустку з {} не повідомлено до {} ({}, ч. 11 ст. 10 Закону «Про відпустки»)",
                        fmt_date(r.start),
                        fmt_date(r.notify_by),
                        // saturate: text for the user: a missing value shows as empty text
                        ctx.repr(&r.employee.to_string()).unwrap_or_default()
                    ),
                )
                .link(Link::Document { id: r.doc })
                .into(),
            );
        }
    }
    out.extend(super::sick_percent_check::diagnostics(ctx, org, period)?);
    out.extend(f5(ctx, org, period)?);
    out.extend(crate::hr::documents::average_check::closing(
        ctx,
        org,
        period,
        paid_in_full,
    )?);
    Ok(out)
}

/// Closing diagnostics of Ф5 for a month (step `payroll.check`).
fn f5(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<Vec<Diagnostic>> {
    let mut out = crate::hr::queries::military::diagnostics(ctx, org, period)?;
    for a in crate::hr::queries::discipline::actions(ctx, org, None, None)? {
        if a.date > period.last_day() || a.date < period.first_day() {
            continue;
        }
        let doc = ctx.document(&a.doc)?;
        if doc
            .header
            .read(DisciplinaryActionHeader::F.announced_on)?
            .is_none()
        {
            out.push(
                Notice::new(
                    N::DisciplinaryUnannounced,
                    format!(
                        "Стягнення {} від {} ({}) не повідомлено працівникові під розписку (ст. 149 КЗпП)",
                        a.number,
                        crate::domain::text::fmt_date(a.date),
                        // saturate: text for the user: a missing value shows as empty text
                        ctx.repr(&a.employee.to_string()).unwrap_or_default()
                    ),
                )
                .link(Link::Document { id: a.doc })
                .into(),
            );
        }
    }
    Ok(out)
}
