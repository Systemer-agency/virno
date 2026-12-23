//! Step 7 of the month: the PSP, PDFO and military levy on the month's income and the ESV by months
//! of action, aggregated per natural person within the organization. Also the annual non-taxable
//! limits (п. 165.1 ПКУ) and the split of the taxes of a payment by settlement account.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::Datelike;
use engine::prelude::*;
use kernel::trace::{Calc, DocRef, Reason, Source, Trace, Val};

use crate::hr::Employee;
use crate::hr::Timeline;
use crate::hr::{PersonInfo, PspDecision};
use crate::payroll::calc::esv::{
    EsvFixed, EsvLine, EsvPart, diia_esv_person_month, esv_person_month, esv_prev,
};
use crate::payroll::calc::{AccrualRow, Env, T_ACCRUALS, T_TAXES, accrual_rows};
use crate::payroll::documents::interim;
use crate::payroll::documents::payroll_accrual::model::AccrualLine;
use crate::payroll::domain::rules;
use crate::payroll::domain::rules::taxes::{reasons, zero_t};
use crate::payroll::explain::taxes as rule;
use crate::payroll::model::catalogs::accrual_kind::{AccrualKind, Kinds, Method, kind_codes};
use crate::payroll::model::rates::Rates;
use crate::payroll::registers::payroll_accruals::{
    ACCRUALS, employee_action_facts, employee_facts_from, history_bound,
};
use engine::kinds::Employee as EmployeeKind;
use engine::typed::{AnyDocRef, Ref, TypedRow};
use kernel::Percent;

mod write;

use write::net_pay_trace;
pub use write::{put_traces, write_taxes};

/// Taxes of one employee in the document.
#[derive(Debug, Clone, PartialEq)]
pub struct EmployeeTaxes {
    pub employee: Id,
    /// The employee's row number in the table `taxes` (for the sources of the traces).
    pub row: usize,
    /// Accrued by this document and payable through 661/663.
    pub accrued: Amount,
    /// Accrued in the month by separate documents (vacation pay, compensation of unused
    /// vacation, first-half salary).
    pub other_accrued: Amount,
    /// Taxable income already received (additional benefit), not payable.
    pub benefit: Amount,
    /// PDFO base for the whole month (including the separate documents).
    pub pdfo_base: Amount,
    /// Part of the month's PDFO base accrued by this document.
    pub own_pdfo_base: Amount,
    /// Military levy base of the whole month.
    pub military_levy_base: Amount,
    /// Part of the month's military levy base accrued by this document.
    pub own_military_levy_base: Amount,
    pub psp: Amount,
    /// Kind of the social tax benefit applied (`engine::core_catalogs::PSP_KINDS`).
    pub psp_kind: String,
    /// PDFO and military levy withheld by the separate documents of the month.
    pub other_pdfo: Amount,
    pub other_military_levy: Amount,
    /// PDFO and military levy of this document: the month's tax minus what was withheld.
    pub pdfo: Amount,
    pub military_levy: Amount,
    pub esv: Amount,
    /// Deductions withheld by this document (alimony, writs, trade union dues, loans).
    pub deductions: Amount,
    /// The part of the vacation pay storno debt above 20 % of the wages to pay (ч. 1 ст. 128 КЗпП):
    /// it is not withheld but paid out, and it stays on the debit of 661.
    pub storno_unwithheld: Amount,
    pub to_pay: Amount,
    /// The traces of the row's numbers (only while recording is on).
    pub traces: TaxTraces,
}

/// The traces of the fields of a row of the `taxes` table ([`put_traces`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TaxTraces {
    pub pdfo_base: Option<Trace>,
    pub psp: Option<Trace>,
    pub pdfo: Option<Trace>,
    pub military_levy: Option<Trace>,
    pub to_pay: Option<Trace>,
}

/// Where a row in the bases comes from: the table `accruals` of the document being computed, or
/// another document (a separate accrual document of the month).
#[derive(Debug, Clone, PartialEq)]
pub enum TermSource {
    Row(usize),
    Doc(DocRef),
}

impl TermSource {
    /// The source of a field of the row.
    pub fn source(&self, field: &str) -> Source {
        match self {
            TermSource::Row(i) => Source::field(format!("{T_ACCRUALS}/{i}/{field}")),
            TermSource::Doc(d) => Source::document(d.clone()),
        }
    }
}

/// One accrual row in the PDFO and military levy bases ([`IncomeSums::terms`]): what
/// [`IncomeSums::add_term`] decided for it, so that the trace of a base lists the rows of the sum.
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "which bases an accrual enters (natural, per diem, PDFO, military levy): independent attributes of its kind, read by name"
)]
pub struct BaseTerm {
    pub src: TermSource,
    pub amount: Amount,
    pub exempt: Amount,
    /// Grossed up by the natural coefficient (п. 164.5 ПКУ).
    pub natural: bool,
    /// The per diem above the norm (`per_diem_excess`).
    pub per_diem: bool,
    pub pdfo: bool,
    pub military_levy: bool,
}

/// Which base [`base_t`] sums.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaseOf {
    Pdfo,
    MilitaryLevy,
}

/// The PDFO or military levy base of the terms (an employee's rows) as a trace value of
/// `payroll.income_bases`:
/// `sum(accrued − exempt, grossed up by the natural coefficient where the kind says so)`. It
/// follows the same rules as [`IncomeSums::add_term`], so the sum is the base.
pub fn base_t(c: &mut Calc, terms: &[BaseTerm], rates: &Rates, of: BaseOf) -> Val {
    let mut vals = Vec::new();
    for t in terms.iter().filter(|t| match of {
        BaseOf::Pdfo => t.pdfo,
        BaseOf::MilitaryLevy => t.military_levy,
    }) {
        let accrued = c.amount("accrued", t.amount, || t.src.source("amount"));
        let taxable = if t.exempt.is_zero() {
            accrued
        } else {
            let exempt = c.amount("exempt", t.exempt, || t.src.source("exempt"));
            let v = c.sub(&accrued, &exempt);
            c.because(v, || {
                Reason::new(reasons::ANNUAL_EXEMPT).param("exempt", &exempt)
            })
        };
        let grossed = if t.natural && (of == BaseOf::Pdfo || rates.military_levy_natural) {
            if t.per_diem {
                let mut n = c.nested();
                let r = rates.pdfo_rate_t(&mut n, "pdfoRate");
                let g = rules::natural_base_t(&mut n, &taxable, &r);
                let trace = n.finish(rule::PER_DIEM_EXCESS, &g);
                c.child("perDiemExcess", trace, &g)
            } else {
                let r = rates.pdfo_rate_t(c, "pdfoRate");
                rules::natural_base_t(c, &taxable, &r)
            }
        } else {
            if t.natural {
                c.note(reasons::MILITARY_LEVY_NO_COEFFICIENT);
            }
            taxable
        };
        vals.push(grossed);
    }
    match vals.len() {
        0 => zero_t(c),
        1 => vals.remove(0),
        _ => c.sum(&vals),
    }
}

/// Income of accrual rows by tax base.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct IncomeSums {
    /// Payable through 661/663.
    pub accrued: Amount,
    /// Tax-only income (additional benefit).
    pub benefit: Amount,
    /// PDFO base (non-cash income grossed up by the natural coefficient).
    pub pdfo_base: Amount,
    /// Wage-type income for the PSP limit.
    pub psp_income: Amount,
    pub military_levy_base: Amount,
    /// ESV-able accruals by months of action.
    pub esv: BTreeMap<Period, Amount>,
    /// Income in the alimony base (Перелік № 146).
    pub alimony_base: Amount,
    /// The part of the PDFO base that is preferential Дія Сіті income
    /// ([`AccrualKind::diia_preferential`]), taxed at 5 % when the organization applies the regime
    /// in the month.
    pub diia_base: Amount,
    /// Дія Сіті preferential part of `esv` by months of action.
    pub diia_esv: BTreeMap<Period, Amount>,
    /// The months of action in `esv` that have грошове забезпечення
    /// ([`AccrualKind::military_pay`]): the maximum ESV base of the person's month is that of the
    /// military pay.
    pub military_esv: BTreeSet<Period>,
    /// The number of rows in `diia_base`.
    pub diia_rows: usize,
    /// The number of `esv` rows by month of action.
    pub esv_rows: BTreeMap<Period, usize>,
    /// The rows of the PDFO and military levy bases, for their traces ([`base_t`]). It holds only
    /// rows added with their place ([`IncomeSums::add_term`]).
    pub terms: Vec<BaseTerm>,
}

impl IncomeSums {
    pub fn add(&mut self, k: &AccrualKind, r: &AccrualRow, rates: &Rates) {
        self.add_term(k, r, rates, None);
    }

    /// Like [`IncomeSums::add`], but also keeps the row as a term of the bases at `src`.
    pub fn add_term(
        &mut self,
        k: &AccrualKind,
        r: &AccrualRow,
        rates: &Rates,
        src: Option<TermSource>,
    ) {
        if let Some(src) = src
            && (k.pdfo || k.military_levy)
        {
            self.terms.push(BaseTerm {
                src,
                amount: r.amount,
                exempt: r.exempt,
                natural: k.natural,
                per_diem: k.code == kind_codes::PER_DIEM_EXCESS,
                pdfo: k.pdfo,
                military_levy: k.military_levy,
            });
        }
        if k.tax_only {
            self.benefit += r.amount;
        } else {
            self.accrued += r.amount;
        }
        // The part exempt within the annual limit is not in the PDFO and military levy bases (ПКУ
        // пп. 170.7.3; п. 16-1 підрозд. 10 розд. XX). The bases come from the single term of the
        // row.
        let taxable = r.amount - r.exempt;
        let term = row_term(k, r, &PartRates::general(rates));
        if k.pdfo {
            self.pdfo_base += term.pdfo_base;
            if k.diia_preferential {
                self.diia_base += term.pdfo_base;
                self.diia_rows += 1;
            }
            // The social tax benefit applies to wage-type income only (ПКУ п. 169.1).
            if !k.tax_only && k.psp_income {
                self.psp_income += taxable;
            }
        }
        if k.military_levy {
            // The natural coefficient of п. 164.5 ПКУ is derived from the PDFO rate; it applies to
            // the military levy only when the legal norm says so.
            self.military_levy_base += term.ml_base;
        }
        if k.esv {
            let month = r.esv_period();
            *self.esv.entry(month).or_insert(Amount::ZERO) += r.amount;
            *self.esv_rows.entry(month).or_insert(0) += 1;
            if k.diia_preferential {
                *self.diia_esv.entry(month).or_insert(Amount::ZERO) += r.amount;
            }
            if k.military_pay {
                self.military_esv.insert(month);
            }
        }
        // saturate: a row without its own flag takes the flag of its accrual kind
        if r.alimony_base.unwrap_or(k.alimony_base) && !k.tax_only {
            self.alimony_base += r.amount;
        }
    }

    /// Sums of one employee's rows.
    pub fn of(
        kinds: &Kinds,
        rates: &Rates,
        rows: &[AccrualRow],
        employee: &Id,
    ) -> Result<IncomeSums> {
        let mut out = IncomeSums::default();
        for r in rows.iter().filter(|r| &r.employee == employee) {
            out.add(kinds.require(&r.kind)?, r, rates);
        }
        Ok(out)
    }

    /// [`IncomeSums::of`] with the base terms: `index[i]` is the number of `rows[i]` in the
    /// document's `accruals` table.
    pub fn of_indexed(
        kinds: &Kinds,
        rates: &Rates,
        rows: &[AccrualRow],
        index: &[usize],
        employee: &Id,
    ) -> Result<IncomeSums> {
        let mut out = IncomeSums::default();
        for (i, r) in rows
            .iter()
            .enumerate()
            .filter(|(_, r)| &r.employee == employee)
        {
            // saturate: in the source of a trace, a row beyond the index of the source rows names
            // its own position
            let at = index.get(i).copied().unwrap_or(i);
            out.add_term(kinds.require(&r.kind)?, r, rates, Some(TermSource::Row(at)));
        }
        Ok(out)
    }
}

/// The numbers of the `accruals` rows that [`accrual_rows`] reads, in its order.
pub fn accrual_row_index(doc: &Document, p: Period) -> Result<Vec<usize>> {
    let mut out = Vec::new();
    for (i, r) in doc.rows(T_ACCRUALS).iter().enumerate() {
        if AccrualRow::from_row(r, p)?.is_some() {
            out.push(i);
        }
    }
    Ok(out)
}

/// Taxes of a document.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TaxResult {
    pub employees: Vec<EmployeeTaxes>,
    pub esv: Vec<EsvLine>,
    pub deductions: Vec<crate::payroll::calc::deductions::DeductionLine>,
    /// The vacation pay storno debts ([`StornoDebt`]).
    pub storno: Vec<StornoDebt>,
}

/// An employee's debt after the storno of the vacation pay for the days granted in advance (the
/// storno less the ПДФО and ВЗ it removed). It is withheld from the final settlement within the
/// limit of ч. 1 ст. 128 КЗпП (20 % of the wages to pay, less the other deductions of the payment);
/// the rest is paid out and stays on the debit of 661.
#[derive(Debug, Clone, PartialEq)]
pub struct StornoDebt {
    pub employee: Id,
    /// The storno of the vacation pay (positive).
    pub storno: Amount,
    /// The storno less the taxes it removed.
    pub debt: Amount,
    /// The wages to pay without the storno (the base of the limit).
    pub net: Amount,
    /// 20 % of `net` less the other deductions.
    pub limit: Amount,
    pub withheld: Amount,
    pub unwithheld: Amount,
}

/// Whether the employee counts as having worked the whole month for the ESV minimum base: «у разі
/// перебування у трудових відносинах … повний календарний місяць **або** відпрацювання всіх робочих
/// днів звітного місяця» (Інструкція № 449, розд. III п. 2 пп. 6), that is, employed on every
/// calendar day, or on every working day of the month by the employee's work schedule (hired on the
/// first working day, dismissed on the last one). No absence ends the employment, so none makes the
/// month incomplete: leave without pay, child care leave, suspension, mobilization, sick leave or
/// maternity leave, whose benefit is part of the base of its months (ЗІР 201.04 № 39798). A month
/// without any base has no ESV at all.
pub fn full_month(env: &Env<'_>, emp: &Employee, tl: &Timeline, p: Period) -> Result<bool> {
    Ok(tl.employed_throughout(p.first_day(), p.last_day()) || all_working_days(env, emp, tl, p)?)
}

/// Whether the employee is employed on every working day of month `p` by the schedule (and the
/// month has a working day).
fn all_working_days(env: &Env<'_>, emp: &Employee, tl: &Timeline, p: Period) -> Result<bool> {
    let sch = env.schedules(&emp.id)?;
    let mut any = false;
    for d in crate::hr::days(p.first_day(), p.last_day()) {
        if sch.day(&env.cal, emp, tl, d).is_working() {
            if !tl.is_employed_on(d) {
                return Ok(false);
            }
            any = true;
        }
    }
    Ok(any)
}

/// Whether the minimum ESV base applies to a record in a month (ч. 5 ст. 8 Закону № 2464-VI): only
/// at the main place of work, not for a person with a disability (ч. 13 ст. 8), not for an exempted
/// record, not for a contract with non-fixed working hours (абз. 4 ч. 5 ст. 8 Закону № 2464-VI),
/// and only for a full month in employment.
pub fn esv_minimum_applies(
    env: &Env<'_>,
    emp: &Employee,
    person: &PersonInfo,
    tl: &Timeline,
    a: Period,
) -> Result<bool> {
    Ok(esv_minimum_refusal(env, emp, person, tl, a)?.is_none())
}

/// Why the minimum ESV base does not apply to a record in a month ([`esv_minimum_applies`]): the
/// reason code for the trace, `None` if it applies.
pub fn esv_minimum_refusal(
    env: &Env<'_>,
    emp: &Employee,
    person: &PersonInfo,
    tl: &Timeline,
    a: Period,
) -> Result<Option<&'static str>> {
    Ok(if !emp.is_main() {
        Some(reasons::ESV_MIN_NOT_MAIN_PLACE)
    } else if emp.esv_min_exempt {
        Some(reasons::ESV_MIN_EXEMPT)
    } else if emp.nonfixed_hours() {
        Some(reasons::ESV_MIN_NONFIXED_HOURS)
    } else if person.disabled_on(emp, a.last_day()) {
        Some(reasons::ESV_MIN_DISABLED)
    } else if !full_month(env, emp, tl, a)? {
        Some(reasons::ESV_MIN_INCOMPLETE_MONTH)
    } else {
        None
    })
}

/// Whether the document accrues the employee's forced absence average for month `action`, and the
/// rule of a minimum contribution for each month of the absence is in force in the accrual month
/// `p` (`payroll.esv_min_each_month_forced_absence`).
fn forced_absence_minimum(
    env: &Env<'_>,
    rows: &[AccrualRow],
    emp: &Id,
    action: Period,
    p: Period,
) -> Result<bool> {
    let any = rows.iter().any(|r| {
        r.employee == *emp
            && r.action == action
            && r.amount.is_positive()
            && env
                .kinds
                .get(&r.kind)
                .is_some_and(|k| k.method == Method::ForcedAbsence)
    });
    Ok(any
        && crate::payroll::model::norms::ESV_MIN_EACH_MONTH_FORCED_ABSENCE
            .in_force(env.ctx, p.last_day())?)
}

pub(crate) fn employees_in_order(rows: &[AccrualRow]) -> Vec<Id> {
    let mut seen = BTreeSet::new();
    rows.iter()
        .filter(|r| seen.insert(r.employee))
        .map(|r| r.employee)
        .collect()
}

/// The month in whose social tax benefit income limit an accrual counts (ПКУ пп. 169.4.1). Income
/// «нарахований … протягом звітного податкового місяця» (абз. 1) counts in the month of the accrual
/// document (`registered`). The exception is the pay for a period with kept earnings (vacation,
/// sick leave, pay by the average; `Method::kept_earnings`), which абз. 3 assigns to the months it
/// is accrued for, that is, its month of action (July vacation pay does not count toward June's
/// benefit). A September salary raise made by an October order, or a September bonus accrued in
/// October, is October income.
pub(crate) fn psp_month(kind: &AccrualKind, action: Period, registered: Period) -> Period {
    if kind.method.kept_earnings() {
        action
    } else {
        registered
    }
}

/// Wage income of month `p` for the PSP limit (ПКУ пп. 169.4.1; [`psp_month`]): the rows of this
/// document (registered in `p`) and of the other documents (registered by the document date) that
/// count in `p`, returned as `(this document, the other documents)`.
fn psp_income_of_month(
    env: &Env<'_>,
    rows: &[AccrualRow],
    employee: Ref<EmployeeKind>,
    p: Period,
    bound: MomentBound,
    doc: Option<AnyDocRef>,
) -> Result<(Amount, usize, Amount)> {
    let counts = |k: &Id, action: Period, registered: Period| {
        env.kinds.get(k).is_some_and(|k| {
            k.pdfo && k.psp_income && !k.tax_only && psp_month(k, action, registered) == p
        })
    };
    let mine: Vec<&AccrualRow> = rows
        .iter()
        .filter(|r| r.employee == employee.id() && counts(&r.kind, r.action, p))
        .collect();
    let own: Amount = mine.iter().map(|r| r.amount).sum();
    // Reads the facts that can count in `p` by their keys, not from the employee's history. The
    // kinds with kept earnings count by the month of action, so these are their facts with month of
    // action `p`; the others count by the month of their document, so these are their facts dated
    // in `p` (the two sets do not overlap).
    let kept = env.kinds.ids_where(|k| k.method.kept_earnings());
    let by_action = employee_action_facts(env.ctx, &env.org, employee, p, &kept, bound, doc)?;
    let dated = env.month_facts(p, bound, doc)?;
    let others: Amount = by_action
        .iter()
        .chain(
            dated
                .iter()
                .filter(|f| f.employee == employee.id() && !kept.contains(&f.kind)),
        )
        .filter(|f| counts(&f.kind, f.action, Period::of(f.moment.date)))
        .map(|f| f.amount)
        .sum();
    Ok((own, mine.len(), others))
}

/// Employees absent in month `p` for whom the document accrues nothing, but whose ESV base of `p`
/// was accrued earlier below the minimum wage: the maternity benefit of a later month of the leave,
/// accrued in the month the leave started. The month stays full (the employment continues), and its
/// ESV is charged on at least the minimum wage (ч. 5 ст. 8 Закону № 2464-VI; ЗІР 201.04 № 39798:
/// «якщо після помісячного розподілу суми допомоги … така сума за повний місяць становить менше
/// мінімального розміру заробітної плати, єдиний внесок розраховується як добуток розміру
/// мінімальної заробітної плати … та ставки»). The month's payroll charges the addition.
fn base_only_employees(
    env: &Env<'_>,
    p: Period,
    present: &[Id],
    rates: &Rates,
    bound: MomentBound,
    doc: &Id,
    interim: &BTreeSet<Id>,
) -> Result<Vec<Id>> {
    // Loads the month's absences of the employees without rows through the index of parties, in one
    // load for all of them. The list keeps the order of the organization's [`Absences::load`]
    // (documents in the order of the books, the travellers of a trip in the order of its rows, then
    // the suspensions by employee), so the rows of the table `taxes` come in that order.
    let absent: Vec<Id> = env
        .employees()
        .map(|e| e.id)
        .filter(|id| !present.contains(id))
        .collect();
    let month = env.absences_of(&absent)?;
    let mut out: Vec<Id> = Vec::new();
    for a in month
        .list
        .iter()
        .filter(|a| a.from <= p.last_day() && p.first_day() <= a.to)
    {
        if out.contains(&a.employee) {
            continue;
        }
        let emp = Employee::load(env.ctx, &a.employee)?;
        if emp.org != Some(env.org) || !emp.is_main() || emp.employment.is_contractor() {
            continue;
        }
        let prev = esv_prev(
            env,
            emp.reference(),
            p,
            bound,
            Some(AnyDocRef(*doc)),
            interim,
        )?;
        if prev.base.is_positive() && prev.eff < rates.min_wage {
            out.push(emp.id);
        }
    }
    Ok(out)
}

/// One record in the [`compute_taxes`] computation.
struct Rec {
    emp: Employee,
    /// Its row number in the table `taxes`.
    idx: usize,
    own: IncomeSums,
    other: IncomeSums,
    other_pdfo: Amount,
    other_ml: Amount,
    /// The month's wage income for the PSP limit, from this document and from the others.
    psp_own: Amount,
    psp_own_rows: usize,
    psp_others: Amount,
}

/// A person's wage income for the month for the PSP limit, as a trace value (the person's records,
/// in this document and the others).
fn psp_income_t(c: &mut Calc, group: &[&Rec], p: Period) -> Val {
    let mut terms = Vec::new();
    for r in group {
        let emp = r.emp.id;
        let n = r.psp_own_rows;
        terms.push(c.amount("income", r.psp_own, || {
            Source::rows(T_ACCRUALS, n)
                .filter("employee", emp)
                .filter("actionPeriod", p)
        }));
        if !r.psp_others.is_zero() {
            terms.push(c.amount("otherIncome", r.psp_others, || {
                Source::register(ACCRUALS)
                    .filter("employee", emp)
                    .filter("actionPeriod", p)
            }));
        }
    }
    if terms.len() == 1 {
        terms.remove(0)
    } else {
        c.sum(&terms)
    }
}

/// The source of a field in row `i` of the table `taxes`.
fn tax_field(i: usize, field: &str) -> Source {
    Source::field(format!("{T_TAXES}/{i}/{field}"))
}

/// Computes the taxes of the document's rows: PSP, PDFO and military levy on the month's income
/// (with the month's separate accrual documents, minus what they withheld), ESV by months of action
/// net of what other documents already charged, aggregated by person; and deductions.
///
/// Every number is a value of the trace builder (`kernel::trace::Calc`). While the recalculation of
/// `doc.save` records (`ctx.explain()`), the rows get the traces of their PDFO base, PSP, PDFO,
/// military levy, net and ESV ([`put_traces`]); otherwise nothing is built.
pub fn compute_taxes(env: &Env<'_>, doc: &Document, p: Period) -> Result<TaxResult> {
    // `Env::month_facts`, used by `esv_prev` and `psp_income_of_month`, reads the accruals dated in
    // a month once for all the employees and months of the computation.
    let ex = env.ctx.explain();
    let rows = accrual_rows(doc, p)?;
    let row_index = accrual_row_index(doc, p)?;
    let interim = interim::load_month(env.ctx, &env.org, p)?;
    let interim_ids: BTreeSet<Id> = interim.iter().map(|d| d.id).collect();
    let rates = Rates::of_month(env.ctx, &env.org, p)?;
    let bound = history_bound(doc);
    let mut out = TaxResult::default();
    let mut month_rates: HashMap<Period, Rates> = HashMap::new();
    let mut employees = employees_in_order(&rows);
    for d in &interim {
        for r in &d.rows {
            if !employees.contains(&r.employee) {
                employees.push(r.employee);
            }
        }
    }
    let base_only = base_only_employees(env, p, &employees, &rates, bound, &doc.id, &interim_ids)?;
    employees.extend(base_only.iter().copied());
    let mut calcs: Vec<Rec> = Vec::new();
    for (idx, emp_id) in employees.iter().enumerate() {
        let emp = Employee::load(env.ctx, emp_id)?;
        let own = IncomeSums::of_indexed(&env.kinds, &rates, &rows, &row_index, emp_id)?;
        let mut other = IncomeSums::default();
        let (mut other_pdfo, mut other_ml) = (Amount::ZERO, Amount::ZERO);
        for d in &interim {
            let src = || {
                TermSource::Doc(DocRef::new(
                    d.id,
                    d.doc_type.clone(),
                    d.number.clone(),
                    d.date,
                ))
            };
            for r in d.rows.iter().filter(|r| &r.employee == emp_id) {
                other.add_term(env.kinds.require(&r.kind)?, r, &rates, Some(src()));
            }
            for t in d.taxes.iter().filter(|t| &t.employee == emp_id) {
                other_pdfo += t.pdfo;
                other_ml += t.military_levy;
            }
        }
        let (psp_own, psp_own_rows, psp_others) = psp_income_of_month(
            env,
            &rows,
            emp.reference(),
            p,
            bound,
            Some(AnyDocRef(doc.id)),
        )?;
        calcs.push(Rec {
            emp,
            idx,
            own,
            other,
            other_pdfo,
            other_ml,
            psp_own,
            psp_own_rows,
            psp_others,
        });
    }
    // Persons in the order of their first record.
    let mut persons: Vec<String> = Vec::new();
    for c in &calcs {
        let key = c.emp.person_key();
        if !persons.contains(&key) {
            persons.push(key);
        }
    }
    let mut taxes: HashMap<Id, EmployeeTaxes> = HashMap::new();
    let mut esv_lines: Vec<EsvLine> = Vec::new();
    for key in &persons {
        let group: Vec<&Rec> = calcs
            .iter()
            .filter(|c| &c.emp.person_key() == key)
            .collect();
        let info = PersonInfo::of(env.ctx, &group[0].emp)?;
        // PSP: one benefit per person, and the limit counts the wage income of all the person's
        // records (the same tax agent). The person's benefit goes to the record of the main place
        // of work, else of an external part-time job: one benefit from one employer (п. 169.1 ПКУ)
        // at one place the payer chooses by application (пп. 169.2.1, 169.2.2). An internal
        // part-time job takes what the main record leaves (п. 169.1: the wage income from one
        // employer).
        let holder = group.iter().position(|c| c.emp.is_main()).or_else(|| {
            group
                .iter()
                .position(|c| c.emp.employment == crate::hr::EmploymentType::ExternalCombo)
        });
        let decision = holder.map(|h| info.psp_decision(&group[h].emp, p, &rates.psp_coefs));
        let mut order: Vec<usize> = holder.into_iter().collect();
        order.extend((0..group.len()).filter(|g| Some(*g) != holder));
        // The person's benefit and its kind, before the records' bases are processed.
        let mut granted: Option<(Val, String, Option<Reason>)> = None;
        // The `taxes` rows that took a part of the benefit.
        let mut applied: Vec<(usize, Amount)> = Vec::new();
        let mut psps: HashMap<Id, (Amount, Option<Trace>, Option<Reason>, String)> = HashMap::new();
        for gi in order {
            let c = group[gi];
            let i = c.idx;
            let pdfo_base = c.own.pdfo_base + c.other.pdfo_base;
            let mut cp = ex.calc();
            let mut refusal: Option<Reason> = None;
            let mut psp_kind = String::new();
            let remainder = granted
                .clone()
                .filter(|_| c.emp.employment == crate::hr::EmploymentType::InternalCombo);
            let psp_v = match (&decision, Some(gi) == holder, remainder) {
                (Some(PspDecision::Granted(g)), true, _) => {
                    let income = psp_income_t(&mut cp, &group, p);
                    let base = rates.psp_amount_t(&mut cp, "benefit");
                    let limit = rates.psp_limit_t(&mut cp, "limit");
                    let emp = c.emp.id;
                    let (person, from_card) = (c.emp.person, g.children_from_card);
                    let children = cp.count("children", g.children.max(0), || {
                        if from_card {
                            Source::catalog("person", person.id(), "children")
                        } else {
                            Source::catalog(crate::hr::EMPLOYEE, emp, "pspChildren")
                        }
                    });
                    let (benefit, limit) = rules::psp_right_t(
                        &mut cp,
                        g.size,
                        &children,
                        &base,
                        &limit,
                        &rates.psp_coefs,
                    );
                    if g.size != rules::PspSize::Basic {
                        let kind = g.kind.clone();
                        cp.note(|| {
                            Reason::new(reasons::PSP_SIZE)
                                .param("kind", kernel::trace::Value::text(kind))
                                .param("children", &children)
                        });
                    }
                    let v = rules::psp_t(&mut cp, &income, true, &benefit, &limit);
                    if v.is_positive() {
                        psp_kind = g.kind.clone();
                        // The reason on the benefit node goes with it to the records that take the
                        // remainder (a trace names every reason of its nodes).
                        let why = ex.is_on().then(|| {
                            Reason::new(reasons::PSP_APPLIED)
                                .param("income", &income)
                                .param("limit", &limit)
                        });
                        granted = Some((v.clone(), g.kind.clone(), why));
                        let base = cp.amount("pdfoBase", pdfo_base, || tax_field(i, "pdfoBase"));
                        if base.decimal() < v.decimal() {
                            let m = cp.min(&v, &base);
                            cp.because(m, || {
                                Reason::new(reasons::PSP_LIMITED_BY_INCOME).param("pdfoBase", &base)
                            })
                        } else {
                            v
                        }
                    } else {
                        if ex.is_on() {
                            refusal = rules::taxes::psp_refusal(&income, &limit);
                        }
                        v
                    }
                }
                (Some(PspDecision::Refused(code)), true, _) => {
                    // Without an application, the month's income is checked against the highest
                    // limit the person could have. Above it, the benefit is impossible even with an
                    // application, and that is then the reason (пп. 169.4.1 before пп. 169.2.2 ПКУ,
                    // `rules::taxes::psp_refusal_ordered`).
                    let why = if *code == reasons::PSP_NO_APPLICATION {
                        let income = psp_income_t(&mut cp, &group, p);
                        let limit = rates.psp_limit_t(&mut cp, "limit");
                        let (n, from_card) = info.psp_children_known(&c.emp, p.last_day());
                        let (emp, person) = (c.emp.id, c.emp.person);
                        let children = cp.count("children", n, || {
                            if from_card {
                                Source::catalog("person", person.id(), "children")
                            } else {
                                Source::catalog(crate::hr::EMPLOYEE, emp, "pspChildren")
                            }
                        });
                        let limit = rules::taxes::psp_highest_limit_t(&mut cp, &children, &limit);
                        rules::taxes::psp_refusal_ordered(code, &income, &limit)
                    } else {
                        Reason::new(code)
                    };
                    if ex.is_on() {
                        refusal = Some(why.clone());
                    }
                    cp.note(why);
                    zero_t(&mut cp)
                }
                (_, false, Some((whole, kind, why))) => {
                    if let Some(r) = why {
                        cp.note(r);
                    }
                    // What the other records of the employer took.
                    let used: Vec<Val> = applied
                        .iter()
                        .map(|(row, a)| {
                            let row = *row;
                            cp.amount("pspOtherRecords", *a, || tax_field(row, "psp"))
                        })
                        .collect();
                    let used = match used.len() {
                        0 => zero_t(&mut cp),
                        1 => used[0].clone(),
                        _ => cp.sum(&used),
                    };
                    let left = cp.sub_nonzero(&whole, &used);
                    if left.is_positive() {
                        psp_kind = kind;
                        let left = cp.because(left, reasons::PSP_EMPLOYER_REMAINDER);
                        let base = cp.amount("pdfoBase", pdfo_base, || tax_field(i, "pdfoBase"));
                        if base.decimal() < left.decimal() {
                            let m = cp.min(&left, &base);
                            cp.because(m, || {
                                Reason::new(reasons::PSP_LIMITED_BY_INCOME).param("pdfoBase", &base)
                            })
                        } else {
                            left
                        }
                    } else {
                        cp.note(reasons::PSP_OTHER_RECORD);
                        if ex.is_on() {
                            refusal = Some(Reason::new(reasons::PSP_OTHER_RECORD));
                        }
                        zero_t(&mut cp)
                    }
                }
                _ => {
                    cp.note(reasons::PSP_OTHER_RECORD);
                    if ex.is_on() {
                        refusal = Some(Reason::new(reasons::PSP_OTHER_RECORD));
                    }
                    zero_t(&mut cp)
                }
            };
            let psp = psp_v.amount();
            if psp.is_positive() {
                applied.push((i, psp));
            }
            let psp_trace = cp.finish(rule::PSP, &psp_v);
            psps.insert(c.emp.id, (psp, psp_trace, refusal, psp_kind));
        }
        for c in &group {
            let i = c.idx;
            let pdfo_base = c.own.pdfo_base + c.other.pdfo_base;
            let ml_base = c.own.military_levy_base + c.other.military_levy_base;
            let terms = || {
                c.own
                    .terms
                    .iter()
                    .chain(&c.other.terms)
                    .cloned()
                    .collect::<Vec<_>>()
            };
            // the PDFO base (`payroll.income_bases`)
            let pdfo_base_trace = if ex.is_on() {
                let mut cb = ex.calc();
                let b = base_t(&mut cb, &terms(), &rates, BaseOf::Pdfo);
                cb.finish(rule::INCOME_BASES, &b)
            } else {
                None
            };
            // saturate: an employee without a decision on the PSP gets none
            let (psp, psp_trace, refusal, psp_kind) = psps.remove(&c.emp.id).unwrap_or_default();
            // PDFO (`payroll.pdfo`; for a Дія Сіті specialist, `payroll.pdfo_diia_city`).
            let mut ct = ex.calc();
            let income = ct.amount("income", pdfo_base, || tax_field(i, "pdfoBase"));
            let psp_t = if psp.is_zero() {
                if let Some(r) = refusal.clone() {
                    ct.note(r);
                }
                zero_t(&mut ct)
            } else {
                ct.child("psp", psp_trace.clone(), psp)
            };
            let rate = rates.pdfo_rate_t(&mut ct, "rate");
            let (month_tax, pdfo_rule) = match rates.diia_percent_for(&c.emp) {
                Some(diia_percent) => {
                    let pref = c.own.diia_base + c.other.diia_base;
                    let emp = c.emp.id;
                    let n = c.own.diia_rows + c.other.diia_rows;
                    let pref = ct.amount("preferential", pref, || {
                        Source::rows(T_ACCRUALS, n)
                            .filter("employee", emp)
                            .filter("diiaPreferential", true)
                    });
                    let general = ct.sub_nonzero(&income, &pref);
                    let diia_rate = rates.diia_percent_t(&mut ct, "diiaRate", diia_percent);
                    (
                        rules::pdfo_diia_t(&mut ct, &general, &pref, &psp_t, &rate, &diia_rate),
                        rule::PDFO_DIIA_CITY,
                    )
                }
                None => (rules::pdfo_t(&mut ct, &income, &psp_t, &rate), rule::PDFO),
            };
            let other = ct.amount("otherPdfo", c.other_pdfo, || tax_field(i, "otherPdfo"));
            let pdfo_v = ct.sub_nonzero(&month_tax, &other);
            let pdfo = pdfo_v.amount();
            let pdfo_trace = ct.finish(pdfo_rule, &pdfo_v);
            // The military levy (`payroll.military_levy`); its base is `payroll.income_bases`.
            let mut cm = ex.calc();
            let base_trace = if ex.is_on() {
                let mut n = cm.nested();
                let b = base_t(&mut n, &terms(), &rates, BaseOf::MilitaryLevy);
                n.finish(rule::INCOME_BASES, &b)
            } else {
                None
            };
            let base = cm.child("base", base_trace, ml_base);
            let rate = rates.military_levy_rate_t(&mut cm, "rate");
            let levy = rules::military_levy_t(&mut cm, &base, &rate);
            let other = cm.amount("otherMilitaryLevy", c.other_ml, || {
                tax_field(i, "otherMilitaryLevy")
            });
            let ml_v = cm.sub_nonzero(&levy, &other);
            let military_levy = ml_v.amount();
            let ml_trace = cm.finish(rule::MILITARY_LEVY, &ml_v);
            taxes.insert(
                c.emp.id,
                EmployeeTaxes {
                    employee: c.emp.id,
                    row: c.idx,
                    accrued: c.own.accrued,
                    other_accrued: c.other.accrued,
                    benefit: c.own.benefit + c.other.benefit,
                    pdfo_base,
                    own_pdfo_base: c.own.pdfo_base,
                    military_levy_base: ml_base,
                    own_military_levy_base: c.own.military_levy_base,
                    psp,
                    psp_kind,
                    other_pdfo: c.other_pdfo,
                    other_military_levy: c.other_ml,
                    pdfo,
                    military_levy,
                    esv: Amount::ZERO,
                    deductions: Amount::ZERO,
                    storno_unwithheld: Amount::ZERO,
                    to_pay: c.own.accrued - pdfo - military_levy,
                    traces: TaxTraces {
                        pdfo_base: pdfo_base_trace,
                        psp: psp_trace,
                        pdfo: pdfo_trace,
                        military_levy: ml_trace,
                        to_pay: None,
                    },
                },
            );
        }
        // ESV by months of action
        let mut actions: BTreeSet<Period> = BTreeSet::new();
        for c in &group {
            actions.extend(c.own.esv.keys().copied());
            actions.extend(c.other.esv.keys().copied());
            if base_only.contains(&c.emp.id) {
                actions.insert(p);
            }
        }
        let in_doc: BTreeSet<Id> = group.iter().map(|c| c.emp.id).collect();
        for action in actions {
            if let std::collections::hash_map::Entry::Vacant(e) = month_rates.entry(action) {
                e.insert(Rates::of_month(env.ctx, &env.org, action)?);
            }
            let mr = &month_rates[&action];
            let mut parts = Vec::new();
            for c in &group {
                // saturate: a month with no ESV base accruals of the employee in this document has
                // a base of 0
                let base_own = c.own.esv.get(&action).copied().unwrap_or(Amount::ZERO);
                // saturate: a month with no ESV base accruals of the employee in the other
                // documents of the month has a base of 0
                let base_interim = c.other.esv.get(&action).copied().unwrap_or(Amount::ZERO);
                let base = base_own + base_interim;
                // saturate: a month with no preferential (Дія Сіті) ESV base of the employee in
                // this document counts as 0
                let pref_base = c.own.diia_esv.get(&action).copied().unwrap_or(Amount::ZERO)
                    + c.other
                        .diia_esv
                        .get(&action)
                        .copied()
                        // saturate: a month with no preferential (Дія Сіті) ESV base of the
                        // employee in the other documents counts as 0
                        .unwrap_or(Amount::ZERO);
                let tl = Timeline::load(env.ctx, &env.org, &c.emp)?;
                let prev = esv_prev(
                    env,
                    c.emp.reference(),
                    action,
                    bound,
                    Some(AnyDocRef(doc.id)),
                    &interim_ids,
                )?;
                if base.is_zero() && prev.base.is_zero() && prev.eff.is_zero() {
                    continue;
                }
                let min_refusal = if action <= p {
                    esv_minimum_refusal(env, &c.emp, &info, &tl, action)?
                } else {
                    Some(reasons::ESV_MIN_LATER_MONTH)
                };
                // «сума єдиного внеску, нарахована за кожний місяць вимушеного прогулу … не може
                // бути меншою за розмір мінімального страхового внеску» (абз. 2 ч. 2 ст. 7 Закону
                // № 2464-VI у ред. Закону № 4697-IX; the version of the norm is the one in force on
                // the accrual date): a month of forced absence gets the minimum even though it is
                // not a full month in employment. The other refusals (not the main place, a
                // disability, the non-fixed hours) still apply (unverified).
                let min_refusal = if min_refusal == Some(reasons::ESV_MIN_INCOMPLETE_MONTH)
                    && action < p
                    && forced_absence_minimum(env, &rows, &c.emp.id, action, p)?
                {
                    None
                } else {
                    min_refusal
                };
                parts.push(EsvPart {
                    emp: &c.emp,
                    base,
                    base_own,
                    // saturate: the source of the trace: a month without ESV rows of the employee counts 0 rows
                    own_rows: c.own.esv_rows.get(&action).copied().unwrap_or(0),
                    base_interim,
                    row: None,
                    prev,
                    min_applies: min_refusal.is_none(),
                    min_refusal,
                    disabled: info.disabled_on(&c.emp, action.last_day()),
                    pref_base: if crate::payroll::queries::diia::is_specialist(&c.emp) {
                        pref_base
                    } else {
                        Amount::ZERO
                    },
                });
            }
            if parts.is_empty() {
                continue;
            }
            // For грошове забезпечення військовослужбовців, поліцейських, осіб рядового і
            // начальницького складу, the maximum base of the person's month is that of the military
            // pay (ст. 39 Закону № 4059-IX у ред. Закону № 4561-IX — з 01.08.2025; ст. 32 Закону
            // № 4695-IX — 2026 рік).
            let military_rates;
            let mr = if group.iter().any(|c| {
                c.own.military_esv.contains(&action) || c.other.military_esv.contains(&action)
            }) {
                military_rates = mr.clone().with_military_pay(env.ctx, action)?;
                &military_rates
            } else {
                mr
            };
            // The person's other records keep what other documents charged for them. For the
            // records of the other pool of the minimum contribution (the gig fee), only their base
            // counts (the payroll has no contractors).
            let pool = crate::payroll::queries::diia::esv_pool(parts[0].emp);
            let mut fixed = EsvFixed::default();
            let mut cross_eff = Amount::ZERO;
            for other in env.persons.get(key).into_iter().flatten() {
                if in_doc.contains(&other.id) {
                    continue;
                }
                let mut prev = esv_prev(
                    env,
                    other.reference(),
                    action,
                    bound,
                    Some(AnyDocRef(doc.id)),
                    &interim_ids,
                )?;
                if !crate::payroll::queries::diia::is_specialist(other) {
                    prev.pref_base = Amount::ZERO;
                }
                if crate::payroll::queries::diia::esv_pool(other) == pool {
                    fixed.add(other, &prev);
                } else {
                    cross_eff += prev.eff;
                }
            }
            // Дія Сіті: the minimum contribution of a specialist (ч. 14¹ ст. 8 Закону № 2464-VI)
            let diia = mr
                .diia_pdfo_rate
                .and_then(|_| diia_esv_person_month(&parts, action, mr, &fixed, cross_eff, ex));
            let lines = match diia {
                Some(lines) => lines,
                None => esv_person_month(
                    &parts,
                    action,
                    mr,
                    fixed.sums.eff + cross_eff,
                    fixed.sums.base,
                    ex,
                    rule::ESV,
                ),
            };
            for line in lines {
                if let Some(t) = taxes.get_mut(&line.employee) {
                    t.esv += line.esv;
                }
                esv_lines.push(line);
            }
        }
    }
    // deductions after the taxes
    let lines =
        crate::payroll::calc::deductions::compute(env, doc, p, &rows, &interim, &taxes, &rates)?;
    for l in &lines {
        if let Some(t) = taxes.get_mut(&l.employee) {
            t.deductions += l.withheld;
            t.to_pay -= l.withheld;
        }
    }
    out.deductions = lines;
    out.storno = storno_debts(env, doc, p, &rows, &mut taxes)?;
    for c in &calcs {
        if let Some(mut t) = taxes.remove(&c.emp.id) {
            if ex.is_on() {
                t.traces.to_pay = net_pay_trace(ex, c.idx, &t);
            }
            out.employees.push(t);
        }
    }
    // ESV lines in the order of the employees, months ascending
    let order: Vec<Id> = out.employees.iter().map(|t| t.employee).collect();
    esv_lines.sort_by_key(|l| {
        (
            order
                .iter()
                .position(|e| *e == l.employee)
                // saturate: as a sort key, an ESV line of an employee who is not among the
                // document's employees goes last
                .unwrap_or(usize::MAX),
            l.action,
        )
    });
    out.esv = esv_lines;
    Ok(out)
}

/// The document's vacation pay storno debts ([`StornoDebt`]); the part above the limit is added
/// back to the wages to pay. The debt is the difference between the wages to pay with and without
/// the storno rows, both before the deductions. The month's taxes are computed both ways, so the
/// rounding is that of the month.
fn storno_debts(
    env: &Env<'_>,
    doc: &Document,
    p: Period,
    rows: &[AccrualRow],
    taxes: &mut HashMap<Id, EmployeeTaxes>,
) -> Result<Vec<StornoDebt>> {
    use crate::payroll::calc::vacation_storno::is_storno;
    if !rows.iter().any(is_storno) {
        return Ok(Vec::new());
    }
    let mut plain = doc.clone();
    let mut kept = Vec::new();
    for r in doc.rows(T_ACCRUALS) {
        if AccrualRow::from_row(r, p)?.is_none_or(|a| !is_storno(&a)) {
            kept.push(r.clone());
        }
    }
    *plain.rows_mut(T_ACCRUALS) = kept;
    let without = compute_taxes(env, &plain, p)?;
    let limits = crate::payroll::model::rates::deduction_limits(env.ctx, p.last_day())?;
    let mut out = Vec::new();
    for w in &without.employees {
        let Some(t) = taxes.get_mut(&w.employee) else {
            continue;
        };
        let storno: Amount = rows
            .iter()
            .filter(|r| r.employee == w.employee && is_storno(r))
            .map(|r| -r.amount)
            .sum();
        if !storno.is_positive() {
            continue;
        }
        let net = w.to_pay + w.deductions;
        let debt = (net - (t.to_pay + t.deductions)).max_of(Amount::ZERO);
        // ч. 1 ст. 128 КЗпП: «загальний розмір усіх відрахувань … не може перевищувати двадцяти
        // процентів … заробітної плати, яка належить до виплати» (`payroll.deduction_limit_general`)
        let limit = (Amount::new(net.decimal() * limits.general.value()) - t.deductions)
            .max_of(Amount::ZERO);
        let withheld = debt.min_of(limit);
        let unwithheld = debt - withheld;
        t.storno_unwithheld = unwithheld;
        t.to_pay += unwithheld;
        out.push(StornoDebt {
            employee: w.employee,
            storno,
            debt,
            net,
            limit,
            withheld,
            unwithheld,
        });
    }
    Ok(out)
}

/// Sets the tax-free part of the rows of kinds with an annual limit (нецільова матеріальна
/// допомога, ПКУ пп. 170.7.3). Per person, the total for the calendar year of the accrual must not
/// exceed the income limit of пп. 169.4.1 in force on 1 January (`payroll.psp_income_limit`: 1,4 ×
/// the subsistence minimum, rounded to 10 UAH; 2026 — 4 660,00). The rows of earlier documents of
/// the year use the limit first; the excess is taxed.
pub fn apply_annual_exempt(env: &Env<'_>, doc: &mut Document, p: Period) -> Result<()> {
    let year_start = p.year_start();
    let limit = Rates::on(env.ctx, year_start.first_day())?.psp_limit;
    let bound = history_bound(doc);
    let doc_id = doc.id;
    let exempt_kind = |k: &Id| env.kinds.get(k).is_some_and(|k| k.annual_exempt);
    let mut remaining: HashMap<String, Amount> = HashMap::new();
    let rows = doc.rows_mut(T_ACCRUALS);
    for r in rows.iter_mut() {
        r.unset(AccrualLine::F.exempt);
    }
    for r in rows.iter_mut() {
        let Some(a) = AccrualRow::from_row(r, p)? else {
            continue;
        };
        if !exempt_kind(&a.kind) || !a.amount.is_positive() {
            continue;
        }
        let emp = Employee::load(env.ctx, &a.employee)?;
        let left = match remaining.entry(emp.person_key()) {
            Entry::Occupied(left) => left.into_mut(),
            Entry::Vacant(slot) => {
                // Counts what other documents granted earlier in the year to any record of the
                // person.
                let mut used = Amount::ZERO;
                let mut records = vec![emp.clone()];
                records.extend(env.same_person(&emp).into_iter().cloned());
                // Reads each record's movements in the year of `p` (from the first day of the year,
                // not the employee's whole history).
                for e in &records {
                    let from = year_start.first_day();
                    used += employee_facts_from(
                        env.ctx,
                        &env.org,
                        e.reference(),
                        from,
                        bound,
                        Some(AnyDocRef(doc_id)),
                    )?
                    .iter()
                    .filter(|f| f.moment.date.year() == p.year() && exempt_kind(&f.kind))
                    .map(|f| f.amount)
                    .sum::<Amount>();
                }
                slot.insert((limit - used).max_of(Amount::ZERO))
            }
        };
        let exempt = a.amount.min_of(*left);
        *left -= exempt;
        if exempt.is_positive() {
            r.put("exempt", exempt);
        }
    }
    Ok(())
}

/// An employee's PDFO rates `(general, preferential)` when the Дія Сіті rate applies in the month
/// of `rates` ([`settlement_split`] weighs the PDFO of the accounts by them).
pub fn diia_split_rates(rates: &Rates, emp: &Employee) -> Option<(Percent, Percent)> {
    rates
        .diia_pdfo_rate
        .filter(|_| crate::payroll::queries::diia::is_specialist(emp))
        .map(|d| (rates.pdfo_rate, d))
}

/// The rates for the parts of a person's taxes by income feature ([`tax_parts`]): the PDFO rate (18
/// %), the preferential rate of a specialist of a Дія Сіті resident in the month (5 %), the
/// military levy rate and whether the natural coefficient applies to the levy base.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PartRates {
    pub pdfo: Percent,
    pub preferential: Option<Percent>,
    pub military_levy: Percent,
    pub military_levy_natural: bool,
}

impl PartRates {
    /// The rates of `emp` in the month of `rates` ([`Rates::of_month`]).
    pub fn of(rates: &Rates, emp: &Employee) -> Self {
        PartRates {
            pdfo: rates.pdfo_rate,
            preferential: rates.diia_percent_for(emp),
            military_levy: rates.military_levy_rate,
            military_levy_natural: rates.military_levy_natural,
        }
    }

    /// The rates for a person whose card is not an employee card (a contractor on an act): no
    /// preferential rate, because an act with a single feature gets its whole tax anyway.
    pub fn general(rates: &Rates) -> Self {
        PartRates {
            pdfo: rates.pdfo_rate,
            preferential: None,
            military_levy: rates.military_levy_rate,
            military_levy_natural: rates.military_levy_natural,
        }
    }

    /// [`PartRates::of`] when `person` is an employee, else [`PartRates::general`].
    pub fn of_person(ctx: &dyn PostingReads, rates: &Rates, person: &Id) -> Self {
        match Employee::load(ctx, person) {
            Ok(emp) => Self::of(rates, &emp),
            Err(_) => Self::general(rates),
        }
    }
}

/// The single term of an accrual row: its feature, its PDFO base and its military levy base. The
/// PDFO base is `accrued − exempt`, grossed up by the natural coefficient `100 / (100 − rate)`
/// where the kind says so (п. 164.5 ПКУ: income in kind, the per diem above the norm), at the rate
/// of the row (5 % for the preferential wages of a Дія Сіті specialist, пп. 170.14¹.2; else 18 %).
/// The military levy base takes the coefficient only when the norm `payroll.military_levy_natural`
/// says so. A base that the kind does not tax is zero. The bases of the document
/// ([`IncomeSums::add_term`]), the parts ([`tax_parts`]) and the shares of the rows in 1-ПВ use
/// this term.
pub fn row_term(k: &AccrualKind, r: &AccrualRow, rates: &PartRates) -> rules::FeatureTerm {
    let taxable = r.amount - r.exempt;
    let grossed = if k.natural {
        rules::natural_base(taxable, rates.pdfo.fraction())
    } else {
        taxable
    };
    let pdfo_rate = match rates.preferential {
        Some(p) if k.diia_preferential => p,
        _ => rates.pdfo,
    };
    rules::FeatureTerm {
        feature: k.income_feature,
        pdfo_base: if k.pdfo { grossed } else { Amount::ZERO },
        pdfo_rate,
        ml_base: match (k.military_levy, rates.military_levy_natural) {
            (false, _) => Amount::ZERO,
            (true, true) => grossed,
            (true, false) => taxable,
        },
        ml_rate: rates.military_levy,
    }
}

/// Splits the PDFO `pdfo` and the military levy `military_levy` that a document withheld from
/// `employee`, whose rows in the document are `rows`, by income feature ([`rules::pdfo_by_code`]).
/// Each feature has its own base and rate, with the base grossed up by the natural coefficient
/// where the kind says so (п. 164.5 ПКУ): the preferential wages of a Дія Сіті specialist at 5 %
/// (пп. 170.14¹.2), the rest at 18 %; the wages take what is left. The posting of the register
/// `payroll.taxes` and 4ДФ (графи 4а, 5а, 4, 5) read the parts this way.
pub fn tax_parts(
    kinds: &Kinds,
    rates: &PartRates,
    rows: &[AccrualRow],
    employee: &Id,
    pdfo: Amount,
    military_levy: Amount,
) -> rules::PdfoByFeature {
    let terms: Vec<rules::FeatureTerm> = rows
        .iter()
        .filter(|r| &r.employee == employee)
        .filter_map(|r| kinds.get(&r.kind).map(|k| (k, r)))
        .filter(|(k, _)| k.pdfo || k.military_levy)
        .map(|(k, r)| row_term(k, r, rates))
        .collect();
    rules::pdfo_by_code(&terms, pdfo, military_levy)
}

/// Splits an employee's withholdings between the settlement accounts (661/663):
/// `(account, payable gross, pdfo, military levy)`, 661 first. Tax-only income (additional benefit)
/// adds to the withholdings of its account but not to the payable gross. With the Дія Сіті rates
/// (`diia`: general and preferential PDFO rate) the PDFO is split by the tax of each account (wages
/// at 5 % on 661, sick pay at 18 % on 663), not by the bases. The social tax benefit is split
/// between the parts proportionally ([`rules::psp_on_general`]): it reduces every part by the same
/// share, so the tax of each account after the benefit is proportional to its tax before it and
/// these weights give the split of [`rules::pdfo_diia`] (to the kopeck of the rounding): wages
/// 3 000 + sick 1 000, ПСП 1 664, ПДФО 192,72 → weights 150,00 and 180,00 → 87,60 on 661 and 105,12
/// on 663.
pub fn settlement_split(
    kinds: &Kinds,
    rows: &[AccrualRow],
    employee: &Id,
    pdfo: Amount,
    military_levy: Amount,
    diia: Option<(Percent, Percent)>,
) -> Vec<(String, Amount, Amount, Amount)> {
    let mut accounts: BTreeMap<String, (Amount, Amount, Amount)> = BTreeMap::new();
    let mut preferential: BTreeMap<String, Amount> = BTreeMap::new();
    for r in rows.iter().filter(|r| &r.employee == employee) {
        let Some(k) = kinds.get(&r.kind) else {
            continue;
        };
        let e = accounts.entry(k.credit_account.clone()).or_insert((
            Amount::ZERO,
            Amount::ZERO,
            Amount::ZERO,
        ));
        if !k.tax_only {
            e.0 += r.amount;
        }
        if k.pdfo {
            e.1 += r.amount - r.exempt;
            if k.diia_preferential {
                *preferential
                    .entry(k.credit_account.clone())
                    .or_insert(Amount::ZERO) += r.amount - r.exempt;
            }
        }
        if k.military_levy {
            e.2 += r.amount - r.exempt;
        }
    }
    if accounts.is_empty() {
        // The employee has no rows in the document (only separate accruals in the month), so the
        // correction of the withholdings goes to 661.
        if pdfo.is_zero() && military_levy.is_zero() {
            return Vec::new();
        }
        return vec![(
            engine::acc::WAGES.code().to_string(),
            Amount::ZERO,
            pdfo,
            military_levy,
        )];
    }
    let list: Vec<(String, (Amount, Amount, Amount))> = accounts.into_iter().collect();
    let weights: Vec<Amount> = list
        .iter()
        .map(|(acc, v)| match diia {
            Some((rate, diia_rate)) => {
                // saturate: an account with no preferential (Дія Сіті) base has none, so its whole
                // base is at the general rate
                let pref = preferential.get(acc).copied().unwrap_or(Amount::ZERO);
                (v.1 - pref).mul_dec(rate.fraction()) + pref.mul_dec(diia_rate.fraction())
            }
            None => v.1,
        })
        .collect();
    let pdfo = rules::split_by_weights(pdfo, &weights);
    let ml = rules::split_by_weights(
        military_levy,
        &list.iter().map(|(_, v)| v.2).collect::<Vec<_>>(),
    );
    list.into_iter()
        .enumerate()
        .map(|(i, (acc, v))| (acc, v.0, pdfo[i], ml[i]))
        .collect()
}
