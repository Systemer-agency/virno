//! Checks of the document and the catalog: all errors together (1001), Ukrainian texts with field
//! paths, and the option of the module's policy section.

use engine::prelude::*;
use pretty_assertions::assert_eq;

use super::support::{fields, operation, world};

#[test]
fn every_error_of_the_lines_comes_at_once() {
    let mut w = world();
    let (wheat, bags) = (w.wheat, w.bags);
    let doc = operation(
        &w,
        "2026-03-05",
        "RECEIPT",
        &[(wheat, "0", "8.50"), (bags, "400", "-1")],
    );
    let err = w.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(
        fields(&err),
        vec![
            (
                "goods[0].qty".into(),
                "Цінності, рядок 1: кількість має бути більшою за нуль".into()
            ),
            (
                "goods[1].price".into(),
                "Цінності, рядок 2: ціна не може бути від'ємною".into()
            ),
        ]
    );
}

#[test]
fn an_act_without_values_is_not_posted() {
    let mut w = world();
    let doc = operation(&w, "2026-03-05", "RECEIPT", &[]);
    let err = w.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(
        fields(&err),
        vec![(
            "goods".into(),
            "Додайте хоча б одну цінність, яку приймаєте на зберігання або повертаєте".into()
        )]
    );
}

#[test]
fn the_policy_of_the_module_can_require_the_place() {
    let mut w = world();
    w.t.ok(
        "policy.set",
        json!({"org": w.org, "validFrom": "2026-01-01", "policy": {"template": {"requirePlace": true}}}),
    );
    let wheat = w.wheat;
    let mut doc = operation(&w, "2026-03-05", "RECEIPT", &[(wheat, "10", "8.50")]);
    doc["header"]["place"] = Value::Null;
    let err =
        w.t.err("doc.save", json!({"doc": doc.clone(), "post": true}));
    let errors = fields(&err);
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].0, "place");
    assert!(
        errors[0].1.starts_with("Вкажіть місце зберігання"),
        "{}",
        errors[0].1
    );
    // With the place it is posted.
    doc["header"]["place"] = json!(w.place);
    w.t.save_doc(doc, true);
}

#[test]
fn the_policy_option_is_declared_in_the_section_of_the_module() {
    let w = world();
    // Only the module's own options (the core declares its own: the details of the accounting
    // policy order `policy.engine.*` and the cost accounting scheme).
    let options: Vec<String> =
        w.t.app
            .policy_options()
            .map(|o| o.path())
            .filter(|p| p.starts_with("policy.template."))
            .collect();
    assert_eq!(options, vec!["policy.template.requirePlace".to_string()]);
}

#[test]
fn the_name_of_a_place_is_unique_in_the_organization() {
    let mut w = world();
    let err = w.t.err(
        "catalog.save",
        json!({"type": "template.item", "item": {"name": " склад № 2 ", "data": {"org": w.org, "address": "м. Вінниця"}}}),
    );
    assert_eq!(
        fields(&err),
        vec![(
            "name".into(),
            "Місце зберігання «склад № 2» в організації вже є: дайте іншу назву або виберіть наявне"
                .into()
        )]
    );
    // Another organization may have a place of the same name.
    let other = w.t.org("ТОВ «Інша»");
    w.t.catalog(
        "template.item",
        "Склад № 2",
        json!({"org": other, "address": "м. Київ"}),
    );
}

#[test]
fn a_place_needs_an_address() {
    let mut w = world();
    let err = w.t.err(
        "catalog.save",
        json!({"type": "template.item", "item": {"name": "Склад № 3", "data": {"org": w.org}}}),
    );
    let errors = fields(&err);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].0, "data.address");
}

#[test]
fn the_owner_of_the_catalog_fills_the_address_without_extra_spaces() {
    let mut w = world();
    // `CatalogType::fill` (on `&dyn PostingReads`) runs before the checks of the save
    let saved = w.t.ok(
        "catalog.save",
        json!({"type": "template.item", "item": {"name": "Склад № 5",
               "data": {"org": w.org, "address": "  м. Вінниця,   вул. Складська, 5 "}}}),
    );
    assert_eq!(saved["data"]["address"], "м. Вінниця, вул. Складська, 5");
}
