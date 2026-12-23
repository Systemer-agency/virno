//! Document `hr.salary_change` («Зміна окладів»): new salaries of several employees from one date,
//! which may be in the past (the next payroll recalculates, as after a transfer). Every row writes
//! a `payroll.hr` record `[employee, doc]` with the new salary and rate and the other terms in
//! force; it is not an event of Д5. `indexationRaise` makes the month the base month of the
//! indexation (п. 5 Порядку № 1078: the CPI of the month of a raise is taken as 1).
//!
//! Filling (`hr.salaryChange.fill`): by scope (all / division / position) and method (percent /
//! amount / set), rounded to the kopeck, the hryvnia or 10 hryvnias, half away from zero.

pub mod model;
pub mod print {
    pub mod salary_change_order;
}

pub use model::{
    FillMethod, FillRounding, FillScope, SalaryChangeFillParams, SalaryChangeHeader,
    SalaryChangeRow, SalaryChangeTables, SalaryChangeTotals,
};

use crate::hr::rules::notices::HrDocNotice as N;
use chrono::NaiveDate;
use engine::document::Phase;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{AnyDocRef, DocDraft, DocInvariants, FieldSet, Ref, TypedRow};
use kernel::{Exact, Percent};
use rust_decimal_macros::dec;

use crate::domain::text::fmt_date;
use crate::hr::documents::common::HrEvent;
use crate::hr::documents::hr_transfer::TransferKind;
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::model::work_rate::WorkRate;
use crate::hr::queries::employment::Timeline;
use crate::hr::registers::payroll_hr::HR_REGISTER;
use crate::model::settings::WORK_RATE_MAX;
use crate::print::common::terms_on;

pub const SALARY_CHANGE: &str = "hr.salary_change";
pub const T_ROWS: &str = SalaryChangeTables::F.rows.name();
pub const FILL: &str = "hr.salaryChange.fill";

/// Whom «Заповнити» takes (`scope` of [`FILL`]).
pub const SCOPES: &[(&str, &str)] = &[
    ("ALL", "Усі працівники"),
    ("DIVISION", "Працівники підрозділу"),
    ("POSITION", "Працівники на посаді"),
];

/// How the new salary is found (`method` of [`FILL`]).
pub const METHODS: &[(&str, &str)] = &[
    ("PERCENT", "Підвищити на відсоток"),
    ("AMOUNT", "Підвищити на суму"),
    ("SET", "Встановити новий оклад"),
];

/// The rounding of the new salary (`rounding` of [`FILL`], [`round_to`]).
pub const ROUNDINGS: &[(&str, &str)] = &[
    ("KOP", "До копійки"),
    ("UAH", "До гривні"),
    ("TEN", "До 10 гривень"),
];

/// Old terms of an employee: on `date − 1` (or on `date` for a hire on that day).
fn old_terms(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    emp: &Employee,
    date: NaiveDate,
    exclude: Option<AnyDocRef>,
) -> Result<crate::hr::queries::employment::Terms> {
    let tl = Timeline::load_excluding(ctx, org, emp, exclude)?;
    let d = date
        .pred_opt()
        .filter(|d| tl.is_employed_on(*d))
        // saturate: an open end (no «по» date) is treated as the date it is compared with
        .unwrap_or(date);
    Ok(terms_on(&tl, emp, d))
}

engine::document_kind!(
    pub SalaryChange = SALARY_CHANGE
);

impl DocumentType for SalaryChange {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(SALARY_CHANGE, "Зміна окладів", "Зміни окладів")
            .total_labels(&[engine::meta::total_labels::TOTAL])
            .number_prefix("ЗО-")
            .printable()
            .fields(SalaryChangeHeader::field_metas())
            .tables_of::<SalaryChangeTables>()
            .command(
                DocumentCommand::new(FILL, "Заповнити")
                    .hint(
                        "Працівники за охопленням і новий оклад: відсоток, сума або нове значення",
                    )
                    .needs(&[SalaryChangeHeader::F.effective_date.name()])
                    .params(SalaryChangeFillParams::field_metas()),
            )
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let f = SalaryChangeRow::F;
        let date = doc.header.read(SalaryChangeHeader::F.effective_date)?;
        let org = doc.org;
        let id = doc.id;
        let mut total = Amount::ZERO;
        for r in doc.rows_mut(T_ROWS) {
            r.unset(f.old_salary);
            r.unset(f.old_rate);
            r.unset(f.delta);
            let (Some(date), Some(e)) = (date, r.read(f.employee)?) else {
                continue;
            };
            let Ok(emp) = Employee::load(ctx, &e.id()) else {
                continue;
            };
            let old = old_terms(ctx, &org, &emp, date, Some(AnyDocRef(id)))?;
            r.write(f.old_salary, old.salary);
            r.write(f.old_rate, WorkRate::new(old.rate.value()));
            if let Some(new) = r.read(f.new_salary)? {
                r.write(f.delta, new - old.salary);
                total += new - old.salary;
            }
        }
        doc.totals.write(SalaryChangeTotals::F.total, total);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = SalaryChangeHeader::read(&doc.header)?;
        let date = h.effective_date;
        let mut set = MovementSet::new();
        for r in doc.table(SalaryChangeTables::F.rows)? {
            let e = r.employee.id();
            let emp = Employee::load(ctx, &e)?;
            let old = old_terms(ctx, &doc.org, &emp, date, Some(AnyDocRef(doc.id)))?;
            // saturate: an optional value that was not entered means none (0 / empty), as the form
            // shows it
            let rate = r.new_rate.unwrap_or(WorkRate::new(old.rate.value()));
            set.info(InfoWrite {
                register: HR_REGISTER.into(),
                org: Some(doc.org),
                period: date,
                dims: vec![e.to_string(), doc.id.to_string()],
                value: json!({
                    "event": HrEvent::Transfer.code(),
                    "kind": TransferKind::SalaryChange.code(),
                    "salary": r.new_salary,
                    "workRate": rate.text(),
                    "position": old.position,
                    "division": old.division,
                    "workSchedule": old.schedule,
                    "indexationRaise": h.indexation_raise,
                    "number": doc.number,
                    "salaryChange": true,
                }),
            });
        }
        Ok(set)
    }

    /// Warns about a salary below the minimum wage × rate (a top-up will be accrued, ст. 3¹ Закону
    /// № 108/95) and about rows that change nothing.
    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        let f = SalaryChangeRow::F;
        let Some(date) = doc.header.read(SalaryChangeHeader::F.effective_date)? else {
            return Ok(());
        };
        // saturate: the fill of a draft: what cannot be read is left out; the check of the document reports the employee when it is posted
        let min = crate::payroll::min_wage(ctx, date).ok();
        // The first row that changes the pay for the worse: (row, old, new).
        let mut worse: Option<(usize, Amount, Amount)> = None;
        for (i, r) in doc.rows(T_ROWS).iter().enumerate() {
            let (Some(e), Some(new)) = (r.read(f.employee)?, r.read(f.new_salary)?) else {
                continue;
            };
            let Ok(emp) = Employee::load(ctx, &e.id()) else {
                continue;
            };
            let old = old_terms(ctx, &doc.org, &emp, date, Some(AnyDocRef(doc.id)))?;
            let new_rate = r.read(f.new_rate)?;
            // The rate multiplies the salaries to compare them: a free decimal here
            // saturate: an optional value not entered: none (0 / empty) is its meaning, as the form
            // shows it.
            let rate = new_rate.map_or(old.rate.value(), WorkRate::value);
            if let Some(m) = min
                && new.decimal() * rate < m.decimal() * rate.min(Decimal::ONE)
                && new < m
            {
                out.notice(Notice::on(N::SalaryBelowMinWage, FieldError::new(
                    format!("{T_ROWS}[{i}].{}", f.new_salary.name()),
                    format!("Працівники, рядок {}: оклад менший за мінімальну заробітну плату {} — буде нараховано доплату до мінімальної (ст. 3¹ Закону «Про оплату праці»)", i + 1, crate::domain::text::fmt_amount(m)),
                )));
            }
            // ст. 103 КЗпП: the salary × the rate falls (a higher salary needs no notice)
            if worse.is_none() && new.decimal() * rate < old.salary.decimal() * old.rate.value() {
                worse = Some((i, old.salary, new));
            }
            if new == old.salary && new_rate.is_none() {
                out.notice(Notice::on(
                    N::SalaryChangeUnchanged,
                    FieldError::new(
                        format!("{T_ROWS}[{i}].{}", f.new_salary.name()),
                        format!("Працівники, рядок {}: умови не змінюються", i + 1),
                    ),
                ));
            }
        }
        if let Some(w) = worse {
            out.notices(notice_warnings(ctx, doc, date, w)?);
        }
        Ok(())
    }
}

/// Warns about the notice of a change of pay for the worse (ст. 103, ч. 3 ст. 32 КЗпП; ч. 2 ст. 3
/// Закону № 2136-IX: the norm `hr.working_conditions_notice` on the date of the change) and about a
/// decrease back-dated before the order (the pay for time already worked is not made worse).
fn notice_warnings(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    date: NaiveDate,
    (i, old, new): (usize, Amount, Amount),
) -> Result<Vec<Notice>> {
    use crate::hr::model::norms::keys::{self as keys, WorkingConditionsNotice};
    let h = SalaryChangeHeader::F;
    let mut out = Vec::new();
    let notice = doc.header.read(h.notice_date)?;
    let cal = crate::hr::Calendar::load(ctx)?;
    // The amounts with plain spaces: the text is quoted into the order and the notice.
    let amount = |a: Amount| crate::domain::text::fmt_amount(a).replace('\u{a0}', " ");
    match keys::working_conditions_notice(ctx, &cal, date)? {
        WorkingConditionsNotice::NotRequired => {}
        WorkingConditionsNotice::BeforeIntroduction => match notice {
            None => out.push(Notice::on(N::SalaryWorseNoticeMissing, FieldError::new(
                h.notice_date.name(),
                format!(
                    "Працівники, рядок {}: оклад зменшується ({} → {}) — це зміна умов оплати праці в бік погіршення. Зазначте дату повідомлення працівника: під час воєнного стану — не пізніше дня запровадження, {} (ч. 2 ст. 3 Закону № 2136-IX; ст. 103 КЗпП)",
                    i + 1,
                    amount(old),
                    amount(new),
                    fmt_date(date)
                ),
            ))),
            Some(n) if n > date => out.push(Notice::on(N::SalaryWorseNoticeLate, FieldError::new(
                h.notice_date.name(),
                format!(
                    "Під час воєнного стану про погіршення умов оплати праці повідомляють не пізніше дня їх запровадження: до {} включно (ч. 2 ст. 3 Закону № 2136-IX)",
                    fmt_date(date)
                ),
            ))),
            Some(_) => {}
        },
        WorkingConditionsNotice::TwoMonths => {
            let by = date
                - chrono::Months::new(keys::ESSENTIAL_CONDITIONS_NOTICE_MONTHS.on(ctx, date)?);
            match notice {
                None => out.push(Notice::on(N::SalaryWorseNoticeMissing, FieldError::new(
                    h.notice_date.name(),
                    format!(
                        "Працівники, рядок {}: оклад зменшується ({} → {}) — це зміна умов оплати праці в бік погіршення. Зазначте дату повідомлення працівника: не пізніш як за два місяці до запровадження, до {} (ст. 103, ч. 3 ст. 32 КЗпП)",
                        i + 1,
                        amount(old),
                        amount(new),
                        fmt_date(by)
                    ),
                ))),
                Some(n) if n > by => out.push(Notice::on(N::SalaryWorseNoticeLate, FieldError::new(
                    h.notice_date.name(),
                    format!(
                        "Про погіршення умов оплати праці повідомляють не пізніш як за два місяці до їх запровадження: до {} (ст. 103, ч. 3 ст. 32 КЗпП)",
                        fmt_date(by)
                    ),
                ))),
                Some(_) => {}
            }
        }
    }
    if date < doc.date {
        out.push(Notice::on(N::SalaryWorseBackdated, FieldError::new(
            h.effective_date.name(),
            format!(
                "Оклад зменшується з {} — раніше дати наказу {}: умови оплати праці за вже відпрацьований час не погіршують заднім числом; перевірте дату «Діє з»",
                fmt_date(date),
                fmt_date(doc.date)
            ),
        )));
    }
    Ok(out)
}

/// Rounding step of the mass change: to the kopeck, the hryvnia or 10 hryvnias, half away
/// from zero.
pub fn round_to(value: Exact, rounding: FillRounding) -> Amount {
    value.round(rounding.rule())
}

/// Parameters of `hr.salaryChange.fill`.
pub struct FillSpec {
    pub scope: FillScope,
    pub division: Option<Id>,
    pub position: Option<Id>,
    pub change: FillChange,
    pub rounding: FillRounding,
}

/// The change of the salaries a fill makes: the method ([`FillMethod`]) with its value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FillChange {
    /// Raise by a percent (10 — by 10 %).
    Percent(Percent),
    /// Raise by a sum, unrounded.
    Raise(Exact),
    /// The new salary, unrounded.
    Set(Exact),
}

impl FillChange {
    /// The change that `method` makes with the free decimal of the command.
    pub fn of(method: FillMethod, value: Exact) -> Self {
        match method {
            FillMethod::Percent => Self::Percent(Percent::new(value.decimal())),
            FillMethod::Amount => Self::Raise(value),
            FillMethod::Set => Self::Set(value),
        }
    }

    /// The new salary from the old one `salary`, before its rounding.
    fn apply(self, salary: Amount) -> Exact {
        let salary = salary.decimal();
        Exact::new(match self {
            Self::Percent(p) => salary * (Decimal::ONE + p.value() / dec!(100)),
            Self::Raise(a) => salary + a.decimal(),
            Self::Set(a) => a.decimal(),
        })
    }
}

/// `hr.salaryChange.fill`: fills rows for the employees in scope who work on `effectiveDate`.
pub fn fill(ctx: &ReadCtx<'_>, doc: &mut Document, spec: &FillSpec) -> Result<()> {
    let effective = SalaryChangeHeader::F.effective_date;
    let date = doc.header.read(effective)?.ok_or_else(|| {
        Error::field(
            format!("doc.header.{}", effective.name()),
            format!("Не заповнено поле «{}»", effective.label()),
        )
    })?;
    let mut rows = Vec::new();
    for emp in Employee::list(ctx, &doc.org)? {
        if emp.employment.is_contractor() {
            continue;
        }
        let tl = Timeline::load_excluding(ctx, &doc.org, &emp, Some(AnyDocRef(doc.id)))?;
        if !tl.is_employed_on(date) {
            continue;
        }
        let old = old_terms(ctx, &doc.org, &emp, date, Some(AnyDocRef(doc.id)))?;
        // The terms in force (the card's are their first version).
        let division = old.division;
        let position = old.position;
        let in_scope = match spec.scope {
            FillScope::All => true,
            FillScope::Division => division == spec.division,
            FillScope::Position => position == spec.position,
        };
        if !in_scope {
            continue;
        }
        // The new salary before its rounding.
        let new = spec.change.apply(old.salary);
        let f = SalaryChangeRow::F;
        let mut r = Row::new();
        r.write(f.employee, Ref::new(emp.id));
        r.write(f.new_salary, round_to(new, spec.rounding));
        rows.push(r);
    }
    doc.tables.insert(T_ROWS.into(), rows);
    Ok(())
}

/// The invariants of the salary change (`engine::typed::DocInvariants`): at least one employee,
/// each only once; the new salary is positive and the rate is in range; every employee belongs to
/// the organization and works on the effective date. The order is read as a draft; a malformed
/// value is an error of its field and stops the document's own checks.
impl DocInvariants for SalaryChange {
    type Reading = DocDraft<SalaryChange>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let (rows, f) = (SalaryChangeTables::F.rows, SalaryChangeRow::F);
        let (org, date) = (doc.doc.org, doc.header.effective_date);
        if doc.tables.rows.is_empty() {
            errors.push(FieldError::new(
                rows.name(),
                "Додайте хоча б одного працівника",
            ));
        }
        let mut seen = Vec::new();
        let max_rate = WORK_RATE_MAX.get_in_check(ctx)?;
        for (i, r) in doc.tables.rows.iter().enumerate() {
            if let Some(s) = r.new_salary
                && !s.is_positive()
            {
                errors.push(rows.row_error(
                    i,
                    f.new_salary,
                    "новий оклад має бути більшим за нуль",
                ));
            }
            if let Some(rate) = r.new_rate
                && !rate.in_range(max_rate)
            {
                errors.push(rows.row_error(
                    i,
                    f.new_rate,
                    format!(
                        "ставка — більше 0 і не більше {}",
                        WorkRate::max_text(max_rate)
                    ),
                ));
            }
            let Some(e) = r.employee.map(|r| r.id()) else {
                continue;
            };
            if seen.contains(&e) {
                errors.push(rows.row_error(i, f.employee, "працівник уже є в документі"));
                continue;
            }
            seen.push(e);
            if let Some(d) = date
                && let Ok(emp) = Employee::load(ctx, &e)
            {
                if emp.org != Some(org) {
                    errors.push(rows.row_error(
                        i,
                        f.employee,
                        "працівник належить іншій організації",
                    ));
                    continue;
                }
                let tl = Timeline::load_excluding(ctx, &org, &emp, Some(AnyDocRef(doc.doc.id)))?;
                if !tl.is_employed_on(d) {
                    errors.push(rows.row_error(
                        i,
                        f.employee,
                        format!("«{}» не працює в організації {}", emp.name, fmt_date(d)),
                    ));
                }
            }
        }
        Ok(())
    }
}

/// Registers the document type and its print forms.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.document(SalaryChange)
        .place("hr", 22)
        .print(print::salary_change_order::SalaryChangeOrder)
        .typed::<SalaryChange>()
        .invariants();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounding_of_plus_ten_percent() {
        // +10 % to the hryvnia
        let up = |s: Decimal| round_to(Exact::new(s * dec!(1.1)), FillRounding::Hryvnia);
        assert_eq!(up(dec!(20000)), Amount::from_int(22000));
        assert_eq!(up(dec!(15500)), Amount::from_int(17050));
        assert_eq!(up(dec!(8647)), Amount::from_int(9512));
        assert_eq!(
            round_to(Exact::new(dec!(9511.70)), FillRounding::TenHryvnias),
            Amount::from_int(9510)
        );
        assert_eq!(
            round_to(Exact::new(dec!(9511.705)), FillRounding::Kopeck),
            Amount::new(dec!(9511.71))
        );
    }
}
