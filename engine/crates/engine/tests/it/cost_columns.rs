//! Cost columns of documents (`engine::document::cost_columns`): a posted document is read with the
//! cost from its entries, while its stored body keeps the estimate from filling; the journal sorts
//! by the posted sum, and Т12 `engine.cost_columns_equal_entries` reports an entry of the source
//! outside the rows. Modules declare their columns.
//!
//! The test type books its entries with the source `primary` on the lines of its rows
//! (`cost_line`): a row of 100,00 is booked as 100,00 + `shift`, as a calculator would book a cost
//! other than the fill estimate.

use engine::document::cost_columns::cost_line;
use engine::prelude::*;
use engine::testing::{FnDocument, TestApp};
use pretty_assertions::assert_eq;

/// The test type: rows of amounts, the estimate `total`, entries for each row booked at `shift`
/// above its amount (a header field), and one more entry at the header when `stray` is set.
fn cost_type() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::new("test_cost", "Списання", "Списання", "test")
            .field(FieldMeta::amount("shift", "Різниця"))
            .field(FieldMeta::amount("stray", "Поза рядками"))
            .table(TableMeta::new(
                "rows",
                "Рядки",
                vec![FieldMeta::amount("amount", "Сума")],
            ))
            .total_labels(&[("total", "Разом")])
            .lines_total("total", "rows", "amount")
            .cost_column("rows", "amount", "total", "primary")
            .writes_entries(),
        |_ctx, doc| {
            let shift = doc.header.get_amount("shift")?;
            let stray = doc.header.get_amount("stray")?;
            let rows = doc.rows("rows");
            let mut set = MovementSet::new();
            for (i, r) in rows.iter().enumerate() {
                let cost = r.get_amount("amount")? + shift;
                set.entry(GlEntry::new("949", "719", cost).line(cost_line(rows.len(), i, 0)?));
            }
            if !stray.is_zero() {
                set.entry(GlEntry::new("949", "719", stray));
            }
            Ok(set)
        },
    )
    .with_recalc(|_ctx, doc| {
        let mut sum = Amount::ZERO;
        for r in doc.rows("rows") {
            sum += r.get_amount("amount")?;
        }
        doc.totals.put("total", sum);
        Ok(())
    })
    .checked()
}

fn app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            m.document(cost_type());
        })
        .build()
}

/// The stored `totals.total` of a document (its body as saved).
fn stored_total(t: &TestApp, id: &str) -> String {
    let id = id.to_string();
    t.read(move |ctx| {
        Ok(ctx.test_conn().query_row(
            "SELECT json_extract(body, '$.totals.total') FROM pri_core_documents WHERE id = ?1",
            [id],
            |r| r.get::<_, String>(0),
        )?)
    })
}

#[test]
fn a_posted_document_shows_the_cost_of_its_entries() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    let doc = t.doc_json(
        "test_cost",
        org,
        "2026-03-10",
        json!({"shift": "10"}),
        json!({"rows": [{"amount": "100"}, {"amount": "20"}]}),
    );
    // A draft: the estimate of its fill.
    let draft = t.ok("doc.save", json!({"doc": doc}));
    let id = draft["id"].as_str().unwrap().to_string();
    assert_eq!(draft["totals"]["total"], "120.00");
    // posted: 100 + 10 and 20 + 10 of the entries, 140,00 in all
    let posted = t.ok("doc.post", json!({"id": id}));
    assert_eq!(
        posted["tables"]["rows"][0]["amount"], "110.00",
        "{posted:#}"
    );
    let got = t.ok("doc.get", json!({"id": id}));
    assert_eq!(got["tables"]["rows"][0]["amount"], "110.00", "{got:#}");
    assert_eq!(got["tables"]["rows"][1]["amount"], "30.00");
    assert_eq!(got["totals"]["total"], "140.00");
    // The journal shows the sum of the entries; the stored body keeps the estimate.
    let list = t.ok("doc.list", json!({"types": ["test_cost"]}));
    assert_eq!(list["items"][0]["total"], "140.00", "{list:#}");
    assert_eq!(stored_total(&t, &id), "120.00");
    // unposted: no entries, the estimate again
    let unposted = t.ok("doc.unpost", json!({"id": id}));
    assert_eq!(unposted["totals"]["total"], "120.00", "{unposted:#}");
    assert_eq!(stored_total(&t, &id), "120.00");
}

#[test]
fn the_journal_sorts_a_posted_document_by_the_sum_of_its_entries() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    // 100,00 estimated, 160,00 booked; 150,00 estimated and booked
    let mut ids = Vec::new();
    for (amount, shift) in [("100", "60"), ("150", "0")] {
        let doc = t.doc_json(
            "test_cost",
            org,
            "2026-03-10",
            json!({"shift": shift}),
            json!({"rows": [{"amount": amount}]}),
        );
        let saved = t.ok("doc.save", json!({"doc": doc, "post": true}));
        ids.push(saved["id"].as_str().unwrap().to_string());
    }
    let list = t.ok(
        "doc.list",
        json!({"types": ["test_cost"], "orderBy": "TOTAL", "ascending": true}),
    );
    let order: Vec<&str> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["id"].as_str().unwrap())
        .collect();
    // 150,00 before 160,00 (by the estimate it would be 100,00 first)
    assert_eq!(order, vec![ids[1].as_str(), ids[0].as_str()], "{list:#}");
}

#[test]
fn an_entry_of_the_source_outside_the_rows_is_a_defect() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    let doc = t.doc_json(
        "test_cost",
        org,
        "2026-03-10",
        json!({"stray": "5"}),
        json!({"rows": []}),
    );
    t.ok("doc.save", json!({"doc": doc, "post": true}));
    let r = t.ok("integrity.start", json!({}));
    let found: Vec<serde_json::Value> = ["violations", "findings"]
        .iter()
        .flat_map(|l| r[*l].as_array().cloned().unwrap_or_default())
        .filter(|v| {
            v["code"].as_str().or_else(|| v["rule"].as_str())
                == Some("engine.cost_columns_equal_entries")
        })
        .collect();
    assert_eq!(found.len(), 1, "{r:#}");
    // No row shows the entry's 5,00. An entry of the posting takes its own line, so only a table
    // without rows leaves it outside; the numbering of a calculator's requests is checked against
    // their rows.
    assert_eq!(found[0]["details"]["document"], "0.00", "{r:#}");
    assert_eq!(found[0]["details"]["entries"], "5.00");
}

#[test]
fn a_cost_column_that_is_no_amount_of_a_table_stops_the_build() {
    let err = TestApp::builder()
        .configure(|m| {
            m.document(FnDocument::new(
                DocumentTypeMeta::new("test_cost_bad", "Списання", "Списання", "test")
                    .table(TableMeta::new(
                        "rows",
                        "Рядки",
                        vec![FieldMeta::string("note", "Примітка")],
                    ))
                    .cost_column("rows", "note", "total", "primary")
                    .cost_column("rows", "cost", "total", "primary"),
                |_ctx, _doc| Ok(MovementSet::new()),
            ));
        })
        .try_build()
        .err()
        .expect("the build refuses the declaration")
        .to_string();
    assert!(
        err.contains("`rows.note`: the column is not an amount"),
        "{err}"
    );
    assert!(err.contains("`rows.cost`: no column `cost`"), "{err}");
    assert!(err.contains("the total `total` has no label"), "{err}");
    assert!(err.contains("one cost column per type"), "{err}");
}
