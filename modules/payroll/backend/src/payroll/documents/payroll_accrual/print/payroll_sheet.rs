//! Payroll sheets:
//!
//! * `payroll.sheet`: «Розрахунково-платіжна відомість» (landscape). For each employee: the
//!   accruals by kind (salary, bonuses, vacation pay, sick pay, other), the withholdings (PDFO,
//!   military levy, other deductions such as alimony, writs, trade union dues and loans, so that
//!   «Утримано, усього» adds up, ст. 30 Закону «Про оплату праці»), the amounts paid by the
//!   separate accrual documents (first-half salary, vacation pay before the vacation), the amount
//!   to pay and the employer's ESV. The grouping of the columns (нараховано — утримано — до
//!   виплати) follows the standard form № П-7 «Розрахунково-платіжна відомість (зведена)» of the
//!   order of Держкомстат of 05.12.2008 № 489. It is printed from the monthly payroll
//!   (`payroll.accrual`, together with the separate accrual documents of the month), the first-half
//!   accrual (`payroll.salary_advance`) and the report `payroll.sheet`;
//! * `payroll.payment_sheet`: «Платіжна відомість» of a salary payment (`payroll.salary_payment`),
//!   with the employees, the amounts and the total in words. A cash payment has the position and a
//!   column to sign for the cash received; a bank transfer to the employees' accounts has the
//!   РНОКПП and the current (card) account IBAN of every employee and the head's approval.

use chrono::NaiveDate;
use engine::prelude::*;
use engine::report::{Params, params_object};
use print::{data, format, words};

use crate::hr::Timeline;
use crate::payroll::calc::ACCRUAL_DOC;
use crate::payroll::documents::interim::ADVANCE_DOC;
use crate::payroll::model::catalogs::accrual_kind::Kinds;
use crate::print::common::{
    Category, docs_of, employees_by_name, gather, month_of, org_block, period_caption,
    position_text, source, terms_on,
};

pub const PAYROLL_SHEET: &str = "payroll.sheet";
const PAYROLL_SHEET_TYP: &str = include_str!("../../../../../templates/payroll_sheet.typ");
/// Number of cells in a row of the payroll sheet (the template merges name and position).
pub const SHEET_COLUMNS: usize = 19;

/// What a payroll sheet is printed for.
struct Scope {
    org: Id,
    to: NaiveDate,
    docs: Vec<Document>,
    only: Option<Id>,
    caption: String,
}

fn scope(ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<(Scope, Option<Document>)> {
    match input {
        PrintInput::Document(doc) => {
            let p = month_of(doc)?;
            let mut caption = period_caption(p.first_day(), p.last_day());
            if doc.doc_type == ADVANCE_DOC {
                caption.push_str(" (перша половина місяця)");
            }
            Ok((
                Scope {
                    org: doc.org,
                    to: p.last_day(),
                    docs: docs_of(ctx, doc)?,
                    only: None,
                    caption,
                },
                Some(doc.clone()),
            ))
        }
        PrintInput::Report { params, .. } => {
            let p = params_object(params)?;
            let org = Params(&p).org()?;
            let (from, to) = Params(&p).range()?;
            Ok((
                Scope {
                    org,
                    to,
                    docs: crate::payroll::reports::common::posted_payrolls(ctx, &org, from, to)?,
                    only: p.get_id("employee")?,
                    caption: period_caption(from, to),
                },
                None,
            ))
        }
        PrintInput::CatalogItem(_) => Err(Error::internal(
            "відомість друкується з документа або звіту",
        )),
    }
}

/// «Розрахунково-платіжна відомість».
pub struct PayrollSheet;

impl PrintForm for PayrollSheet {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(PAYROLL_SHEET, "Розрахунково-платіжна відомість")
            .document(ACCRUAL_DOC)
            .document(ADVANCE_DOC)
            .report("payroll.sheet")
            .default_form()
            .landscape()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let title = "Розрахунково-платіжна відомість";
        let (s, doc) = scope(ctx, input)?;
        let org = ctx.organization(&s.org, s.to)?;
        let kinds = Kinds::load(ctx)?;
        let mut sums = gather(&kinds, &s.docs)?;
        if let Some(only) = s.only {
            sums.retain(|id, _| *id == only);
        }
        if doc.as_ref().is_some_and(|d| d.doc_type == ADVANCE_DOC) {
            // The sheet of the first-half salary pays out that salary itself: it is the amount «до
            // виплати», not a payment made before the settlement.
            for e in sums.values_mut() {
                e.month_to_pay += e.separate_to_pay;
                e.separate_to_pay = Amount::ZERO;
            }
        }
        let employees = employees_by_name(ctx, sums.keys().copied())?;
        let mut rows = Vec::new();
        let mut total = crate::print::common::EmployeeSums::default();
        let mut benefit = Amount::ZERO;
        let blank = |a: Amount| format::amount_or_blank(a);
        for (i, emp) in employees.iter().enumerate() {
            let e = &sums[&emp.id];
            let tl = Timeline::load(ctx, &s.org, emp)?;
            let terms = terms_on(&tl, emp, s.to);
            let (position, _) = position_text(ctx, terms.position.or(emp.position))?;
            benefit += e.get(Category::Benefit);
            for (c, a) in &e.by_category {
                *total.by_category.entry(*c).or_insert(Amount::ZERO) += *a;
            }
            total.worked_days += e.worked_days;
            total.pdfo += e.pdfo;
            total.military_levy += e.military_levy;
            total.deductions.extend(e.deductions.iter().cloned());
            total.esv += e.esv;
            total.separate_to_pay += e.separate_to_pay;
            total.month_to_pay += e.month_to_pay;
            rows.push(vec![
                (i + 1).to_string(),
                emp.code.clone(),
                emp.name.clone(),
                position,
                format::amount(terms.salary),
                if e.worked_days > 0 {
                    e.worked_days.to_string()
                } else {
                    String::new()
                },
                blank(e.get(Category::Basic)),
                blank(e.get(Category::Bonus)),
                blank(e.get(Category::Vacation)),
                blank(e.get(Category::Sick)),
                blank(e.get(Category::Other)),
                format::amount(e.accrued()),
                blank(e.pdfo),
                blank(e.military_levy),
                blank(e.other_deductions()),
                format::amount(e.withheld()),
                blank(e.separate_to_pay),
                format::amount(e.month_to_pay),
                blank(e.esv),
            ]);
        }
        let totals = vec![
            String::new(),
            String::new(),
            "Разом".to_string(),
            format!("працівників: {}", employees.len()),
            String::new(),
            String::new(),
            blank(total.get(Category::Basic)),
            blank(total.get(Category::Bonus)),
            blank(total.get(Category::Vacation)),
            blank(total.get(Category::Sick)),
            blank(total.get(Category::Other)),
            format::amount(total.accrued()),
            format::amount(total.pdfo),
            format::amount(total.military_levy),
            blank(total.other_deductions()),
            format::amount(total.withheld()),
            blank(total.separate_to_pay),
            format::amount(total.month_to_pay),
            format::amount(total.esv),
        ];
        let footnote = if benefit.is_zero() {
            String::new()
        } else {
            format!(
                "ПДФО і військовий збір утримано також з доходу у вигляді додаткового блага (добові понад норму тощо), який не виплачується: {} грн.",
                format::amount(benefit)
            )
        };
        let (frame, number, date, file_name) = match &doc {
            Some(d) => {
                let mut frame = data::document_frame(ctx, d, title);
                frame["landscape"] = json!(true);
                (
                    frame,
                    d.number.clone(),
                    format::date(d.date),
                    data::document_file_name(title, d),
                )
            }
            None => {
                // «Розрахунково-платіжна відомість за період з … по …»: the caption continues
                // the title, report_frame would join them with a comma
                let caption = format!("{title} {}", s.caption);
                (
                    data::report_frame(&caption, "", true),
                    String::new(),
                    format::date(s.to),
                    caption,
                )
            }
        };
        let data = json!({
            "frame": frame,
            "title": title,
            "number": number,
            "date": date,
            "caption": s.caption,
            "org": org_block(&org),
            "rows": rows,
            "totals": totals,
            "toPay": format::amount(total.month_to_pay),
            "words": words::words_uah(total.month_to_pay),
            "footnote": footnote,
            "signatures": [
                data::signature("Затверджую", data::head_position(&org), &org.director_name),
                data::signature("Перевірив", "Головний бухгалтер", &org.accountant_name),
                data::signature("Склав", "Бухгалтер", &engine::kernel::SignatoryName::BLANK),
            ],
        });
        Ok(source(PAYROLL_SHEET_TYP, data, file_name))
    }
}
