//! Explanations of the payroll taxes (examples 1–5): the traces the recalculation of
//! `payroll.accrual` stores for the PSP, PDFO, the military levy, ESV and the net, and the cost of
//! storing them.

use std::time::{Duration, Instant};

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

/// The index of an employee's row in the table `taxes`.
fn tax_row(doc: &Value, emp: Id) -> usize {
    doc["tables"]["taxes"]
        .as_array()
        .and_then(|rows| rows.iter().position(|r| r["employee"] == json!(emp)))
        .expect("a taxes row")
}

#[test]
fn the_taxes_of_a_payroll_are_explained_by_their_traces() {
    let mut t = app_on("2026-03-31");
    let org = t.org("ТОВ «Пояснення»");
    // 0,5 ставки, 9 000 → 4 500,00 з заявою на ПСП; 20 000,00 з заявою (дохід понад межу)
    let melnyk = employee(
        &mut t,
        org,
        "Мельник Оксана Іванівна",
        "9000",
        json!({"hireDate": "2025-01-01", "workRate": 0.5, "partTime": true, "psp": true}),
    );
    let tkach = employee(
        &mut t,
        org,
        "Ткач Тарас Іванович",
        "20000",
        json!({"hireDate": "2025-01-01", "psp": true}),
    );
    let doc = calculate_post(&mut t, org, "2026-03");
    let m = tax_row(&doc, melnyk);
    let k = tax_row(&doc, tkach);
    // (4 500 − 1 664) × 18 % = 510,48; the PSP is a nested trace
    let pdfo = trace(&t, &doc, &format!("field:taxes/{m}/pdfo"));
    assert_eq!(pdfo.rule(), "payroll.pdfo");
    assert_eq!(pdfo.result().to_string(), "510.48");
    assert_eq!(pdfo.formula_text(), "round2((income − psp) × rate)");
    assert_eq!(pdfo.child("psp").map(|c| c.rule()), Some("payroll.psp"));
    assert!(pdfo.verify().is_ok());
    println!("PDFO with the PSP:\n{}", pdfo.to_json());
    // 20 000 × 18 % = 3 600,00, the benefit refused by the limit
    let pdfo = trace(&t, &doc, &format!("field:taxes/{k}/pdfo"));
    assert_eq!(pdfo.result().to_string(), "3600.00");
    assert!(pdfo.reason("PSP_INCOME_OVER_LIMIT").is_some());
    // 20 000 × 5 % = 1 000,00 on the base of `payroll.income_bases`
    let ml = trace(&t, &doc, &format!("field:taxes/{k}/militaryLevy"));
    assert_eq!(ml.result().to_string(), "1000.00");
    assert_eq!(
        ml.child("base").map(|c| c.rule()),
        Some("payroll.income_bases")
    );
    println!("Military levy:\n{}", ml.to_json());
    // 4 500 − 510,48 − 225,00 = 3 764,52
    let net = trace(&t, &doc, &format!("field:taxes/{m}/toPay"));
    assert_eq!(net.result().to_string(), "3764.52");
    // ESV: the minimum base 8 647 × 22 % = 1 902,34 with its reason
    let esv_row = doc["tables"]["esv"]
        .as_array()
        .and_then(|rows| rows.iter().position(|r| r["employee"] == json!(melnyk)))
        .expect("an ESV row");
    let esv = trace(&t, &doc, &format!("field:esv/{esv_row}/esv"));
    assert_eq!(esv.result().to_string(), "1902.34");
    assert!(esv.reason("ESV_MIN_BASE_APPLIED").is_some());
    println!("ESV with the minimum base:\n{}", esv.to_json());
    // The trace line for the accountant.
    let rule = t.read(|ctx| Ok(ctx.app().calc_rule("payroll.esv").cloned()));
    println!(
        "ESV in one line: {}",
        engine::explain::text::line(&esv, rule.as_ref())
    );
}

#[test]
fn the_traces_are_built_only_on_saving() {
    // `payroll.preview` computes the same document and stores nothing
    let mut t = app_on("2026-03-31");
    let org = t.org("ТОВ «Перегляд»");
    veteran(&mut t, org, "Іваненко Іван Іванович", "20000");
    let preview = calculate(&mut t, org, "2026-03");
    assert_eq!(taxes_rows(&preview), 1);
    let sets = t.read(|ctx| ctx.all_explanation_sets());
    assert!(sets.is_empty(), "{sets:?}");
}

fn taxes_rows(doc: &Value) -> usize {
    doc["tables"]["taxes"].as_array().map_or(0, Vec::len)
}

/// Measures the cost of saving a payroll of 100 employees: the fill and the save of
/// `payroll.calculate`, then a save of the same body again. It is a debug build on a machine shared
/// with other builds, so the numbers are only a guide. Run by hand:
/// `cargo test -p mod-payroll --test it -- --ignored --nocapture the_cost_of_saving`.
#[test]
#[ignore = "a measure, run by hand"]
fn the_cost_of_saving_a_payroll_of_100_employees() {
    let mut t = app();
    let org = t.org("ТОВ «Сто працівників»");
    for i in 0..100 {
        let salary = format!("{}", 7000 + i * 250);
        let extra = match i % 4 {
            0 => json!({"hireDate": "2025-01-01", "psp": true}),
            1 => json!({"hireDate": "2025-01-01", "workRate": 0.5, "partTime": true}),
            2 => json!({"hireDate": "2025-01-01", "employmentType": "EXTERNAL_COMBO"}),
            _ => json!({"hireDate": "2025-01-01"}),
        };
        employee(
            &mut t,
            org,
            &format!("Працівник {i:03} Тест"),
            &salary,
            extra,
        );
    }
    let timed = |t: &mut TestApp, f: &mut dyn FnMut(&mut TestApp) -> Value| {
        let started = Instant::now();
        let v = f(t);
        (started.elapsed(), v)
    };
    let mut calculate = Vec::new();
    let mut resave = Vec::new();
    let mut doc = Value::Null;
    for _ in 0..3 {
        let (d, v) = timed(&mut t, &mut |t| {
            t.ok(
                "payroll.calculate",
                json!({"org": org, "period": "2026-03", "post": false}),
            )
        });
        calculate.push(d);
        doc = v;
    }
    for _ in 0..3 {
        let body = doc.clone();
        let (d, v) = timed(&mut t, &mut |t| {
            t.ok("doc.save", json!({"doc": body.clone(), "post": false}))
        });
        resave.push(d);
        doc = v;
    }
    let ms = |v: &[Duration]| -> String {
        let list: Vec<String> = v
            .iter()
            .map(|d| format!("{:.1}", d.as_secs_f64() * 1000.0))
            .collect();
        let min = v.iter().min().map_or(0.0, |d| d.as_secs_f64() * 1000.0);
        format!("{} (min {min:.1}) ms", list.join(", "))
    };
    let rows = doc["tables"]["taxes"].as_array().map_or(0, Vec::len);
    println!(
        "payroll.calculate, 100 employees ({rows} tax rows): {}",
        ms(&calculate)
    );
    println!("doc.save of the same body: {}", ms(&resave));
    assert_eq!(rows, 100);
}
