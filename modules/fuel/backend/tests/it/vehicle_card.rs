//! The section «Подорожні листи і пальне» of the vehicle card extends the core card
//! (`mod_fuel::extensions::vehicle`). Its checks run with the card's checks (`check(Commit)`), and
//! a field of the core card (the expense account, the division) gets only one message. The card's
//! generic choice condition already rejects such a value before the checks of the type and of the
//! extensions run, but the extension still leaves these two fields to the core card (its invariants
//! report them with the same text). Accounting scenarios cover the texts; this test checks the
//! number of messages on a field, which a scenario does not see.

use engine::prelude::*;
use engine::stock::CostingProvider;
use engine::testing::TestApp;
use mod_fuel::FuelModule;

use crate::rules::{NoCosting, NoCostingCalc};

fn app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            m.contribute::<dyn CostingProvider>(NoCosting);
            m.calculator(NoCostingCalc);
        })
        .module(FuelModule)
        .build()
}

/// The error messages of a `catalog.save` of a vehicle with fuel accounting.
fn save_errors(t: &mut TestApp, org: Id, fuel: Id, extra: Value) -> Vec<(String, String)> {
    let mut data = json!({"org": org, "regNumber": "АА 0003 ВВ", "vehicleType": "CAR",
                          "fuelAccounting": true, "fuelItem": fuel});
    for (k, v) in extra.as_object().unwrap() {
        data[k] = v.clone();
    }
    let err = t
        .call(
            "catalog.save",
            json!({"type": "vehicle", "item": {"name": "Легковий", "data": data}}),
        )
        .unwrap_err();
    assert_eq!(err.code, 1001, "{}", err.message);
    err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            (
                m["field"].as_str().unwrap().to_string(),
                m["message"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn count(messages: &[(String, String)], field: &str) -> usize {
    messages.iter().filter(|(f, _)| f == field).count()
}

#[test]
fn a_field_the_core_card_reports_is_reported_once() {
    let mut t = app();
    let org = t.org("ТОВ «Перевізник»");
    let fuel = t.goods("Бензин А-95");
    let wrong_account = save_errors(&mut t, org, fuel, json!({"expense": {"account": "361"}}));
    assert_eq!(
        count(&wrong_account, "data.expense.account"),
        1,
        "{wrong_account:?}"
    );
    let shop = t.catalog("division", "Цех № 1", json!({"org": org, "kind": "MAIN"}));
    let division = save_errors(
        &mut t,
        org,
        fuel,
        json!({"expense": {"account": "92", "analytics": {"division": shop}}}),
    );
    assert_eq!(
        count(&division, "data.expense.analytics.division"),
        1,
        "{division:?}"
    );
}

#[test]
fn the_section_reports_its_own_fields_and_the_registration_number() {
    let mut t = app();
    let org = t.org("ТОВ «Перевізник»");
    let fuel = t.goods("Бензин А-95");
    let messages = save_errors(
        &mut t,
        org,
        fuel,
        json!({"regNumber": null, "tankCapacity": "-5", "expense": {"account": "92"}}),
    );
    assert_eq!(count(&messages, "data.regNumber"), 1, "{messages:?}");
    assert_eq!(count(&messages, "data.tankCapacity"), 1, "{messages:?}");
}
