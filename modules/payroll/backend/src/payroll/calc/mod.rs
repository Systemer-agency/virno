//! module-tree: the month's payroll pipeline (it reads through ctx) has no standard folder:
//! `calculators/` holds the movements derived by registers (`impl Calculator`), and no other module
//! has a pipeline of this kind.
//!
//! The payroll pipeline of one month. The steps are the files of the folder ([`salary`], [`retro`],
//! [`late`], [`rows`], [`sick`], [`topup`], [`taxes`] and [`esv`], with [`average`],
//! [`indexation`], [`deductions`] and [`fill`], which fills the month's documents):
//!
//! 1. salary by worked days (the month's working days in the production calendar minus absences),
//!    split at changes of the employment terms;
//! 2. retroactive recalculation of the previous 12 months that already have a posted payroll: the
//!    difference between what is due under the current personnel data and what was accrued is
//!    accrued now, with the period of action in the past;
//! 3. offset of the salary accrued for the first half of the month (`payroll.salary_advance`): step
//!    1 accrues the month's salary in full, and the first-half accrual is cancelled here;
//! 4. sick leaves closed in the month (average under Order 1266): the first days at the employer's
//!    expense, the rest at the expense of the Pension Fund (Дт 378 Кт 663), split by months of
//!    action; the maternity benefit of the leaves starting in the month, split by the months of the
//!    leave (Дт 378 Кт 663); together with the days paid by the average, also the sick leaves,
//!    maternity leaves and absences of past months that their payroll did not pay because they were
//!    entered after it ([`late`]);
//! 5. additional benefits from advance reports;
//! 6. minimum wage top-up (recomputed on every recalculation of the document);
//! 7. PSP, PDFO, military levy on the month's income; ESV by months of action with the minimum and
//!    maximum base.
//!
//! Vacation pay, the compensation of unused vacation and the first-half salary are accrued by
//! separate documents ([`crate::payroll::documents::interim`]), with PDFO and military levy
//! withheld on payment. The monthly payroll does not accrue them again: it adds them to the month's
//! income for the PSP limit, PDFO and military levy (minus what those documents withheld) and
//! charges their ESV by months of action.
//!
//! [`generate`] (`payroll.calculate`) runs steps 1–5. They also include the sick pay and the
//! maternity benefit (the employer at the main place of work assigns and pays them; the part from
//! the 6th day of a sick leave and the maternity benefit are at the expense of the Pension Fund,
//! ч. 1 і 3 ст. 22, ст. 26 Закону № 1105-XIV), overtime, night work and work on days off
//! ([`crate::payroll::documents::extra_work`]), and pay by the 2-month average (business trips).
//! [`recompute`] (`doc.recalculate` / every save) builds the indexation
//! ([`crate::payroll::documents::indexation_base`]), the minimum wage top-up (the indexation is
//! compared with the minimum wage), the taxes and the deductions
//! ([`crate::payroll::documents::deduction_order`]), so that manual rows (bonuses) are always taxed
//! correctly.
//!
//! Taxes are aggregated by the natural person within the organization: the records of the main job,
//! internal combined jobs and civil-law contracts of one person share the maximum ESV base and the
//! PSP income limit. The ESV minimum applies only to the main place of work, not to a person with a
//! disability and not to an exempted record, and no absence makes the month incomplete. The PSP
//! limit counts income by months of action.

pub mod allowances;
pub mod average;
pub mod deductions;
pub mod delay_compensation;
pub mod esv;
pub mod evening;
pub mod fill;
pub mod indexation;
pub mod late;
pub mod late_idle;
pub mod retro;
pub mod rows;
pub mod salary;
pub mod sick;
pub mod taxes;
pub mod topup;
pub mod vacation_storno;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use chrono::NaiveDate;
use engine::prelude::*;

use crate::hr::Calendar;
use crate::hr::Employee;
use crate::hr::Timesheets;
use crate::hr::{Absences, Schedules, SheetHours, Timeline};
use crate::model::policy::PayrollPolicy;
use crate::payroll::calc::indexation::retro_indexation_rows_t;
use crate::payroll::calc::retro::retro_rows;
use crate::payroll::calc::rows::{advance_offsets, benefit_rows_t, idle_rows};
use crate::payroll::calc::salary::{RowTraces, salary_calc_t};
use crate::payroll::calc::sick::sick_rows_t;
use crate::payroll::calc::taxes::{TaxResult, apply_annual_exempt, compute_taxes, write_taxes};
use crate::payroll::calc::topup::{put_row_traces, rebuild_topups, round_rows};
use crate::payroll::documents::interim::{self, ADVANCE_DOC, InterimDoc};
use crate::payroll::documents::payroll_accrual::model::{self, AccrualLine, PayrollAccrualHeader};
use crate::payroll::documents::payroll_history::InitialData;
use crate::payroll::model::catalogs::accrual_kind::{AccrualKindItem, Kinds, Method, kind_codes};
use crate::payroll::model::rates;
use crate::payroll::registers::payroll_accruals::{
    AccrualFact, employee_accrual_facts, employee_months_facts, history_bound, month_facts_of,
};
use engine::kinds::Employee as EmployeeKind;
use engine::typed::{AnyDocRef, Ref, TypedRow};
use kernel::{Hours, Percent};

/// Document type of the monthly payroll.
pub const ACCRUAL_DOC: &str = "payroll.accrual";
/// Table names of the payroll document (the tables of `payroll.accrual::model`; the separate
/// accrual documents and the act use the same names).
pub const T_ACCRUALS: &str = model::ACCRUALS.name();
pub const T_TAXES: &str = model::TAXES.name();
pub const T_ESV: &str = model::ESV.name();
pub const T_DEDUCTIONS: &str = model::DEDUCTIONS.name();

/// Data of a calculation shared across one organization. History data is read lazily, each by its
/// key, when the calculation asks for it: an employee's absences and shifts by the index of
/// parties, a month's timesheets by the index of accounting months. So the form of one employee's
/// document reads only that employee's history, and the payroll of a month only that of its
/// employees.
pub struct Env<'a> {
    pub ctx: &'a dyn engine::BoundedReads,
    pub org: Id,
    pub cal: Calendar,
    pub kinds: Kinds,
    /// The organization's employee records by person key ([`Employee::person_key`]).
    pub persons: BTreeMap<String, Vec<Employee>>,
    /// The organization's first day of accounting ([`engine::closing::accounting_start`]): the
    /// averages name the earlier months without data ([`average::Average::missing`]).
    pub history_from: Option<chrono::NaiveDate>,
    /// The absences of an employee ([`Env::absences`]).
    absences: RefCell<HashMap<Id, Rc<Absences>>>,
    /// The schedules with the shifts of the posted rosters of an employee ([`Env::schedules`]).
    schedules: RefCell<HashMap<Id, Rc<Schedules>>>,
    /// The posted timesheets of a month ([`Env::sheets`]).
    sheets: RefCell<HashMap<Period, Rc<MonthSheets>>>,
    /// Absence documents that the salary by days leaves out for a while
    /// ([`Env::without_absences`]): the recalculation of a past month asks what was due before the
    /// absences entered after its payroll ([`retro::retro_rows`]).
    masked_absences: RefCell<BTreeSet<Id>>,
    /// The employees and the months whose idle days the salary by days counts as worked for a
    /// while ([`Env::with_idle_as_worked`]): the idle time entered after the payroll of its month
    /// without a decision of the accountant ([`late_idle`]).
    idle_as_worked: RefCell<BTreeSet<(Id, Period)>>,
    /// An employee's «Початкові дані для середнього заробітку», read by the index of parties at
    /// their first average in the calculation ([`Env::initial`]).
    initial: RefCell<HashMap<Id, Rc<InitialData>>>,
    /// The accruals of the organization dated in a month ([`Env::month_facts`]).
    month_facts: MonthFactsCache,
    /// The last day the salary of a longer week is paid as in the card
    /// ([`Env::longer_week_fixed_through`]).
    longer_week_fixed: std::cell::OnceCell<Option<chrono::NaiveDate>>,
}

/// The accruals of a month by (month, bound, the document left out) ([`Env::month_facts`]).
type MonthFactsCache =
    RefCell<HashMap<(Period, MomentBound, Option<AnyDocRef>), Rc<Vec<AccrualFact>>>>;

/// The posted timesheets of one month.
#[derive(Default)]
pub struct MonthSheets {
    /// Worked days and idle time by (employee, month).
    pub timesheets: Timesheets,
    /// Hours of the posted v2 timesheets by (employee, month).
    pub hours: HashMap<(Id, Period), SheetHours>,
}

impl<'a> Env<'a> {
    pub fn load(ctx: &'a dyn engine::BoundedReads, org: Id) -> Result<Self> {
        let mut persons: BTreeMap<String, Vec<Employee>> = BTreeMap::new();
        for e in Employee::list(ctx, &org)? {
            persons.entry(e.person_key()).or_default().push(e);
        }
        Ok(Env {
            ctx,
            org,
            cal: Calendar::load(ctx)?,
            kinds: Kinds::load(ctx)?,
            persons,
            history_from: engine::closing::accounting_start(ctx, &org)?,
            absences: RefCell::default(),
            schedules: RefCell::default(),
            sheets: RefCell::default(),
            masked_absences: RefCell::default(),
            idle_as_worked: RefCell::default(),
            initial: RefCell::default(),
            month_facts: RefCell::default(),
            longer_week_fixed: std::cell::OnceCell::new(),
        })
    }

    /// The last day of the months closed before the program raised the salary of a longer week
    /// itself ([`crate::model::changed_rules::LONGER_WEEK_SALARY`]), read once.
    pub fn longer_week_fixed_through(&self) -> Result<Option<chrono::NaiveDate>> {
        if let Some(last) = self.longer_week_fixed.get() {
            return Ok(*last);
        }
        let last = engine::rule_start::fixed_through(
            self.ctx,
            &self.org,
            &crate::model::changed_rules::LONGER_WEEK_SALARY,
        )?;
        Ok(*self.longer_week_fixed.get_or_init(|| last))
    }

    /// The organization's employee records, in the order of the person keys.
    pub fn employees(&self) -> impl Iterator<Item = &Employee> {
        self.persons.values().flatten()
    }

    /// The absences of the `employees` together, by the index of the parties: one
    /// load in the order of the organization's absences (not kept for the employees one by one).
    pub fn absences_of(&self, employees: &[Id]) -> Result<Absences> {
        Absences::load_of(self.ctx, &self.org, employees, None)
    }

    /// The posted absences of the employee `employee` (his documents by the index of the
    /// parties): an [`Absences`] of his only.
    pub fn absences(&self, employee: &Id) -> Result<Rc<Absences>> {
        if let Some(a) = self.absences.borrow().get(employee) {
            return Ok(Rc::clone(a));
        }
        let a = Rc::new(Absences::load_of(
            self.ctx,
            &self.org,
            std::slice::from_ref(employee),
            None,
        )?);
        self.absences.borrow_mut().insert(*employee, Rc::clone(&a));
        Ok(a)
    }

    /// The schedules of the organization with the shifts of the posted rosters of the employee
    /// `employee`: ask of his days only.
    pub fn schedules(&self, employee: &Id) -> Result<Rc<Schedules>> {
        if let Some(s) = self.schedules.borrow().get(employee) {
            return Ok(Rc::clone(s));
        }
        let s = Rc::new(Schedules::load_of(
            self.ctx,
            &self.org,
            std::slice::from_ref(employee),
        )?);
        self.schedules.borrow_mut().insert(*employee, Rc::clone(&s));
        Ok(s)
    }

    /// The posted timesheets of the month `p` (by the index of the accounting months).
    pub fn sheets(&self, p: Period) -> Result<Rc<MonthSheets>> {
        if let Some(s) = self.sheets.borrow().get(&p) {
            return Ok(Rc::clone(s));
        }
        let s = Rc::new(MonthSheets {
            timesheets: Timesheets::load_months(self.ctx, &self.org, p, p, None)?,
            hours: crate::hr::posted_hours_of_months(self.ctx, &self.org, p, p)?,
        });
        self.sheets.borrow_mut().insert(p, Rc::clone(&s));
        Ok(s)
    }

    /// The hours in the employee's posted v2 timesheet for month `p`.
    pub fn sheet_hours(&self, employee: &Id, p: Period) -> Result<Option<SheetHours>> {
        Ok(self.sheets(p)?.hours.get(&(*employee, p)).cloned())
    }

    /// The employee's absences that the salary by days takes off the worked time: every posted
    /// absence except the documents left out by [`Env::without_absences`].
    pub(crate) fn salary_absences(&self, employee: &Id) -> Result<Vec<crate::hr::Absence>> {
        let all = self.absences(employee)?;
        let masked = self.masked_absences.borrow();
        Ok(all
            .of(employee)
            .filter(|a| !masked.contains(&a.doc))
            .cloned()
            .collect())
    }

    /// Runs `f` with the salary by days as if the absence documents `docs` were not posted.
    pub(crate) fn without_absences<T>(&self, docs: &[Id], f: impl FnOnce() -> T) -> T {
        let before = self.masked_absences.replace(docs.iter().copied().collect());
        let out = f();
        self.masked_absences.replace(before);
        out
    }

    /// Runs `f` with the salary by days as if the employee had worked on the idle days of the
    /// timesheets of `months`.
    pub(crate) fn with_idle_as_worked<T>(
        &self,
        employee: &Id,
        months: &[Period],
        f: impl FnOnce() -> T,
    ) -> T {
        let before = self
            .idle_as_worked
            .replace(months.iter().map(|a| (*employee, *a)).collect());
        let out = f();
        self.idle_as_worked.replace(before);
        out
    }

    /// Whether the salary by days counts the idle days of the month as worked
    /// ([`Env::with_idle_as_worked`]).
    pub(crate) fn is_idle_as_worked(&self, employee: &Id, p: Period) -> bool {
        self.idle_as_worked.borrow().contains(&(*employee, p))
    }

    /// The initial data of the employee `employee` (his rows of «Початкові дані для середнього
    /// заробітку», by the index of the parties), read once for the calculation.
    pub fn initial(&self, employee: Ref<EmployeeKind>) -> Result<Rc<InitialData>> {
        if let Some(i) = self.initial.borrow().get(&employee.id()) {
            return Ok(Rc::clone(i));
        }
        let i = Rc::new(InitialData::load_of(self.ctx, &self.org, employee)?);
        self.initial
            .borrow_mut()
            .insert(employee.id(), Rc::clone(&i));
        Ok(i)
    }

    /// The accrual history for the averages of `employee`, visible at `bound` and without `exclude`
    /// ([`crate::payroll::registers::payroll_accruals::accrual_facts`] for one employee): their
    /// movements by the key of the register and their initial data, read once for the calculation.
    pub fn accrual_facts(
        &self,
        employee: Ref<EmployeeKind>,
        bound: MomentBound,
        exclude: Option<AnyDocRef>,
    ) -> Result<Vec<AccrualFact>> {
        let mut facts = employee_accrual_facts(self.ctx, &self.org, employee, bound, exclude)?;
        facts.extend(
            self.initial(employee)?
                .facts(Some(&employee), bound, exclude)?,
        );
        Ok(facts)
    }

    /// The organization's accrual movements dated in `month`, visible at `bound`, without the
    /// movements of `exclude` ([`month_facts_of`]). Read once for the calculation, for all
    /// employees.
    pub fn month_facts(
        &self,
        month: Period,
        bound: MomentBound,
        exclude: Option<AnyDocRef>,
    ) -> Result<Rc<Vec<AccrualFact>>> {
        let key = (month, bound, exclude);
        if let Some(f) = self.month_facts.borrow().get(&key) {
            return Ok(Rc::clone(f));
        }
        let f = Rc::new(month_facts_of(self.ctx, &self.org, month, bound, exclude)?);
        self.month_facts.borrow_mut().insert(key, Rc::clone(&f));
        Ok(f)
    }

    /// Payroll options of the accounting policy for a month.
    pub fn policy(&self, p: Period) -> Result<PayrollPolicy> {
        PayrollPolicy::for_org(self.ctx, &self.org, p.last_day())
    }

    /// Other records of the same person (the record itself excluded).
    pub fn same_person(&self, emp: &Employee) -> Vec<&Employee> {
        self.persons
            .get(&emp.person_key())
            .map(|v| v.iter().filter(|e| e.id != emp.id).collect())
            // saturate: a person with this record only has no other records
            .unwrap_or_default()
    }
}

/// An employee's accrual history in a payroll calculation: the register movements visible at
/// `bound` without the document `exclude`, the rows the calculation added, and the earnings from
/// «Початкові дані для середнього заробітку». These earnings are added only at the first average
/// the calculation computes ([`Self::averaged`]), so a month in which the employee has no sick
/// leave or pay by the average does not read them.
pub struct History {
    employee: Ref<EmployeeKind>,
    bound: MomentBound,
    exclude: Option<AnyDocRef>,
    moves: Vec<AccrualFact>,
    averaged: std::cell::OnceCell<Vec<AccrualFact>>,
}

impl History {
    /// The history of `employee` with the movements `moves` read through `bound` without
    /// `exclude` ([`crate::payroll::registers::payroll_accruals::accrual_moves`]).
    pub fn new(
        employee: Ref<EmployeeKind>,
        bound: MomentBound,
        exclude: Option<AnyDocRef>,
        moves: Vec<AccrualFact>,
    ) -> Self {
        History {
            employee,
            bound,
            exclude,
            moves,
            averaged: std::cell::OnceCell::new(),
        }
    }

    /// The movements and the added rows: what the month's calculation reads besides the averages
    /// (the payroll rows of the months, the indexation).
    pub fn moves(&self) -> &[AccrualFact] {
        &self.moves
    }

    /// Adds the rows the calculation computed (the recalculation of the past months).
    pub fn extend(&mut self, rows: impl IntoIterator<Item = AccrualFact>) {
        self.moves.extend(rows);
        self.averaged = std::cell::OnceCell::new();
    }

    /// The history of the averages: the movements and the rows added, and the initial data of
    /// the employee ([`Env::initial`], read once for the calculation).
    pub fn averaged(&self, env: &Env<'_>) -> Result<&[AccrualFact]> {
        if let Some(all) = self.averaged.get() {
            return Ok(all);
        }
        let mut all = self.moves.clone();
        all.extend(env.initial(self.employee)?.facts(
            Some(&self.employee),
            self.bound,
            self.exclude,
        )?);
        Ok(self.averaged.get_or_init(|| all))
    }
}

/// Whether an accrual of a document of month `doc_month` is a back-dated wage whose ESV base and Д1
/// row belong to the month of the document. Наказ МФУ № 4 (ред. № 243), Д1 графа 09: «Якщо
/// нарахування заробітної плати здійснюється за попередній звітний (податковий) період, зокрема у
/// зв'язку з уточненням кількості відпрацьованого часу, виявленням помилок, суми донарахованої
/// заробітної плати включаються до заробітної плати місяця, у якому були здійснені такі
/// донарахування». This covers the recalculation of past months, and a bonus or an indexation for a
/// past month. The following are instead distributed over the months they are for: the vacation pay
/// (КТН 10 for later months), the sick pay and the maternity benefit of earlier months (rows of
/// their months, КЗО 29 / 36, without a КТН) and the civil-law fee for work longer than a month
/// (ч. 2 ст. 7 Закону № 2464-VI, КТН 1). The wages accrued after a dismissal are distributed too
/// ([`assign_esv_months`]).
pub fn back_dated_wage(method: Method, action: Period, doc_month: Period) -> bool {
    action < doc_month
        && !method.esv_by_months()
        && !matches!(
            method,
            Method::Vacation | Method::SickEmployer | Method::SickPfu | Method::Maternity
        )
}

/// A row of a kind accrued for a period of several months ([`Method::split_by_months`]: the average
/// for a forced absence, the difference for a lower-paid work), entered as one row for its whole
/// period, is split into equal parts for the calendar months of the period, the last one taking the
/// remaining kopecks. The split is by абз. 1, 2 ч. 2 ст. 7 Закону № 2464-VI: the ESV is charged «на
/// суму, що визначається шляхом ділення … на кількість місяців, за які вона нарахована» (by the
/// number of months, as for the civil-law fee). Each part has its month of action. A row within one
/// month keeps its month.
fn split_period_rows(env: &Env<'_>, doc: &mut Document) -> Result<()> {
    let f = AccrualLine::F;
    let split = |r: &Row| -> Result<bool> {
        Ok(env
            .kinds
            .of_row(r)?
            .is_some_and(|k| k.method.split_by_months()))
    };
    let mut any = false;
    for r in doc.rows(T_ACCRUALS) {
        if split(r)? {
            any = true;
            break;
        }
    }
    if !any {
        return Ok(());
    }
    let rows = doc.rows(T_ACCRUALS).to_vec();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let (Some(from), Some(to), Some(amount)) = (
            row.read(f.date_from)?,
            row.read(f.date_to)?,
            row.read(f.amount)?,
        ) else {
            out.push(row);
            continue;
        };
        if !split(&row)? || to < from {
            out.push(row);
            continue;
        }
        let parts = crate::payroll::documents::gph_act::month_parts(amount, from, to);
        if parts.len() < 2 {
            let mut row = row;
            row.write(f.action_period, Period::of(from));
            out.push(row);
            continue;
        }
        let n = parts.len();
        let note = row.read(f.note)?;
        for (month, a, b, part) in parts {
            let mut r = row.clone();
            r.write(f.action_period, month);
            r.write(f.date_from, a);
            r.write(f.date_to, b);
            r.write(f.amount, part);
            let share = format!(
                "частка за {}: {} / {n} міс. ({}–{}; абз. 2 ч. 2 ст. 7 Закону № 2464-VI)",
                month.label_ua(),
                crate::domain::text::fmt_amount(amount),
                kernel::format_date_ua(from),
                kernel::format_date_ua(to),
            );
            let text = match &note {
                Some(n) if !n.is_empty() => format!("{n}; {share}"),
                _ => share,
            };
            r.write(f.note, text);
            out.push(r);
        }
    }
    *doc.rows_mut(T_ACCRUALS) = out;
    Ok(())
}

/// Sets the ESV month of the back-dated wages of a document of month `p` ([`back_dated_wage`]) to
/// `p`. Only an addition moves: when an employee's back-dated rows for a month of action total a
/// decrease, they still correct that month, because the Порядок speaks of «донарахування». A
/// decrease is КТН 3 or, for the time of a vacation, a sickness or a maternity leave, a negative
/// row of that month. The total is taken by cause: the recalculation for a late absence (the source
/// of its row, [`retro::retro_rows`]) is netted, together with the pay of that absence (the same
/// source), apart from the rest of the month. So a back-dated raise goes to `p` even when an
/// absence of the same month decreases it.
///
/// The wages of a person dismissed before `p` keep their month: the Порядок has a rule of its own
/// for them, КТН 1 «для осіб, яким після звільнення з роботи нараховано заробітну плату (дохід) за
/// відпрацьований час» (Д1 графа 09), and абз. 2 ч. 2 ст. 7 Закону № 2464-VI charges the ESV on
/// such sums by the months they are for.
pub fn assign_esv_months(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    kinds: &Kinds,
    rows: &mut [AccrualRow],
    p: Period,
) -> Result<()> {
    let back = |r: &AccrualRow| {
        kinds
            .get(&r.kind)
            .is_some_and(|k| back_dated_wage(k.method, r.action, p))
    };
    let mut dismissed: BTreeMap<Id, bool> = BTreeMap::new();
    for r in rows.iter().filter(|r| back(r)) {
        if let std::collections::btree_map::Entry::Vacant(e) = dismissed.entry(r.employee) {
            let employee = Employee::load(ctx, &r.employee)?;
            e.insert(dismissed_before(&Timeline::load(ctx, org, &employee)?, p));
        }
    }
    let own_month = |r: &AccrualRow| {
        dismissed.get(&r.employee) == Some(&true)
            && kinds
                .get(&r.kind)
                .is_some_and(|k| for_time_worked(k.method))
    };
    // The late absences behind the recalculations (their sources), by employee and month of action.
    // The pay of such an absence (a business trip paid by the contract) has the same source and
    // nets with its recalculation.
    let late: BTreeSet<(Id, Period, Id)> = rows
        .iter()
        .filter(|r| {
            kinds
                .get(&r.kind)
                .is_some_and(|k| k.method == Method::Retro)
        })
        .filter_map(|r| r.source.map(|s| (r.employee, r.action, s)))
        .collect();
    let cause = |r: &AccrualRow| {
        let source = r
            .source
            .filter(|s| late.contains(&(r.employee, r.action, *s)));
        (r.employee, r.action, source)
    };
    let mut net: BTreeMap<(Id, Period, Option<Id>), Amount> = BTreeMap::new();
    for r in rows.iter().filter(|r| back(r)) {
        *net.entry(cause(r)).or_insert(Amount::ZERO) += r.amount;
    }
    for r in rows.iter_mut() {
        r.esv_month =
            (back(r) && !own_month(r) && !net.get(&cause(r)).is_some_and(|a| a.is_negative()))
                .then_some(p);
    }
    Ok(())
}

/// Whether the employment ended before month `p` and there is no new one in it: the wages accrued
/// in `p` are accrued after the dismissal.
pub fn dismissed_before(tl: &Timeline, p: Period) -> bool {
    !tl.employed_any(p.first_day(), p.last_day())
        && tl
            .employment_end(p.first_day())
            .is_some_and(|end| end < p.first_day())
}

/// Whether the kind of a wage is «за відпрацьований час» for КТН 1 after a dismissal: every wage but
/// the compensation for unused vacation.
pub fn for_time_worked(method: Method) -> bool {
    method != Method::Compensation
}

/// [`assign_esv_months`] over the accrual table of a document (`esvPeriod`).
fn assign_esv_periods(env: &Env<'_>, doc: &mut Document, p: Period) -> Result<()> {
    let parsed: Vec<Option<AccrualRow>> = doc
        .rows(T_ACCRUALS)
        .iter()
        .map(|r| AccrualRow::from_row(r, p))
        .collect::<Result<_>>()?;
    let mut typed: Vec<AccrualRow> = parsed.iter().flatten().cloned().collect();
    assign_esv_months(env.ctx, &env.org, &env.kinds, &mut typed, p)?;
    let mut months = typed.into_iter().map(|r| r.esv_month);
    for (row, parsed) in doc.rows_mut(T_ACCRUALS).iter_mut().zip(parsed) {
        let month = parsed.and_then(|_| months.next().flatten());
        row.write_opt(AccrualLine::F.esv_period, month);
    }
    Ok(())
}

/// The period of the payroll document (`header.period`; «Нарахування за першу половину місяця» and
/// «Виплата зарплати» have the same field). `None` if blank; a damaged value is an error that names
/// the field on the document form.
pub fn doc_period(doc: &Document) -> Result<Option<Period>> {
    match doc.doc_type.as_str() {
        crate::payroll::documents::salary_payment::PAYMENT_DOC => doc
            .header
            .read(crate::payroll::documents::salary_payment::SalaryPaymentHeader::F.period),
        ADVANCE_DOC => doc
            .header
            .read(crate::payroll::documents::salary_advance::SalaryAdvanceHeader::F.period),
        _ => doc.header.read(PayrollAccrualHeader::F.period),
    }
}

/// One accrual row of the document (typed).
#[derive(Debug, Clone, PartialEq)]
pub struct AccrualRow {
    pub employee: Id,
    pub kind: Id,
    pub action: Period,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub days: i64,
    pub norm_days: Option<u32>,
    pub work_rate: Option<crate::hr::WorkRate>,
    pub base: Option<Amount>,
    pub percent: Option<Percent>,
    pub amount: Amount,
    pub source: Option<Id>,
    pub note: String,
    /// Hours (overtime, night work, days off).
    pub hours: Option<Hours>,
    /// Period a bonus is accrued for.
    pub bonus_from: Option<NaiveDate>,
    pub bonus_to: Option<NaiveDate>,
    /// Part not taxed by PDFO and the military levy within the annual limit (kinds with
    /// [`crate::payroll::model::catalogs::accrual_kind::AccrualKind::annual_exempt`], ПКУ пп.
    /// 170.7.3); set by [`apply_annual_exempt`].
    pub exempt: Amount,
    /// The month whose ESV base and Д1 row take this row when it is not the month of action: a
    /// back-dated accrual of wages ([`assign_esv_months`]). `None` means the month of action.
    pub esv_month: Option<Period>,
    /// Overrides the kind's alimony base flag for this row (Перелік № 146, п. 12 пп. 2:
    /// compensation for vacation not used over several years is in the base).
    pub alimony_base: Option<bool>,
}

impl AccrualRow {
    pub fn new(
        employee: Ref<EmployeeKind>,
        kind: Ref<AccrualKindItem>,
        action: Period,
        amount: Amount,
    ) -> Self {
        AccrualRow {
            employee: employee.id(),
            kind: kind.id(),
            action,
            from: None,
            to: None,
            days: 0,
            norm_days: None,
            work_rate: None,
            base: None,
            percent: None,
            amount,
            source: None,
            note: String::new(),
            hours: None,
            bonus_from: None,
            bonus_to: None,
            exempt: Amount::ZERO,
            esv_month: None,
            alimony_base: None,
        }
    }

    /// The month of this row's ESV base and Д1 row.
    pub fn esv_period(&self) -> Period {
        // saturate: the ESV month of an accrual is its action month unless the row names another
        self.esv_month.unwrap_or(self.action)
    }

    /// A fresh row of the table `accruals`, with the values written as the payroll always writes
    /// them: days even when zero, coefficients without trailing zeros.
    pub fn to_row(&self) -> Row {
        let f = AccrualLine::F;
        let mut r = Row::new();
        r.write(f.employee, Ref::new(self.employee));
        r.write(f.kind, Ref::new(self.kind));
        r.write(f.action_period, self.action);
        r.write_opt(f.date_from, self.from);
        r.write_opt(f.date_to, self.to);
        r.write(f.days, self.days);
        r.write_opt(f.norm_days, self.norm_days.map(i64::from));
        r.write_opt(f.work_rate, self.work_rate);
        r.write_opt(f.base, self.base);
        r.write_opt(
            f.percent,
            self.percent.map(|p| Percent::new(p.value().normalize())),
        );
        r.write(f.amount, self.amount);
        r.write_opt(f.source_doc, self.source.map(engine::typed::Link::new));
        if !self.note.is_empty() {
            r.write(f.note, self.note.clone());
        }
        r.write_opt(
            f.hours,
            self.hours.map(|h| Hours::new(h.value().normalize())),
        );
        r.write_opt(f.bonus_from, self.bonus_from);
        r.write_opt(f.bonus_to, self.bonus_to);
        if !self.exempt.is_zero() {
            r.write(f.exempt, self.exempt);
        }
        r.write_opt(f.esv_period, self.esv_month.filter(|m| *m != self.action));
        if let Some(a) = self.alimony_base {
            // Writes `false` too (a typed `write` leaves a blank `false` blank): either way the row
            // overrides the flag of its kind.
            r.insert(f.alimony_base.name().to_string(), Value::Bool(a));
        }
        r
    }

    /// Typed row; `None` for incomplete rows (reported by validation) and for a malformed value.
    ///
    /// `esvPeriod` is set by [`assign_esv_months`].
    pub fn from_row(row: &Row, period: Period) -> Result<Option<Self>> {
        let f = AccrualLine::F;
        // A row without an employee or a kind is not an accrual yet (an incomplete row).
        let (Some(employee), Some(kind)) = (row.read(f.employee)?, row.read(f.kind)?) else {
            return Ok(None);
        };
        // saturate: a row without its own action period acts in the month of its document
        let action = row.read(f.action_period)?.unwrap_or(period);
        Ok(Some(AccrualRow {
            employee: employee.id(),
            kind: kind.id(),
            action,
            from: row.read(f.date_from)?,
            to: row.read(f.date_to)?,
            // saturate: a stored accrual row with blank days has 0 days
            days: row.read(f.days)?.unwrap_or(0),
            norm_days: row
                .read(f.norm_days)?
                // saturate: a count of days, non-negative by construction, fits the type
                .map(|n| u32::try_from(n.max(0)).unwrap_or(u32::MAX)),
            work_rate: row.read(f.work_rate)?,
            base: row.read(f.base)?,
            percent: (row.read(f.percent)?.map(Percent::value)).map(Percent::new),
            amount: row.read_or_default(f.amount)?,
            source: row.read(f.source_doc)?.map(|d| d.id()),
            note: row.read_or_default(f.note)?,
            hours: (row.read(f.hours)?.map(Hours::value)).map(Hours::new),
            bonus_from: row.read(f.bonus_from)?,
            bonus_to: row.read(f.bonus_to)?,
            // A blank exempt part of a stored accrual row is 0 (nothing exempt).
            exempt: row.read_or_default(f.exempt)?,
            // Blank means no separate month, so the month of action applies (`esv_period`).
            esv_month: row.read(f.esv_period)?.filter(|m| *m != action),
            // Blank means no override, so the flag of its accrual kind applies.
            alimony_base: row.read(f.alimony_base)?,
        }))
    }

    fn as_fact(&self, doc: &Id) -> AccrualFact {
        AccrualFact {
            recorder: *doc,
            moment: Moment::new(self.action.last_day(), 0),
            employee: self.employee,
            kind: self.kind,
            action: self.action,
            esv_month: self.esv_month,
            amount: self.amount,
            days: self.days,
            excluded_days: kernel::Days::ZERO,
            unpaid_days: kernel::Days::ZERO,
            initial: false,
            bonus_from: self.bonus_from,
            bonus_to: self.bonus_to,
        }
    }
}

/// Typed accrual rows of a document (an incomplete row is skipped, a damaged one is the error
/// naming its field).
pub fn accrual_rows(doc: &Document, period: Period) -> Result<Vec<AccrualRow>> {
    let mut out = Vec::new();
    for r in doc.rows(T_ACCRUALS) {
        if let Some(a) = AccrualRow::from_row(r, period)? {
            out.push(a);
        }
    }
    Ok(out)
}

/// The amount cells of [`accrual_rows`], parallel to them (`accruals/<i>/amount`): the entry for a
/// row names the cell its amount came from (`GlEntry::explains`).
pub fn accrual_cells(doc: &Document, period: Period) -> Result<Vec<Option<String>>> {
    let mut out = Vec::new();
    for (i, r) in doc.rows(T_ACCRUALS).iter().enumerate() {
        if let Some(a) = AccrualRow::from_row(r, period)? {
            out.push(crate::payroll::documents::posting::cell_of(
                doc, T_ACCRUALS, i, "amount", a.amount,
            )?);
        }
    }
    Ok(out)
}

/// Posted payroll documents of an organization by period (without one document).
#[derive(Debug, Clone, Default)]
pub struct PayrollDocs {
    /// Monthly payroll documents by month.
    pub by_period: BTreeMap<Period, Vec<Id>>,
    /// The documents that record the salary of a month: the monthly payroll documents and the
    /// first-half accruals (`payroll.salary_advance`).
    pub ids: BTreeSet<Id>,
}

impl PayrollDocs {
    /// Loads every posted payroll document of the organization, for the checks and the closing.
    pub fn load(
        ctx: &dyn engine::PostingReads,
        org: &Id,
        exclude: Option<AnyDocRef>,
    ) -> Result<Self> {
        let of = |t: &str| {
            ctx.all_documents(&DocFilter {
                org: Some(*org),
                types: Some(vec![t.into()]),
                status: Some(DocStatus::Posted),
                include_deleted: Some(false),
                ascending: true,
                ..Default::default()
            })
        };
        Self::of_docs(of(ACCRUAL_DOC)?, of(ADVANCE_DOC)?, exclude)
    }

    /// Loads the posted payroll documents of the months from `from` onwards (the header field
    /// `period`) by the index of accounting months: the fill of a month reads the months of its
    /// recalculation depth and later.
    pub fn load_from(
        ctx: &dyn engine::BoundedReads,
        org: &Id,
        from: Period,
        exclude: Option<AnyDocRef>,
    ) -> Result<Self> {
        let last = Period::of(kernel::dates::OPEN_END);
        let of = |t: &str| ctx.posted_document_heads_of_period(org, &[t], from, last);
        Self::of_docs(of(ACCRUAL_DOC)?, of(ADVANCE_DOC)?, exclude)
    }

    fn of_docs(
        accruals: Vec<Document>,
        advances: Vec<Document>,
        exclude: Option<AnyDocRef>,
    ) -> Result<Self> {
        let mut out = PayrollDocs::default();
        for d in accruals
            .into_iter()
            .filter(|d| exclude.is_none_or(|x| x.id() != d.id))
        {
            if let Some(p) = doc_period(&d)? {
                out.by_period.entry(p).or_default().push(d.id);
                out.ids.insert(d.id);
            }
        }
        out.ids.extend(advances.into_iter().map(|d| d.id));
        Ok(out)
    }
}

/// The months of action of the accruals of `emp` that the fill of month `p` reads. These are the
/// months of the recalculation (the depth of the accounting policy: the retro rows, the indexation
/// of past months); the base periods of the averages under Порядок № 100 for pay by the average in
/// `p` and in the months of the recalculation with a posted payroll
/// (`average_payment::payroll_rows_t`, `past_rows_t`); and the base periods of the averages under
/// Порядок № 1266 for the sick leaves closed in `p` and in those months (`sick::sick_rows_t`
/// through `Late::rows`: a leaf entered after the payroll of its month is paid by a later one), on
/// the first day of the case (`sick::case_start`). The code of the average itself chooses each base
/// period and reads no accrual to choose it ([`AverageInputs::months_read_100_other`],
/// [`AverageInputs::months_read_1266`]). Every consumer of the facts filters them by a month of
/// this set.
fn fact_months(
    env: &Env<'_>,
    emp: &Employee,
    tl: &Timeline,
    p: Period,
    docs: &PayrollDocs,
) -> Result<Vec<Period>> {
    use crate::payroll::calc::average::AverageInputs;
    let depth = env.policy(p)?.retro_months()?;
    let retro: Vec<Period> = p.add_months(-depth).through(p.prev()).collect();
    let mut months: BTreeSet<Period> = retro.iter().copied().collect();
    let none: &[AccrualFact] = &[];
    let annual_bonus = env.policy(p)?.annual_bonus_avg_method;
    let sch = env.schedules(&emp.id)?;
    let schedule_day = |d: NaiveDate| sch.day(&env.cal, emp, tl, d).is_working();
    let absences = env.absences(&emp.id)?;
    let by_schedule = AverageInputs {
        cal: &env.cal,
        kinds: &env.kinds,
        employee: emp,
        timeline: tl,
        absences: &absences,
        facts: none,
        annual_bonus,
        history_from: env.history_from,
        schedule_day: Some(&schedule_day),
        payroll_months: None,
    };
    let by_calendar = AverageInputs {
        cal: &env.cal,
        kinds: &env.kinds,
        employee: emp,
        timeline: tl,
        absences: &absences,
        facts: none,
        annual_bonus,
        history_from: env.history_from,
        schedule_day: None,
        payroll_months: None,
    };
    let averaged = std::iter::once(p).chain(
        retro
            .iter()
            .copied()
            .filter(|a| docs.by_period.contains_key(a)),
    );
    for q in averaged {
        for a in absences
            .of(&emp.id)
            .filter(|a| a.paid_by_average_100() && a.from <= q.last_day() && q.first_day() <= a.to)
        {
            months.extend(by_schedule.months_read_100_other(env.ctx, a.from)?);
        }
        // The sick leaves closed in `q`: those of `p` and of a past month whose payroll did not pay
        // them (`Late::rows` calls `sick_rows_t` for each). The base is taken on the first day of
        // the case (for a continuation, of its primary leave), as `sick_rows_t` takes it.
        for a in absences
            .of(&emp.id)
            .filter(|a| a.is_sick() && q.contains(a.to))
        {
            let start =
                sick::case_start(env.ctx, &absences, (&emp.id, &a.doc), (a.from, &a.cause))?;
            months.extend(by_calendar.months_read_1266(env.ctx, start)?);
        }
    }
    Ok(months.into_iter().collect())
}

/// Data shared by the fill of all employees in a month (steps 1–5 of [`generate`]). It is read once
/// for the document, and then [`MonthFill::employee`] fills one employee. [`generate`] fills all of
/// them; the explanation of the filled values (`DocumentType::explain_filled` of `payroll.accrual`,
/// [`crate::payroll::explain::salary`]) can fill one employee again.
pub struct MonthFill {
    /// Month of the document.
    pub period: Period,
    /// The document being filled: its own movements are not history.
    doc: Id,
    /// Moment up to which the accruals are history ([`history_bound`]).
    bound: MomentBound,
    salary_kind: Id,
    /// Posted payroll documents of the organization without this one (retroactive recalculation).
    docs: PayrollDocs,
    /// Additional benefits of the advance reports of the month, of all employees (with their
    /// traces when `on`).
    benefits: Vec<(AccrualRow, RowTraces)>,
    /// Posted first-half accruals (`payroll.salary_advance`) of the month.
    advances: Vec<InterimDoc>,
    /// Overtime, night work and work on days off of the month and of the past months posted after
    /// their payroll ([`late`]), of all employees (with their traces when `on`).
    extra: Vec<(AccrualRow, RowTraces)>,
    /// The fill records the traces of the values it sets ([`MonthFill::employee_t`]).
    on: bool,
    /// The past months with a posted payroll and the rows of those payrolls that name their
    /// document ([`late::Late`]): this payroll pays the documents of past months that they did not
    /// pay ([`late::Late::rows`]).
    late: late::Late,
    /// Compensation, for all employees, for wages of earlier months paid late in this month (Закон
    /// № 2050-III, [`delay_compensation::month_rows_t`]).
    delay: Vec<(AccrualRow, RowTraces)>,
    /// The posted dismissals of the month with the days of a vacation granted in advance
    /// ([`vacation_storno::month_dismissals`]), read once for all the employees.
    dismissals: Vec<vacation_storno::Dismissal>,
    /// The rows the accountant entered in this document for past months whose kinds are compared
    /// with the minimum wage (the difference for a lower-paid work), by employee and month of
    /// action ([`pending_compared`]). The recalculation of a past month compares them too, so its
    /// top-up decreases.
    pending: BTreeMap<(Id, Period), Amount>,
}

impl MonthFill {
    /// Reads what the employees of month `p` share.
    pub fn load(env: &Env<'_>, p: Period, doc: &Document) -> Result<Self> {
        Self::load_t(env, p, doc, false)
    }

    /// [`MonthFill::load`] for a fill that records the traces of the values it sets (`on`): the
    /// explanation of the filled values ([`crate::payroll::explain::salary::explain_filled`]).
    pub fn load_t(env: &Env<'_>, p: Period, doc: &Document, on: bool) -> Result<Self> {
        let salary_kind = env.kinds.by_code(kind_codes::SALARY)?.id;
        // The months of the recalculation depth and later (`retro`, `indexation`, the past months
        // of [`late`]).
        let depth = env.policy(p)?.retro_months()?;
        let docs = PayrollDocs::load_from(
            env.ctx,
            &env.org,
            p.add_months(-depth),
            Some(AnyDocRef(doc.id)),
        )?;
        let advances = interim::load_month(env.ctx, &env.org, p)?
            .into_iter()
            .filter(|d| d.doc_type == ADVANCE_DOC)
            .collect();
        let late = late::Late::load(env, p, &docs)?;
        // With the documents of the past months posted after their payroll ([`late`]): the advance
        // reports, the extra work.
        let benefits = late.rows(env, p, |a| benefit_rows_t(env, a, on))?;
        let mut extra = late.rows(env, p, |a| {
            crate::payroll::documents::extra_work::month_rows_t(env, a, on)
        })?;
        extra.extend(late.rows(env, p, |a| evening::month_rows_t(env, a, on))?);
        let delay = delay_compensation::month_rows_t(env, p, on)?;
        let dismissals = vacation_storno::month_dismissals(env, p)?;
        let pending = pending_compared(env, doc, p)?;
        Ok(MonthFill {
            period: p,
            doc: doc.id,
            bound: history_bound(doc),
            salary_kind,
            docs,
            benefits,
            advances,
            extra,
            on,
            late,
            delay,
            dismissals,
            pending,
        })
    }

    /// Generated rows (steps 1–5) of one employee, in the order of the document; none for a
    /// civil-law contractor (the fees are accrued by their acts, `payroll.gph_act`).
    pub fn employee(&self, env: &Env<'_>, emp: &Employee) -> Result<Vec<AccrualRow>> {
        Ok(self
            .employee_t(env, emp)?
            .into_iter()
            .map(|(row, _)| row)
            .collect())
    }

    /// [`MonthFill::employee`] with the traces of the values each row was filled with (empty unless
    /// the fill was loaded with recording on, [`MonthFill::load_t`]). They cover the worked days,
    /// the norm and the salary of a salary row, and the amounts of the recalculation of past months
    /// and of the indexation of past months, of the first-half offset, of the idle time, of the
    /// extra work, of the sick pay (with the average of Порядок № 1266 nested), of the maternity
    /// benefit (the part that falls in the document's month), of the pay by the average and of a
    /// business trip (the 2-month average nested, both sums of ч. 5 ст. 121 КЗпП), of the per diem
    /// above the norm (the advance report) and of the bonuses of incentive orders.
    pub fn employee_t(
        &self,
        env: &Env<'_>,
        emp: &Employee,
    ) -> Result<Vec<(AccrualRow, RowTraces)>> {
        if emp.employment.is_contractor() {
            return Ok(Vec::new());
        }
        let (p, bound, doc, on) = (self.period, self.bound, &self.doc, self.on);
        let tl = Timeline::load(env.ctx, &env.org, emp)?;
        // Reads the accruals of the months of action that the fill needs ([`fact_months`]), not the
        // employee's history. The initial data are read at the employee's first average
        // (`History::averaged`).
        let months = fact_months(env, emp, &tl, p, &self.docs)?;
        let all_kinds = env.kinds.ids_where(|_| true);
        let doc_ref = Some(AnyDocRef(*doc));
        let mut facts = History::new(
            emp.reference(),
            bound,
            doc_ref,
            employee_months_facts(
                env.ctx,
                &env.org,
                emp.reference(),
                &months,
                &all_kinds,
                bound,
                doc_ref,
            )?,
        );
        let salary = salary_calc_t(env, self.salary_kind, emp, &tl, p, on)?;
        // The idle time of the month and of a past month whose timesheet was posted after its
        // payroll — by the decision of the accountant about the salary already accrued
        // ([`late_idle`]); a month without the decision stays as it was accrued.
        let idle = self.late.rows(env, p, |a| {
            if a == p {
                idle_rows(env, emp, &tl, p, salary.norm, on)
            } else {
                late_idle::late_rows(
                    env,
                    emp,
                    &tl,
                    a,
                    (&self.late, facts.moves(), &self.docs),
                    on,
                )
            }
        })?;
        let waiting =
            late_idle::waiting_months(env, emp, &tl, (&self.late, facts.moves(), &self.docs))?;
        let kept: Vec<Period> = waiting
            .iter()
            .copied()
            .chain(late_idle::left_months(env, &self.late, emp, &tl)?)
            .collect();
        let allowances = allowances::Allowances::load(env, (emp, &tl), self.salary_kind, on)?
            .rows(&self.late, p, &kept)?;
        // What this payroll accrues for past months of the kinds compared with the minimum wage:
        // the rows of the accountant, the allowances and the extra pays by the timesheets and the
        // orders entered later.
        let mut added: BTreeMap<Period, Amount> = BTreeMap::new();
        for (r, _) in allowances
            .iter()
            .chain(self.extra.iter().filter(|(r, _)| r.employee == emp.id))
        {
            if r.action < p && env.kinds.require(&r.kind)?.min_wage_compare {
                *added.entry(r.action).or_insert(Amount::ZERO) += r.amount;
            }
        }
        let pending = |a: Period| {
            // saturate: a month with no row to add: nothing is added
            let sum = |v: Option<&Amount>| v.copied().unwrap_or(Amount::ZERO);
            let by_hand = sum(self.pending.get(&(emp.id, a)));
            retro::Added {
                total: by_hand + sum(added.get(&a)),
                by_hand,
            }
        };
        let retro = env.with_idle_as_worked(&emp.id, &waiting, || -> Result<_> {
            let mut rows = retro_rows(env, emp, &tl, p, (facts.moves(), &self.docs), &pending, on)?;
            rows.extend(retro_indexation_rows_t(
                env, emp, &tl, p, &facts, &self.docs, bound, doc_ref, on,
            )?);
            Ok(rows)
        })?;
        facts.extend(retro.iter().map(|(r, _)| r.as_fact(doc)));
        // The documents of the month and those of past months their payroll did not pay (a sick
        // leave closed in a month already calculated).
        let sick = self
            .late
            .rows(env, p, |a| sick_rows_t(env, emp, &tl, a, &facts, on))?;
        let maternity = self.late.rows(env, p, |a| {
            crate::payroll::documents::maternity_leave::payroll_rows_t(env, emp, a, on)
        })?;
        let average = self.late.rows(env, p, |a| {
            crate::payroll::documents::average_payment::payroll_rows_t(env, emp, &tl, a, &facts, on)
        })?;
        let mut out = Vec::new();
        let mut traces = salary.traces.into_iter();
        out.extend(
            salary
                .rows
                .into_iter()
                // saturate: the source of a trace (an explanation, not a value): what cannot be read names no source
                .map(|r| (r, traces.next().unwrap_or_default())),
        );
        out.extend(idle);
        out.extend(allowances);
        out.extend(advance_offsets(env, emp, p, &self.advances, on)?);
        out.extend(
            self.extra
                .iter()
                .filter(|(r, _)| r.employee == emp.id)
                .cloned(),
        );
        out.extend(average);
        out.extend(sick);
        out.extend(maternity);
        out.extend(retro);
        // The storno of the vacation pay for the days granted in advance, in the month of the
        // dismissal (п. 2 ч. 2 ст. 127 КЗпП; Порядок № 4 розд. II підрозд. 2 п. 1); a dismissal
        // posted after the payroll of its month — by that payroll calculated again, not by this one
        // (ПКУ пп. 169.4.2 «в», 169.4.3).
        out.extend(
            self.late.of_month(
                env,
                vacation_storno::storno_rows(env, emp, &self.dismissals)?
                    .into_iter()
                    .map(|r| (r, RowTraces::default()))
                    .collect(),
            )?,
        );
        // ст. 4 Закону № 2050-III: the compensation is accrued in the month the debt is paid.
        out.extend(
            self.delay
                .iter()
                .filter(|(r, _)| r.employee == emp.id)
                .cloned(),
        );
        out.extend(
            self.benefits
                .iter()
                .filter(|(b, _)| b.employee == emp.id)
                .cloned(),
        );
        // Bonuses planned by incentive orders (`payroll.planned`). An order for a month already
        // calculated, posted after its payroll, is paid by this one ([`late`]), and its ESV base
        // and Д1 row are this month's (back-dated wages, [`assign_esv_months`]).
        out.extend(self.late.rows(env, p, |a| {
            crate::hr::incentive_payroll_rows_t(env, emp, a, on)
        })?);
        Ok(out)
    }
}

/// A provisional decision: the rows of `doc` that the accountant entered (a manual kind or one
/// split by months) whose kind is compared with the minimum wage, for the months before `p`, by
/// employee and month of action. A row for a period goes by its months
/// ([`crate::payroll::documents::gph_act::month_parts`], as [`split_period_rows`] splits it),
/// otherwise by its month of action. The difference in earnings for a lower-paid work is part of
/// the wage of its month that ст. 3-1 Закону «Про оплату праці» compares with the minimum wage
/// (ч. 2: its list of what is not counted is closed; Інструкція № 5 п. 2.1.4 — the basic wage). So
/// when it is accrued later for a past month, it lowers the top-up of that month, and the
/// recalculation of the month reverses the difference.
fn pending_compared(
    env: &Env<'_>,
    doc: &Document,
    p: Period,
) -> Result<BTreeMap<(Id, Period), Amount>> {
    let f = AccrualLine::F;
    let mut out: BTreeMap<(Id, Period), Amount> = BTreeMap::new();
    for row in doc.rows(T_ACCRUALS) {
        let Some(k) = env.kinds.of_row(row)? else {
            continue;
        };
        if !k.min_wage_compare || !(k.method == Method::Manual || k.method.split_by_months()) {
            continue;
        }
        let (Some(emp), Some(amount)) = (row.read(f.employee)?, row.read(f.amount)?) else {
            continue;
        };
        let parts = match (row.read(f.date_from)?, row.read(f.date_to)?) {
            (Some(from), Some(to)) if k.method.split_by_months() && from <= to => {
                crate::payroll::documents::gph_act::month_parts(amount, from, to)
                    .into_iter()
                    .map(|(month, _, _, part)| (month, part))
                    .collect()
            }
            _ => {
                let month = match row.read(f.action_period)? {
                    Some(m) => m,
                    // A row without its own month belongs to the month of the document
                    // (`round_rows`).
                    None => p,
                };
                vec![(month, amount)]
            }
        };
        for (month, part) in parts.into_iter().filter(|(m, _)| *m < p) {
            *out.entry((emp.id(), month)).or_insert(Amount::ZERO) += part;
        }
    }
    Ok(out)
}

/// Generates the rows (steps 1–5) for every employee of the organization. The documents that name
/// the employees (their vacations, absences, deductions, indexation, …) are read once for the pass
/// and grouped by employee (`engine::document::party_pass`). Each read returns the same answer as
/// the index of parties, so the rows are the same.
pub fn generate(env: &Env<'_>, p: Period, doc: &Document) -> Result<Vec<AccrualRow>> {
    let staff = Employee::list(env.ctx, &env.org)?;
    let ids: Vec<Id> = staff.iter().map(|e| e.id).collect();
    engine::document::party_pass::grouped_by_party(env.ctx, &env.org, &ids, || {
        let month = MonthFill::load(env, p, doc)?;
        let mut out = Vec::new();
        for emp in &staff {
            out.extend(month.employee(env, emp)?);
        }
        Ok(out)
    })
}

/// Runs steps 6–7: row amounts, minimum wage top-up, taxes and totals (`doc.recalculate`, every
/// save).
pub fn recompute(ctx: &dyn engine::BoundedReads, doc: &mut Document) -> Result<()> {
    let Some(p) = doc_period(doc)? else {
        write_taxes(doc, &TaxResult::default());
        return Ok(());
    };
    let env = Env::load(ctx, doc.org)?;
    split_period_rows(&env, doc)?;
    round_rows(&env, doc, p)?;
    let indexed = crate::payroll::calc::indexation::rebuild(&env, doc, p)?;
    let min_wage = rates::min_wage(ctx, p.first_day())?;
    rebuild_topups(&env, doc, p, min_wage)?;
    assign_esv_periods(&env, doc, p)?;
    apply_annual_exempt(&env, doc, p)?;
    put_row_traces(ctx.explain(), &env, doc, p, min_wage)?;
    let taxes = compute_taxes(&env, doc, p)?;
    write_taxes(doc, &taxes);
    crate::payroll::calc::taxes::put_traces(ctx.explain(), &taxes);
    indexed.put(ctx.explain(), doc)
}
