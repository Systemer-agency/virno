//! The business trip order: document `hr.business_trip` («Відрядження») with one or more
//! travellers.
//!
//! КЗпП ст. 121 (zakon.rada.gov.ua/laws/show/322-08, ред. від 04.11.2026): the job (position) is
//! kept for the whole trip (ч. 4). Under ч. 5, «оплата праці за виконану роботу здійснюється
//! відповідно до умов, визначених трудовим або колективним договором, і розмір такої оплати праці
//! не може бути нижчим середнього заробітку»: the monthly payroll pays the days by the salary of
//! the terms if it is higher than the average, otherwise by the average; the per diem, travel and
//! lodging are reimbursed through the advance report (mod-cash). The average is that of Порядок
//! № 100 (п. 2, 8): 2 calendar months before the month of the trip over the worked days of those
//! months, the same calculation as `payroll.average_payment` with the reason «відрядження»
//! ([`crate::payroll::documents::average_payment`]). The worked days and the paid days of the trip
//! follow the traveller's schedule (п. 8 абз. 1: «які мають бути оплачені»; the shifts of a shift
//! schedule, the production calendar on the five-day week).
//!
//! A posted order creates an absence `AveragePaid` for every traveller: the salary does not pay
//! those working days, and the monthly payroll accrues `business_trip_avg` month by month, the
//! greater of the salary of those days and the average
//! ([`crate::payroll::documents::average_payment::payroll_rows`],
//! [`crate::payroll::calc::salary::contract_pay`]). The column «Оплата за середнім» of the order
//! shows the average, and the timesheet marks the days ВД (07). The order itself has no movements.
//! An «Оплата за середнім заробітком» for the same days, a vacation or a sick leave cannot be
//! posted over it (and vice versa), so the trip is never paid twice.

pub mod model;
pub mod print {
    pub mod business_trip_order;
}

use engine::document::Phase;
use engine::explain::Subject;
use engine::prelude::*;

use crate::hr::rules::notices::HrDocNotice as N;
use engine::notice::Notice;
use engine::typed::{AnyDocRef, DocDraft, DocInvariants, TypedRow};
use kernel::trace::{Source, Unit};
use kernel::{Days, WorkingDays};
use rust_decimal_macros::dec;

use crate::domain::text::fmt_date;
use crate::hr::Schedules;
use crate::hr::documents::common::preview_inputs_scheduled;
use crate::hr::model::calendar::Calendar;
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::queries::employment::{Absence, AbsenceKind, Absences, Timeline};
use crate::payroll::explain_average as rule;

pub use model::{
    BusinessTripHeader, BusinessTripTables, BusinessTripTotals, TravellerRow, TripKind,
};

pub const BUSINESS_TRIP: &str = "hr.business_trip";
/// The table part of the travellers ([`BusinessTripTables::F`]`.travellers`).
pub const T_TRAVELLERS: &str = BusinessTripTables::F.travellers.name();

/// The kinds of a trip, as `advance_report.tripKind` of mod-cash.
pub const TRIP_KINDS: &[(&str, &str)] = TripKind::OPTIONS;

/// The absences of the travellers of a business trip document (one per row with dates).
pub fn absences(d: &Document) -> Result<Vec<Absence>> {
    let f = TravellerRow::F;
    let mut out = Vec::new();
    for r in d.rows(T_TRAVELLERS) {
        let (Some(employee), Some(from), Some(to)) =
            (r.read(f.employee)?, r.read(f.from)?, r.read(f.to)?)
        else {
            continue;
        };
        let employee = employee.id();
        if to < from {
            continue;
        }
        out.push(Absence {
            doc: d.id,
            number: d.number.clone(),
            employee,
            kind: AbsenceKind::AveragePaid,
            from,
            to,
            percent: None,
            short_tenure: false,
            cause: String::new(),
            open_end: false,
        });
    }
    Ok(out)
}

engine::document_kind!(
    /// «Відрядження».
    pub BusinessTrip = BUSINESS_TRIP
);

impl DocumentType for BusinessTrip {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(BUSINESS_TRIP, "Відрядження", "Відрядження")
            .total_labels(&[engine::meta::total_labels::TOTAL])
            .number_prefix("ВДР-")
            .printable()
            .header_of::<BusinessTripHeader>()
            .tables_of::<BusinessTripTables>()
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let cal = Calendar::load(ctx)?;
        let f = TravellerRow::F;
        // Only the travellers' shifts are read (by the index of the parties).
        let mut travellers: Vec<Id> = Vec::new();
        for r in doc.rows(T_TRAVELLERS) {
            if let Some(e) = r.read(f.employee)? {
                travellers.push(e.id());
            }
        }
        let schedules = Schedules::load_of(ctx, &doc.org, &travellers)?;
        let mut total = Amount::ZERO;
        let mut rows = std::mem::take(doc.rows_mut(T_TRAVELLERS));
        let ex = ctx.explain();
        let (mut traces, mut averages) = (Vec::new(), Vec::new());
        for (i, r) in rows.iter_mut().enumerate() {
            r.unset(f.days);
            r.unset(f.working_days);
            r.unset(f.avg_daily);
            r.unset(f.amount);
            let (Some(from), Some(to)) = (r.read(f.from)?, r.read(f.to)?) else {
                continue;
            };
            if to < from {
                continue;
            }
            r.write(f.days, Days::between(from, to));
            // The working days of the production calendar until the traveller is known.
            r.write(
                f.working_days,
                WorkingDays::new(i64::from(cal.working_days(from, to))),
            );
            let Some(e) = r.read(f.employee)? else {
                continue;
            };
            let Some(item) = ctx.catalog_item_opt(&e.id())? else {
                continue;
            };
            let Ok(emp) = Employee::from_item(&item) else {
                continue;
            };
            // Порядок № 100, п. 8 абз. 1: the days the traveller would have worked are the working
            // days (shifts) of the traveller's schedule, or those of the production calendar on the
            // five-day week (as `payroll.average_payment` counts them).
            let tl = Timeline::load(ctx, &doc.org, &emp)?;
            let working =
                WorkingDays::new(i64::from(schedules.pay_days(&cal, &emp, &tl, from, to)));
            r.write(f.working_days, working);
            let (avg, _) = trip_average(ctx, doc, &emp, from, &schedules)?;
            // The pay by the average with its trace (rule `payroll.average_pay`):
            // `average × working days`; the monthly payroll compares it with the salary of those
            // days.
            let mut c = ex.calc();
            let n = c.days("days", working.get(), move || {
                Source::field(format!("{T_TRAVELLERS}/{i}/{}", f.working_days.name()))
            });
            let hundred = c.operand("percent", dec!(100), Unit::Percent, Source::Constant);
            let v = avg.pay_t(&mut c, &n, &hundred);
            let amount = v.amount();
            r.write(f.avg_daily, avg.daily);
            r.write(f.amount, amount);
            total += amount;
            traces.push((i, c.finish(rule::AVERAGE_PAY, &v)));
            if ex.is_on() {
                averages.push((i, avg.shown_trace()));
            }
        }
        *doc.rows_mut(T_TRAVELLERS) = rows;
        doc.totals.write(BusinessTripTotals::F.total, total);
        for (i, trace) in traces {
            ex.put(|| Subject::cell(T_TRAVELLERS, i, f.amount.name()), trace);
        }
        for (i, trace) in averages {
            ex.put(|| Subject::cell(T_TRAVELLERS, i, f.avg_daily.name()), trace);
        }
        Ok(())
    }

    /// If a base month has no payroll yet, the average is preliminary. The accruals of the base
    /// months are other documents, so this is a warning of the posting, not of the form.
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase != Phase::Commit || !out.shows_warnings() {
            return Ok(());
        }
        let f = TravellerRow::F;
        let schedules = Schedules::load(ctx, &doc.org)?;
        for (i, r) in doc.rows(T_TRAVELLERS).iter().enumerate() {
            let (Some(e), Some(from)) = (r.read(f.employee)?, r.read(f.from)?) else {
                continue;
            };
            let Some(item) = ctx.catalog_item_opt(&e.id())? else {
                continue;
            };
            let Ok(emp) = Employee::from_item(&item) else {
                continue;
            };
            let (avg, unaccrued) = trip_average(ctx, doc, &emp, from, &schedules)?;
            if unaccrued.is_empty() {
                continue;
            }
            out.notice(Notice::on(N::BusinessTripAveragePreliminary, FieldError::new(
                format!("{T_TRAVELLERS}[{i}].{}", f.avg_daily.name()),
                format!(
                    "Працівники, рядок {}: зарплату за {} ще не нараховано — середньоденна {} попередня: за нарахованими місяцями, без заробітку й днів ненарахованих (п. 8 Порядку № 100). Оплату днів відрядження за Порядком № 100 (два місяці перед місяцем відрядження) остаточно рахує нарахування зарплати за {}",
                    i + 1,
                    unaccrued.join(", "),
                    crate::domain::text::fmt_amount(avg.daily),
                    Period::of(from).label_ua()
                ),
            )));
        }
        Ok(())
    }

    fn post(&self, _ctx: &PostingCtx<'_>, _doc: &Document) -> Result<MovementSet> {
        // The pay is accrued by the monthly payroll of each month of the trip.
        Ok(MovementSet::new())
    }
}

/// The average of a traveller (Порядок № 100, п. 2 абз. 4 і п. 8: the two calendar months before
/// the month of the trip) and the months of that base period in which the employee worked but has
/// no accrual yet, because the order is issued before the payroll of the previous month. Порядок
/// № 100, п. 8 абз. 1: the daily average is the earnings «за фактично відпрацьовані протягом двох
/// місяців робочі дні» divided by the number of those days. The earnings and the days come from the
/// same months, so a month without its accrual is left out of both: otherwise 20 000 of December
/// over the days of December and January would give 444,44 instead of 20 000 / 23 = 869,57. The
/// order shows this preliminary average with a warning; once the month is accrued, the order shows
/// the final one, and the payroll of the trip month pays it in full. The worked days are those of
/// the traveller's schedule (п. 8 абз. 1; as the payroll counts them).
fn trip_average(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    emp: &Employee,
    from: chrono::NaiveDate,
    schedules: &Schedules,
) -> Result<(crate::payroll::Average, Vec<String>)> {
    // Accruals dated before the trip belong to its base period, even if the order is dated earlier
    // than the payroll of the previous month.
    let bound = crate::hr::documents::common::event_bound(doc, from);
    // The average is preliminary while a base month is not accrued; the labels become the warning
    // of the order.
    preview_inputs_scheduled(ctx, doc, emp, bound, schedules, |i| {
        i.order_100_other_trip(ctx, from)
            .map(|(avg, labels)| (avg.preliminary(), labels))
    })
}

/// The invariants of the business trip order (`engine::typed::DocInvariants`): at least one
/// traveller; the period of each row is ordered, the employee is employed throughout it, and it
/// does not overlap the other absences or an earlier row of the same employee. The order is read as
/// a draft; a malformed value is an error of its field and stops the document's own checks.
impl DocInvariants for BusinessTrip {
    type Reading = DocDraft<BusinessTrip>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let (travellers, f) = (BusinessTripTables::F.travellers, TravellerRow::F);
        let org = doc.doc.org;
        if doc.tables.travellers.is_empty() {
            errors.push(FieldError::new(
                travellers.name(),
                "Додайте працівника, якого направляють у відрядження",
            ));
        }
        let others = Absences::load(ctx, &org, Some(AnyDocRef(doc.doc.id)))?;
        let own = absences(&doc.doc)?;
        for (i, r) in doc.tables.travellers.iter().enumerate() {
            let (Some(e), Some(from), Some(to)) = (r.employee, r.from, r.to) else {
                continue;
            };
            let e = e.id();
            if to < from {
                errors.push(travellers.row_error(
                    i,
                    f.to,
                    "дата закінчення раніша за дату початку",
                ));
                continue;
            }
            // ч. 3 ст. 121 КЗпП (Закон № 4339-IX): the points of departure and of return of an
            // employee who works remotely are named in the order
            if r.remote == Some(true)
                && crate::hr::model::norms::keys::TRIP_REMOTE_DEPARTURE_POINT.in_force(ctx, from)?
            {
                let blank = |v: &Option<String>| v.as_deref().is_none_or(|t| t.trim().is_empty());
                let text = "Для працівника, який працює дистанційно, у наказі зазначають пункт відправлення у відрядження й пункт повернення (ч. 3 ст. 121 КЗпП)";
                if blank(&r.departure_point) {
                    errors.push(travellers.row_error(i, f.departure_point, text));
                }
                if blank(&r.return_point) {
                    errors.push(travellers.row_error(i, f.return_point, text));
                }
            }
            let emp = Employee::load(ctx, &e)?;
            if !Timeline::load(ctx, &org, &emp)?.employed_throughout(from, to) {
                errors.push(travellers.row_error(
                    i,
                    f.from,
                    format!(
                        "«{}» не працює в організації протягом {}–{}",
                        emp.name,
                        fmt_date(from),
                        fmt_date(to)
                    ),
                ));
            }
            for a in others.overlapping(&e, from, to) {
                errors.push(travellers.row_error(
                    i,
                    f.from,
                    format!(
                        "період перетинається з документом {} ({}, {}) — ті самі дні не оплачуються двічі",
                        a.number,
                        a.kind.label(),
                        a.period_text()
                    ),
                ));
            }
            if own
                .iter()
                .enumerate()
                .any(|(j, a)| j < i && a.employee == e && a.from <= to && from <= a.to)
            {
                errors.push(travellers.row_error(
                    i,
                    f.from,
                    format!("«{}» уже є в наказі на ці дні", emp.name),
                ));
            }
        }
        Ok(())
    }
}

/// Registers the document type and its print forms.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.document(BusinessTrip)
        .place("hr", 58)
        .print(print::business_trip_order::BusinessTripOrder)
        .typed::<BusinessTrip>()
        .invariants();
}
