//! The template's program settings (`model::settings`): declared with descriptions, defaults and
//! bounds, read as the defaults on a fresh database, changed by `settings.set` (an organization's
//! value overrides the database value) and restored to default by `settings.reset`. They affect the
//! storage term reminders (`template.termReminder.list`) and nothing in the books: an act's entries
//! and the balance stay the same.

use engine::prelude::*;
use pretty_assertions::assert_eq;

use super::support::{World, a, world};
use mod_template::model::settings::{REMIND_OVERDUE, TERM_REMINDER_DAYS};

/// A posted acceptance of `qty` kg of wheat × 8,50 on `date` with the term `term`; its id.
fn act(w: &mut World, date: &str, term: &str, qty: &str) -> Id {
    let doc = w.t.doc_json(
        "template.operation",
        w.org,
        date,
        json!({"kind": "RECEIPT", "counterparty": w.owner, "place": w.place, "term": term}),
        json!({"goods": [{"item": w.wheat, "qty": qty, "price": "8.50"}]}),
    );
    let v = w.t.save_doc(doc, true);
    Id::parse(v["id"].as_str().expect("id")).expect("an id")
}

/// The ids and days left of the reminders on 15.03.2026.
fn reminders(w: &mut World) -> (Value, Vec<(Id, i64)>) {
    let r = w.t.ok(
        "template.termReminder.list",
        json!({"org": w.org, "date": "2026-03-15"}),
    );
    let items = r["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            (
                Id::parse(i["document"].as_str().unwrap()).unwrap(),
                i["daysLeft"].as_i64().unwrap(),
            )
        })
        .collect();
    (r, items)
}

#[test]
fn the_settings_are_declared_with_their_defaults_and_read_as_the_defaults() {
    let mut w = world();
    let org = w.org;
    assert_eq!(
        w.t.read(|ctx| Ok((
            TERM_REMINDER_DAYS.get_for(ctx, &org)?.get(),
            REMIND_OVERDUE.get(ctx)?
        ))),
        (7, true)
    );
    let list = w.t.ok("settings.list", json!({"module": "template"}));
    let codes: Vec<(&str, &str, &Value)> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["code"].as_str().unwrap(),
                s["level"].as_str().unwrap(),
                &s["default"],
            )
        })
        .collect();
    assert_eq!(
        codes,
        vec![
            ("template.term_reminder_days", "ORGANIZATION", &json!(7)),
            ("template.remind_overdue", "BASE", &json!(true)),
        ]
    );
    // The agent finds them by the module, with their descriptions and defaults.
    let module = w.t.ok("api.module", json!({"code": "template"}));
    let settings = module["model"]["settings"].as_array().unwrap();
    assert_eq!(settings.len(), 2, "{module}");
    assert_eq!(
        (
            &settings[0]["code"],
            &settings[0]["default"],
            &settings[0]["min"],
            &settings[0]["max"],
            &settings[0]["unitLabel"]
        ),
        (
            &json!("template.term_reminder_days"),
            &json!(7),
            &json!(0),
            &json!(90),
            &json!("днів")
        )
    );
    assert!(
        settings[0]["description"]
            .as_str()
            .unwrap()
            .starts_with("За скільки днів до кінця строку зберігання"),
        "{module}"
    );
}

#[test]
fn a_changed_setting_changes_the_reminders_and_not_the_books() {
    let mut w = world();
    // 20.03 − 15.03 = 5 days; 30.04: 16 days of March + 30 of April = 46; 10.03 — ended 5 days ago
    let soon = act(&mut w, "2026-03-05", "2026-03-20", "100");
    let later = act(&mut w, "2026-03-06", "2026-04-30", "200");
    let ended = act(&mut w, "2026-03-02", "2026-03-10", "50");
    let (r, items) = reminders(&mut w);
    assert_eq!(items, vec![(ended, -5), (soon, 5)]);
    assert_eq!(
        r["settings"],
        json!([
            {"kind": "SETTING", "code": "template.term_reminder_days", "value": "7"},
            {"kind": "SETTING", "code": "template.remind_overdue", "value": "true"},
        ])
    );
    let balance = |w: &mut World| {
        w.t.ok(
            "template.balance.get",
            json!({"org": w.org, "date": "2026-03-15"}),
        )["total"]
            .clone()
    };
    // 850,00 + 1 700,00 + 425,00
    let before = balance(&mut w);
    assert_eq!(
        before.as_str().unwrap().parse::<Amount>().unwrap(),
        a("2975")
    );

    let org = w.org;
    w.t.ok(
        "settings.set",
        json!({"code": "template.term_reminder_days", "value": 60, "org": org}),
    );
    w.t.ok(
        "settings.set",
        json!({"code": "template.remind_overdue", "value": false}),
    );
    let (r, items) = reminders(&mut w);
    assert_eq!(items, vec![(soon, 5), (later, 46)]);
    assert_eq!(
        (&r["horizonDays"], &r["overdueIncluded"]),
        (&json!(60), &json!(false))
    );
    // The books are the same; an act posted now has the same entries as before.
    assert_eq!(balance(&mut w), before);
    let id = act(&mut w, "2026-03-15", "2026-03-31", "10");
    let entries = w.t.ok("doc.movements.get", json!({"id": id}));
    let amounts: Vec<&Value> = entries["gl"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| &e["amount"])
        .collect();
    // 10 × 8,50 = 85,00
    assert_eq!(amounts, vec![&json!("85.00")], "{entries}");

    // The organization's value takes precedence over the database value; reset brings back the
    // default.
    w.t.ok(
        "settings.set",
        json!({"code": "template.term_reminder_days", "value": 3}),
    );
    assert_eq!(
        w.t.read(|ctx| Ok(TERM_REMINDER_DAYS.get_for(ctx, &org)?.get())),
        60
    );
    w.t.ok(
        "settings.reset",
        json!({"code": "template.term_reminder_days", "org": org}),
    );
    assert_eq!(
        w.t.read(|ctx| Ok(TERM_REMINDER_DAYS.get_for(ctx, &org)?.get())),
        3
    );
    w.t.ok(
        "settings.reset",
        json!({"code": "template.term_reminder_days"}),
    );
    w.t.ok("settings.reset", json!({"code": "template.remind_overdue"}));
    let (_, items) = reminders(&mut w);
    assert_eq!(items, vec![(ended, -5), (soon, 5)]);
}
