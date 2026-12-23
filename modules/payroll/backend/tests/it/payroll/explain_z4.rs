//! Explanations of indexation and deductions (examples 9–10): the traces that the recalculation of
//! `payroll.accrual` stores for the indexation rows and deduction lines, and the traces of
//! recalculating the indexation of past months.

use engine::explain::Lookup;
use engine::prelude::*;
use pretty_assertions::assert_eq;

use super::common::*;

/// The trace stored at `subject` of the current version of a document.
fn trace(t: &TestApp, doc: &Value, subject: &str) -> kernel::trace::Trace {
    let id = doc_id(doc);
    let version = doc["version"].as_i64().expect("version");
    match t.read(|ctx| ctx.explanation(&id, version, subject)) {
        Lookup::Explained { trace, .. } => *trace,
        other => panic!("{subject}: no explanation: {other:?}"),
    }
}

/// The index of the first row of `table` matching `pred`.
fn row_of(doc: &Value, table: &str, pred: impl Fn(&Value) -> bool) -> usize {
    doc["tables"][table]
        .as_array()
        .and_then(|rows| rows.iter().position(pred))
        .unwrap_or_else(|| panic!("no row in {table}: {}", doc["tables"][table]))
}

/// The trace line for the accountant.
fn line(t: &TestApp, trace: &kernel::trace::Trace) -> String {
    let rule = t.read(|ctx| Ok(ctx.app().calc_rule(trace.rule()).cloned()));
    engine::explain::text::line(trace, rule.as_ref())
}

#[test]
fn the_indexation_is_explained_with_its_base_month_and_the_table_of_the_cpi() {
    let mut t = app_on("2026-06-30");
    let org = t.org("ТОВ «Індексація»");
    // No base month of its own, so January 2026 applies, by the budget law.
    let tkach = veteran(&mut t, org, "Ткач Тарас Іванович", "20000");
    let doc = calculate_post(&mut t, org, "2026-06");
    let i = row_of(&doc, "accruals", |r| {
        r["employee"] == json!(tkach) && r["amount"] == "139.78"
    });
    // min(20 000; 3 328) × 4,2 / 100 = 139,776 → 139,78
    let tr = trace(&t, &doc, &format!("field:accruals/{i}/amount"));
    assert_eq!(tr.rule(), "payroll.indexation");
    assert_eq!(tr.result().to_string(), "139.78");
    assert_eq!(
        tr.formula_text(),
        "round2(min(income, subsistenceMin) × growth / hundred)"
    );
    assert!(tr.reason("INDEX_BASE_BUDGET_LAW").is_some());
    assert!(tr.reason("INDEX_THRESHOLD_EXCEEDED").is_some());
    assert!(tr.reason("INDEX_INCOME_CAPPED").is_some());
    // February … April: 101,0; 102,7; 104,2
    assert_eq!(tr.table("cpi").map(|t| t.rows().len()), Some(3));
    assert!(tr.verify().is_ok());
    println!("Indexation:\n{}", tr.to_json());
    println!("Indexation in one line: {}", line(&t, &tr));
}

#[test]
fn a_writ_cut_by_its_limit_is_explained_with_the_net_and_what_is_carried() {
    let mut t = app_on("2026-03-31");
    let org = t.org("ТОВ «Утримання»");
    let tkach = employee(
        &mut t,
        org,
        "Ткач Тарас Іванович",
        "20000",
        json!({"hireDate": "2025-01-01", "indexationBaseMonth": "2026-01"}),
    );
    let creditor = t.catalog(
        "counterparty",
        "ТОВ «Кредитор-Плюс»",
        json!({"kind": "LEGAL", "edrpou": "41000007"}),
    );
    t.post_doc(
        "payroll.deduction_order",
        org,
        "2026-02-10",
        json!({"employee": tkach, "kind": "WRIT", "method": "FIXED", "amount": "5000",
               "recipient": creditor, "startDate": "2026-03-01"}),
        json!({}),
    );
    let doc = calculate_post(&mut t, org, "2026-03");
    let i = row_of(&doc, "deductions", |r| r["kind"] == "WRIT");
    // 20 000 − 3 600 − 1 000 = 15 400; min(5 000; 15 400 × 20 % = 3 080) = 3 080,00
    let tr = trace(&t, &doc, &format!("field:deductions/{i}/withheld"));
    assert_eq!(tr.rule(), "payroll.deduction_limits");
    assert_eq!(tr.result().to_string(), "3080.00");
    assert_eq!(tr.formula_text(), "min(due, round2(net × generalLimit))");
    assert!(tr.reason("DEDUCTION_LIMIT_WRIT").is_some());
    assert!(tr.reason("DEDUCTION_CARRIED").is_some());
    assert_eq!(
        tr.child("net").map(|c| c.result().to_string()),
        Some("15400.00".to_string())
    );
    assert!(tr.verify().is_ok());
    println!("Writ:\n{}", tr.to_json());
    println!("Writ in one line: {}", line(&t, &tr));
}

/// A salary raise from June, ordered in July (back-dated): June becomes the base month, so its
/// indexation is the fixed amount 139,78 − 100,00 = 39,78 instead of the accrued 139,78, and the
/// July fill recalculates it: −100,00 for June. The row's trace is `due − accrued`, with June's
/// indexation as a nested trace.
#[test]
fn the_recalculation_of_the_indexation_of_a_past_month_is_explained() {
    let mut t = app_on("2026-07-31");
    let org = t.org("ТОВ «Перерахунок»");
    let emp = veteran(&mut t, org, "Олійник Ольга Петрівна", "20000");
    let june = calculate_post(&mut t, org, "2026-06");
    assert_eq!(sum_kind(&t, &june, emp, "indexation"), a("139.78"));
    post_hr(
        &mut t,
        "hr.transfer",
        org,
        "2026-07-01",
        json!({"employee": emp, "effectiveDate": "2026-06-01", "salary": "20100",
               "workRate": 1, "indexationRaise": true}),
    );
    let july = calculate_post(&mut t, org, "2026-07");
    let id = doc_id(&july);
    let traces = t.read(|ctx| {
        let doc = ctx.document(&id)?;
        mod_payroll::payroll::explain::indexation::recalculation_traces(ctx, &doc)
    });
    assert_eq!(traces.len(), 1, "{july}");
    let (i, tr) = &traces[0];
    assert_eq!(july["tables"]["accruals"][*i]["actionPeriod"], "2026-06");
    // Due 39,78 − accrued 139,78 = −100,00.
    assert_eq!(tr.result().to_string(), "-100.00");
    assert_eq!(amt(&july["tables"]["accruals"][*i]["amount"]), a("-100.00"));
    assert_eq!(tr.formula_text(), "due − accrued");
    assert_eq!(
        tr.child("due").map(|c| c.result().to_string()),
        Some("39.78".to_string())
    );
    assert!(tr.reason("INDEX_RECALC_PAST_MONTH").is_some());
    assert!(tr.verify().is_ok());
    println!("Recalculation of June:\n{}", tr.to_json());
    println!("Recalculation in one line: {}", line(&t, tr));
}
