//! A database made without the reference data pack: the tax cards get the Treasury accounts (the
//! set `engine.treasury_kyiv`) once, when the pack arrives. What the accountant entered or cleared
//! is kept, and applying the pack a second time changes nothing.

use std::sync::Arc;

use engine::platform::reference::PackStore;
use engine::prelude::*;
use engine::testing::TestApp;
use mod_cash::CashModule;
use pretty_assertions::assert_eq;
use rusqlite::Connection;

use crate::common::stubs;

/// The accounts of the test pack in use on 15.03.2026, the day of the tests
/// (`engine/testdata/sets/engine.treasury_kyiv.jsonl`): VAT (14060100, no dates), the military levy
/// (11011000 until 30.06.2026), the employer's ЄСВ (71040000).
const VAT: &str = "UA208999980313050029000026001";
const MILITARY_LEVY: &str = "UA718999980313090063000026001";
const ESV: &str = "UA888999980000355669201022615";

/// The application and a database it made without a pack.
fn base_without_pack() -> (App, Connection) {
    let app = TestApp::builder()
        .module(CashModule)
        .configure(stubs)
        .try_build()
        .unwrap();
    app.set_reference_packs(Arc::new(PackStore::empty()));
    let conn = app.open_in_memory().unwrap();
    (app, conn)
}

fn ok(app: &App, conn: &mut Connection, method: &str, params: Value) -> Value {
    match app.call(conn, method, params) {
        Ok((v, _)) => v,
        Err(e) => panic!("{method}: {e}"),
    }
}

/// The tax cards, by code.
fn taxes(app: &App, conn: &mut Connection) -> std::collections::BTreeMap<String, Value> {
    let list = ok(
        app,
        conn,
        "catalog.list",
        json!({"type": "tax", "limit": 500}),
    );
    let items = list["items"].as_array().unwrap();
    let cards: std::collections::BTreeMap<String, Value> = items
        .iter()
        .map(|i| (i["code"].as_str().unwrap().to_string(), i.clone()))
        .collect();
    assert_eq!(cards.len(), items.len(), "a tax twice: {list:#}");
    cards
}

fn iban(cards: &std::collections::BTreeMap<String, Value>, code: &str) -> Option<String> {
    cards[code]["data"]["payeeIban"].as_str().map(str::to_owned)
}

/// Saves the card of the tax `code` with `requisites` on top of its data.
fn save(app: &App, conn: &mut Connection, code: &str, requisites: Value) {
    let card = taxes(app, conn)[code].clone();
    let mut data = card["data"].clone();
    for (k, v) in requisites.as_object().unwrap() {
        data[k] = v.clone();
    }
    ok(
        app,
        conn,
        "catalog.save",
        json!({"type": "tax", "item": {"id": card["id"], "name": card["name"], "data": data}}),
    );
}

#[test]
fn the_pack_loaded_later_fills_the_payees_of_the_taxes_once() {
    let (app, mut conn) = base_without_pack();
    let before = taxes(&app, &mut conn);
    for code in ["vat", "military_levy", "esv", "pdfo"] {
        assert_eq!(iban(&before, code), None, "{code}");
    }
    // The accountant entered the payee of the VAT himself, and only the name of that of the ЄСВ.
    let own = "UA378999980333179340000026007";
    save(
        &app,
        &mut conn,
        "vat",
        json!({"payeeName": "ГУК у Львівській області", "payeeCode": "37993783", "payeeIban": own}),
    );
    save(
        &app,
        &mut conn,
        "esv",
        json!({"payeeName": "ГУ ДПС у Львівській області"}),
    );

    app.set_reference_packs(PackStore::test());
    let report = ok(&app, &mut conn, "referenceData.apply", json!({}));
    assert!(
        report["sets"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["code"] == "engine.treasury_kyiv"),
        "{report:#}"
    );
    let filled = taxes(&app, &mut conn);
    assert_eq!(filled.len(), before.len());
    assert_eq!(
        iban(&filled, "military_levy").as_deref(),
        Some(MILITARY_LEVY)
    );
    assert_eq!(
        filled["military_levy"]["data"]["payeeCode"],
        json!("37993783")
    );
    // Credited by district, so the program knows no account for it.
    assert_eq!(iban(&filled, "pdfo"), None);
    // The accountant's values stay, including a detail entered on its own.
    assert_eq!(iban(&filled, "vat").as_deref(), Some(own));
    assert_eq!(iban(&filled, "esv"), None);
    assert_eq!(
        filled["esv"]["data"]["payeeName"],
        json!("ГУ ДПС у Львівській області")
    );

    // The accountant clears a card the program filled; applying the same pack again, both by the
    // method and on opening the database, changes nothing.
    save(
        &app,
        &mut conn,
        "military_levy",
        json!({"payeeName": null, "payeeCode": null, "payeeIban": null}),
    );
    let kept = taxes(&app, &mut conn);
    app.set_reference_packs(PackStore::test());
    let again = ok(&app, &mut conn, "referenceData.apply", json!({}));
    assert_eq!(again["sets"], json!([]));
    app.init(&mut conn).unwrap();
    assert_eq!(taxes(&app, &mut conn), kept);
    assert_eq!(iban(&kept, "military_levy"), None);
}

#[test]
fn the_opening_of_the_base_with_the_pack_fills_the_payees_too() {
    let (app, mut conn) = base_without_pack();
    app.set_reference_packs(PackStore::test());
    assert!(!app.is_current(&conn).unwrap());
    app.init(&mut conn).unwrap();
    assert!(app.is_current(&conn).unwrap());
    let cards = taxes(&app, &mut conn);
    assert_eq!(iban(&cards, "vat").as_deref(), Some(VAT));
    assert_eq!(
        iban(&cards, "military_levy").as_deref(),
        Some(MILITARY_LEVY)
    );
    assert_eq!(iban(&cards, "esv").as_deref(), Some(ESV));

    // The same cards as in a database made with the pack.
    let with_pack = TestApp::builder()
        .module(CashModule)
        .configure(stubs)
        .try_build()
        .unwrap();
    let mut fresh = with_pack.open_in_memory().unwrap();
    let data = |cards: std::collections::BTreeMap<String, Value>| -> Vec<(String, Value)> {
        cards
            .into_iter()
            .map(|(code, card)| (code, card["data"].clone()))
            .collect()
    };
    assert_eq!(data(cards), data(taxes(&with_pack, &mut fresh)));
}
