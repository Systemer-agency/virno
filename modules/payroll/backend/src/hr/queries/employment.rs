//! Personnel data used by the calculation: employment timeline (hire, transfers, dismissal) and
//! absences (vacations, sick leaves) from posted HR documents.

use kernel::Percent;
use std::collections::BTreeSet;

use chrono::{Days, NaiveDate};
use engine::info::InfoRecord;
use engine::prelude::*;
use engine::typed::{AnyDocRef, FieldSet, InfoRecordValue, TypedRow};
use kernel::OnDate;

use crate::domain::count::Tally;
use crate::hr::documents::common::PersonFields;
use crate::hr::documents::military_call_up::{CallUpEvent, MilitaryCallUpHeader};
use crate::hr::documents::vacation::model::{VacationHeader, VacationKind};
use crate::hr::model::calendar::{Calendar, days};
use crate::hr::model::catalogs::employee::{Employee, wage_dims_of};
use crate::hr::model::work_rate::WorkRate;
use crate::hr::registers::payroll_hr::{HR_REGISTER, HrTermsRecord, TermsEvent};
use engine::analytics::{Analytics, CostAddress};
use engine::kinds::ExpenseItem;
use engine::typed::Kind as _;

/// Document type codes of the HR documents.
pub mod doc_types {
    pub const HIRE: &str = "hr.hire";
    pub const TRANSFER: &str = "hr.transfer";
    pub const DISMISSAL: &str = "hr.dismissal";
    pub const VACATION: &str = "hr.vacation";
    pub const SICK_LEAVE: &str = "payroll.sick_leave";
    pub const MATERNITY_LEAVE: &str = "payroll.maternity_leave";
    pub const SUSPENSION: &str = "hr.suspension";
    /// «Призов на військову службу» (ч. 3 ст. 119 КЗпП; split from `hr.suspension`).
    pub const MILITARY_CALL_UP: &str = "hr.military_call_up";
    pub const VACATION_COMPENSATION: &str = "hr.vacation_compensation";
    pub const AVERAGE_PAYMENT: &str = "payroll.average_payment";
}

/// Employment terms valid from a date.
#[derive(Debug, Clone, PartialEq)]
pub struct Terms {
    pub salary: Amount,
    pub rate: WorkRate,
    pub position: Option<Id>,
    /// The employee's division from this date: the order's, else the card's (the card is the first
    /// version of the timeline). `None` if neither names one.
    pub division: Option<Id>,
    /// Work schedule from this date; `None` means the card's, else the organization's `5x40`. A
    /// transfer without a schedule keeps the one in force.
    pub schedule: Option<Id>,
    /// The expense account of the wages from this date (a transfer to the sales division moves the
    /// wages from 92 to 93: П(С)БО 16 п. 18, 19; Інструкція № 291, рах. 92, 93); `None` means the
    /// card's. A transfer without one keeps the account in force; a loaded timeline fills the
    /// card's account into the terms that name none.
    pub expense_account: Option<String>,
    /// Paid by the hour (the card's system of pay; no order changes it yet).
    pub hourly: bool,
    /// The expense item of the wages: from the address of the transfer in force, else the card's.
    pub expense_item: Option<Id>,
    /// The other values of the wage address (the types of R): those of the transfer in force
    /// override the card's.
    pub dims: Analytics,
}

impl Terms {
    /// The terms on the card of `emp`: the first version of employment for an employee taken over
    /// without an order. This is the only place that reads the card's terms.
    pub fn of_card(emp: &Employee) -> Self {
        Terms {
            salary: emp.salary,
            rate: emp.work_rate,
            position: emp.position,
            division: emp.division,
            schedule: emp.work_schedule,
            expense_account: Some(emp.expense_account.clone()),
            hourly: emp.is_hourly(),
            expense_item: emp.expense_item,
            dims: emp.expense_dims.clone(),
        }
    }

    /// Fills what the order leaves blank from the card of `emp`, which is its first version: the
    /// readers take the terms on a date, never the card.
    fn with_card(mut self, emp: &Employee) -> Self {
        self.position = self.position.or(emp.position);
        self.division = self.division.or(emp.division);
        self.schedule = self.schedule.or(emp.work_schedule);
        if self.expense_account.is_none() {
            self.expense_account = Some(emp.expense_account.clone());
        }
        self.hourly = emp.is_hourly();
        self.expense_item = self.expense_item.or(emp.expense_item);
        self.dims = self.dims.over(&emp.expense_dims);
        self
    }
}

/// A continuous interval with constant terms (`to` is inclusive; `None` means open-ended).
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    pub from: NaiveDate,
    pub to: Option<NaiveDate>,
    pub terms: Terms,
    /// The HR order that set the terms (hire, transfer); `None` means the employee card. It is the
    /// source of the salary in the explanation of a calculation (`payroll.salary_by_days`).
    pub source: Option<Id>,
}

/// Personnel event.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Hire(Terms),
    Transfer(Terms),
    /// Employment ends the day before the event date.
    Dismiss,
}

impl Event {
    fn priority(&self) -> u8 {
        match self {
            Event::Dismiss => 0,
            Event::Hire(_) => 1,
            Event::Transfer(_) => 2,
        }
    }
}

/// Employment history of an employee.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Timeline {
    pub segments: Vec<Segment>,
}

/// An event with the HR order that recorded it (`None` means the employee card).
type SourcedEvent = (NaiveDate, Event, Option<Id>);

fn close(open: &mut Option<Segment>, segments: &mut Vec<Segment>, at: NaiveDate) {
    if let Some(mut s) = open.take()
        && let Some(end) = at.pred_opt()
        && end >= s.from
    {
        s.to = Some(end);
        segments.push(s);
    }
}

impl Timeline {
    /// Builds the timeline from events (any order).
    pub fn from_events(events: Vec<(NaiveDate, Event)>) -> Self {
        Self::from_sourced_events(events.into_iter().map(|(d, e)| (d, e, None)).collect())
    }

    /// [`from_events`](Self::from_events) with the order that recorded each event.
    fn from_sourced_events(mut events: Vec<SourcedEvent>) -> Self {
        events.sort_by_key(|(d, e, _)| (*d, e.priority()));
        let mut segments = Vec::new();
        let mut open: Option<Segment> = None;
        for (date, event, source) in events {
            match event {
                Event::Hire(terms) => {
                    close(&mut open, &mut segments, date);
                    open = Some(Segment {
                        from: date,
                        to: None,
                        terms,
                        source,
                    });
                }
                Event::Transfer(mut terms) => {
                    if let Some(prev) = &open {
                        // A transfer changes only the terms it names (КЗпП ст. 32): the position,
                        // the division, the schedule and the account it leaves blank stay as they
                        // are in force, not as on the card.
                        if terms.position.is_none() {
                            terms.position = prev.terms.position;
                        }
                        if terms.division.is_none() {
                            terms.division = prev.terms.division;
                        }
                        if terms.schedule.is_none() {
                            terms.schedule = prev.terms.schedule;
                        }
                        // The address of the wages: the transfer without one keeps the address in
                        // force whole (the account, the item, the types of R).
                        if terms.expense_account.is_none() {
                            terms.expense_account = prev.terms.expense_account.clone();
                            terms.expense_item = prev.terms.expense_item;
                            terms.dims = prev.terms.dims.clone();
                        }
                        close(&mut open, &mut segments, date);
                        open = Some(Segment {
                            from: date,
                            to: None,
                            terms,
                            source,
                        });
                    }
                }
                Event::Dismiss => close(&mut open, &mut segments, date),
            }
        }
        if let Some(s) = open {
            segments.push(s);
        }
        Timeline { segments }
    }

    /// A cheap check of whether anyone in the organization was hired by `until`: a record in the
    /// staff register by then (one step of its index), or else a card with «Дата прийняття» by then
    /// (a hire without an order, [`card_hire_applies`]). It backs the declared rejection of the
    /// payroll «Заповнити»: `false` means there is nobody to calculate; `true` does not promise
    /// rows (everybody may be dismissed before the month).
    pub fn hired_by(ctx: &dyn engine::BoundedReads, org: &Id, until: NaiveDate) -> Result<bool> {
        if ctx
            .slice_last(HR_REGISTER, Some(org), until, &[])?
            .is_some()
        {
            return Ok(true);
        }
        Ok(Employee::list(ctx, org)?
            .iter()
            .any(|e| e.hire_date.is_some_and(|h| h <= until)))
    }

    /// The organization's staff (not the contractors) who were never hired: no hire in the staff
    /// register and no «Дата прийняття» in the card (cards made by the setup wizard for the salary
    /// debts), sorted by name. It reads each one's card and records by their keys, with no
    /// calculation.
    pub fn never_hired(ctx: &dyn engine::BoundedReads, org: &Id) -> Result<Vec<Employee>> {
        let mut out = Vec::new();
        for e in Employee::list(ctx, org)? {
            if !e.employment.is_contractor() && Timeline::load(ctx, org, &e)?.segments.is_empty() {
                out.push(e);
            }
        }
        out.sort_by_cached_key(|e| engine::catalog::uk_sort_key(&e.name));
        Ok(out)
    }

    /// Loads the timeline of an employee: HR orders (register `payroll.hr`) override the card. The
    /// employment from the card (hire/dismissal dates, salary, rate) applies unless a hire order
    /// starts on or before the card's hire date ([`card_hire_applies`]); transfer and dismissal
    /// orders modify it. So an employee taken over with the card, then dismissed and hired again by
    /// orders, keeps the first employment.
    pub fn load(ctx: &dyn engine::BoundedReads, org: &Id, emp: &Employee) -> Result<Self> {
        Self::load_excluding(ctx, org, emp, None)
    }

    /// Like [`load`](Self::load) without the orders recorded by one document.
    pub fn load_excluding(
        ctx: &dyn engine::BoundedReads,
        org: &Id,
        emp: &Employee,
        exclude: Option<AnyDocRef>,
    ) -> Result<Self> {
        Self::load_inner(ctx, org, emp, exclude, None)
    }

    /// The timeline that a hire order `doc` starting on `start` is checked against: the other
    /// orders, and the card only when the order does not take its place. When the order starts on
    /// or before the card's date, it is itself the hire that date stood for, which is the rule of
    /// [`card_hire_applies`] once the order is posted. Otherwise, with «Дата прийняття» 16.11 in
    /// the card, the order from 16.11 would be rejected with «уже працює з 16.11».
    pub fn load_for_hire(
        ctx: &dyn engine::BoundedReads,
        org: &Id,
        emp: &Employee,
        doc: AnyDocRef,
        start: NaiveDate,
    ) -> Result<Self> {
        Self::load_inner(ctx, org, emp, Some(doc), Some(start))
    }

    fn load_inner(
        ctx: &dyn engine::BoundedReads,
        org: &Id,
        emp: &Employee,
        exclude: Option<AnyDocRef>,
        hire_at: Option<NaiveDate>,
    ) -> Result<Self> {
        let records = ctx.info_history(HR_REGISTER, Some(org), &[&emp.id.to_string()])?;
        let records: Vec<&InfoRecord> = records
            .iter()
            .filter(|r| exclude.is_none_or(|x| r.recorder != Some(x.id())))
            .collect();
        Self::of_records(emp, records, hire_at)
    }

    /// The timeline of `emp` from its `payroll.hr` records already read (`records` holds only this
    /// employee's). It applies the rule of [`load`](Self::load) for a reader that takes the
    /// organization's history once (the digest of the cards of Дія Сіті, `diia::compliance`).
    pub fn of_records(
        emp: &Employee,
        records: Vec<&InfoRecord>,
        hire_at: Option<NaiveDate>,
    ) -> Result<Self> {
        let card_hire = card_hire_applies(emp, &records)?
            && !matches!((hire_at, emp.hire_date), (Some(s), Some(h)) if s <= h);
        let mut events = Vec::new();
        let mut has_dismissal = false;
        for r in records {
            let terms = || -> Result<Terms> { record_terms(r) };
            // A record of another event (none such is written) is not an event of the timeline.
            match record_event(r)? {
                Some(TermsEvent::Hire) => {
                    events.push((r.period, Event::Hire(terms()?), r.recorder))
                }
                Some(TermsEvent::Transfer) => {
                    events.push((r.period, Event::Transfer(terms()?), r.recorder))
                }
                Some(TermsEvent::Dismissal) => {
                    has_dismissal = true;
                    events.push((r.period, Event::Dismiss, r.recorder));
                }
                None => {}
            }
        }
        if card_hire && let Some(hire) = emp.hire_date {
            events.push((hire, Event::Hire(Terms::of_card(emp)), None));
            if !has_dismissal && let Some(d) = emp.dismissal_date {
                events.push((d + Days::new(1), Event::Dismiss, None));
            }
        }
        let mut t = Self::from_sourced_events(events);
        for s in &mut t.segments {
            s.terms = s.terms.clone().with_card(emp);
        }
        Ok(t)
    }

    /// The terms on a date (when employed). This is the only reader of the employment on a date:
    /// the department, the account and the system of pay are those of the date, not of the card.
    pub fn terms_on(&self, d: NaiveDate) -> Option<OnDate<&Terms>> {
        let s = self
            .segments
            .iter()
            .find(|s| s.from <= d && s.to.is_none_or(|t| d <= t))?;
        kernel::Timeline::new([(s.from, &s.terms)]).ok()?.into_on(d)
    }

    pub fn is_employed_on(&self, d: NaiveDate) -> bool {
        self.terms_on(d).is_some()
    }

    /// Parts of `from..=to` covered by employment, with their terms.
    pub fn clip(&self, from: NaiveDate, to: NaiveDate) -> Vec<(NaiveDate, NaiveDate, Terms)> {
        self.segments
            .iter()
            .filter_map(|s| {
                let a = s.from.max(from);
                // saturate: an open end (no «по» date) is treated as the date it is compared with
                let b = s.to.map_or(to, |t| t.min(to));
                (a <= b).then(|| (a, b, s.terms.clone()))
            })
            .collect()
    }

    /// [`clip`](Self::clip) with the HR order that set the terms of each part (`None` means the
    /// employee card).
    pub fn clip_sourced(
        &self,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Vec<(NaiveDate, NaiveDate, Terms, Option<Id>)> {
        self.segments
            .iter()
            .filter_map(|s| {
                let a = s.from.max(from);
                // saturate: an open end (no «по» date) is treated as the date it is compared with
                let b = s.to.map_or(to, |t| t.min(to));
                (a <= b).then(|| (a, b, s.terms.clone(), s.source))
            })
            .collect()
    }

    /// The HR order that set the terms in force on a date (`None` if it was the card, or the person
    /// was not employed).
    pub fn source_on(&self, d: NaiveDate) -> Option<Id> {
        self.segments
            .iter()
            .find(|s| s.from <= d && s.to.is_none_or(|t| d <= t))
            .and_then(|s| s.source)
    }

    /// Whether every day of `from..=to` is covered by employment.
    pub fn employed_throughout(&self, from: NaiveDate, to: NaiveDate) -> bool {
        let mut next = from;
        for (a, b, _) in self.clip(from, to) {
            if a > next {
                return false;
            }
            if b >= next {
                match b.succ_opt() {
                    Some(n) => next = n,
                    None => return true,
                }
            }
        }
        next > to
    }

    /// Whether the employee works at least one day of `from..=to`.
    pub fn employed_any(&self, from: NaiveDate, to: NaiveDate) -> bool {
        !self.clip(from, to).is_empty()
    }

    /// Start of the continuous employment that includes `d` (or ends last before it).
    pub fn employment_start(&self, d: NaiveDate) -> Option<NaiveDate> {
        let idx = self.segments.iter().rposition(|s| s.from <= d)?;
        let mut start = self.segments[idx].from;
        let mut i = idx;
        while i > 0 {
            let prev = &self.segments[i - 1];
            if prev.to.and_then(|t| t.succ_opt()) == Some(start) {
                start = prev.from;
                i -= 1;
            } else {
                break;
            }
        }
        Some(start)
    }

    /// The end of the continuous employment that includes `d` (or of the last one ending before
    /// it); `None` if there was no dismissal (or no employment).
    pub fn employment_end(&self, d: NaiveDate) -> Option<NaiveDate> {
        let mut i = self.segments.iter().rposition(|s| s.from <= d)?;
        while i + 1 < self.segments.len()
            && self.segments[i].to.and_then(|t| t.succ_opt()) == Some(self.segments[i + 1].from)
        {
            i += 1;
        }
        self.segments[i].to
    }

    /// Terms of the last segment that starts on or before `d` (also after dismissal).
    pub fn last_terms(&self, d: NaiveDate) -> Option<OnDate<&Terms>> {
        let s = self.segments.iter().rev().find(|s| s.from <= d)?;
        kernel::Timeline::new([(s.from, &s.terms)]).ok()?.into_on(d)
    }
}

/// Whether the hire date of the employee card starts an employment, that is, no hire order
/// (register `payroll.hr`) starts on or before it. Orders never change the card, so a card hire
/// date together with a later hire order means an employment taken over with the card and a new one
/// after a dismissal.
pub fn card_hire_applies(emp: &Employee, records: &[&InfoRecord]) -> Result<bool> {
    let Some(h) = emp.hire_date else {
        return Ok(false);
    };
    for r in records {
        if r.period <= h && record_event(r)? == Some(TermsEvent::Hire) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The cost address of the wages a transfer writes to its record of `payroll.hr`,
/// a key the definition of the register does not describe
/// (`documents::common::terms_record`).
#[derive(engine::typed::DocFields, Debug, Clone, PartialEq)]
struct RecordAccount {
    #[field(label = "Рахунок витрат зарплати")]
    expense: Option<CostAddress>,
}

/// The event of a `payroll.hr` record: none for a blank code; an unknown code is an error of the
/// field.
pub fn record_event(r: &InfoRecord) -> Result<Option<TermsEvent>> {
    let Some(v) = r.value.as_object() else {
        return Ok(None);
    };
    v.read(HrTermsRecord::F.event)
}

/// The employment terms of a record of `payroll.hr` (a hire or a transfer).
pub fn record_terms(r: &InfoRecord) -> Result<Terms> {
    let rec = HrTermsRecord::from_record(r)?;
    let address = r
        .value
        .as_object()
        .map(|v| v.read(RecordAccount::F.expense))
        .transpose()?
        .flatten();
    let item = address
        .as_ref()
        .and_then(|a| a.analytics.get(ExpenseItem::CODE));
    let dims = address
        .as_ref()
        .map_or_else(Analytics::new, |a| wage_dims_of(&a.analytics));
    Ok(Terms {
        // saturate: an optional value that was not entered means none (0 / empty), as the form
        // shows it
        salary: rec.salary.unwrap_or_default(),
        // saturate: with no terms in force, the full rate (1) applies, the rate of a card without
        // its own value
        rate: WorkRate::new(rec.work_rate.unwrap_or(WorkRate::FULL).value()),
        position: rec.position.map(|p| p.id()),
        division: rec.division.map(|d| d.id()),
        schedule: rec.work_schedule.map(|s| s.id()),
        expense_account: address.map(|a| a.account.code().trim().to_string()),
        // The order does not name it: the card's, by the loaded timeline.
        hourly: false,
        // The values that the address leaves blank come from the card, through the loaded timeline.
        expense_item: item,
        dims,
    })
}

/// The kind of an absence. It is serialized as the variant name (`PAID_VACATION`), which the
/// fingerprint of the base of an average keeps (`payroll::calc::average::print`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AbsenceKind {
    /// Paid vacation by the Order 100 average: annual main, additional, for employees with
    /// children, study leave.
    PaidVacation,
    /// Leave without pay by agreement of the parties (ст. 26 Закону «Про відпустки», ст. 12
    /// Закону № 2136-IX).
    UnpaidVacation,
    /// Mandatory leave without pay (ст. 25 Закону «Про відпустки»).
    UnpaidMandatory,
    /// Leave to care for a child under 3 (ст. 18 Закону «Про відпустки»), not paid by the
    /// employer.
    ChildCare,
    /// Maternity leave (ст. 17 Закону «Про відпустки»), paid by the Pension Fund.
    Maternity,
    /// Temporary disability.
    Sick,
    /// Suspension of the employment contract (ст. 13 Закону № 2136-IX): not paid, no ESV.
    Suspension,
    /// Military service after a call-up (ч. 3 ст. 119 КЗпП): the job is kept, but not the average
    /// earnings (since 19.07.2022, Закон № 2352-IX; the norm `hr.military_service_keeps_average`).
    Mobilization,
    /// Days of military service for which the average earnings are kept (ч. 3 ст. 119 КЗпП before
    /// Закон № 2352-IX: 01.04.2014–18.07.2022). The monthly payroll pays them by the 2-month
    /// average (kind `military_average`). They are time with the earnings kept, so they are in the
    /// bases of the averages and in the tenure for the annual leave (п. 2 ч. 1 ст. 9 Закону «Про
    /// відпустки»).
    MilitaryAverage,
    /// Time paid by the 2-month average (business trip ст. 121 КЗпП, state duties, other cases
    /// of Порядок № 100 п. 2): working days that the salary does not pay.
    AveragePaid,
}

impl AbsenceKind {
    /// Whether its calendar days are excluded from the 12-month base of Порядок № 100 (п. 4: time
    /// for which the earnings were not kept). Sick leave and paid vacations are not excluded: their
    /// pay is part of the earnings.
    pub fn excluded_from_100(self) -> bool {
        matches!(
            self,
            AbsenceKind::UnpaidVacation
                | AbsenceKind::UnpaidMandatory
                | AbsenceKind::ChildCare
                | AbsenceKind::Maternity
                | AbsenceKind::Suspension
                | AbsenceKind::Mobilization
        )
    }

    /// Whether its calendar days are excluded from the base of Порядок № 1266 (п. 3: days of
    /// temporary disability, maternity, child care and other time without earnings).
    pub fn excluded_from_1266(self) -> bool {
        !matches!(
            self,
            AbsenceKind::PaidVacation | AbsenceKind::AveragePaid | AbsenceKind::MilitaryAverage
        )
    }

    /// Days without pay for Д1 (графа 13).
    pub fn is_unpaid_leave(self) -> bool {
        matches!(
            self,
            AbsenceKind::UnpaidVacation | AbsenceKind::UnpaidMandatory | AbsenceKind::ChildCare
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            AbsenceKind::PaidVacation => "відпустка",
            AbsenceKind::UnpaidVacation => "відпустка без збереження заробітної плати",
            AbsenceKind::UnpaidMandatory => "обов'язкова відпустка без збереження заробітної плати",
            AbsenceKind::ChildCare => "відпустка для догляду за дитиною",
            AbsenceKind::Maternity => "відпустка у зв'язку з вагітністю та пологами",
            AbsenceKind::Sick => "лікарняний",
            AbsenceKind::Suspension => "призупинення дії трудового договору",
            AbsenceKind::Mobilization => "призов на військову службу",
            AbsenceKind::MilitaryAverage => {
                "призов на військову службу зі збереженням середнього заробітку"
            }
            AbsenceKind::AveragePaid => "оплата за середнім заробітком",
        }
    }
}

/// An absence from a posted vacation or sick leave document.
#[derive(Debug, Clone, PartialEq)]
pub struct Absence {
    pub doc: Id,
    pub number: String,
    pub employee: Id,
    pub kind: AbsenceKind,
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Sick pay percent of the document (sick leaves only).
    pub percent: Option<Percent>,
    /// Insurance tenure under 6 months in the last 12 months (sick leaves only).
    pub short_tenure: bool,
    /// Cause of the temporary disability (`SICK_CAUSES`; sick leaves only, empty otherwise).
    pub cause: String,
    /// The end is not known (a mobilization without «Дата закінчення»):
    /// `to` is [`OPEN_END`] until a later «Повернення до роботи» of the employee ends it.
    pub open_end: bool,
}

/// The `to` of an absence without an end date: far enough for every calculation, since each one
/// clips the absences to its own period.
// not-a-norm: technical: the end of an absence without an end date is far enough for every
// calculation, since each one clips the absences to its own period
pub const OPEN_END: NaiveDate = match NaiveDate::from_ymd_opt(2099, 12, 31) {
    Some(d) => d,
    None => NaiveDate::MIN,
};

impl Absence {
    /// Whether the absence is paid by the average earnings of Порядок № 100: a leave paid at the
    /// average, or the average kept during military service.
    pub fn paid_by_average_100(&self) -> bool {
        matches!(
            self.kind,
            AbsenceKind::AveragePaid | AbsenceKind::MilitaryAverage
        )
    }

    /// A sick leave (paid by the average of Порядок № 1266).
    pub fn is_sick(&self) -> bool {
        self.kind == AbsenceKind::Sick
    }

    /// The period for messages: «з 09.02.2026 по 31.12.2026» / «з 09.02.2026, без дати закінчення».
    pub fn period_text(&self) -> String {
        if self.open_end {
            format!(
                "з {}, без дати закінчення",
                crate::domain::text::fmt_date(self.from)
            )
        } else {
            format!(
                "{}–{}",
                crate::domain::text::fmt_date(self.from),
                crate::domain::text::fmt_date(self.to)
            )
        }
    }
}

/// The document types of absences.
const ABSENCE_TYPES: [&str; 7] = [
    doc_types::VACATION,
    doc_types::SICK_LEAVE,
    doc_types::MATERNITY_LEAVE,
    doc_types::SUSPENSION,
    doc_types::MILITARY_CALL_UP,
    doc_types::AVERAGE_PAYMENT,
    crate::hr::documents::business_trip::BUSINESS_TRIP,
];

/// The absence types with an end date in the header (`endDate`, a key of search): every type of
/// [`ABSENCE_TYPES`] except the business trip, whose travellers carry the dates.
const ENDING_TYPES: [&str; 6] = [
    doc_types::VACATION,
    doc_types::SICK_LEAVE,
    doc_types::MATERNITY_LEAVE,
    doc_types::SUSPENSION,
    doc_types::MILITARY_CALL_UP,
    doc_types::AVERAGE_PAYMENT,
];

/// Absences of an organization's employees.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Absences {
    pub list: Vec<Absence>,
}

impl Absences {
    /// Loads the absences of every employee of the organization from the posted documents,
    /// optionally without one document (the one being validated). It covers the whole organization,
    /// for the reports and the checks of a posting.
    pub fn load(ctx: &dyn PostingReads, org: &Id, exclude: Option<AnyDocRef>) -> Result<Self> {
        // The absences of every employee, read once per memo pass and shared by the signals of
        // «Кадри» (`engine::posting::memo`).
        #[derive(Hash, PartialEq, Eq)]
        #[repr(transparent)]
        struct AllOf(Id);
        match exclude {
            None => engine::posting::memo::remember(ctx, AllOf(*org), || {
                Self::load_inner(ctx, org, None)
            }),
            Some(_) => Self::load_inner(ctx, org, exclude),
        }
    }

    fn load_inner(ctx: &dyn PostingReads, org: &Id, exclude: Option<AnyDocRef>) -> Result<Self> {
        let types: Vec<&str> = ABSENCE_TYPES
            .into_iter()
            .filter(|t| ctx.app().document_meta(t).is_some())
            .collect();
        let docs = ctx.all_documents(&DocFilter {
            org: Some(*org),
            types: Some(types.iter().map(|t| t.to_string()).collect()),
            status: Some(DocStatus::Posted),
            include_deleted: Some(false),
            ascending: true,
            ..Default::default()
        })?;
        Self::of_docs(ctx, docs, exclude, None)
    }

    /// The absences of the organization's employees that overlap `from..=to` (`to` of none means
    /// open), found by the keys of their ends («Ключ працівник × період відсутності»): the
    /// documents that end on or after `from` (the header key `endDate`, form A; the rows of the
    /// travellers by `travellers.to`, form B); every call-up and return (a return ends the open
    /// call-up whatever its hidden «Дата закінчення»); and the suspensions with their employees'
    /// earlier orders (the term by the law counts them). The search does not go by the date of a
    /// document, because a vacation is ordered in advance and a sick leave is entered after it
    /// closes. It is bounded by the absences around the window and the call-ups, not by the
    /// history. The signals of «Кадри» read it, while the calculations read [`Absences::load`].
    pub fn load_window(
        ctx: &dyn PostingReads,
        org: &Id,
        from: NaiveDate,
        to: Option<NaiveDate>,
    ) -> Result<Self> {
        // The signals of «Кадри» share one window (`engine::posting::memo`, as `load`).
        #[derive(Hash, PartialEq, Eq)]
        struct Window(Id, NaiveDate, Option<NaiveDate>);
        engine::posting::memo::remember(ctx, Window(*org, from, to), || {
            Self::window_inner(ctx, org, from, to)
        })
    }

    fn window_inner(
        ctx: &dyn PostingReads,
        org: &Id,
        from: NaiveDate,
        to: Option<NaiveDate>,
    ) -> Result<Self> {
        use crate::hr::documents::business_trip::{BUSINESS_TRIP, model as trip};
        let posted =
            |types: &[&str], cond: Option<engine::typed::KeyFilter>| -> Result<Vec<Document>> {
                let types: Vec<String> = types
                    .iter()
                    .filter(|t| ctx.app().document_meta(t).is_some())
                    .map(|t| t.to_string())
                    .collect();
                if types.is_empty() {
                    return Ok(Vec::new());
                }
                ctx.all_documents(&DocFilter {
                    org: Some(*org),
                    types: Some(types),
                    status: Some(DocStatus::Posted),
                    include_deleted: Some(false),
                    ascending: true,
                    where_: cond.into_iter().collect(),
                    ..Default::default()
                })
            };
        let end = VacationHeader::K.end_date;
        let ending: Vec<&str> = ENDING_TYPES
            .into_iter()
            .filter(|t| *t != doc_types::MILITARY_CALL_UP)
            .collect();
        let mut docs = posted(&ending, Some(end.at_least(&from)))?;
        // Every call-up and return of the organization. A call-up without an end lasts until a
        // return, and a return has no end: «Дата закінчення» is shown for a call-up only but may
        // stay in the body. A return with a stale end before the window is read too, so that the
        // call-up it ended does not stay open in the window. O(call-ups).
        docs.extend(posted(&[doc_types::MILITARY_CALL_UP], None)?);
        docs.extend(posted(
            &[BUSINESS_TRIP],
            Some(
                trip::TravellerRow::K
                    .to
                    .at_least(&from)
                    .in_table(trip::BusinessTripTables::F.travellers.name()),
            ),
        )?);
        // The term of a suspension counts the employee's earlier orders (`suspension::term`).
        let mut suspended: Vec<Id> = Vec::new();
        for d in docs.iter().filter(|d| d.doc_type == doc_types::SUSPENSION) {
            if let Some(e) = d.header.read(PersonFields::F.employee)? {
                suspended.push(e.id());
            }
        }
        if !suspended.is_empty() {
            suspended.sort();
            suspended.dedup();
            docs.retain(|d| d.doc_type != doc_types::SUSPENSION);
            docs.extend(crate::queries::page::posted_of_parties(
                ctx,
                org,
                &[doc_types::SUSPENSION],
                &suspended,
                None,
                None,
            )?);
        }
        // Puts the documents in the order of the books, each one once.
        docs.sort_by_key(|d| (d.date, d.seq, d.id));
        docs.dedup_by_key(|d| d.id);
        let mut all = Self::of_docs(ctx, docs, None, None)?;
        all.list
            .retain(|a| a.to >= from && to.is_none_or(|t| a.from <= t));
        Ok(all)
    }

    /// [`Absences::load`] for the employees `employees` only: it reads their documents through the
    /// party index, so it is bounded by these employees. It serves the forms of the documents and
    /// the calculations of one employee.
    pub fn load_of(
        ctx: &dyn engine::BoundedReads,
        org: &Id,
        employees: &[Id],
        exclude: Option<AnyDocRef>,
    ) -> Result<Self> {
        let docs = crate::queries::page::posted_of_parties(
            ctx,
            org,
            &ABSENCE_TYPES,
            employees,
            None,
            None,
        )?;
        Self::of_docs(ctx, docs, exclude, Some(employees))
    }

    /// The absences of the posted documents `docs` (in the order of the books) without `exclude`.
    /// `only` keeps the absences of these employees only, because a document of another employee
    /// may name one of them in another party field.
    fn of_docs(
        ctx: &dyn engine::BoundedReads,
        docs: Vec<Document>,
        exclude: Option<AnyDocRef>,
        only: Option<&[Id]>,
    ) -> Result<Self> {
        let mut list = Vec::new();
        // «Повернення до роботи» (`hr.military_call_up` with the event RETURN): the first day
        // back of an employee ends the open call-up before it
        let mut returns: Vec<(Id, NaiveDate)> = Vec::new();
        // The suspensions end on the day the law gives (`suspension::term`): their terms depend on
        // the employee's other orders.
        let mut suspensions: Vec<(crate::hr::documents::suspension::term::Order, Absence)> =
            Vec::new();
        for d in docs {
            if exclude.is_some_and(|x| x.id() == d.id) {
                continue;
            }
            if is_return(&d)? {
                let f = PersonFields::F;
                if let (Some(e), Some(on)) =
                    (d.header.read(f.employee)?, d.header.read(f.start_date)?)
                {
                    returns.push((e.id(), on));
                }
                continue;
            }
            if d.doc_type == doc_types::SUSPENSION {
                if let (Some(o), Some(a)) = (
                    crate::hr::documents::suspension::term::order_of(&d)?,
                    absence_of(&d)?,
                ) {
                    suspensions.push((o, a));
                }
                continue;
            }
            if d.doc_type == crate::hr::documents::business_trip::BUSINESS_TRIP {
                // one absence per traveller
                list.extend(crate::hr::documents::business_trip::absences(&d)?);
            } else if let Some(a) = absence_of(&d)? {
                list.push(a);
            }
        }
        for a in list.iter_mut().filter(|a| a.open_end) {
            if let Some(back) = returns
                .iter()
                .filter(|(e, on)| *e == a.employee && *on > a.from)
                .map(|(_, on)| *on)
                .min()
            {
                // saturate: calendar arithmetic on a date the program accepts
                // (kernel::MIN_YEAR…MAX_YEAR) cannot fail; the fallback is never taken
                a.to = back.pred_opt().unwrap_or(back);
                a.open_end = false;
            }
        }
        list.extend(suspension_absences(ctx, suspensions)?);
        let mut list = split_military_average(ctx, list)?;
        if let Some(only) = only {
            list.retain(|a| only.contains(&a.employee));
        }
        Ok(Absences { list })
    }

    pub fn of(&self, employee: &Id) -> impl Iterator<Item = &Absence> {
        let e = *employee;
        self.list.iter().filter(move |a| a.employee == e)
    }

    fn covered(
        &self,
        employee: &Id,
        from: NaiveDate,
        to: NaiveDate,
        pred: impl Fn(AbsenceKind) -> bool,
    ) -> BTreeSet<NaiveDate> {
        let mut out = BTreeSet::new();
        for a in self.of(employee).filter(|a| pred(a.kind)) {
            for d in days(a.from.max(from), a.to.min(to)) {
                out.insert(d);
            }
        }
        out
    }

    /// Working days of `from..=to` the employee was absent (any absence).
    pub fn absent_working_days(
        &self,
        employee: &Id,
        from: NaiveDate,
        to: NaiveDate,
        cal: &Calendar,
    ) -> u32 {
        self.covered(employee, from, to, |_| true)
            .into_iter()
            .filter(|d| cal.is_working_day(*d))
            .day_count()
    }

    /// Calendar days of `from..=to` excluded from the base of the Order 100 average.
    pub fn excluded_days_100(&self, employee: &Id, from: NaiveDate, to: NaiveDate) -> u32 {
        self.covered(employee, from, to, AbsenceKind::excluded_from_100)
            .iter()
            .day_count()
    }

    /// Calendar days of `from..=to` excluded from the base of the Order 1266 average.
    pub fn excluded_days_1266(&self, employee: &Id, from: NaiveDate, to: NaiveDate) -> u32 {
        self.covered(employee, from, to, AbsenceKind::excluded_from_1266)
            .iter()
            .day_count()
    }

    /// Calendar days of `from..=to` covered by absences of the given kinds.
    pub fn days_of(
        &self,
        employee: &Id,
        from: NaiveDate,
        to: NaiveDate,
        pred: impl Fn(AbsenceKind) -> bool,
    ) -> u32 {
        self.covered(employee, from, to, pred).iter().day_count()
    }

    /// Working days of `from..=to` covered by absences of the given kinds.
    pub fn working_days_of(
        &self,
        employee: &Id,
        from: NaiveDate,
        to: NaiveDate,
        cal: &Calendar,
        pred: impl Fn(AbsenceKind) -> bool,
    ) -> u32 {
        self.covered(employee, from, to, pred)
            .into_iter()
            .filter(|d| cal.is_working_day(*d))
            .day_count()
    }

    /// Absences of an employee overlapping `from..=to`.
    pub fn overlapping(&self, employee: &Id, from: NaiveDate, to: NaiveDate) -> Vec<&Absence> {
        self.of(employee)
            .filter(|a| a.from <= to && from <= a.to)
            .collect()
    }
}

/// Vacation kinds and the absence they make; an unknown code counts as a paid vacation.
pub fn vacation_absence_kind(code: &str) -> AbsenceKind {
    // saturate: an optional value that was not entered means none (0 / empty), as the form
    // shows it
    VacationKind::parse(code).map_or(AbsenceKind::PaidVacation, vacation_kind_absence)
}

/// The absence a vacation of the kind makes.
pub fn vacation_kind_absence(kind: VacationKind) -> AbsenceKind {
    match kind {
        VacationKind::Unpaid
        | VacationKind::UnpaidMartial
        | VacationKind::UnpaidMartialIdp
        | VacationKind::UnpaidOther
        // Умови № 45 п. 5 абз. 2: creative leave for creative activity is without pay.
        | VacationKind::CreativeUnpaid => AbsenceKind::UnpaidVacation,
        VacationKind::UnpaidMandatory | VacationKind::UnpaidStudy => AbsenceKind::UnpaidMandatory,
        // п. 3 ч. 1 ст. 25 Закону «Про відпустки», ч. 7 ст. 179 КЗпП: until six years by the
        // medical report, unpaid
        VacationKind::Childcare | VacationKind::Childcare6 => AbsenceKind::ChildCare,
        VacationKind::Annual
        | VacationKind::Additional
        | VacationKind::Children
        | VacationKind::Study
        | VacationKind::Chornobyl
        // ст. 16-2 Закону «Про відпустки»: «із збереженням заробітної плати»
        | VacationKind::Veteran
        // ст. 19-1: «одноразова оплачувана відпустка»
        | VacationKind::Birth
        // ст. 18-1: «одноразова оплачувана відпустка»
        | VacationKind::Adoption
        | VacationKind::Creative => AbsenceKind::PaidVacation,
    }
}

/// Whether the document is the return to work after military service (the RETURN event of
/// `hr.military_call_up`: it ends an open call-up and is not an absence). A malformed event is an
/// error of the field.
fn is_return(d: &Document) -> Result<bool> {
    Ok(d.doc_type == doc_types::MILITARY_CALL_UP
        && d.header.read(MilitaryCallUpHeader::F.event)? == Some(CallUpEvent::Return))
}

/// The absences of suspensions. Each ends on the last day of its term by the law (`effectiveEnd`,
/// абз. 2 ч. 2 ст. 13 Закону № 2136-IX) or on the day before its early resumption («Відновлення дії
/// трудового договору», абз. 5 ч. 1 ст. 13). An employee's orders are processed together, in the
/// order of their starts. An order that suspends nothing (it starts after the limit is used up) is
/// not an absence.
fn suspension_absences(
    ctx: &dyn engine::BoundedReads,
    mut orders: Vec<(crate::hr::documents::suspension::term::Order, Absence)>,
) -> Result<Vec<Absence>> {
    if !orders.is_empty() {
        let ids: Vec<Id> = orders.iter().map(|(o, _)| o.doc).collect();
        let resumed = crate::hr::documents::suspension::term::resumptions(ctx, &ids, None)?;
        for (o, _) in &mut orders {
            o.resumed = resumed.get(&o.doc).copied();
        }
    }
    let mut employees: Vec<Id> = orders.iter().map(|(o, _)| o.employee).collect();
    employees.sort();
    employees.dedup();
    let mut out = Vec::new();
    for e in employees {
        let (os, abs): (Vec<_>, Vec<_>) = orders
            .iter()
            .filter(|(o, _)| o.employee == e)
            .cloned()
            .unzip();
        let terms = crate::hr::documents::suspension::term::terms(ctx, &os)?;
        for (mut a, t) in abs.into_iter().zip(terms) {
            if t.end < a.from {
                continue;
            }
            a.to = t.end;
            out.push(a);
        }
    }
    Ok(out)
}

/// Splits the days of a call-up by the norm `hr.military_service_keeps_average` (ч. 3 ст. 119
/// КЗпП): the spans with the average kept become [`AbsenceKind::MilitaryAverage`], the rest stay
/// [`AbsenceKind::Mobilization`]; an open end stays with the last span. It runs after the returns
/// are applied, so a return within the kept span ends it.
fn split_military_average(
    ctx: &dyn engine::BoundedReads,
    list: Vec<Absence>,
) -> Result<Vec<Absence>> {
    let mut out = Vec::with_capacity(list.len());
    for a in list {
        if a.kind != AbsenceKind::Mobilization {
            out.push(a);
            continue;
        }
        let spans = crate::hr::documents::military_call_up::norms::spans(ctx, a.from, a.to)?;
        let last = spans.len();
        for (i, (from, to, kept)) in spans.into_iter().enumerate() {
            let mut part = a.clone();
            part.from = from;
            part.to = to;
            part.kind = if kept {
                AbsenceKind::MilitaryAverage
            } else {
                AbsenceKind::Mobilization
            };
            part.open_end = a.open_end && i + 1 == last;
            out.push(part);
        }
    }
    Ok(out)
}

/// Absence described by a vacation, sick leave, maternity leave, suspension or average payment
/// document (`None` for other types).
pub fn absence_of(d: &Document) -> Result<Option<Absence>> {
    let kind = match d.doc_type.as_str() {
        doc_types::SICK_LEAVE => AbsenceKind::Sick,
        doc_types::VACATION => d
            .header
            .read(VacationHeader::F.vacation_kind)?
            // saturate: a blank vacation kind means the annual paid one, as the form shows it
            .map_or(AbsenceKind::PaidVacation, vacation_kind_absence),
        doc_types::MATERNITY_LEAVE => AbsenceKind::Maternity,
        doc_types::SUSPENSION => AbsenceKind::Suspension,
        // «Повернення до роботи» is not an absence (below)
        doc_types::MILITARY_CALL_UP => AbsenceKind::Mobilization,
        doc_types::AVERAGE_PAYMENT => AbsenceKind::AveragePaid,
        _ => return Ok(None),
    };
    if is_return(d)? {
        return Ok(None);
    }
    let f = PersonFields::F;
    let (Some(employee), Some(from)) = (d.header.read(f.employee)?, d.header.read(f.start_date)?)
    else {
        return Ok(None);
    };
    let employee = employee.id();
    // ст. 119 ч. 3 КЗпП: the job of a mobilized employee is kept «на строк до його закінчення
    // [особливого періоду] або до дня фактичного звільнення», so the end is not a calendar date.
    let (to, open_end) = match d.header.read(f.end_date)? {
        Some(to) => (to, false),
        None if kind == AbsenceKind::Mobilization => (OPEN_END, true),
        None => return Ok(None),
    };
    Ok(Some(Absence {
        doc: d.id,
        number: d.number.clone(),
        employee,
        kind,
        from,
        to,
        percent: if kind == AbsenceKind::Sick {
            d.header.opt_decimal("percent")?.map(Percent::new)
        } else {
            None
        },
        short_tenure: kind == AbsenceKind::Sick
            && d.header.flag_of(
                "shortTenure",
                "Страховий стаж менше 6 місяців за останні 12 місяців",
            )?,
        cause: if kind == AbsenceKind::Sick {
            d.header.text_at(crate::payroll::SickLeaveHeader::F.cause)?
        } else {
            String::new()
        },
        open_end,
    }))
}

/// The month of the new workplace named by the employee's posted hire order that starts on `hired`
/// (`newWorkplaceDate`, not later than the hire). The employee's orders are the recorders of his
/// records in the staff register (`payroll.hr`, by his key), each read by its id.
pub fn new_workplace_month(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    emp: &Employee,
    hired: NaiveDate,
) -> Result<Option<Period>> {
    use doc_types::HIRE;
    if ctx.app().document_meta(HIRE).is_none() {
        return Ok(None);
    }
    let records = ctx.info_history(HR_REGISTER, Some(org), &[&emp.id.to_string()])?;
    let mut seen = std::collections::HashSet::new();
    for id in records.iter().filter_map(|r| r.recorder) {
        if !seen.insert(id) {
            continue;
        }
        let Some(d) = ctx.document_opt(&id)? else {
            continue;
        };
        if d.doc_type != HIRE || d.status != DocStatus::Posted || d.deletion_mark {
            continue;
        }
        // A posted order passed its checks: its header reads whole.
        let h = crate::hr::documents::hire::HireHeader::read(&d.header)?;
        if h.employee.id() == emp.id
            && h.start_date == hired
            && let Some(w) = h.new_workplace_date
            && w <= hired
        {
            return Ok(Some(Period::of(w)));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use rust_decimal_macros::dec;

    fn d(s: &str) -> NaiveDate {
        kernel::parse_date(s).unwrap()
    }

    fn terms(salary: i64) -> Terms {
        Terms {
            salary: Amount::from_int(salary),
            rate: WorkRate::new(dec!(1)),
            position: None,
            division: None,
            schedule: None,
            expense_account: None,
            hourly: false,
            expense_item: None,
            dims: Analytics::new(),
        }
    }

    #[test]
    fn timeline_from_events() {
        let t = Timeline::from_events(vec![
            (d("2026-03-01"), Event::Transfer(terms(25_000))),
            (d("2025-06-16"), Event::Hire(terms(20_000))),
            (d("2026-05-01"), Event::Dismiss),
        ]);
        assert_eq!(
            t.segments,
            vec![
                Segment {
                    from: d("2025-06-16"),
                    to: Some(d("2026-02-28")),
                    terms: terms(20_000),
                    source: None,
                },
                Segment {
                    from: d("2026-03-01"),
                    to: Some(d("2026-04-30")),
                    terms: terms(25_000),
                    source: None,
                },
            ]
        );
        assert_eq!(
            t.terms_on(d("2026-02-28"))
                .map(OnDate::into_value)
                .unwrap()
                .salary,
            Amount::from_int(20_000)
        );
        assert!(t.terms_on(d("2026-05-01")).is_none());
        assert!(t.terms_on(d("2025-06-15")).is_none());
        assert!(t.employed_throughout(d("2026-02-01"), d("2026-03-31")));
        assert!(!t.employed_throughout(d("2025-06-01"), d("2025-06-30")));
        assert!(t.employed_any(d("2025-06-01"), d("2025-06-30")));
        assert!(!t.employed_throughout(d("2026-04-01"), d("2026-05-31")));
        assert_eq!(t.employment_start(d("2026-04-10")), Some(d("2025-06-16")));
        assert_eq!(t.employment_end(d("2025-07-01")), Some(d("2026-04-30")));
        let parts = t.clip(d("2026-02-15"), d("2026-03-10"));
        assert_eq!(parts.len(), 2);
        assert_eq!((parts[0].0, parts[0].1), (d("2026-02-15"), d("2026-02-28")));
        assert_eq!((parts[1].0, parts[1].1), (d("2026-03-01"), d("2026-03-10")));
    }

    #[test]
    fn transfer_without_employment_is_ignored_and_rehire_restarts() {
        let t = Timeline::from_events(vec![
            (d("2026-01-01"), Event::Transfer(terms(1))),
            (d("2026-01-10"), Event::Hire(terms(10_000))),
            (d("2026-02-01"), Event::Dismiss),
            (d("2026-03-01"), Event::Hire(terms(12_000))),
            // Same-day transfer replaces the terms of the new segment.
            (d("2026-03-01"), Event::Transfer(terms(13_000))),
        ]);
        assert_eq!(t.segments.len(), 2);
        assert_eq!(t.segments[0].to, Some(d("2026-01-31")));
        assert_eq!(t.segments[1].from, d("2026-03-01"));
        assert_eq!(t.segments[1].terms.salary, Amount::from_int(13_000));
        assert_eq!(t.employment_start(d("2026-03-20")), Some(d("2026-03-01")));
        assert_eq!(t.employment_end(d("2026-01-20")), Some(d("2026-01-31")));
        assert_eq!(t.employment_end(d("2026-03-20")), None);
        assert_eq!(t.employment_end(d("2025-12-31")), None);
        assert_eq!(
            t.last_terms(d("2026-02-15"))
                .map(OnDate::into_value)
                .unwrap()
                .salary,
            Amount::from_int(10_000)
        );
    }

    #[test]
    fn absence_day_counts() {
        let e = Id::new();
        let abs = Absences {
            list: vec![
                Absence {
                    doc: Id::new(),
                    number: "ЛН-1".into(),
                    employee: e,
                    kind: AbsenceKind::Sick,
                    from: d("2026-03-05"),
                    to: d("2026-03-11"),
                    percent: None,
                    short_tenure: false,
                    cause: String::new(),
                    open_end: false,
                },
                Absence {
                    doc: Id::new(),
                    number: "ВД-1".into(),
                    employee: e,
                    kind: AbsenceKind::PaidVacation,
                    from: d("2026-03-23"),
                    to: d("2026-04-05"),
                    percent: None,
                    short_tenure: false,
                    cause: String::new(),
                    open_end: false,
                },
            ],
        };
        let cal = Calendar::martial();
        // Sick 5–11 March: Thu 5, Fri 6, Mon 9, Tue 10, Wed 11 → 5 working days; vacation 23–31
        // March: Mon 23 … Fri 27, Mon 30, Tue 31 → 7 working days.
        assert_eq!(
            abs.absent_working_days(&e, d("2026-03-01"), d("2026-03-31"), &cal),
            12
        );
        // Order 1266: sick days are excluded (7 calendar days); Order 100 excludes nothing.
        assert_eq!(
            abs.excluded_days_1266(&e, d("2026-03-01"), d("2026-03-31")),
            7
        );
        assert_eq!(
            abs.excluded_days_100(&e, d("2026-03-01"), d("2026-03-31")),
            0
        );
        assert_eq!(
            abs.overlapping(&e, d("2026-04-01"), d("2026-04-30")).len(),
            1
        );
        assert!(
            abs.overlapping(&Id::new(), d("2026-03-01"), d("2026-03-31"))
                .is_empty()
        );
    }

    #[test]
    fn exclusion_rules_by_norm() {
        use AbsenceKind::*;
        // Порядок № 100, п. 4: paid time stays in the base, and time without earnings is excluded.
        for k in [PaidVacation, Sick, AveragePaid] {
            assert!(!k.excluded_from_100(), "{k:?}");
        }
        for k in [
            UnpaidVacation,
            UnpaidMandatory,
            ChildCare,
            Maternity,
            Suspension,
            Mobilization,
        ] {
            assert!(k.excluded_from_100(), "{k:?}");
            assert!(k.excluded_from_1266(), "{k:?}");
        }
        assert!(Sick.excluded_from_1266());
        assert!(!PaidVacation.excluded_from_1266());
        assert_eq!(vacation_absence_kind("CHILDCARE"), ChildCare);
        assert_eq!(vacation_absence_kind("CHILDCARE6"), ChildCare);
        assert_eq!(vacation_absence_kind("UNPAID"), UnpaidVacation);
        assert_eq!(vacation_absence_kind("STUDY"), PaidVacation);
    }
}
