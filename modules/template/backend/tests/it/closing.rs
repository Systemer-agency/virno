//! The closing step `template.closed_places` (`closing/`, `StepCtx`): at month end it warns about
//! values left at a place closed by then, runs after the core's checks (the module gives it no
//! number) and does not stop the closing.

use engine::closing::StepKind;
use engine::notice::NoticeCatalog;
use engine::prelude::*;
use mod_template::closing::ClosedPlacesStep;
use mod_template::rules::notices::TemplateNotice;
use pretty_assertions::assert_eq;

use super::support::{receipt, world};

/// The step in the result of `closing.month.close`.
fn step(result: &Value) -> Value {
    result["steps"]
        .as_array()
        .expect("steps")
        .iter()
        .find(|s| s["code"] == ClosedPlacesStep::CODE)
        .cloned()
        .expect("the step of the module")
}

#[test]
fn a_closed_place_with_values_is_reported_at_the_end_of_the_month() {
    let mut w = world();
    // A place closed from 25.03 accepts values before that day: 12 000 kg of wheat and 400 bags on
    // 05.03.
    w.place = w.t.catalog(
        "template.item",
        "Склад № 4",
        json!({"org": w.org, "address": "м. Вінниця, вул. Складська, 4", "closedFrom": "2026-03-25"}),
    );
    receipt(&mut w);

    // February: nothing at the place yet, the check passes
    let feb = w.t.close_month(json!({"org": w.org, "period": "2026-02"}));
    assert_eq!(step(&feb)["diagnostics"], json!([]), "{feb}");

    // March: the values are still there on 31.03, so there is a warning, and the month is closed
    // anyway
    let mar = w.t.close_month(json!({"org": w.org, "period": "2026-03"}));
    assert_eq!(mar["closed"], json!(true), "{mar}");
    let s = step(&mar);
    let diagnostics = s["diagnostics"].as_array().expect("diagnostics");
    assert_eq!(diagnostics.len(), 1, "{s}");
    assert_eq!(
        diagnostics[0]["code"],
        json!(TemplateNotice::ClosedPlaceHoldsValues.code())
    );
    assert_eq!(diagnostics[0]["severity"], json!("WARNING"));
    assert_eq!(
        diagnostics[0]["message"],
        json!(
            "Місце зберігання «Склад № 4» закрито з 25.03.2026, а на 31.03.2026 на ньому лишаються цінності: Мішки поліпропіленові — 400; Пшениця 3 класу — 12 000"
        )
    );

    // After the period checks of the core and before the closing of the income: `build` gave the
    // step its number.
    let order = |code: &str| {
        w.t.app
            .closing_steps()
            .iter()
            .find(|s| s.code() == code)
            .map(|s| s.order())
            .expect(code)
    };
    let own = order(ClosedPlacesStep::CODE);
    assert!(
        order("period_checks") < own && own < order("close_income_expense"),
        "{own}"
    );
}
