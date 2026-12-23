//! A card is saved under the same rule as a document: a value that the card's typed structure
//! cannot read (a code that the metadata keeps as text) is rejected with the other field errors
//! (1001) and not stored (`CatalogTypeMeta::data_checks`, declared by `data_of` along with the
//! structure, not by the type; for documents, `typed::bodies::unreadable_values`). The type here
//! has a code field with no pattern and no rule of its own, so only its structure rejects the
//! value.

use engine::prelude::*;
use engine::testing::TestApp;
use engine::typed::*;
use serde_json::json;

engine::catalog_kind!(ProbeBank = "t_probe_bank");

#[derive(CatalogFields, Debug, Clone, PartialEq)]
struct ProbeBankData {
    #[field(label = "МФО банку")]
    mfo: Option<engine::kernel::Mfo>,
    #[field(label = "Примітка")]
    note: Option<String>,
}

engine::typed_catalog!(ProbeBank => ProbeBankData);

fn app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            m.catalog(
                CatalogTypeMeta::new(ProbeBank::CODE, "Банк", "Банки").data_of::<ProbeBankData>(),
            );
        })
        .build()
}

#[test]
fn a_card_value_its_structure_cannot_read_is_refused_with_the_other_errors() {
    let mut t = app();
    let err = t.err(
        "catalog.save",
        json!({"type": ProbeBank::CODE, "item": {"name": "Банк",
               "data": {"mfo": "МФО?", "note": "текст читається", "noSuchField": 1}}}),
    );
    assert_eq!(err.code, 1001, "{err:?}");
    let mut fields: Vec<&str> = err.data["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .filter_map(|m| m["field"].as_str())
        .collect();
    fields.sort_unstable();
    assert_eq!(fields, ["data.mfo", "data.noSuchField"], "{err:?}");
    // A code that reads is stored.
    let saved = t.call(
        "catalog.save",
        json!({"type": ProbeBank::CODE, "item": {"name": "Банк", "data": {"mfo": "300001"}}}),
    );
    assert!(saved.is_ok(), "{saved:?}");
}
