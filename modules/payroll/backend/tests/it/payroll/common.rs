//! Fixtures of the payroll integration tests.

use std::cell::Cell;

use engine::prelude::*;
pub use engine::testing::{TestApp, amount, date};
use mod_payroll::PayrollModule;

thread_local! {
    static RNOKPP: Cell<u64> = const { Cell::new(0) };
}

/// Test application: engine (with the catalogs of the money holders of the core service
/// «Гроші») + payroll.
pub fn app() -> TestApp {
    app_on("2026-03-15")
}

/// The application of the tests: a trace of a calculation that does not agree with the number
/// of its document fails the save (`ExplainPolicy::Fail`, as the runner of the cases).
pub fn app_on(today: &str) -> TestApp {
    builder_on(today).build()
}

/// The builder of [`app_on`], for a test that builds the same application again: another build of
/// the program over the same database.
pub fn builder_on(today: &str) -> engine::testing::TestAppBuilder {
    TestApp::builder()
        .module(PayrollModule)
        .today(date(today))
        .configure_core(|c| {
            c.explain_policy(engine::explain::ExplainPolicy::Fail);
        })
}

pub fn next_rnokpp() -> String {
    RNOKPP.with(|c| {
        c.set(c.get() + 1);
        format!("{:010}", 3_000_000_000u64 + c.get())
    })
}

/// Creates an employee; `extra` overrides/extends the card data.
pub fn employee(t: &mut TestApp, org: Id, name: &str, salary: &str, extra: Value) -> Id {
    let mut data = json!({
        "org": org,
        "rnokpp": next_rnokpp(),
        "salary": salary,
        "expense": {"account": "92"},
    });
    if let (Some(d), Value::Object(e)) = (data.as_object_mut(), extra) {
        for (k, v) in e {
            d.insert(k, v);
        }
    }
    t.catalog("employee", name, data)
}

/// Employee working since 2025-01-01 with the given salary and the full sick pay by the tenure.
pub fn veteran(t: &mut TestApp, org: Id, name: &str, salary: &str) -> Id {
    employee(
        t,
        org,
        name,
        salary,
        json!({"hireDate": "2025-01-01", "sickPayPercent": "100", "sickPayGround": "TENURE"}),
    )
}

pub fn kind(t: &TestApp, code: &str) -> Id {
    t.by_code("payroll.accrual_kind", code)
}

/// `payroll.preview`: the payroll of the month without saving.
pub fn calculate(t: &mut TestApp, org: Id, period: &str) -> Value {
    t.ok("payroll.preview", json!({"org": org, "period": period}))
}

/// `payroll.calculate` with posting; returns the document.
pub fn calculate_post(t: &mut TestApp, org: Id, period: &str) -> Value {
    t.ok(
        "payroll.calculate",
        json!({"org": org, "period": period, "post": true}),
    )
}

pub fn doc_id(doc: &Value) -> Id {
    Id::parse(doc["id"].as_str().expect("id")).expect("valid id")
}

/// Accrual rows of an employee (optionally of one kind).
pub fn rows(doc: &Value, emp: Id, kind: Option<Id>) -> Vec<&Value> {
    doc["tables"]["accruals"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter(|r| r["employee"] == json!(emp))
                .filter(|r| kind.is_none_or(|k| r["kind"] == json!(k)))
                .collect()
        })
        .unwrap_or_default()
}

/// Sum of the employee's rows of a kind.
pub fn sum_kind(t: &TestApp, doc: &Value, emp: Id, code: &str) -> Amount {
    rows(doc, emp, Some(kind(t, code)))
        .iter()
        .map(|r| amt(&r["amount"]))
        .sum()
}

pub fn amt(v: &Value) -> Amount {
    match v {
        Value::Null => Amount::ZERO,
        Value::String(s) if s.is_empty() => Amount::ZERO,
        Value::String(s) => amount(s),
        other => panic!("not an amount: {other}"),
    }
}

/// Taxes row of an employee.
pub fn taxes(doc: &Value, emp: Id) -> &Value {
    doc["tables"]["taxes"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["employee"] == json!(emp)))
        .unwrap_or_else(|| panic!("no taxes row for {emp} in {}", doc["tables"]["taxes"]))
}

/// ESV line of an employee for a month of action.
pub fn esv_line<'a>(doc: &'a Value, emp: Id, action: &str) -> &'a Value {
    doc["tables"]["esv"]
        .as_array()
        .and_then(|rows| {
            rows.iter()
                .find(|r| r["employee"] == json!(emp) && r["actionPeriod"] == action)
        })
        .unwrap_or_else(|| panic!("no ESV line {action} in {}", doc["tables"]["esv"]))
}

pub fn post_hr(t: &mut TestApp, doc_type: &str, org: Id, date: &str, header: Value) -> Id {
    t.post_doc(doc_type, org, date, header, json!({}))
}

pub fn vacation(t: &mut TestApp, org: Id, emp: Id, from: &str, to: &str) -> Id {
    post_hr(
        t,
        "hr.vacation",
        org,
        from,
        json!({"employee": emp, "vacationKind": "ANNUAL", "startDate": from, "endDate": to}),
    )
}

pub fn sick_leave(t: &mut TestApp, org: Id, emp: Id, from: &str, to: &str) -> Id {
    post_hr(
        t,
        "payroll.sick_leave",
        org,
        to,
        json!({"employee": emp, "startDate": from, "endDate": to}),
    )
}

/// Posts initial earnings: `(period, kind code, amount, excluded days)`.
pub fn history(
    t: &mut TestApp,
    org: Id,
    date: &str,
    emp: Id,
    rows: &[(&str, &str, &str, i64)],
) -> Id {
    let rows: Vec<Value> = rows
        .iter()
        .map(|(p, k, a, ex)| {
            json!({"employee": emp, "period": p, "kind": kind(t, k), "amount": a, "excludedDays": ex})
        })
        .collect();
    t.post_doc(
        "payroll.history",
        org,
        date,
        json!({}),
        json!({"rows": rows}),
    )
}

/// Twelve months of salary `amount` for `from..=to` periods.
pub fn monthly(from: &str, to: &str) -> Vec<String> {
    let (a, b): (Period, Period) = (from.parse().unwrap(), to.parse().unwrap());
    a.through(b).map(|p| p.to_string()).collect()
}

/// A bank account with an opening balance on 311.
pub fn funded_bank_account(t: &mut TestApp, org: Id, balance: &str) -> Id {
    let acc = t.bank_account(org, "Поточний рахунок", "UAH", json!({}));
    t.post_doc(
        "opening_balance",
        org,
        "2025-12-31",
        json!({}),
        json!({"cash": [{"kind": "BANK", "bankAccount": acc, "amount": balance}]}),
    );
    acc
}

/// Transfers the PDFO and the military levy to the budget from the bank account `bank` on `date`
/// (Дт 641 / 642 Кт 311, «Ручна операція»): 4ДФ графи 4, 5 report the actual transfer.
pub fn taxes_transferred(t: &mut TestApp, org: Id, bank: Id, date: &str, pdfo: &str, ml: &str) {
    let item = |t: &TestApp, code: &str| -> Id {
        t.read(|ctx| Ok(ctx.catalog_by_code("tax", code)?.expect("tax item").id))
    };
    let (p, m) = (item(t, "pdfo"), item(t, "military_levy"));
    let mut doc = t.doc_json(
        "manual_operation",
        org,
        date,
        json!({}),
        json!({"entries": [
            {"dr": "641", "cr": "311", "amount": pdfo, "drSub1": p, "crSub1": bank},
            {"dr": "642", "cr": "311", "amount": ml, "drSub1": m, "crSub1": bank}
        ]}),
    );
    doc["comment"] = json!("Перерахування ПДФО і ВЗ");
    t.save_doc(doc, true);
}

/// GL entries of a document as `(dr, cr, amount)` sorted for order-independent comparison.
pub fn sorted_entries(t: &TestApp, id: Id) -> Vec<(String, String, Amount)> {
    let mut e = t.entry_triples(id);
    e.sort();
    e
}

pub fn a(s: &str) -> Amount {
    amount(s)
}
