//! `hr.dismissal_order` — «Наказ (розпорядження) про припинення трудового договору (контракту)»
//! (типова форма № П-4, наказ Держкомстату України від 05.12.2008 № 489), document `hr.dismissal`:
//! the order, with the cause in the wording of the law, and the calculation of the compensation for
//! unused vacation.

use crate::hr::print::common::data_value;
use engine::prelude::*;
use engine::typed::TypedRow;
use print::{data, format};
use serde::Serialize;

use crate::hr::documents::dismissal::{DismissalBasis, DismissalHeader};
use crate::hr::queries::employment::{Timeline, doc_types};
use crate::payroll::traced;
use crate::payroll::{average_block, exact_daily};
use crate::print::common::{
    accountant_signatures, date_quoted, employee_of, expect_document, form_ref_489, head_signature,
    hryvnias, org_block, person, source, terms_on,
};

pub const DISMISSAL_ORDER: &str = "hr.dismissal_order";

const DISMISSAL_TYP: &str = include_str!("../../../../../templates/dismissal_order.typ");

/// «Звільнення» — типова форма № П-4 з розрахунком компенсації невикористаної відпустки.
pub struct DismissalOrder;

/// The data for the template of the dismissal order (П-4).
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct DismissalOrderData {
    frame: Value,
    form_ref: Value,
    org: Value,
    number: String,
    date: String,
    employee: Value,
    dismissal_date: String,
    reason: String,
    compensation: String,
    severance: String,
    basis: String,
    head: Value,
    calc: Value,
}

/// The calculation of the order: its sections and totals.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct CalcTotals {
    compensation: Value,
    severance: Value,
    totals: Value,
    signatures: Value,
}

impl PrintForm for DismissalOrder {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            DISMISSAL_ORDER,
            "Наказ про припинення трудового договору (П-4)",
        )
        .document(doc_types::DISMISSAL)
        .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, "Наказ про припинення трудового договору")?;
        let title = "Наказ про припинення трудового договору";
        let org = ctx.organization(&doc.org, doc.date)?;
        let emp = employee_of(ctx, doc)?;
        let tl = Timeline::load(ctx, &doc.org, &emp)?;
        // A draft prints too: the fields are read one by one, only the date is required.
        let f = DismissalHeader::F;
        let date = doc.header.read_req(f.dismissal_date)?;
        let terms = terms_on(&tl, &emp, date);
        let days = doc
            .header
            .read(f.unused_vacation_days)?
            // saturate: print: a missing or unreadable value prints as a blank cell (the document
            // was checked when posted)
            .map_or(0, kernel::Days::get);
        // saturate: print: a missing or unreadable value prints as a blank cell (the document
        // was checked when posted)
        let compensation = doc.header.read(f.compensation)?.unwrap_or_default();
        // saturate: print: a missing or unreadable value prints as a blank cell (the document
        // was checked when posted)
        let severance = doc.header.read(f.severance)?.unwrap_or_default();
        let months = doc
            .header
            .read(f.severance_months)?
            // saturate: print: a missing or unreadable value prints as a blank cell (the document
            // was checked when posted)
            .unwrap_or_default()
            .decimal()
            .normalize();
        // The compensation of unused vacation (ст. 83 КЗпП, ст. 24 Закону «Про відпустки») and the
        // severance pay (ст. 44 КЗпП) are separate sections; the totals are of the whole document.
        let compensation_calc = if days > 0 {
            let pay = traced::field(ctx, doc, f.compensation.name())?;
            let mut block = average_block(ctx, doc, &emp, &tl, date, &[pay])?;
            // The unrounded daily average is used, so that the product gives the compensation
            // («728,767123… × 5», not «728,77 × 5» = 3 643,85).
            let daily = exact_daily(ctx, doc, &emp, date)?;
            block["result"] = json!([[
                format!(
                    "Компенсація за {days} {} невикористаної відпустки: {} × {days}",
                    calendar_days(days.unsigned_abs()),
                    engine::format::amount_exact(daily)
                ),
                hryvnias(compensation)
            ]]);
            block
        } else {
            Value::Null
        };
        // п. 3 ст. 36 КЗпП: the severance in minimum wages of the dismissal date
        let min_wages = doc.header.read(f.severance_min_wages)?;
        let severance_calc = if let (true, Some(count), Some(min_wage)) = (
            severance.is_positive(),
            min_wages,
            doc.header.read(f.min_wage)?,
        ) {
            data_value(&CalcSection {
                text: String::new(),
                base_period: String::new(),
                months: Value::Null,
                lines: json!([
                    [
                        format!(
                            "Мінімальна заробітна плата на день звільнення, {}",
                            format::date(date)
                        ),
                        hryvnias(min_wage)
                    ],
                    [
                        format!("Вихідна допомога: {} × {}", format::amount(min_wage), count),
                        hryvnias(severance)
                    ],
                ]),
                norms: "ст. 44 КЗпП (п. 3 ст. 36 — у розмірі мінімальних заробітних плат)"
                    .to_string(),
            })
        } else if severance.is_positive() {
            // saturate: print: a missing or unreadable value prints as a blank cell (the document
            // was checked when posted)
            let monthly = doc.header.read(f.avg_monthly)?.unwrap_or_default();
            // The unrounded average monthly earnings are used, so that the product gives the
            // severance.
            // saturate: print: an absent or unreadable value prints as a blank cell of the form
            // (the document was checked when posted)
            let exact_monthly = exact_monthly(ctx, doc, &emp, date)?.unwrap_or(monthly.decimal());
            let result = json!([
                format!(
                    "Вихідна допомога: {} × {}",
                    engine::format::amount_exact(exact_monthly),
                    format::decimal(months, 0, 2)
                ),
                hryvnias(severance)
            ]);
            match (
                traced::field(ctx, doc, f.avg_monthly.name())?,
                traced::field(ctx, doc, f.severance.name())?,
            ) {
                (Some(m), Some(sev)) => severance_block(ctx, doc, &m, &sev, result),
                _ => data_value(&CalcSection {
                    text: severance_explanation(ctx, doc)?,
                    base_period: "".to_string(),
                    months: Value::Null,
                    lines: json!([
                        [
                            "Середній місячний заробіток (Порядок № 100, п. 2: два календарні місяці перед звільненням)",
                            hryvnias(monthly)
                        ],
                        result,
                    ]),
                    norms: "".to_string(),
                }),
            }
        } else {
            Value::Null
        };
        let calc = if compensation_calc.is_null() && severance_calc.is_null() {
            Value::Null
        } else {
            let accrued: Amount = doc
                .rows(crate::payroll::T_ACCRUALS)
                .iter()
                .map(|r| r.get_amount("amount"))
                .sum::<Result<Amount>>()?;
            data_value(&CalcTotals {
                compensation: compensation_calc,
                severance: severance_calc,
                totals: json!([
                    ["Разом нараховано", hryvnias(accrued)],
                    [
                        "Утримано ПДФО",
                        // saturate: print: a missing or unreadable value prints as a blank cell (the document
                        // was checked when posted)
                        hryvnias(doc.header.read(f.pdfo)?.unwrap_or_default())
                    ],
                    [
                        "Утримано військовий збір",
                        // saturate: print: a missing or unreadable value prints as a blank cell (the document
                        // was checked when posted)
                        hryvnias(doc.header.read(f.military_levy)?.unwrap_or_default())
                    ],
                    [
                        "До виплати",
                        // saturate: print: a missing or unreadable value prints as a blank cell (the document
                        // was checked when posted)
                        hryvnias(doc.header.read(f.to_pay)?.unwrap_or_default())
                    ],
                ]),
                signatures: accountant_signatures(&org),
            })
        };
        // «Вихідна допомога ___ грн ___ коп.» of П-4: the amount the document accrued
        let severance_text = if let (true, Some(count)) = (severance.is_positive(), min_wages) {
            format!(
                "{} ({} × мінімальна заробітна плата)",
                hryvnias(severance),
                count
            )
        } else if severance.is_positive() {
            format!(
                "{} ({} × середній місячний заробіток)",
                hryvnias(severance),
                format::decimal(months, 0, 2)
            )
        } else {
            String::new()
        };
        let compensation_text = if days > 0 {
            format!(
                "за {days} {} невикористаної щорічної відпустки",
                calendar_days(days.unsigned_abs())
            )
        } else {
            "невикористаної щорічної відпустки немає".to_string()
        };
        let (cause, basis) = dismissal_cause(
            doc.header.read(f.basis_code)?,
            // saturate: print: a missing or unreadable value prints as a blank cell (the document
            // was checked when posted)
            &doc.header.read(f.reason)?.unwrap_or_default(),
            &doc.comment,
        );
        let data = data_value(&DismissalOrderData {
            frame: data::document_frame(ctx, doc, title),
            form_ref: form_ref_489("П-4"),
            org: org_block(&org),
            number: doc.number.clone(),
            date: format::date(doc.date),
            employee: person(ctx, &emp, &terms)?,
            dismissal_date: date_quoted(date),
            reason: cause,
            compensation: compensation_text,
            severance: severance_text,
            basis,
            head: head_signature(&org),
            calc,
        });
        Ok(source(
            DISMISSAL_TYP,
            data,
            data::document_file_name(title, doc),
        ))
    }
}

/// The unrounded average monthly earnings for the severance pay, from the stored trace of
/// `severance` of the printed version (its nested `monthly`), else of `avgMonthly`. A version
/// without them is computed again if the result still gives the document's average monthly earnings
/// (`None` otherwise).
fn exact_monthly(
    ctx: &PrintCtx<'_>,
    doc: &Document,
    emp: &crate::hr::model::catalogs::employee::Employee,
    date: chrono::NaiveDate,
) -> Result<Option<Decimal>> {
    let f = DismissalHeader::F;
    if let Some(sev) = traced::field(ctx, doc, f.severance.name())?
        && sev.child("monthly").is_some()
    {
        return Ok(Some(
            crate::payroll::explain_average::severance_line(&sev).0,
        ));
    }
    if let Some(m) = traced::field(ctx, doc, f.avg_monthly.name())?
        .as_ref()
        .and_then(traced::unrounded)
    {
        return Ok(Some(m));
    }
    let reads: &ReadCtx<'_> = ctx;
    let (avg, monthly) = crate::hr::documents::common::preview_inputs(reads, doc, emp, |i| {
        i.order_100_other(reads, date)
            .map(|(avg, monthly)| (avg.preliminary(), monthly))
    })?;
    let exact = avg.monthly_t(&mut kernel::trace::Calc::off()).decimal();
    let stored = doc.header.read(f.avg_monthly)?;
    Ok((stored == Some(monthly) && Amount::new(exact) == monthly).then_some(exact))
}

/// A section of the order's calculation (the compensation for unused vacation, the severance pay).
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct CalcSection {
    text: String,
    base_period: String,
    months: Value,
    lines: Value,
    norms: String,
}

/// The calculation of the severance pay from the stored traces of the printed version: the two
/// months of the average (`avgMonthly` with its nested daily average), the average monthly earnings
/// and the severance (`severance`), with the norms of the rules.
fn severance_block(
    ctx: &PrintCtx<'_>,
    doc: &Document,
    monthly: &kernel::trace::Trace,
    severance: &kernel::trace::Trace,
    result: Value,
) -> Value {
    let app = ctx.app();
    // saturate: print: a missing or unreadable value prints as a blank cell (the document
    // was checked when posted)
    let shown = format::amount(Amount::new(monthly.result().decimal().unwrap_or_default()));
    let mut norms = vec![monthly, severance];
    let (base, months, mut lines, text) = match monthly.child("average") {
        Some(avg) => {
            norms.push(avg);
            let lines = if let Value::Array(l) = traced::average_lines(app, avg) {
                l
            } else {
                Vec::new()
            };
            (
                traced::base_period(avg),
                // saturate: print: a missing or unreadable value prints as a blank cell (the document
                // was checked when posted)
                traced::months_table(app, avg).unwrap_or(Value::Null),
                lines,
                traced::reasons_note(app, avg),
            )
        }
        None => (String::new(), Value::Null, Vec::new(), String::new()),
    };
    lines.push(json!([
        format!(
            "Середній місячний заробіток (Порядок № 100, п. 2, 8: два календарні місяці перед звільненням): {}",
            traced::formula_only(app, monthly)
        ),
        format!("{shown} грн")
    ]));
    lines.push(result);
    data_value(&CalcSection {
        text,
        base_period: base,
        months,
        lines: json!(lines),
        norms: traced::norms_text(app, &norms, doc.date),
    })
}

fn calendar_days(n: u64) -> &'static str {
    print::words::plural(
        n,
        ["календарний день", "календарні дні", "календарних днів"],
    )
}

/// How the document computed the average monthly earnings for the severance: the explanation of the
/// average in the note of its accrual row (`Вихідна допомога: …; <average>`), as the document wrote
/// it. The print does not recompute it.
fn severance_explanation(ctx: &PrintCtx<'_>, doc: &Document) -> Result<String> {
    let kinds = crate::payroll::Kinds::load(ctx)?;
    let severance = kinds.by_code(crate::payroll::kind_codes::SEVERANCE)?;
    let f = crate::payroll::InterimAccrualLine::F;
    for r in doc.rows(crate::payroll::T_ACCRUALS) {
        if r.read(f.kind)?.map(|k| k.id()) == Some(severance.id) {
            let note = r.read_or_default(f.note)?;
            return Ok(match note.split_once("; ") {
                Some((_, avg)) => avg.to_string(),
                None => String::new(),
            });
        }
    }
    Ok(String::new())
}

/// «Причина та підстава звільнення» of П-4: for a ground from the list, the wording of the law with
/// the article (the same text as Д5 графа 17); otherwise the free text of the order. For a listed
/// ground the free text names the basis document (заява, службова записка) and goes into «Підстава»
/// together with the comment.
fn dismissal_cause(code: Option<DismissalBasis>, reason: &str, comment: &str) -> (String, String) {
    let reason = reason.trim();
    let comment = comment.trim();
    let join = |a: &str, b: &str| match (a.is_empty(), b.is_empty()) {
        (true, _) => b.to_string(),
        (_, true) => a.to_string(),
        _ => format!("{a}; {b}"),
    };
    match code.and_then(crate::payroll::termination_text) {
        Some(t) => (capitalize(t), join(reason, comment)),
        None => (reason.to_string(), comment.to_string()),
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod dismissal_tests {
    use super::*;

    #[test]
    fn the_cause_is_the_wording_of_the_law_for_a_listed_ground() {
        assert_eq!(
            dismissal_cause(
                Some(DismissalBasis::Art38),
                "Заява працівника від 06.11.2026",
                ""
            ),
            (
                "За власним бажанням, частина перша статті 38 Кодексу законів про працю України"
                    .to_string(),
                "Заява працівника від 06.11.2026".to_string()
            )
        );
        assert_eq!(
            dismissal_cause(None, "За власним бажанням, ст. 38 КЗпП України", "Заява"),
            (
                "За власним бажанням, ст. 38 КЗпП України".to_string(),
                "Заява".to_string()
            )
        );
        assert_eq!(
            dismissal_cause(
                Some(DismissalBasis::Art36P1),
                "Угода від 01.11.2026",
                "Службова записка"
            )
            .1,
            "Угода від 01.11.2026; Службова записка"
        );
    }
}
