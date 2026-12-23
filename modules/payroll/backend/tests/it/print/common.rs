//! Fixtures of the print tests: an organization with full details, employees with personnel numbers
//! and positions, initial earnings for averages.

use engine::prelude::*;
pub use engine::testing::{TestApp, date};
use mod_payroll::PayrollModule;
use print::PrintModule;

pub const EDRPOU: &str = "34554322";
pub const ORG_FULL: &str = "Товариство з обмеженою відповідальністю «Приклад Кадри»";

/// Engine (with the catalogs of the money holders of the core) + print + payroll.
pub fn app() -> TestApp {
    TestApp::builder()
        .platform(PrintModule)
        .module(PayrollModule)
        .today(date("2026-03-15"))
        .build()
}

pub fn org(t: &mut TestApp) -> Id {
    t.catalog(
        "organization",
        "ТОВ «Приклад Кадри»",
        json!({
            "fullName": ORG_FULL,
            "edrpou": EDRPOU,
            "ipn": "345543226548",
            "vatPayer": true,
            "taxSystem": "GENERAL",
            "address": "03150, м. Київ, вул. Прикладна, 1",
            "director": "Бондаренко Олег Іванович",
            "accountant": "Шевченко Марія Петрівна",
        }),
    )
}

/// A position with its code by the Класифікатор професій.
pub fn position(t: &mut TestApp, name: &str, code: &str) -> Id {
    t.catalog("position", name, json!({"classifierCode": code}))
}

/// An employee with a personnel number; `extra` extends the card.
pub fn employee(
    t: &mut TestApp,
    org: Id,
    tab: &str,
    name: &str,
    rnokpp: &str,
    salary: &str,
    extra: Value,
) -> Id {
    let mut data =
        json!({"org": org, "rnokpp": rnokpp, "salary": salary, "expense": {"account": "92"}});
    if let (Some(d), Value::Object(e)) = (data.as_object_mut(), extra) {
        for (k, v) in e {
            d.insert(k, v);
        }
    }
    let v = t.ok(
        "catalog.save",
        json!({"type": "employee", "item": {"code": tab, "name": name, "data": data}}),
    );
    Id::parse(v["id"].as_str().unwrap()).unwrap()
}

pub fn kind(t: &TestApp, code: &str) -> Id {
    t.by_code("payroll.accrual_kind", code)
}

/// Initial earnings: `amount` of salary for every month of `from..=to`.
pub fn history(t: &mut TestApp, org: Id, emp: Id, from: &str, to: &str, amount: &str) -> Id {
    let (a, b): (Period, Period) = (from.parse().unwrap(), to.parse().unwrap());
    let salary = kind(t, "salary");
    let rows: Vec<Value> = a
        .through(b)
        .map(|p| json!({"employee": emp, "period": p, "kind": salary, "amount": amount, "excludedDays": 0}))
        .collect();
    t.post_doc(
        "payroll.history",
        org,
        "2026-03-01",
        json!({}),
        json!({"rows": rows}),
    )
}

pub fn id_of(v: &Value) -> Id {
    Id::parse(v["id"].as_str().expect("id")).expect("valid id")
}

/// A bank account with an opening balance on 311.
pub fn bank(t: &mut TestApp, org: Id, balance: &str) -> Id {
    let uah = t.currency("UAH");
    let acc = t.catalog(
        "bank_account",
        "Поточний рахунок",
        json!({"org": org, "currency": uah, "kind": "CURRENT",
               "iban": "UA213223130000026007233566001", "bankName": "АТ «Укрексімбанк»",
               "bankCode": "322313"}),
    );
    t.post_doc(
        "opening_balance",
        org,
        "2025-12-31",
        json!({}),
        json!({"cash": [{"kind": "BANK", "bankAccount": acc, "amount": balance}]}),
    );
    acc
}
