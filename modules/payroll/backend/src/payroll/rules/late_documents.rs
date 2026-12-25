//! What the documents entered after the payroll of their month ask the accountant to decide: the
//! texts of the notices of the payroll, of the dismissal and of the step «Перевірка зарплати».
//!
//! * the idle time of a timesheet — the salary of its days is already accrued, the program does not
//!   take it back by itself ([`crate::payroll::calc::late_idle`]);
//! * the dismissal of an employee with days of a vacation granted in advance — the vacation pay is
//!   reversed by the payroll of the month of the dismissal calculated again; the payment of its
//!   wages stays;
//! * the per diem above the norm of an advance report — the next payroll accrues the income; when
//!   the income in fact arose in the month of the report, the payroll of that month is calculated
//!   again.

use std::collections::BTreeSet;

use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::AnyDocRef;

use crate::domain::text::fmt_amount;
use crate::hr::Employee;
use crate::payroll::calc::late::Late;
use crate::payroll::calc::late_idle::IdleOverpayment;
use crate::payroll::calc::{AccrualRow, Env, PayrollDocs, T_ACCRUALS, vacation_storno};
use crate::payroll::model::catalogs::accrual_kind::kind_codes;
use crate::payroll::rules::notices::PayrollDocNotice as N;

/// The end of the texts: what to do with a report already filed.
const AMEND: &str =
    "Якщо Податковий розрахунок за цей місяць уже подано, подайте уточнюючий (ст. 50 ПКУ)";

/// The payroll of the month is posted without the storno of the vacation pay a dismissal of the
/// month gives.
struct UnreversedStorno {
    name: String,
    dismissal: Id,
    number: String,
    month: Period,
    /// The sum of the vacation pay to reverse, positive.
    amount: Amount,
    /// The days granted in advance.
    days: String,
}

/// The dismissals of `months` with the days granted in advance no posted payroll has reversed.
fn unreversed(env: &Env<'_>, late: &Late, months: &[Period]) -> Result<Vec<UnreversedStorno>> {
    let mut out = Vec::new();
    for &a in months {
        let dismissals = vacation_storno::month_dismissals(env, a)?;
        for d in &dismissals {
            let emp = Employee::load(env.ctx, &d.employee)?;
            let rows = vacation_storno::storno_rows(env, &emp, std::slice::from_ref(d))?;
            let mut amount = Amount::ZERO;
            for r in rows {
                if !late.has(env, &r)? {
                    amount -= r.amount;
                }
            }
            if amount.is_positive() {
                out.push(UnreversedStorno {
                    name: emp.name.clone(),
                    dismissal: d.id,
                    number: d.number.clone(),
                    month: a,
                    amount,
                    days: d.days.format_ua(),
                });
            }
        }
    }
    Ok(out)
}

impl UnreversedStorno {
    fn text(&self) -> String {
        format!(
            "{}: звільнення № {} проведено після розрахунку зарплати за {} — відпускні за {} дн., надані авансом, {} грн не сторновано. Розрахуйте зарплату за {} ще раз — її перерахує місяць звільнення (п. 2 ч. 2 ст. 127 КЗпП); виплату скасовувати не потрібно. {AMEND}",
            self.name,
            self.number,
            self.month.label_ua(),
            self.days,
            fmt_amount(self.amount),
            self.month.label_ua(),
        )
    }
}

/// The notices of the documents entered after the payroll of their month, for the payroll `doc` of
/// month `p` ([module](self)).
pub(crate) fn payroll_notices(
    ctx: &dyn engine::BoundedReads,
    env: &Env<'_>,
    doc: &Document,
    p: Period,
    rows: &[AccrualRow],
) -> Result<Vec<Notice>> {
    let mut out = per_diem_notices(ctx, env, p, rows)?;
    let docs = PayrollDocs::load_from(
        ctx,
        &env.org,
        p.add_months(-env.policy(p)?.retro_months()?),
        Some(AnyDocRef(doc.id)),
    )?;
    let late = Late::load(env, p, &docs)?;
    let place = |employee: &Id| {
        rows.iter()
            .position(|r| r.employee == *employee)
            .map_or_else(
                || T_ACCRUALS.to_string(),
                |i| format!("{T_ACCRUALS}[{i}].amount"),
            )
    };
    for o in idle(env, &late, &docs, Some(AnyDocRef(doc.id)))? {
        out.push(Notice::on(
            N::LateIdleOverpayment,
            FieldError::new(place(&o.employee), o.text()),
        ));
    }
    for s in unreversed(env, &late, late.months())? {
        out.push(Notice::on(
            N::LateDismissalStorno,
            FieldError::new(T_ACCRUALS, s.text()),
        ));
    }
    Ok(out)
}

/// The idle time that waits for the decision of the accountant, of all the employees.
fn idle(
    env: &Env<'_>,
    late: &Late,
    docs: &PayrollDocs,
    exclude: Option<AnyDocRef>,
) -> Result<Vec<IdleOverpayment>> {
    let mut out = Vec::new();
    for emp in env.employees() {
        out.extend(IdleOverpayment::of(env, late, docs, emp, exclude)?);
    }
    Ok(out)
}

/// The same for the step «Перевірка зарплати» of month `p`: the month itself — its payroll is
/// posted and a timesheet or a dismissal came after it — and the months of the recalculation
/// before it. Returns the employees whose idle time is told: their pay differs from the personnel
/// data for the reason named here.
pub(crate) fn closing_notices(env: &Env<'_>, p: Period) -> Result<(Vec<Notice>, BTreeSet<Id>)> {
    let next = p.next();
    let docs = PayrollDocs::load_from(
        env.ctx,
        &env.org,
        next.add_months(-env.policy(p)?.retro_months()?),
        None,
    )?;
    let late = Late::load(env, next, &docs)?;
    let mut out = Vec::new();
    let mut told = BTreeSet::new();
    for o in idle(env, &late, &docs, None)? {
        if o.month == p {
            told.insert(o.employee);
        }
        let mut n = Notice::new(N::LateIdleOverpayment, o.text());
        if let Some(id) = o.sheet {
            n = n.link(Link::Document { id });
        }
        out.push(n);
    }
    for s in unreversed(env, &late, late.months())? {
        out.push(
            Notice::new(N::LateDismissalStorno, s.text()).link(Link::Document { id: s.dismissal }),
        );
    }
    Ok((out, told))
}

/// The per diem above the norm of the advance reports of earlier months the payroll of `p` accrues:
/// why the income is of this month and when it is not.
fn per_diem_notices(
    ctx: &dyn engine::BoundedReads,
    env: &Env<'_>,
    p: Period,
    rows: &[AccrualRow],
) -> Result<Vec<Notice>> {
    let kind = env.kinds.by_code(kind_codes::PER_DIEM_EXCESS)?.id;
    let mut out = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        if r.kind != kind || r.action >= p {
            continue;
        }
        let Some(report) = r.source.map(|id| ctx.document(&id)).transpose()? else {
            continue;
        };
        let name = Employee::load(ctx, &r.employee)?.name;
        let month = r.action.label_ua();
        // п. 125-1.1 ПКУ, the last paragraph: an agent that corrects the tax itself answers for
        // nothing only within the tax year (to verify against the first source)
        let year = if r.action.year() == p.year() {
            String::new()
        } else {
            format!(
                " Рік авансового звіту ({}) уже закінчився: звільнення податкового агента від відповідальності за самостійне виправлення діє лише протягом податкового року (п. 125-1.1 ПКУ) — перевірте, чи не належить дохід тому року.",
                r.action.year()
            )
        };
        out.push(Notice::on(
            N::LatePerDiemIncome,
            FieldError::new(
                format!("{T_ACCRUALS}[{i}].amount"),
                format!(
                    "{name}: авансовий звіт № {} від {} проведено після розрахунку зарплати за {month}, тож добові понад норму {} грн нараховано в {} — ПДФО, військовий збір і рядок 4ДФ з ознакою 118 цього місяця. Якщо дохід фактично нараховано ще за {month}, а документ лише внесено із запізненням, розрахуйте зарплату за {month} ще раз. {AMEND}.{year}",
                    report.number,
                    kernel::format_date_ua(report.date),
                    fmt_amount(r.amount),
                    p.label_ua(),
                ),
            ),
        ));
    }
    Ok(out)
}

/// The warning of a dismissal posted after the payroll of its month: the vacation pay of the days
/// granted in advance waits for that payroll calculated again.
pub(crate) fn dismissal_notice(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    date: Date,
    days: &str,
    field: &str,
) -> Result<Option<Notice>> {
    let p = Period::of(date);
    let docs = PayrollDocs::load_from(ctx, &doc.org, p, None)?;
    let Some(posted) = docs.by_period.get(&p) else {
        return Ok(None);
    };
    for id in posted {
        let payroll = ctx.document(id)?;
        for row in payroll.rows(T_ACCRUALS) {
            if AccrualRow::from_row(row, p)?.is_some_and(|r| r.source == Some(doc.id)) {
                return Ok(None);
            }
        }
    }
    Ok(Some(Notice::on(
        N::LateDismissalStorno,
        FieldError::new(
            field,
            format!(
                "Зарплату за {month} уже нараховано без сторно відпускних за {days} дн., наданих авансом. Розрахуйте зарплату за {month} ще раз — вона сторнує їх як зарплата місяця звільнення (п. 2 ч. 2 ст. 127 КЗпП); виплату скасовувати не потрібно, наступні місяці цього сторно не нараховують. {AMEND}",
                month = p.label_ua(),
            ),
        ),
    )))
}
