//! Reading an accounting month's documents by the month key (`period`, form A): whole documents and
//! heads (header and totals only) give the same documents with the same header.

use engine::meta::{DocumentTypeMeta, FieldMeta};
use engine::prelude::*;
use engine::testing::{FnDocument, TestApp};
use serde_json::json;

fn app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            m.document(FnDocument::new(
                DocumentTypeMeta::new("t_accrual", "Нарахування", "Нарахування", "test")
                    .number_prefix("НР-")
                    .fields(vec![
                        FieldMeta::new("period", "Місяць", engine::meta::FieldKind::String).key(),
                        FieldMeta::new("note", "Примітка", engine::meta::FieldKind::String),
                    ]),
                |_, _| Ok(MovementSet::new()),
            ));
        })
        .build()
}

/// Each part of a month's document head (id, number, date, header, totals) is read from its own
/// column; the totals are not read as the «на підставі» base document.
#[test]
fn the_heads_of_a_month_are_the_documents_without_their_tables() {
    let mut t = app();
    let org = t.org("ТОВ «Місяць»");
    let mut saved = Vec::new();
    for (date, period) in [("2026-04-02", "2026-03"), ("2026-03-31", "2026-03")] {
        let doc = t.doc_json(
            "t_accrual",
            org,
            date,
            json!({"period": period, "note": date}),
            json!({}),
        );
        saved.push(Id::parse(t.save_doc(doc, true)["id"].as_str().unwrap()).unwrap());
    }
    let p = "2026-03".parse::<Period>().unwrap();
    let whole = t.read(|ctx| ctx.posted_documents_of_period(&org, &["t_accrual"], p, p));
    let heads = t.read(|ctx| ctx.posted_document_heads_of_period(&org, &["t_accrual"], p, p));
    assert_eq!(whole.len(), 2);
    assert_eq!(heads.len(), 2);
    for (w, h) in whole.iter().zip(&heads) {
        assert_eq!(
            (h.id, &h.number, h.date, h.seq, h.status, h.based_on),
            (w.id, &w.number, w.date, w.seq, w.status, w.based_on)
        );
        assert_eq!(h.header, w.header);
        assert_eq!(h.totals, w.totals);
        assert!(h.tables.is_empty());
    }
    // In the order of the books: the document of 31.03 first.
    assert_eq!(heads[0].id, saved[1]);
    assert_eq!(heads[0].header.get("note"), Some(&json!("2026-03-31")));
}
