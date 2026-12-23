//! The sample module against `module-sdk` alone: the registrar rejects none of its declarations,
//! and its handlers, run over a test host (which serves the same calls as the core's host), write a
//! month's plan and compare it with the actuals of account 23. Assembly into the core and user
//! rights are tested by the bridge tests (`engine/crates/module-host/tests/bridge.rs`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code (X1-c): a failed step stops the test with its message; the rules guard \
              the production code"
)]

use module_sdk::host::{CommandCall, Host, ReadCall, ReadHost};
use module_sdk::registrar::Declarations;
use module_sdk::{NaiveDate, SDK_VERSION, SdkError};
use sample_module::{
    DIRECTION, PLAN, PLAN_FACT, PLAN_FACT_GET, PLAN_SET, SDK, SECTION, SampleModule,
};
use serde_json::{Value, json};

const ORG: &str = "0193b6d2-0000-7000-8000-000000000001";
const ALPHA: &str = "0193b6d2-0000-7000-8000-0000000000a1";
const BETA: &str = "0193b6d2-0000-7000-8000-0000000000b2";

/// A test host: the account 23 actuals by cost object, the plan records in memory and the names of
/// the cost objects; it records the calls made to the core.
#[derive(Default)]
struct Books {
    plan: Vec<Value>,
    calls: Vec<String>,
}

impl ReadHost for Books {
    fn read(&mut self, call: ReadCall) -> Result<Value, SdkError> {
        let wire = serde_json::to_value(&call)?;
        self.calls.push(wire["call"].as_str().unwrap().to_string());
        match call {
            ReadCall::LedgerQuery(q) => {
                // The input is that of `ledger.query.run`: the sides of 23 by cost object.
                let input = serde_json::to_value(&q)?;
                assert_eq!(input["relation"], "SIDES");
                assert_eq!(
                    input["filter"],
                    json!([{"col": "acc", "op": "EQ", "values": ["23"]}])
                );
                assert_eq!(input["groupBy"], json!([{"col": "co"}]));
                assert_eq!(input["measures"], json!([{"sum": "dr"}]));
                Ok(json!({
                    "columns": ["co", "dr"],
                    "rows": [
                        [{"id": ALPHA, "name": "Альфа"}, "1000.00"],
                        [null, "300.00"],
                    ],
                }))
            }
            ReadCall::RegisterRead(r) => {
                assert_eq!(r.register.as_str(), PLAN);
                assert_eq!(r.dimensions.get("org"), Some(&json!(ORG)));
                Ok(Value::Array(self.plan.clone()))
            }
            ReadCall::CatalogGet(by) => {
                assert_eq!(by.id.to_string(), BETA);
                Ok(json!({"id": BETA, "name": "Бета"}))
            }
            ReadCall::CatalogList(_) | ReadCall::DocumentGet(_) | ReadCall::Rate(_) => {
                panic!("the module does not read it")
            }
        }
    }

    fn today(&self) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 3, 15).unwrap()
    }
}

impl Host for Books {
    fn command(&mut self, call: CommandCall) -> Result<Value, SdkError> {
        let CommandCall::RegisterWrite(w) = call else {
            panic!("the module writes only its plan");
        };
        assert_eq!(w.register.as_str(), PLAN);
        let record = json!({"date": w.date, "dimensions": w.dimensions, "resources": w.resources});
        // A record of the same month and dimensions replaces the earlier one.
        self.plan.retain(|r| {
            (r["date"].clone(), r["dimensions"].clone())
                != (record["date"].clone(), record["dimensions"].clone())
        });
        self.plan.push(record);
        Ok(json!({"written": true}))
    }
}

#[test]
fn the_declarations_carry_no_refusal() {
    let d = Declarations::of(&SampleModule);
    assert!(d.findings.is_empty(), "{:?}", d.findings);
    assert!(d.manifest.sdk.is_met_by(SDK_VERSION));
    assert_eq!(SDK.major(), 1);
    assert_eq!(d.manifest.code.as_str(), "sample");
    let m = d.metadata();
    assert_eq!(m.analytic_types[0].code.as_str(), DIRECTION);
    assert!(m.analytic_types[0].cost_object);
    assert_eq!(m.registers[0].code.as_str(), PLAN);
    assert!(m.registers[0].periodic);
    assert_eq!(m.reports[0].code.as_str(), PLAN_FACT);
    assert_eq!(m.sections[0].code.as_str(), SECTION);
    assert_eq!(m.queries[0].name.as_str(), PLAN_FACT_GET);
    assert_eq!(m.commands[0].name.as_str(), PLAN_SET);
    let help = &m.help[0].markdown;
    for block in ["## Як перевірити результат", "## Обмеження"] {
        assert!(help.contains(block), "{block}");
    }
    // The metadata is data: it reads back from its JSON.
    let wire = serde_json::to_value(&m).unwrap();
    assert_eq!(
        serde_json::from_value::<module_sdk::registrar::ModuleMetadata>(wire).unwrap(),
        m
    );
}

fn plan_set(d: &Declarations, books: &mut Books, object: &str, month: &str, amount: &str) -> Value {
    d.commands[0]
        .handler
        .call(
            books,
            json!({"org": ORG, "costObject": object, "month": month, "amount": amount}),
        )
        .unwrap()
}

#[test]
fn the_plan_of_a_month_is_compared_with_the_fact_of_account_23() {
    let d = Declarations::of(&SampleModule);
    let mut books = Books::default();
    // Any date of the month is the month: the record is dated by its first day.
    let set = plan_set(&d, &mut books, ALPHA, "2026-01-20", "900");
    assert_eq!(set["month"], "2026-01-01");
    // The same month again, so the record is replaced; a plan of another object without actuals.
    plan_set(&d, &mut books, ALPHA, "2026-01-05", "1500");
    plan_set(&d, &mut books, BETA, "2026-01-01", "400");
    // A February plan is outside the period.
    plan_set(&d, &mut books, ALPHA, "2026-02-01", "7000");
    assert_eq!(books.plan.len(), 3);

    let period = json!({"org": ORG, "from": "2026-01-01", "to": "2026-01-31"});
    let got = d.queries[0]
        .handler
        .call(&mut books, period.clone())
        .unwrap();
    // Hand count: Альфа — план 1 500,00, факт 1 000,00, відхилення −500,00; Бета — план 400,00,
    // факт 0; без об'єкта — факт 300,00; разом план 1 900,00, факт 1 300,00, відхилення −600,00.
    assert_eq!(
        got["totals"],
        json!({"plan": "1900.00", "fact": "1300.00", "deviation": "-600.00"}),
        "{got:#}"
    );
    let lines = got["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 3, "{got:#}");
    let alpha = lines
        .iter()
        .find(|l| l["costObject"]["id"] == ALPHA)
        .unwrap();
    assert_eq!(
        (&alpha["plan"], &alpha["fact"], &alpha["deviation"]),
        (&json!("1500.00"), &json!("1000.00"), &json!("-500.00"))
    );
    let beta = lines
        .iter()
        .find(|l| l["costObject"]["id"] == BETA)
        .unwrap();
    assert_eq!(beta["costObject"]["name"], "Бета", "the name from its card");
    assert_eq!(beta["fact"], "0.00");
    assert!(
        lines
            .iter()
            .any(|l| l["costObject"].is_null() && l["fact"] == "300.00")
    );

    let table = d.reports[0].handler.run(&mut books, &period).unwrap();
    assert_eq!(table.columns.len(), 4);
    assert_eq!(table.rows.len(), 3);
    assert_eq!(table.totals["deviation"], json!("-600.00"));
    assert!(
        table
            .rows
            .iter()
            .any(|r| r.cells["costObject"] == "Без об'єкта витрат")
    );
    assert!(books.calls.iter().all(|c| c != "documentGet"));
}

#[test]
fn a_param_that_does_not_read_is_an_invalid_input() {
    let d = Declarations::of(&SampleModule);
    let mut books = Books::default();
    let e = d.commands[0]
        .handler
        .call(&mut books, json!({"org": ORG, "month": "2026-01-01"}))
        .unwrap_err();
    assert_eq!(e.kind, module_sdk::error::SdkErrorKind::Invalid);
    assert!(books.plan.is_empty());
}
