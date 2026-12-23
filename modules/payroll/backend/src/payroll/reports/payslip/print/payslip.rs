//! `payroll.payslip`, «Розрахунковий листок» (ст. 110 КЗпП, ст. 30 Закону «Про оплату праці»: the
//! employer informs the employee of the wage components, the amounts and grounds of withholdings
//! and the amount to be paid). A page holds several payslips, one per employee: the debt at the
//! start of the month, accruals by kind with days, withholdings, payments made in the month, the
//! debt at the end of the month (to pay) and, for reference, the social tax benefit and the
//! employer's ESV.
//!
//! Every accrual, withholding and tax shows its calculation in one line under its name, from the
//! stored explanation of the documents (the same text `doc.explanation.get` gives, shortened by
//! [`traced::FORMULA_MAX_CHARS`]: a longer one keeps the formula and drops the reasons, and a
//! longer formula is cut at a word with «…»). A row without the explanation shows none.
//!
//! Printed from the monthly payroll `payroll.accrual` (every employee of the month, together with
//! the separate accrual documents of the month) and from the report `payroll.payslip` (one
//! employee, posted documents).

use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;
use engine::prelude::*;
use engine::report::{Params, params_object};
use engine::typed::TypedRow;
use print::{data, format};

use crate::hr::Employee;
use crate::hr::Timeline;
use crate::payroll::calc::{ACCRUAL_DOC, T_ACCRUALS, T_DEDUCTIONS, T_ESV, T_TAXES};
use crate::payroll::documents::payroll_accrual::model::{AccrualLine, DeductionLineRow, EsvLine};
use crate::payroll::model::catalogs::accrual_kind::{Kinds, Method};
use crate::payroll::print::traced;
use crate::payroll::reports::common::posted_payrolls;
use crate::payroll::reports::payslip::owed;
use crate::print::common::{
    EmployeeSums, Line, deduction_title, docs_of, employees_by_name, gather, month_of, org_block,
    person, source, terms_on,
};

pub const PAYSLIP: &str = "payroll.payslip";

const TEMPLATE: &str = include_str!("../../../../../templates/payslip.typ");

/// Accrual lines as printed on a payslip: the salary rows of a month of action are merged (several
/// terms within the month, the first-half salary) and the first-half offset is netted against them,
/// so the month's salary appears once with the days worked.
pub fn payslip_lines(kinds: &Kinds, lines: &[Line]) -> Vec<Line> {
    let method = |l: &Line| kinds.get(&l.kind).map(|k| k.method);
    let mut out: Vec<Line> = Vec::new();
    for l in lines {
        if method(l) == Some(Method::Salary)
            && let Some(m) = out
                .iter_mut()
                .find(|o| o.kind == l.kind && o.action == l.action)
        {
            m.amount += l.amount;
            m.days += l.days;
            m.from = None;
            m.to = None;
            m.rows.extend(l.rows.iter().copied());
            continue;
        }
        out.push(l.clone());
    }
    let offsets: Vec<Line> = out
        .iter()
        .filter(|l| method(l) == Some(Method::AdvanceOffset))
        .cloned()
        .collect();
    for off in offsets {
        let salary = out
            .iter()
            .position(|o| method(o) == Some(Method::Salary) && o.action == off.action);
        if let Some(i) = salary {
            out[i].amount += off.amount;
            out[i].days -= off.days;
            out[i].rows.extend(off.rows.iter().copied());
            if let Some(j) = out
                .iter()
                .position(|o| method(o) == Some(Method::AdvanceOffset) && o.action == off.action)
            {
                out.remove(j);
            }
        }
    }
    out.retain(|l| !l.amount.is_zero() || l.days != 0);
    out
}

struct Month {
    org: Id,
    period: Period,
    docs: Vec<Document>,
    only: Option<Id>,
    /// A draft monthly payroll printed before posting: its net amount is not in the ledger yet.
    draft: Option<Document>,
    source_doc: Option<Document>,
}

fn month(ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<Month> {
    match input {
        PrintInput::Document(doc) => Ok(Month {
            org: doc.org,
            period: month_of(doc)?,
            docs: docs_of(ctx, doc)?,
            only: None,
            draft: (doc.status != DocStatus::Posted).then(|| doc.clone()),
            source_doc: Some(doc.clone()),
        }),
        PrintInput::Report { params, .. } => {
            let p = params_object(params)?;
            let org = Params(&p).org()?;
            let period = p
                .get_period("period")
                .map_err(|_| Error::field("period", "Місяць має формат РРРР-ММ"))?
                .ok_or_else(|| Error::field("period", "Не заповнено поле «Місяць»"))?;
            let employee = p.req_id("employee", "Працівник")?;
            Ok(Month {
                org,
                period,
                docs: posted_payrolls(ctx, &org, period.first_day(), period.last_day())?,
                only: Some(employee),
                draft: None,
                source_doc: None,
            })
        }
        PrintInput::CatalogItem(_) => Err(Error::internal(
            "відомість друкується з документа або звіту",
        )),
    }
}

fn days_text(days: i64) -> String {
    if days == 0 {
        String::new()
    } else {
        days.to_string()
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "the separate inputs of one step, kept from before X1; grouping them is a separate refactor"
)]
fn one(
    ctx: &PrintCtx<'_>,
    kinds: &Kinds,
    m: &Month,
    emp: &Employee,
    sums: &EmployeeSums,
    draft_to_pay: Amount,
    payroll_ids: &BTreeSet<Id>,
    (from, to): (NaiveDate, NaiveDate),
) -> Result<Value> {
    let tl = Timeline::load(ctx, &m.org, emp)?;
    let terms = terms_on(&tl, emp, to);
    // An hourly employee has an hourly rate, not a salary, and their pay for time is «Погодинна
    // оплата» with the month's hours (ст. 110 КЗпП: the payslip shows the parts of the wages).
    let hourly = tl.dims_on(emp, to).into_value().pay_basis.is_hourly();
    let docs: BTreeMap<Id, &Document> = m.docs.iter().map(|d| (d.id, d)).collect();
    let mut accrued_rows = Vec::new();
    let mut accrued = Amount::ZERO;
    let mut benefit = Amount::ZERO;
    for l in payslip_lines(kinds, &sums.lines) {
        if kinds.get(&l.kind).is_some_and(|k| k.tax_only) {
            benefit += l.amount;
            continue;
        }
        accrued += l.amount;
        let salary = kinds
            .get(&l.kind)
            .is_some_and(|k| k.method == Method::Salary);
        let mut name = if hourly && salary {
            // The hours of the monthly payroll rows (the first half is offset there).
            let mut hours = kernel::Hours::ZERO;
            for (id, i) in &l.rows {
                let Some(d) = docs.get(id).filter(|d| d.doc_type == ACCRUAL_DOC) else {
                    continue;
                };
                // A row without hours adds none.
                if let Some(r) = d.rows(T_ACCRUALS).get(*i)
                    && let Some(h) = r.read(AccrualLine::F.hours)?
                {
                    hours += h;
                }
            }
            if hours.is_zero() {
                "Погодинна оплата".to_string()
            } else {
                format!(
                    "Погодинна оплата, {} год",
                    format::decimal(hours.value(), 0, 2)
                )
            }
        } else {
            l.kind_name.clone()
        };
        if l.action != m.period {
            name.push_str(&format!(" за {}", format::period(l.action)));
        } else if let (Some(a), Some(b)) = (l.from, l.to)
            && (a != m.period.first_day() || b != m.period.last_day())
        {
            name.push_str(&format!(" ({})", format::date_range(a, b)));
        }
        let f = traced::rows_formula(ctx, &docs, &l.rows, T_ACCRUALS, "amount")?;
        accrued_rows.push(json!([
            name,
            days_text(l.days),
            format::amount(l.amount),
            f
        ]));
    }
    let withheld = sums.withheld();
    let opening = owed(
        ctx,
        &m.org,
        emp.reference(),
        MomentBound::start_of_day(from),
    )?;
    let closing = owed(ctx, &m.org, emp.reference(), MomentBound::end_of_day(to))? + draft_to_pay;
    let emp_s = emp.id.to_string();
    let mut paid_rows = Vec::new();
    let mut paid = Amount::ZERO;
    for account in [
        engine::acc::WAGES.code(),
        engine::acc::OTHER_EMPLOYEE_PAYMENTS.code(),
    ] {
        let entries = ctx.gl_entries(&EntryQuery {
            org: Some(m.org),
            from: Some(from),
            to: Some(to),
            dr: Some(account.into()),
            ..Default::default()
        })?;
        for e in entries {
            if e.entry.dr_sub[0].as_deref() != Some(emp_s.as_str())
                || payroll_ids.contains(&e.recorder_id)
            {
                continue;
            }
            paid += e.entry.amount;
            // saturate: print: a missing or unreadable value prints as a blank cell (the document
            // was checked when posted)
            let title = ctx.document_title(&e.recorder_id)?.unwrap_or_default();
            paid_rows.push(json!([title, format::amount(e.entry.amount)]));
        }
    }
    // Credits of 661/663 by other documents (manual operations, opening balances in the month).
    let other = closing - (opening + accrued - withheld - paid);
    let mut info = vec![json!([
        "Податкова соціальна пільга",
        format::amount(sums.psp),
        traced::rows_formula(ctx, &docs, &sums.tax_rows, T_TAXES, "psp")?
    ])];
    if !benefit.is_zero() {
        info.push(json!([
            "Додаткове благо (оподатковується, не виплачується)",
            format::amount(benefit)
        ]));
    }
    let mut esv_rows: Vec<(Id, usize)> = Vec::new();
    for d in m.docs.iter() {
        for (i, r) in d.rows(T_ESV).iter().enumerate() {
            if r.read(EsvLine::F.employee)?.map(|e| e.id()) == Some(emp.id) {
                esv_rows.push((d.id, i));
            }
        }
    }
    info.push(json!([
        "ЄСВ, нарахований роботодавцем (не утримується)",
        format::amount(sums.esv),
        traced::rows_formula(ctx, &docs, &esv_rows, T_ESV, "esv")?
    ]));
    if !other.is_zero() {
        accrued_rows.push(json!([
            "Розрахунки за іншими документами (рахунки 661, 663)",
            "",
            format::amount(other)
        ]));
    }
    let mut withheld_rows = vec![
        json!([
            "ПДФО",
            format::amount(sums.pdfo),
            traced::rows_formula(ctx, &docs, &sums.tax_rows, T_TAXES, "pdfo")?
        ]),
        json!([
            "Військовий збір",
            format::amount(sums.military_levy),
            traced::rows_formula(ctx, &docs, &sums.tax_rows, T_TAXES, "militaryLevy")?
        ]),
    ];
    for (k, (_, amount)) in sums.deductions.iter().enumerate() {
        let rows: Vec<(Id, usize)> = sums.deduction_rows.get(k).copied().into_iter().collect();
        withheld_rows.push(json!([
            deduction_label(ctx, &docs, sums, k)?,
            format::amount(*amount),
            traced::rows_formula(ctx, &docs, &rows, T_DEDUCTIONS, "withheld")?
        ]));
    }
    Ok(json!({
        "employee": person(ctx, emp, &terms)?,
        "hourly": hourly,
        "accrued": accrued_rows,
        "accruedTotal": format::amount(accrued + other),
        "withheld": withheld_rows,
        "withheldTotal": format::amount(withheld),
        "paid": paid_rows,
        "paidTotal": format::amount(paid),
        "opening": format::amount(opening),
        "closing": format::amount(closing),
        "info": info,
    }))
}

/// The title of deduction `k` of `sums` with its basis ([`deduction_title`]): the kind from the
/// payroll document row and its «Утримання з працівника» document.
pub(crate) fn deduction_label(
    ctx: &ReadCtx<'_>,
    docs: &BTreeMap<Id, &Document>,
    sums: &EmployeeSums,
    k: usize,
) -> Result<String> {
    let kind = sums
        .deduction_rows
        .get(k)
        .and_then(|(d, i)| docs.get(d).and_then(|d| d.rows(T_DEDUCTIONS).get(*i)))
        .map(|r| r.text_at(DeductionLineRow::F.kind))
        .transpose()?
        // saturate: print: a missing or unreadable value prints as a blank cell (the document
        // was checked when posted)
        .unwrap_or_default();
    match sums.deduction_orders.get(k) {
        Some(order) => deduction_title(ctx, &kind, order),
        None => Ok(sums.deductions[k].0.clone()),
    }
}

/// «Розрахунковий листок».
pub struct PayslipForm;

impl PrintForm for PayslipForm {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(PAYSLIP, "Розрахункові листки")
            .document(ACCRUAL_DOC)
            .report("payroll.payslip")
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let m = month(ctx, input)?;
        let (from, to) = (m.period.first_day(), m.period.last_day());
        let org = ctx.organization(&m.org, to)?;
        let kinds = Kinds::load(ctx)?;
        let mut sums = gather(&kinds, &m.docs)?;
        let drafts = match &m.draft {
            Some(d) => gather(&kinds, std::slice::from_ref(d))?,
            None => Default::default(),
        };
        if let Some(only) = m.only {
            sums.entry(only).or_default();
            sums.retain(|id, _| *id == only);
        }
        let payroll_ids: BTreeSet<Id> = m.docs.iter().map(|d| d.id).collect();
        let employees = employees_by_name(ctx, sums.keys().copied())?;
        if m.only.is_some()
            && let Some(e) = employees.first()
            && e.org != Some(m.org)
        {
            return Err(Error::field(
                "employee",
                format!("Працівник «{}» належить іншій організації", e.name),
            ));
        }
        let mut slips = Vec::new();
        for emp in &employees {
            let draft_to_pay = drafts
                .get(&emp.id)
                .map(|s| s.month_to_pay)
                // saturate: print: a missing or unreadable value prints as a blank cell (the document
                // was checked when posted)
                .unwrap_or(Amount::ZERO);
            slips.push(one(
                ctx,
                &kinds,
                &m,
                emp,
                &sums[&emp.id],
                draft_to_pay,
                &payroll_ids,
                (from, to),
            )?);
        }
        let title = "Розрахунковий листок";
        let period = format::period(m.period);
        let (frame, file_name) = match &m.source_doc {
            Some(d) => (
                data::document_frame(ctx, d, "Розрахункові листки"),
                data::document_file_name("Розрахункові листки", d),
            ),
            None => {
                let name = employees
                    .first()
                    .map(|e| e.name.clone())
                    // saturate: print: a missing or unreadable value prints as a blank cell (the document
                    // was checked when posted)
                    .unwrap_or_default();
                (
                    data::report_frame(title, &format!("{name}, {period}"), false),
                    format!("{title} {name} {period}"),
                )
            }
        };
        let data = json!({
            "frame": frame,
            "title": title,
            "period": format!("за {period}"),
            "org": org_block(&org),
            "slips": slips,
        });
        Ok(source(TEMPLATE, data, file_name))
    }
}
