//! Explanations of time-based pay and of the filled payroll values (the time-based pay example):
//! the salary for the worked days (`RECALC`); the worked days, the norm and the salary that the
//! fill sets (`FILL`); how the filled traces live from version to version (carried over for
//! employees whose rows did not change, `NOT_REPRODUCED` for a value the accountant changed); and
//! the cost of saving a payroll of 100 employees.

use std::time::{Duration, Instant};

use engine::explain::{Lookup, Origin, SetState};
use engine::prelude::*;
use pretty_assertions::assert_eq;

use super::common::*;

/// What the current version of a document says about `subject`.
fn lookup(t: &TestApp, doc: &Value, subject: &str) -> Lookup {
    let id = doc_id(doc);
    let version = doc["version"].as_i64().expect("version");
    t.read(|ctx| ctx.explanation(&id, version, subject))
}

/// The trace of an explained subject.
fn trace(t: &TestApp, doc: &Value, subject: &str) -> (Origin, kernel::trace::Trace) {
    match lookup(t, doc, subject) {
        Lookup::Explained { item, trace, .. } => (item.origin, *trace),
        other => panic!("{subject}: no explanation: {other:?}"),
    }
}

/// The index of the first accrual row of an employee.
fn row_of(doc: &Value, emp: Id) -> usize {
    doc["tables"]["accruals"]
        .as_array()
        .and_then(|rows| rows.iter().position(|r| r["employee"] == json!(emp)))
        .expect("an accrual row")
}

fn get(t: &mut TestApp, doc: &Value) -> Value {
    t.ok("doc.get", json!({"id": doc["id"]}))
}

/// Example 6 of the design: March 2026 has 22 working days; Ткач (22 000,00) is on vacation
/// 02.03–10.03 (7 working days): 22 000 × 1 × 15 / 22 = 15 000,00.
fn march_with_vacation() -> (TestApp, Id, Id, Id) {
    let mut t = app_on("2026-03-31");
    let org = t.org("ТОВ «Оклад»");
    let tkach = veteran(&mut t, org, "Ткач Тарас Іванович", "22000");
    let melnyk = veteran(&mut t, org, "Мельник Оксана Іванівна", "15000");
    vacation(&mut t, org, tkach, "2026-03-02", "2026-03-10");
    (t, org, tkach, melnyk)
}

#[test]
fn the_salary_by_days_and_the_filled_days_are_explained() {
    let (mut t, org, tkach, _) = march_with_vacation();
    let doc = t.ok(
        "payroll.calculate",
        json!({"org": org, "period": "2026-03"}),
    );
    let i = row_of(&doc, tkach);
    assert_eq!(doc["tables"]["accruals"][i]["amount"], json!("15000.00"));
    // The amount: the recalculation, from the cells of the row.
    let (origin, amount) = trace(&t, &doc, &format!("field:accruals/{i}/amount"));
    assert_eq!(origin, Origin::Recalc);
    assert_eq!(amount.rule(), "payroll.salary_by_days");
    assert_eq!(amount.result().to_string(), "15000.00");
    assert_eq!(
        amount.formula_text(),
        "round2(salary × workRate × days / normDays)"
    );
    println!("Salary by days:\n{}", amount.to_json());
    // The worked days: the fill, the calendar minus the vacation.
    let (origin, days) = trace(&t, &doc, &format!("field:accruals/{i}/days"));
    assert_eq!(origin, Origin::Fill);
    assert_eq!(days.rule(), "payroll.worked_days");
    assert_eq!(days.result().to_string(), "15");
    assert_eq!(days.formula_text(), "workingDays − absentDays");
    println!("Worked days:\n{}", days.to_json());
    let (_, norm) = trace(&t, &doc, &format!("field:accruals/{i}/normDays"));
    assert_eq!(norm.result().to_string(), "22");
    let (_, base) = trace(&t, &doc, &format!("field:accruals/{i}/base"));
    assert_eq!(base.rule(), "payroll.salary_by_days");
    assert_eq!(base.result().to_string(), "22000.00");
    let rule = t.read(|ctx| Ok(ctx.app().calc_rule("payroll.worked_days").cloned()));
    println!(
        "Worked days in one line: {}",
        engine::explain::text::line(&days, rule.as_ref())
    );
}

/// The life of the filled traces: fill → save → change one employee → save → post → unpost → post.
/// The second save refills only the employee whose rows changed; the other keeps the trace of the
/// first version, although his data changed in between (a second vacation that a new fill would
/// count).
#[test]
fn the_filled_traces_live_from_version_to_version() {
    let (mut t, org, tkach, melnyk) = march_with_vacation();
    let v1 = t.ok(
        "payroll.calculate",
        json!({"org": org, "period": "2026-03"}),
    );
    let (k, m) = (row_of(&v1, tkach), row_of(&v1, melnyk));
    let tkach_days = format!("field:accruals/{k}/days");
    let melnyk_days = format!("field:accruals/{m}/days");
    let (_, first) = trace(&t, &v1, &tkach_days);
    assert_eq!(first.result().to_string(), "15");
    // The data of Ткач change after the save: another vacation 23.03–24.03 (2 working days).
    vacation(&mut t, org, tkach, "2026-03-23", "2026-03-24");
    // The accountant changes the days of Мельник by hand: 22 → 20.
    let mut body = v1.clone();
    body["tables"]["accruals"][m]["days"] = json!(20);
    let v2 = t.ok("doc.save", json!({"doc": body, "post": false}));
    assert_eq!(v2["version"], json!(2));
    // 15 000 × 20 / 22 = 13 636,36: the recalculation explains the new amount
    assert_eq!(v2["tables"]["accruals"][m]["amount"], json!("13636.36"));
    let (_, amount) = trace(&t, &v2, &format!("field:accruals/{m}/amount"));
    assert_eq!(amount.result().to_string(), "13636.36");
    // The changed value: not reproduced, with the number of the fill.
    match lookup(&t, &v2, &melnyk_days) {
        Lookup::NotReproduced { item, .. } => {
            assert_eq!(item.origin, Origin::Fill);
            assert_eq!(item.rule, "payroll.worked_days");
            assert_eq!(item.result.to_string(), "22");
            println!(
                "NOT_REPRODUCED:\n{}",
                serde_json::to_string_pretty(&item).unwrap()
            );
        }
        other => panic!("{melnyk_days}: {other:?}"),
    }
    // Ткач was not filled again: the trace of version 1 (a new fill would give 13 days)
    let (origin, carried) = trace(&t, &v2, &tkach_days);
    assert_eq!(origin, Origin::Fill);
    assert_eq!(carried, first);
    // Posting, unposting and posting again carry the set of version 2.
    let id = doc_id(&v2);
    t.ok("doc.post", json!({"id": id}));
    t.ok("doc.unpost", json!({"id": id}));
    t.ok("doc.post", json!({"id": id}));
    let v5 = get(&mut t, &v2);
    assert_eq!(v5["version"], json!(5));
    let sets = t.read(|ctx| ctx.explanation_sets(&id));
    let states: Vec<(i64, SetState, i64)> = sets
        .iter()
        .map(|s| (s.version, s.state, s.calc_version))
        .collect();
    assert_eq!(
        states,
        vec![
            (1, SetState::Computed, 1),
            (2, SetState::Computed, 2),
            (3, SetState::Carried, 2),
            (4, SetState::Carried, 2),
            (5, SetState::Carried, 2),
        ]
    );
    assert!(matches!(
        lookup(&t, &v5, &melnyk_days),
        Lookup::NotReproduced { .. }
    ));
    assert_eq!(trace(&t, &v5, &tkach_days).1, first);
    // Saving the same body again: the filled table did not change, so the set is carried over
    // whole.
    let v6 = t.ok("doc.save", json!({"doc": v5, "post": false}));
    let set = t
        .read(|ctx| ctx.explanation_set(&id, v6["version"].as_i64().unwrap()))
        .expect("a set");
    assert_eq!((set.state, set.calc_version), (SetState::Carried, 2));
    // The accountant returns the 22 days: Мельник is filled again and explained.
    let mut body = v6.clone();
    body["tables"]["accruals"][m]["days"] = json!(22);
    let v7 = t.ok("doc.save", json!({"doc": body, "post": false}));
    let (_, again) = trace(&t, &v7, &melnyk_days);
    assert_eq!(again.result().to_string(), "22");
    assert_eq!(trace(&t, &v7, &tkach_days).1, first);
}

/// A filled row the accountant moved (a manual row inserted above it) keeps its trace at the new
/// place; a manual row has no filled trace.
#[test]
fn a_moved_row_keeps_its_filled_trace() {
    let (mut t, org, tkach, melnyk) = march_with_vacation();
    let v1 = t.ok(
        "payroll.calculate",
        json!({"org": org, "period": "2026-03"}),
    );
    let m = row_of(&v1, melnyk);
    let (_, before) = trace(&t, &v1, &format!("field:accruals/{m}/days"));
    let mut body = v1.clone();
    let bonus = json!({"employee": tkach, "kind": kind(&t, "bonus"), "actionPeriod": "2026-03",
        "amount": "1000.00", "days": 0});
    body["tables"]["accruals"]
        .as_array_mut()
        .unwrap()
        .insert(0, bonus);
    let v2 = t.ok("doc.save", json!({"doc": body, "post": false}));
    let m2 = row_of(&v2, melnyk);
    assert_ne!(m, m2);
    let (_, after) = trace(&t, &v2, &format!("field:accruals/{m2}/days"));
    assert_eq!(after, before);
    let b = v2["tables"]["accruals"]
        .as_array()
        .unwrap()
        .iter()
        .position(|r| r["amount"] == json!("1000.00"))
        .unwrap();
    assert!(matches!(
        lookup(&t, &v2, &format!("field:accruals/{b}/days")),
        Lookup::NotCalculated { .. }
    ));
}

/// Measures the cost of saving a payroll of 100 employees with explained filled values:
/// `payroll.calculate` (the fill and the save, which fills every employee again for the traces), a
/// save of the same body (the filled table did not change, so nothing is refilled) and a save with
/// one employee's days changed (only that employee is refilled). Debug build; run by hand:
/// `cargo test -p mod-payroll --test it -- --ignored --nocapture the_cost_of_explaining`.
#[test]
#[ignore = "a measure, run by hand"]
fn the_cost_of_explaining_the_fill_of_100_employees() {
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
    let ms = |v: &[Duration]| -> String {
        let list: Vec<String> = v
            .iter()
            .map(|d| format!("{:.1}", d.as_secs_f64() * 1000.0))
            .collect();
        let min = v.iter().min().map_or(0.0, |d| d.as_secs_f64() * 1000.0);
        format!("{} (min {min:.1}) ms", list.join(", "))
    };
    let (mut calculate, mut resave, mut one) = (Vec::new(), Vec::new(), Vec::new());
    let mut doc = Value::Null;
    for _ in 0..3 {
        let started = Instant::now();
        doc = t.ok(
            "payroll.calculate",
            json!({"org": org, "period": "2026-03", "post": false}),
        );
        calculate.push(started.elapsed());
    }
    for _ in 0..3 {
        let started = Instant::now();
        doc = t.ok("doc.save", json!({"doc": doc.clone(), "post": false}));
        resave.push(started.elapsed());
    }
    for n in 0..3 {
        let mut body = doc.clone();
        body["tables"]["accruals"][0]["days"] = json!(20 - n);
        let started = Instant::now();
        doc = t.ok("doc.save", json!({"doc": body, "post": false}));
        one.push(started.elapsed());
    }
    let id = doc_id(&doc);
    let set = t
        .read(|ctx| ctx.explanation_set(&id, doc["version"].as_i64().unwrap()))
        .expect("a set");
    let items = t.read(|ctx| ctx.explanation_items(&set));
    let fill = items.iter().filter(|i| i.origin == Origin::Fill).count();
    println!(
        "payroll.calculate, 100 employees ({} subjects, {fill} filled): {}",
        items.len(),
        ms(&calculate)
    );
    println!("doc.save of the same body: {}", ms(&resave));
    println!(
        "doc.save with the days of one employee changed: {}",
        ms(&one)
    );
    assert!(fill >= 300, "{fill}");
}
