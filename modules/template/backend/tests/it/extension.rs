//! The extension of a core card (`extensions/counterparty.rs`): the module adds its fields to the
//! counterparty card at its anchor, fills them before the checks, blocks only on its own fields and
//! gives their states to the form, and the application registry records who extends what.

use engine::prelude::*;
use pretty_assertions::assert_eq;

use super::support::{fields, world};

/// The fields of the counterparty card, in order.
fn card_fields(t: &engine::testing::TestApp) -> Vec<String> {
    t.app
        .catalog_meta("counterparty")
        .expect("the counterparty")
        .fields
        .iter()
        .map(|f| f.name.clone())
        .collect()
}

#[test]
fn the_fields_of_the_module_stand_after_the_address_of_the_card() {
    let w = world();
    let names = card_fields(&w.t);
    let at = |n: &str| names.iter().position(|x| x == n).expect(n);
    // `ANCHOR = After(address)`: the two fields right after it, in the order of the structure
    assert_eq!(at("templateContract"), at("address") + 1);
    assert_eq!(at("templateContractDate"), at("address") + 2);
    // The registry: the module, the target and the fields of the extension. The fields of a core
    // card are one namespace shared by all modules (D02), so each begins with the code of its
    // module: a module made from the template builds beside it (`make module-new-check`).
    let ext: Vec<_> =
        w.t.app
            .extensions()
            .iter()
            .filter(|e| e.module == "template")
            .map(|e| (e.short_name(), e.fields.clone()))
            .collect();
    assert_eq!(
        ext,
        vec![(
            "TemplateContract",
            vec!["templateContract", "templateContractDate"]
        )]
    );
}

#[test]
fn the_number_is_trimmed_and_the_date_is_required_with_it() {
    let mut w = world();
    let save = |name: &str, data: Value| json!({"type": "counterparty", "item": {"name": name, "data": data}});
    // A number without a date: `check(Commit)` reports an error on its own field (1001).
    let err = w.t.err(
        "catalog.save",
        save(
            "ТОВ «Зерно»",
            json!({"kind": "LEGAL", "templateContract": "З-7"}),
        ),
    );
    assert_eq!(
        fields(&err),
        vec![(
            "data.templateContractDate".to_string(),
            "Вкажіть дату договору зберігання".to_string()
        )]
    );
    // And a date without a number.
    let err = w.t.err(
        "catalog.save",
        save(
            "ТОВ «Зерно»",
            json!({"kind": "LEGAL", "templateContractDate": "2027-01-12"}),
        ),
    );
    assert_eq!(
        fields(&err),
        vec![(
            "data.templateContract".to_string(),
            "Вкажіть номер договору зберігання".to_string()
        )]
    );
    // both: saved, the number as `fill` trimmed it
    let saved = w.t.ok(
        "catalog.save",
        save(
            "ТОВ «Зерно»",
            json!({"kind": "LEGAL", "templateContract": "  З-7 ", "templateContractDate": "2027-01-12"}),
        ),
    );
    let got = w.t.ok(
        "catalog.get",
        json!({"type": "counterparty", "id": saved["id"]}),
    );
    assert_eq!(got["data"]["templateContract"], json!("З-7"));
    // `view`: with a number the date is required on the form
    assert_eq!(
        got["fieldStates"]["templateContractDate"],
        json!({"required": true})
    );
    // Without a number (the owner of the world) the card has no state of the module.
    let plain = w.t.ok(
        "catalog.get",
        json!({"type": "counterparty", "id": w.owner}),
    );
    assert_eq!(plain["fieldStates"]["templateContractDate"], Value::Null);
}
