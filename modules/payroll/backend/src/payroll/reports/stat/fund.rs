//! The accruals of the posted accrual documents (the monthly payroll, the separate accruals of the
//! first half of the month, vacations and dismissals, the acts of the civil-law and gig contracts)
//! line by line, each with the wage fund component of its kind, its PDFO and military levy and its
//! month of the statistical form (Інструкція зі статистики заробітної плати № 5, z0114-04, ред. від
//! 24.02.2023):
//!
//! * п. 1.4: by the accrual documents «незалежно від терміну їхніх фактичних виплат», before the
//!   withholdings;
//! * п. 1.6.1: vacation pay is spread over the months of the vacation days, that is, the line's
//!   month of action (`actionPeriod`);
//! * п. 1.6.2: an accrual for a previous period goes to the month it is accrued in; every other
//!   line is in the month of its document (for the monthly payroll, its month);
//! * п. 1.5 абз. 3: the fund of the staff leaves out the sums accrued to persons on maternity or
//!   child care leave and to those «звільненим з роботи на момент здійснення нарахувань»: the
//!   person must be in the average list in the month of the accrual
//!   ([`StatList::person_in_average_in`]). The salary of the days worked by an employee dismissed
//!   on 09.10, accrued by the monthly payroll of October, is in the fund of the staff; a bonus
//!   accrued to that employee in November is not.
//!
//! The withholdings of a document are kept per employee (`taxes`), so they are split over the lines
//! by the tax of each line: a Дія Сіті preferential income at 5 %, the rest at the general rate
//! (sick pay 18 %), the military levy by the taxable sums. These are the same weights as in the
//! split between 661 and 663 ([`crate::payroll::calc::taxes::settlement_split`]).

use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::prelude::*;
use engine::typed::AnyDocRef;

use crate::hr::{Employee, EmploymentType};
use crate::payroll::calc::taxes::{PartRates, row_term};
use crate::payroll::calc::{ACCRUAL_DOC, AccrualRow, T_TAXES, accrual_rows, doc_period};
use crate::payroll::domain::rules::split_by_weights;
use crate::payroll::model::catalogs::accrual_kind::{Kinds, Method, WageFund};
use crate::payroll::model::rates::Rates;
use crate::payroll::reports::common::posted_payrolls;
use crate::payroll::reports::stat::staff::StatList;

/// One accrual line.
#[derive(Debug, Clone)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the attributes of an accrual line of the wage fund form (female, unworked time, tax only, staff): independent columns of the form"
)]
pub struct FundLine {
    pub doc: Id,
    pub doc_type: String,
    pub doc_date: NaiveDate,
    /// The month of the document (for the monthly payroll, its month): the month of registration.
    pub registered: Period,
    /// The month of the statistical form (vacation pay goes by the days of the vacation).
    pub month: Period,
    pub employee: Id,
    pub person: String,
    pub name: String,
    pub employment: EmploymentType,
    pub female: bool,
    pub kind: Id,
    pub kind_name: String,
    pub method: Method,
    pub fund: WageFund,
    pub fund_row: Option<String>,
    pub unworked: bool,
    /// The settlement account of the kind (661 / 663).
    pub account: String,
    /// Income for taxation only (not payable).
    pub tax_only: bool,
    pub amount: Amount,
    pub pdfo: Amount,
    pub military_levy: Amount,
    /// The person was a staff member in the average list in the month of the accrual.
    pub staff: bool,
}

impl FundLine {
    /// In the fund of all employees (ряд. 1020).
    pub fn in_fund(&self) -> bool {
        self.fund.in_fund() && !self.tax_only
    }

    /// In the fund of the staff (ряд. 1070): a staff record (main or internal combined job), or a
    /// civil-law or gig contract of a person who is a staff member of the same employer, for a
    /// person in the average list in the month of the accrual.
    ///
    /// A staff member is counted once, on the staff, and not among the contractors (Інструкція
    /// № 286 п. 2.6.2), so the fee under that person's civil-law contract is the fund of a person
    /// of the list: ряд. 1070 (Роз'яснення до 1-ПВ (міс.) розд. І п. 8), while ряд. 7040 гр. 2 does
    /// not take it, because its count (гр. 1, [`StatList::non_staff_average`]) leaves that person
    /// out (Роз'яснення до 1-ПВ (кв.) розд. V п. 3: the count and the fund of a row go together).
    pub fn in_staff_fund(&self) -> bool {
        self.in_fund()
            && (matches!(
                self.employment,
                EmploymentType::Main | EmploymentType::InternalCombo
            ) || self.employment.is_contractor())
            && self.staff
    }
}

/// Which month a line is selected by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonthBy {
    /// The month of the statistical form ([`FundLine::month`]), for 1-ПВ.
    Form,
    /// The month of the accrual ([`FundLine::registered`]), for 3-борг.
    Registered,
}

/// The month of the statistical form of an accrual line.
fn form_month(method: Method, row: &AccrualRow, registered: Period) -> Period {
    if method == Method::Vacation {
        row.action
    } else {
        registered
    }
}

/// The accrual lines whose month (`by`) is in `from..=to`. By the month of the form, documents of
/// three months either side are also read, for vacation pay accrued in advance or late.
pub fn lines(
    ctx: &ReadCtx<'_>,
    org: &Id,
    list: &StatList,
    from: Period,
    to: Period,
    by: MonthBy,
) -> Result<Vec<FundLine>> {
    let kinds = Kinds::load(ctx)?;
    let around = if by == MonthBy::Form { 3 } else { 0 };
    let docs = posted_payrolls(
        ctx,
        org,
        from.add_months(-around).first_day(),
        to.add_months(around).last_day(),
    )?;
    let pick = |method: Method, r: &AccrualRow, registered: Period| match by {
        MonthBy::Form => form_month(method, r, registered),
        MonthBy::Registered => registered,
    };
    let mut employees: BTreeMap<Id, Employee> = BTreeMap::new();
    let mut rates: BTreeMap<Period, Rates> = BTreeMap::new();
    let mut out = Vec::new();
    for d in &docs {
        let registered = if d.doc_type == ACCRUAL_DOC {
            doc_period(d)?.unwrap_or_else(|| Period::of(d.date))
        } else {
            Period::of(d.date)
        };
        let rows = accrual_rows(d, registered)?;
        if !rows
            .iter()
            .filter_map(|r| kinds.get(&r.kind).map(|k| pick(k.method, r, registered)))
            .any(|m| from <= m && m <= to)
        {
            continue;
        }
        if let std::collections::btree_map::Entry::Vacant(e) = rates.entry(registered) {
            e.insert(Rates::of_month(ctx, org, registered)?);
        }
        let rates_m = &rates[&registered];
        // The tax parts that the document posted, by income feature.
        let posted =
            crate::payroll::registers::payroll_taxes::posted_parts(ctx, org, AnyDocRef(d.id))?;
        // The document's withholdings by employee.
        let mut taxes: BTreeMap<Id, (Amount, Amount)> = BTreeMap::new();
        for t in d.rows(T_TAXES) {
            if let Some(e) = t.get_id("employee")? {
                let x = taxes.entry(e).or_insert((Amount::ZERO, Amount::ZERO));
                // Reads the taxes of a stored payroll document (blank is zero). A damaged amount is
                // an error that names it, so a tax never drops out of the report.
                x.0 += t.get_amount("pdfo")?;
                x.1 += t.get_amount("militaryLevy")?;
            }
        }
        let mut by_emp: BTreeMap<Id, Vec<&AccrualRow>> = BTreeMap::new();
        for r in &rows {
            by_emp.entry(r.employee).or_default().push(r);
        }
        for (emp_id, emp_rows) in by_emp {
            if let std::collections::btree_map::Entry::Vacant(e) = employees.entry(emp_id) {
                e.insert(Employee::load(ctx, &emp_id)?);
            }
            let emp = &employees[&emp_id];
            // saturate: a missing key or an empty list adds nothing, so the total is zero
            let (pdfo, ml) = taxes.get(&emp_id).copied().unwrap_or_default();
            // The person's taxes by the income features that the document posted (not a
            // recalculation from today's cards and norms). The PDFO of the per diem above the norm
            // is not in the wage fund. Within a feature the rows share its part by their tax (the
            // one term of a row, `row_term`).
            let part_rates = PartRates::of(rates_m, emp);
            let parts = posted
                .get(&emp_id)
                .cloned()
                .unwrap_or_else(|| crate::payroll::domain::rules::pdfo_by_code(&[], pdfo, ml));
            let mut pdfo_parts = vec![Amount::ZERO; emp_rows.len()];
            let mut ml_parts = vec![Amount::ZERO; emp_rows.len()];
            for (f, part) in parts.iter() {
                let mut idx = Vec::new();
                let mut pdfo_w = Vec::new();
                let mut ml_w = Vec::new();
                for (i, r) in emp_rows.iter().enumerate() {
                    let k = kinds.require(&r.kind)?;
                    if k.income_feature != f {
                        continue;
                    }
                    let term = row_term(k, r, &part_rates);
                    idx.push(i);
                    pdfo_w.push(term.pdfo_base.mul_dec(term.pdfo_rate.fraction()));
                    ml_w.push(term.ml_base);
                }
                for (j, v) in split_or_zero(part.pdfo, &pdfo_w).into_iter().enumerate() {
                    pdfo_parts[idx[j]] = v;
                }
                for (j, v) in split_or_zero(part.military_levy, &ml_w)
                    .into_iter()
                    .enumerate()
                {
                    ml_parts[idx[j]] = v;
                }
            }
            let record = list.records.iter().find(|x| x.emp.id == emp_id);
            let person = emp.person_key();
            let staff = list.person_in_average_in(&person, registered);
            for (i, r) in emp_rows.iter().enumerate() {
                let k = kinds.require(&r.kind)?;
                let month = form_month(k.method, r, registered);
                let selected = pick(k.method, r, registered);
                if selected < from || selected > to {
                    continue;
                }
                out.push(FundLine {
                    doc: d.id,
                    doc_type: d.doc_type.clone(),
                    doc_date: d.date,
                    registered,
                    month,
                    employee: emp_id,
                    person: person.clone(),
                    name: emp.name.clone(),
                    employment: emp.employment,
                    female: record.is_some_and(|x| x.female),
                    kind: k.id,
                    kind_name: k.name.clone(),
                    method: k.method,
                    fund: k.wage_fund,
                    fund_row: k.wage_fund_row.clone(),
                    unworked: k.unworked_time,
                    account: k.credit_account.clone(),
                    tax_only: k.tax_only,
                    amount: r.amount,
                    pdfo: pdfo_parts[i],
                    military_levy: ml_parts[i],
                    staff,
                });
            }
        }
    }
    Ok(out)
}

/// Each weight's share of `total`; nothing if all the weights are zero.
fn split_or_zero(total: Amount, weights: &[Amount]) -> Vec<Amount> {
    if weights.iter().all(|w| w.is_zero()) {
        return vec![Amount::ZERO; weights.len()];
    }
    split_by_weights(total, weights)
}
