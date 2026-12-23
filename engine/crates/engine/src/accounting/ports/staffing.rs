//! The port of the personnel records: an employee's hire and dismissal orders, the long absences
//! that keep the job, and the headcount of a month. It serves the modules that count an
//! organization's employees by their own rules (the single tax limits on the number of employees,
//! п. 291.4 ПКУ; the category of an enterprise, ст. 2 Закону № 996-XIV).
//!
//! The orders, the leaves and the headcount belong to the payroll module, which provides the port
//! (`app.provide::<dyn Staffing>(…)`); a consumer asks `ctx.port::<dyn Staffing>()` without
//! depending on that crate or naming its registers, documents or methods. Without a provider (an
//! application without payroll) the lookup returns `None`, and employment follows the dates on the
//! core's base card `employee` (`engine::people`).

use kernel::{Amount, Date, Id, Period};

use crate::error::Result;
use crate::posting::PostingReads;

/// A personnel order that starts or ends an employment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HrEvent {
    /// Прийняття на роботу (from the date).
    Hire,
    /// Звільнення (the last day of work is the day before).
    Dismissal,
}

/// A long absence during which the employee keeps the job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbsenceKind {
    /// Відпустка у зв'язку з вагітністю та пологами (ст. 17 Закону «Про відпустки»).
    Maternity,
    /// Відпустка для догляду за дитиною до трьох років і до шести років за медичним висновком
    /// (ст. 18 Закону «Про відпустки»).
    ChildCare,
    /// Призов на військову службу під час мобілізації: робоче місце зберігається (ст. 119 КЗпП).
    Mobilization,
}

/// A posted long absence of an employee, inclusive dates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LongAbsence {
    pub employee: Id,
    pub kind: AbsenceKind,
    pub from: Date,
    pub to: Date,
}

/// The headcount of a month.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MonthHeadcount {
    /// The average number of staff rounded to a whole number (Інструкція зі статистики
    /// кількості працівників, наказ Держкомстату від 28.09.2005 № 286).
    pub average_rounded: i64,
    /// The people employed under labour contracts on any day of the month.
    pub employees: i64,
}

/// How a person works for an organization, as classified by the statistics of the number of
/// employees (Інструкція зі статистики кількості працівників, наказ Держкомстату від 28.09.2005
/// № 286).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WorkerKind {
    /// A member of the staff at the main place of work (п. 2.1–2.4): counted in the average
    /// number of staff.
    Staff,
    /// An external combined job (п. 3.3): a person whose main place of work is elsewhere.
    ExternalCombined,
    /// A civil-law contract (п. 3.3), a gig contract included (п. 1 ч. 1 ст. 1 Закону
    /// № 1667-IX: «цивільно-правовий договір»); a sole proprietor is not a worker at all.
    CivilContract,
}

/// One person of an organization in a month, for the statistical forms (the average number of
/// workers, the full-time equivalent, the hours worked: № 1-підприємництво розд. III гр. 1,
/// розд. VI ряд. 600, 601).
#[derive(Debug, Clone, PartialEq)]
pub struct WorkerMonth {
    pub employee: Id,
    pub kind: WorkerKind,
    /// The contract is a gig contract (Закон № 1667-IX), a [`WorkerKind::CivilContract`].
    pub gig: bool,
    /// [`WorkerKind::Staff`]: the calendar days on the list (п. 3.2; a day off takes the number of the previous working day, п. 3.2.1), excluding the women on maternity and child care leave (п. 3.2.2). [`WorkerKind::ExternalCombined`]: the days of the employment, with a day off counted as the previous working day (п. 3.3 абз. 3). [`WorkerKind::CivilContract`]: the days the contract is in force, with a day off counted as the previous working day (п. 3.3 абз. 1, 3), excluding the days the person is on the staff list of the same employer (п. 2.6.2 абз. 2). Each person counts as a whole unit (п. 3.3). Divided by the days of the month, this gives the monthly average; the sum of the three kinds is the «середня кількість працівників» (п. 3.1) used in № 1-підприємництво and for the category of an enterprise (ст. 2 Закону № 996-XIV).
    pub listed_days: i64,
    /// The person's full-time equivalent for the month, unrounded (розд. 4). For staff: the paid
    /// hours (worked hours and paid absences, excluding overtime and the days of temporary
    /// disability) divided by the norm of the month. For a contract: the calendar days it is in
    /// force divided by the days of the month (п. 4.4.2).
    pub fte: kernel::Exact,
    /// The hours worked in the month. For staff: the working days worked (from the timesheet, or
    /// the working days of the employment less the absences; business trips count as worked time) ×
    /// the hours of the day × the rate. For a contract: the working days it is in force × the hours
    /// of the enterprise's working day.
    pub worked_hours: kernel::Exact,
}

/// The employer's ЄСВ that a document charges on one person's income (Закон № 2464-VI: the
/// contribution is charged on each insured person), for the statistical forms that break it down by
/// the activity of the people (№ 1-підприємництво розд. III гр. 10, Роз'яснення Держстату від
/// 10.07.2025 № 19.1.2-12/33-25, розд. IV п. 11: «єдиного внеску … всіх працівників»).
#[derive(Debug, Clone, PartialEq)]
pub struct EmployerContribution {
    /// The document that charged it (the recorder of its entry Дт … Кт 651).
    pub document: Id,
    pub employee: Id,
    /// The contribution; a negative amount is a reversal.
    pub amount: Amount,
}

/// The personnel records of an organization.
#[engine_macros::scoped]
pub trait Staffing: Send + Sync {
    /// The hire and dismissal orders of `employee` of `org`, in date order. Empty if there are no
    /// orders; then the dates of the card apply.
    fn hr_events(
        &self,
        ctx: &dyn crate::posting::BoundedReads,
        org: &Id,
        employee: crate::typed::Ref<crate::kinds::Employee>,
    ) -> Result<Vec<(Date, HrEvent)>>;

    /// The posted long absences of `employee` of `org` that overlap the days `from..=to` (the year
    /// of a declaration). It reads one party's documents of any date (through the index of the
    /// parties), because an absence that began before the window (a call-up has no longest term) or
    /// one ordered after it still covers its days.
    fn long_absences(
        &self,
        ctx: &dyn crate::posting::BoundedReads,
        org: &Id,
        employee: crate::typed::Ref<crate::kinds::Employee>,
        from: Date,
        to: Date,
    ) -> Result<Vec<LongAbsence>>;

    /// The headcount of `org` for the month `period`.
    fn month_headcount(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        period: Period,
    ) -> Result<MonthHeadcount>;

    /// Every person of `org` who worked in the month `period`, with the days, the full-time
    /// equivalent and the hours ([`WorkerMonth`]); a person with several records counts once per
    /// kind. By default there is no data (an application without the personnel records).
    fn month_workers(
        &self,
        _ctx: &dyn PostingReads,
        _org: &Id,
        _period: Period,
    ) -> Result<Vec<WorkerMonth>> {
        Ok(Vec::new())
    }

    /// The position of `employee` of `org` on the date `on` according to the personnel records (the
    /// hire and transfer orders, else the card), for the signatures on forms (Закон № 996-XIV
    /// ст. 9; `engine::people::signatory`). By default there is none, so the position on the card
    /// applies (an application without the personnel records).
    fn position_on(
        &self,
        _ctx: &dyn crate::posting::BoundedReads,
        _org: &Id,
        _employee: crate::typed::Ref<crate::kinds::Employee>,
        _on: Date,
    ) -> Result<Option<Id>> {
        Ok(None)
    }

    /// The employer's ЄСВ charged by the documents of `org` dated `from..=to`, by document and
    /// person ([`EmployerContribution`]). By default there is none (an application without payroll
    /// knows the contribution only from the entries, without the person).
    fn employer_contributions(
        &self,
        _ctx: &dyn PostingReads,
        _org: &Id,
        _from: Date,
        _to: Date,
    ) -> Result<Vec<EmployerContribution>> {
        Ok(Vec::new())
    }
}
