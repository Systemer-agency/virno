//! Choice predicates of the payroll module on fixture data: who works on a date or in a month, and
//! which civil-law contracts are in force.

use std::collections::HashSet;

use mod_payroll::hr::model::choice::{
    CONTRACT_ACTIVE_ON, EMPLOYED_IN, EMPLOYED_ON, NOT_EMPLOYED_ON,
};

use engine::prelude::*;

use super::common::*;

/// Employees: `worker` since 2025-01-01, `left` hired 2025-01-01 and dismissed on
/// 2026-02-27 (the last working day), `newcomer` with no employment.
fn staff(t: &mut TestApp) -> (Id, Id, Id, Id) {
    let org = t.org("ТОВ «Вибір»");
    let worker = veteran(t, org, "Працюючий П.", "20000");
    let left = veteran(t, org, "Звільнений З.", "20000");
    t.post_doc(
        "hr.dismissal",
        org,
        "2026-02-27",
        json!({"employee": left, "dismissalDate": "2026-02-27"}),
        json!({}),
    );
    let newcomer = employee(t, org, "Новий Н.", "20000", json!({}));
    (org, worker, left, newcomer)
}

fn eval(t: &TestApp, p: ChoicePredicate, org: Id, arg: Value) -> HashSet<Id> {
    t.read(|ctx| (p.eval)(ctx, &org, &arg, None))
}

#[test]
fn employed_on_a_date_follows_the_hire_and_the_dismissal() {
    let mut t = app();
    let (org, worker, left, newcomer) = staff(&mut t);
    let feb = eval(&t, EMPLOYED_ON, org, json!("2026-02-27"));
    assert!(feb.contains(&worker) && feb.contains(&left));
    assert!(!feb.contains(&newcomer));
    let mar = eval(&t, EMPLOYED_ON, org, json!("2026-03-02"));
    assert_eq!(mar, HashSet::from([worker]));
    let free = eval(&t, NOT_EMPLOYED_ON, org, json!("2026-03-02"));
    assert_eq!(free, HashSet::from([left, newcomer]));
    // With no date, nobody is selected (the engine skips the condition when the source is blank).
    assert!(eval(&t, EMPLOYED_ON, org, Value::Null).is_empty());
}

#[test]
fn employed_in_a_month_takes_one_working_day() {
    let mut t = app();
    let (org, worker, left, _) = staff(&mut t);
    // The dismissed employee worked in February, not in March (retro accruals are soft).
    assert_eq!(
        eval(&t, EMPLOYED_IN, org, json!("2026-02")),
        HashSet::from([worker, left])
    );
    assert_eq!(
        eval(&t, EMPLOYED_IN, org, json!("2026-03")),
        HashSet::from([worker])
    );
}

#[test]
fn a_civil_law_contract_is_in_force_between_its_dates() {
    let mut t = app();
    let org = t.org("ТОВ «ЦПХ»");
    let contractor = employee(
        &mut t,
        org,
        "Виконавець В.",
        "0",
        json!({"employmentType": "GPH"}),
    );
    let contract = t.catalog(
        "payroll.gph_contract",
        "Договір ЦПХ №1",
        json!({"org": org, "employee": contractor, "number": "1", "date": "2026-01-10",
               "subject": "Розроблення сайту", "from": "2026-01-10", "to": "2026-03-31",
               "expense": {"account": "92"}}),
    );
    assert!(eval(&t, CONTRACT_ACTIVE_ON, org, json!("2026-03-31")).contains(&contract));
    assert!(!eval(&t, CONTRACT_ACTIVE_ON, org, json!("2026-04-01")).contains(&contract));
    assert!(!eval(&t, CONTRACT_ACTIVE_ON, org, json!("2026-01-09")).contains(&contract));
}

#[test]
fn a_vacation_of_a_dismissed_employee_is_refused_at_the_employee_field() {
    let mut t = app();
    let (org, _, left, _) = staff(&mut t);
    let err = t.err(
        "doc.save",
        json!({"doc": t.doc_json("hr.vacation", org, "2026-03-02",
            json!({"employee": left, "vacationKind": "ANNUAL", "startDate": "2026-03-02", "endDate": "2026-03-06"}),
            json!({})), "post": true}),
    );
    let at_employee: Vec<&Value> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["field"] == "employee")
        .collect();
    assert_eq!(at_employee.len(), 1, "{}", err.message);
    assert!(
        at_employee[0]["message"]
            .as_str()
            .unwrap()
            .contains("не працює в організації на дату початку відпустки"),
        "{}",
        err.message
    );
}
