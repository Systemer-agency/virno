//! `hr.dismissal_amounts_notice` — «Повідомлення про нараховані суми, належні працівникові при
//! звільненні», document `hr.dismissal`.
//!
//! ч. 1 ст. 116 КЗпП: all sums due are paid on the day of dismissal, and the employer informs the
//! employee in writing of the sums accrued «в день їх виплати»; ст. 47 КЗпП: on the day of
//! dismissal the employer makes the settlement. It has no standard form and is marked
//! «(перевірити)».
//!
//! The sums: the accruals of the dismissal order (compensation for unused vacation, severance pay)
//! and, if the monthly payroll of the month of dismissal is posted, the employee's accruals from it
//! (salary for the days worked), each kind with its period, days and amount; then the withholdings
//! (PDFO, military levy, other deductions) and the amount to pay.

use crate::hr::print::common::data_value;
use engine::prelude::*;
use engine::typed::TypedRow;
use print::data::{self, Align, Col, Table};
use print::format;
use serde::Serialize;

use crate::hr::documents::dismissal::DismissalHeader;
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::print::common::{executor, position_on, unverified};
use crate::hr::queries::employment::doc_types;
use crate::payroll::Kinds;
use crate::payroll::traced;
use crate::payroll::{ACCRUAL_DOC, T_ACCRUALS, doc_period};
use crate::print::common::{
    Category, date_quoted, expect_document, gather, head_signature, hryvnias, org_block, source,
};

pub const DISMISSAL_AMOUNTS_NOTICE: &str = "hr.dismissal_amounts_notice";

const TEMPLATE: &str = include_str!("../../../../../templates/dismissal_amounts_notice.typ");

/// Posted monthly payrolls of the month.
fn monthly_payrolls(ctx: &ReadCtx<'_>, org: &Id, p: Period) -> Result<Vec<Document>> {
    if ctx.app().document_meta(ACCRUAL_DOC).is_none() {
        return Ok(Vec::new());
    }
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![ACCRUAL_DOC.to_string()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    let mut out = Vec::new();
    for d in docs {
        if doc_period(&d)?.unwrap_or_else(|| Period::of(d.date)) == p {
            out.push(d);
        }
    }
    Ok(out)
}

/// «Повідомлення про нараховані суми, належні при звільненні».
pub struct DismissalAmountsNotice;

/// The data for the template of the notice of amounts due on dismissal (ст. 116 КЗпП).
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct DismissalAmountsData {
    frame: Value,
    org: Value,
    number: String,
    date: String,
    subtitle: String,
    employee: NoticeEmployee,
    intro: String,
    table: Value,
    formulas: Vec<String>,
    withheld: Vec<Value>,
    to_pay: Value,
    payroll_note: String,
    pay_day: String,
    head: Value,
    signatures: [Value; 2],
}

/// The `employee` of [`DismissalAmountsData`].
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct NoticeEmployee {
    name: String,
    tab_number: String,
    position: String,
}

impl PrintForm for DismissalAmountsNotice {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            DISMISSAL_AMOUNTS_NOTICE,
            "Повідомлення про нараховані суми при звільненні",
        )
        .document(doc_types::DISMISSAL)
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, "Повідомлення про нараховані суми при звільненні")?;
        let title = "Повідомлення про нараховані суми при звільненні";
        let org = ctx.organization(&doc.org, doc.date)?;
        let f = DismissalHeader::F;
        let emp = Employee::load(ctx, &doc.header.read_req(f.employee)?.id())?;
        let date = doc.header.read_req(f.dismissal_date)?;
        let month = Period::of(date);
        let payrolls = monthly_payrolls(ctx, &doc.org, month)?;
        let mut docs = vec![doc.clone()];
        docs.extend(payrolls.iter().cloned());
        let kinds = Kinds::load(ctx)?;
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        let sums = gather(&kinds, &docs)?.remove(&emp.id).unwrap_or_default();
        let mut t = Table::new(vec![
            Col::fixed("№ з/п", 9, Align::Center),
            Col::text("Вид виплати", 4),
            Col::text("Період", 2),
            Col::fixed("Днів", 12, Align::Right),
            Col::fixed("Сума, грн", 26, Align::Right),
        ])
        .size(80);
        let mut n = 0;
        let mut accrued = Amount::ZERO;
        // The calculation of each sum in one line, from the stored explanations of the documents.
        let by_id: std::collections::BTreeMap<Id, &Document> =
            docs.iter().map(|d| (d.id, d)).collect();
        let mut formulas = Vec::new();
        for l in sums
            .lines
            .iter()
            .filter(|l| l.category != Category::Benefit)
        {
            n += 1;
            accrued += l.amount;
            let f = traced::rows_formula(ctx, &by_id, &l.rows, T_ACCRUALS, "amount")?;
            if !f.is_empty() {
                formulas.push(format!("{n}. {}: {f}", l.kind_name));
            }
            let period = match (l.from, l.to) {
                (Some(a), Some(b)) => format::date_range(a, b),
                _ => format::period(l.action),
            };
            t.row(vec![
                n.to_string(),
                l.kind_name.clone(),
                period,
                if l.days == 0 {
                    String::new()
                } else {
                    l.days.to_string()
                },
                format::amount(l.amount),
            ]);
        }
        t.bold_row(vec![
            String::new(),
            "Усього нараховано".into(),
            String::new(),
            String::new(),
            format::amount(accrued),
        ]);
        t.fit_width(data::PORTRAIT_WIDTH_MM);
        let mut withheld = vec![
            json!(["Податок на доходи фізичних осіб", hryvnias(sums.pdfo)]),
            json!(["Військовий збір", hryvnias(sums.military_levy)]),
        ];
        // ст. 110 КЗпП: every deduction is shown with its basis.
        for (k, (_, amount)) in sums.deductions.iter().enumerate() {
            let label = crate::payroll::deduction_label(ctx, &by_id, &sums, k)?;
            withheld.push(json!([label, hryvnias(*amount)]));
        }
        let payroll_note = if payrolls.is_empty() {
            format!(
                "Заробітну плату за відпрацьований час {} буде нараховано відомістю за місяць; про її суму працівника буде повідомлено додатково.",
                format::period(month)
            )
        } else {
            String::new()
        };
        let data = data_value(&DismissalAmountsData {
            frame: data::document_frame(ctx, doc, title),
            org: org_block(&org),
            number: doc.number.clone(),
            date: format::date(date),
            subtitle: unverified("Довільна форма (ст. 116 КЗпП)"),
            employee: NoticeEmployee {
                name: emp.name.clone(),
                tab_number: emp.code.clone(),
                position: position_on(ctx, &doc.org, &emp, date)?,
            },
            intro: format!(
                "Відповідно до статті 116 Кодексу законів про працю України повідомляємо про суми, нараховані Вам при звільненні {} (наказ № {} від {}):",
                date_quoted(date),
                doc.number,
                format::date(doc.date)
            ),
            table: t.to_json(),
            formulas,
            withheld,
            to_pay: json!([["До виплати", hryvnias(sums.to_pay())]]),
            payroll_note,
            pay_day: format!(
                "Виплата всіх сум, що належать працівникові, провадиться в день звільнення {} (ст. 47, 116 КЗпП України).",
                format::date(date)
            ),
            head: head_signature(&org),
            signatures: [
                data::signature(
                    "Головний бухгалтер",
                    "Головний бухгалтер",
                    &org.accountant_name,
                ),
                executor(ctx, "Виконавець"),
            ],
        });
        Ok(source(TEMPLATE, data, data::document_file_name(title, doc)))
    }
}
