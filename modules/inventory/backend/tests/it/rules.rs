//! The module rules that only the provider of the costing protocol can break: a test document
//! writes what the calculator `inventory.costing` never writes. The legal operations are accounting
//! scenarios.

use engine::prelude::*;
use engine::testing::FnDocument;

use crate::common::{builder_with, id_of};

/// Restores the value of sugar by 100,00 without any earlier write-down: a `stock` movement marked
/// as a revaluation (Дт 281 Кт 716). The calculator restores only within the write-down the layers
/// carry (НП(С)БО 9 п. 28).
fn restoration() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::new("test_restore", "Відновлення", "Відновлення", "test")
            .moves(&["stock"])
            .field(FieldMeta::reference("item", "Номенклатура", "item"))
            .field(FieldMeta::reference("warehouse", "Склад", "warehouse")),
        |_ctx, doc| {
            let id = |f: &str| doc.header.get_id(f).ok().flatten().unwrap();
            let (wh, item) = (id("warehouse"), id("item"));
            let mut set = MovementSet::new();
            set.movement(
                RegMovement::receipt("stock")
                    .dim("warehouse", wh)
                    .dim("item", item)
                    .qty("qty", Qty::ZERO)
                    .amount("amount", Amount::from_int(100))
                    .attrs(json!({"revalue": true})),
            );
            set.entry(
                GlEntry::new("281", "716", Amount::from_int(100))
                    .dr_subs([item.to_string(), wh.to_string()]),
            );
            Ok(set)
        },
    )
    .checked()
}

#[test]
fn a_restoration_beyond_the_write_down_is_rolled_back() {
    let mut t = builder_with(
        |b| b,
        |app| {
            app.document(restoration());
        },
    )
    .build();
    let org = t.org("ТОВ «Склад»");
    t.set_policy(org, "2026-01-01", &AccountingPolicy::default());
    let wh = t.warehouse("Основний склад");
    let sugar = t.goods("Цукор");
    let receipt = t.doc_json(
        "test_receipt",
        org,
        "2026-03-01",
        json!({"warehouse": wh}),
        json!({"goods": [{"item": sugar, "qty": "10", "amount": "300"}]}),
    );
    id_of(&t.ok("doc.save", json!({"doc": receipt, "post": true})));
    let doc = t.doc_json(
        "test_restore",
        org,
        "2026-03-10",
        json!({"warehouse": wh, "item": sugar}),
        json!({}),
    );
    let err = t
        .call("doc.save", json!({"doc": doc, "post": true}))
        .unwrap_err();
    assert_eq!(err.code, 1008, "{}", err.message);
    let codes: Vec<&str> = err.data["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["code"].as_str().unwrap())
        .collect();
    assert_eq!(codes, vec!["inventory.nrv_restoration_within_writedown"]);
    let v = &err.data["violations"][0];
    // Restored 100,00 against write-downs 0,00.
    assert_eq!(v["details"]["restored"], "100.00");
    assert_eq!(v["details"]["writtenDown"], "0.00");
}
