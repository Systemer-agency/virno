//! The template's legal norms, one of each form (`model::norms`): `norms.list` describes each one
//! with its owner, form, unit, group and what a date without a version means; a version written by
//! `norms.versions.set` is read by the key as its type; a value that does not fit the form (`1` /
//! `0` for a switch, a variant code for a choice, rows by their columns for a list) is rejected
//! with code 1001.

use engine::kernel::{Amount, Days};
use mod_template::model::norms::{
    FEE_CAP, NOTICE_DAYS, RETURN_ORDER, ReturnOrder, TERM_MOVES, VALUE_CLASSES, ValueClass,
};
use serde_json::json;

use super::support::app;

fn date(s: &str) -> kernel::Date {
    s.parse().unwrap()
}

fn set(t: &mut engine::testing::TestApp, code: &str, from: &str, value: &str) {
    t.ok(
        "norms.versions.set",
        json!({"code": code, "validFrom": from, "value": value, "legalRef": "Приклад шаблону"}),
    );
}

#[test]
fn norms_list_describes_the_norm_of_each_form() {
    let mut t = app();
    let list = t.ok("norms.list", json!({}));
    let of = |code: &str| {
        list.as_array()
            .unwrap()
            .iter()
            .find(|d| d["code"] == code)
            .cloned()
            .unwrap_or_else(|| panic!("{code} is not listed: {list}"))
    };
    let notice = of("template.notice_days");
    assert_eq!(
        (
            &notice["owner"],
            &notice["form"],
            &notice["kind"],
            &notice["unit"],
            &notice["unitLabel"],
            &notice["group"],
            &notice["groupLabel"],
            &notice["withoutVersion"],
        ),
        (
            &json!("template"),
            &json!("VALUE"),
            &json!("INTEGER"),
            &json!("DAYS"),
            &json!("днів"),
            &json!("INVENTORY"),
            &json!("Запаси і паливо"),
            &json!("UNSET"),
        )
    );
    assert_eq!(of("template.fee_cap")["withoutVersion"], "NOT_IN_FORCE");
    assert_eq!(of("template.fee_cap")["unit"], "UAH");
    let switch = of("template.term_moves_to_working_day");
    assert_eq!(
        (&switch["form"], &switch["unit"], &switch["withoutVersion"]),
        (&json!("SWITCH"), &json!("FLAG"), &json!("NOT_IN_FORCE"))
    );
    let choice = of("template.return_order");
    assert_eq!(choice["form"], "CHOICE");
    assert_eq!(
        choice["choices"],
        json!([
            {"code": "ON_DEMAND", "label": "на першу вимогу поклажодавця"},
            {"code": "BY_TERM", "label": "після закінчення строку зберігання"},
        ])
    );
    let list_norm = of("template.value_classes");
    assert_eq!(
        (&list_norm["form"], &list_norm["kind"]),
        (&json!("LIST"), &json!("LIST"))
    );
    assert_eq!(list_norm["columns"][1]["name"], "maxDays");
    assert_eq!(list_norm["columns"][1]["unit"], "DAYS");
    // The norms of the core name their owner too.
    assert_eq!(of("min_wage")["owner"], "engine");
    assert_eq!(of("min_wage")["group"], "PAYROLL");
}

#[test]
fn each_form_is_read_by_its_key_as_its_type() {
    let mut t = app();
    set(&mut t, "template.notice_days", "2026-01-01", "3");
    set(&mut t, "template.fee_cap", "2026-07-01", "150.00");
    set(
        &mut t,
        "template.term_moves_to_working_day",
        "2026-01-01",
        "1",
    );
    set(
        &mut t,
        "template.term_moves_to_working_day",
        "2026-10-01",
        "0",
    );
    set(&mut t, "template.return_order", "2026-01-01", "ON_DEMAND");
    set(&mut t, "template.return_order", "2026-09-01", "BY_TERM");
    set(
        &mut t,
        "template.value_classes",
        "2026-01-01",
        r#"[{"code": "GRAIN", "maxDays": 180}, {"code": "VALUABLES", "maxDays": 30}]"#,
    );
    let (spring, autumn) = (date("2026-03-01"), date("2026-10-15"));
    assert_eq!(t.read(|ctx| NOTICE_DAYS.on(ctx, spring)), Days::new(3));
    // The built-in version, starting at the earliest accounting date, comes before the accountant's
    // own; before the first version the value is «не задано», and the error names the norm (by its
    // name in «Норми законодавства») and the date.
    assert_eq!(
        t.read(|ctx| NOTICE_DAYS.on(ctx, date("2025-12-31"))),
        Days::new(3)
    );
    let unset = t.read(|ctx| {
        Ok(NOTICE_DAYS
            .on(ctx, date("2010-12-31"))
            .unwrap_err()
            .to_string())
    });
    assert!(
        unset.contains("Строк повідомлення поклажодавця") && unset.contains("31.12.2010"),
        "{unset}"
    );
    // «не діє» before its law, the value after
    assert_eq!(t.read(|ctx| FEE_CAP.on(ctx, spring)), None);
    assert_eq!(
        t.read(|ctx| FEE_CAP.on(ctx, autumn)),
        Some(Amount::from_int(150))
    );
    // A switch: off without a version; a version «0» turns it off.
    assert!(!t.read(|ctx| TERM_MOVES.in_force(ctx, date("2025-06-01"))));
    assert!(t.read(|ctx| TERM_MOVES.in_force(ctx, spring)));
    assert!(!t.read(|ctx| TERM_MOVES.in_force(ctx, autumn)));
    // A choice: the variant of the date, matched fully.
    let order = |d| match t.read(|ctx| RETURN_ORDER.on(ctx, d)) {
        ReturnOrder::OnDemand => "на першу вимогу",
        ReturnOrder::ByTerm => "після строку",
    };
    assert_eq!(
        (order(spring), order(autumn)),
        ("на першу вимогу", "після строку")
    );
    // A list: the rows of the redaction.
    assert_eq!(
        t.read(|ctx| VALUE_CLASSES.on(ctx, spring)),
        vec![
            ValueClass {
                code: "GRAIN".into(),
                max_days: 180
            },
            ValueClass {
                code: "VALUABLES".into(),
                max_days: 30
            },
        ]
    );
    // The version history, looked up by the key, not by a string: the built-in version from the
    // earliest accounting date, 01.01.2011, then the accountant's two.
    let history = t.read(|ctx| RETURN_ORDER.versions(ctx));
    assert_eq!(
        history
            .iter()
            .map(|v| (v.valid_from.to_string(), v.value.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("2011-01-01".to_string(), "ON_DEMAND"),
            ("2026-01-01".to_string(), "ON_DEMAND"),
            ("2026-09-01".to_string(), "BY_TERM"),
        ]
    );
}

#[test]
fn a_value_not_of_the_form_is_refused() {
    let mut t = app();
    let refused = |t: &mut engine::testing::TestApp, code: &str, value: &str| {
        let e = t.err(
            "norms.versions.set",
            json!({"code": code, "validFrom": "2026-01-01", "value": value, "legalRef": "Приклад"}),
        );
        assert_eq!(e.code, 1001, "{} {}", e.message, e.data);
        format!("{} {}", e.message, e.data)
    };
    let e = refused(&mut t, "template.term_moves_to_working_day", "2");
    assert!(e.contains("1 (діє) або 0 (не діє)"), "{e}");
    let e = refused(&mut t, "template.return_order", "SOMETIMES");
    assert!(
        e.contains("«SOMETIMES» не є варіантом норми")
            && e.contains("ON_DEMAND (на першу вимогу поклажодавця)"),
        "{e}"
    );
    let e = refused(
        &mut t,
        "template.value_classes",
        r#"[{"code": "GRAIN", "maxDays": "півроку"}, {"code": "X", "days": 3}]"#,
    );
    assert!(
        e.contains("рядок 1, «Граничний строк зберігання, днів»: значення має бути цілим")
            && e.contains("рядок 2: стовпця «days» у переліку немає")
            && e.contains("рядок 2: не заповнено «Граничний строк зберігання, днів»"),
        "{e}"
    );
    let e = refused(&mut t, "template.value_classes", "GRAIN, 180");
    assert!(e.contains("масив рядків JSON"), "{e}");
    let e = refused(&mut t, "template.notice_days", "3.5");
    assert!(e.contains("цілим невід'ємним"), "{e}");
}
