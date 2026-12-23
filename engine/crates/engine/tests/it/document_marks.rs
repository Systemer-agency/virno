//! Keyed marks that modules put on documents (`engine::marks`): a write keeps the mark of a
//! document of a marked type up to date (on its own save, on a save of a card its rule reads
//! (`DocMark::of_card`), and on a save of a document that names it (`DocMark::of_document`)), and a
//! reader reads an organization's marked documents by the key. A failure of the rule fails the
//! write; it never means «no mark».

use engine::marks::{DocMark, marked};
use engine::prelude::*;
use engine::testing::{FnDocument, TestApp};
use serde_json::json;

/// The card a marked order names, and whether it marks the order (`flag`) or breaks the rule
/// (`broken`).
fn card_of(d: &Document) -> Option<Id> {
    d.header
        .get("card")
        .and_then(Value::as_str)
        .and_then(|s| Id::parse(s).ok())
}

fn ids_naming(r: &ReadCtx<'_>, field: &str, id: Id) -> Result<Vec<Id>> {
    Ok(r.all_documents(&DocFilter {
        types: Some(vec!["mk_order".to_string()]),
        ..Default::default()
    })?
    .into_iter()
    .filter(|d| d.header.get(field).and_then(Value::as_str) == Some(id.to_string().as_str()))
    .map(|d| d.id)
    .collect())
}

/// An order is marked when its card is flagged; a cover names an order (this does not change the
/// rule here; it only names the order to recompute).
static MARK: DocMark = DocMark {
    code: "mk.flagged",
    types: &["mk_order"],
    document_sources: &["mk_cover"],
    card_sources: &["mk_card"],
    own_movements: false,
    rule: |r, d| {
        let Some(card) = card_of(d) else {
            return Ok(false);
        };
        let item = r.catalog_item(&card)?;
        if item.data.get("broken").and_then(Value::as_bool) == Some(true) {
            return Err(Error::business("правило позначки не може прочитати картку"));
        }
        Ok(item.data.get("flag").and_then(Value::as_bool) == Some(true))
    },
    of_document: |_, d| {
        Ok(d.header
            .get("order")
            .and_then(Value::as_str)
            .and_then(|s| Id::parse(s).ok())
            .into_iter()
            .collect())
    },
    of_card: |r, item| ids_naming(r, "card", item.id),
};

fn app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            m.catalog(
                CatalogTypeMeta::new("mk_card", "Картка", "Картки").fields(vec![
                    FieldMeta::boolean("flag", "Позначає"),
                    FieldMeta::boolean("broken", "Зламана"),
                ]),
            );
            m.document(FnDocument::new(
                DocumentTypeMeta::new("mk_order", "Наказ", "Накази", "test")
                    .field(FieldMeta::reference("card", "Картка", "mk_card")),
                |_ctx, _doc| Ok(MovementSet::new()),
            ));
            m.document(FnDocument::new(
                DocumentTypeMeta::new("mk_cover", "Покриття", "Покриття", "test").field(
                    FieldMeta::reference("order", "Наказ", "mk_order")
                        .link(engine::links::LinkKind::Mentions),
                ),
                |_ctx, _doc| Ok(MovementSet::new()),
            ));
            m.document_mark(&MARK);
        })
        .build()
}

fn marks(t: &TestApp, org: Id) -> Vec<Id> {
    t.read(|r| marked(r, &MARK, &org))
}

/// The card saved again with `data`.
fn save_card(t: &mut TestApp, card: Id, data: Value) {
    let mut item = t.ok("catalog.get", json!({"type": "mk_card", "id": card}));
    item["data"] = data;
    t.ok("catalog.save", json!({"type": "mk_card", "item": item}));
}

/// «Rebuilt = incremental» (for every `Derived`): the declared check finds that the marks the
/// writes maintained equal a replay of the rule, and after `ledgerd bases derived clear` and a
/// rebuild the reader gets the same marks.
fn rebuilt_equals_incremental(t: &mut TestApp, org: Id) {
    let incremental = marks(t, org);
    for d in engine::storage::tiers::check_base(&t.app, &t.conn).unwrap() {
        assert!(d.is_sound(), "{}: {:?}", d.name, d.problems);
    }
    engine::storage::tiers::clear(&t.app, &mut t.conn).unwrap();
    assert_eq!(marks(t, org), Vec::<Id>::new(), "cleared");
    engine::storage::tiers::rebuild_all(&t.app, &mut t.conn).unwrap();
    assert_eq!(marks(t, org), incremental, "rebuilt = incremental");
}

#[test]
fn a_mark_follows_the_document_and_the_card_it_reads() {
    let mut t = app();
    let org = t.org("ТОВ «Позначки»");
    let card = t.catalog("mk_card", "Картка 1", json!({"flag": true}));
    let order = t.post_doc(
        "mk_order",
        org,
        "2026-03-02",
        json!({"card": card}),
        json!({}),
    );
    assert_eq!(
        marks(&t, org),
        vec![order],
        "the posted order of a flagged card"
    );
    rebuilt_equals_incremental(&mut t, org);

    // The card no longer flags, so saving it recomputes the order's mark.
    save_card(&mut t, card, json!({"flag": false}));
    assert_eq!(marks(&t, org), Vec::<Id>::new());
    rebuilt_equals_incremental(&mut t, org);
    save_card(&mut t, card, json!({"flag": true}));
    assert_eq!(marks(&t, org), vec![order]);

    // A document that names the order recomputes its mark (the rule holds, so the mark stays).
    t.post_doc(
        "mk_cover",
        org,
        "2026-03-03",
        json!({"order": order}),
        json!({}),
    );
    assert_eq!(marks(&t, org), vec![order]);
    rebuilt_equals_incremental(&mut t, org);

    // Unposted, it is a draft, which has no mark.
    t.ok("doc.unpost", json!({"id": order}));
    assert_eq!(marks(&t, org), Vec::<Id>::new());
    // Another organization reads none of them.
    let other = t.org("ТОВ «Інша»");
    assert_eq!(marks(&t, other), Vec::<Id>::new());
}

#[test]
fn a_failing_rule_fails_the_write() {
    let mut t = app();
    let org = t.org("ТОВ «Позначки»");
    let card = t.catalog("mk_card", "Картка 1", json!({"flag": true}));
    let order = t.post_doc(
        "mk_order",
        org,
        "2026-03-02",
        json!({"card": card}),
        json!({}),
    );
    // Saving the card whose rule fails is rejected, not silently turned into «no mark».
    let mut item = t.ok("catalog.get", json!({"type": "mk_card", "id": card}));
    item["data"] = json!({"flag": true, "broken": true});
    let e = t.err("catalog.save", json!({"type": "mk_card", "item": item}));
    assert!(e.message.contains("mk.flagged"), "{e:?}");
    assert_eq!(
        marks(&t, org),
        vec![order],
        "the refused write changed nothing"
    );
}
