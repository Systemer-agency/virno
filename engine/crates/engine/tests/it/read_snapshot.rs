//! One read of the database uses one snapshot. The folds of the books (the balance «now» less the
//! turnovers after a moment, read by several statements) are read inside a transaction; outside
//! one, `ReadCtx::folds` holds its own for the read. Within it, a posting that another connection
//! commits between two reads changes nothing the reader sees, and the next snapshot sees it.

use engine::prelude::*;
use engine::testing::{FnDocument, TestApp};
use engine::{AccountQuery, GlEntry, ReadSnapshot};
use serde_json::json;

#[test]
fn a_posting_committed_between_two_reads_of_a_snapshot_is_not_seen() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(FnDocument::new(
                DocumentTypeMeta::new("snap_doc", "Тест", "Тести", "test")
                    .field(FieldMeta::amount("amount", "Сума").required()),
                |_ctx, doc| {
                    let mut set = MovementSet::new();
                    set.entry(GlEntry::new("92", "631", doc.header.get_amount("amount")?));
                    Ok(set)
                },
            ));
        })
        .build();
    let org = t.org("ТОВ «Знімок»");
    t.post_doc(
        "snap_doc",
        org,
        "2026-01-15",
        json!({"amount": "100"}),
        json!({}),
    );
    let dir = std::env::temp_dir().join(format!("snapshot-{}", Id::new()));
    std::fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("base.db");
    t.conn
        .execute("VACUUM INTO ?1", [path.to_str().expect("path")])
        .expect("copy");
    let app = std::sync::Arc::clone(&t.app);
    let mut writer = app.open(&path).expect("writer");
    let reader = app.open(&path).expect("reader");
    let q = AccountQuery::new("92");
    let jan = MomentBound::end_of_day("2026-01-31".parse().expect("date"));
    let feb = MomentBound::end_of_day("2026-02-28".parse().expect("date"));

    let snapshot = ReadSnapshot::begin(&reader).expect("snapshot");
    let ctx = ReadCtx::new(&app, &reader);
    let before = (
        ctx.account_net(&org, &q, jan).expect("jan"),
        ctx.account_net(&org, &q, feb).expect("feb"),
    );
    assert_eq!(before, (Amount::from_int(100), Amount::from_int(100)));
    // Another connection posts in February, which changes both «now» and the turnovers after
    // January.
    let doc =
        json!({"type": "snap_doc", "org": org, "date": "2026-02-10", "header": {"amount": "50"}});
    app.call(&mut writer, "doc.save", json!({"doc": doc, "post": true}))
        .expect("the posting of the writer");
    let again = (
        ctx.account_net(&org, &q, jan).expect("jan"),
        ctx.account_net(&org, &q, feb).expect("feb"),
    );
    assert_eq!(again, before, "the snapshot sees one state of the books");
    drop(snapshot);

    let _next = ReadSnapshot::begin(&reader).expect("snapshot");
    let ctx = ReadCtx::new(&app, &reader);
    assert_eq!(
        ctx.account_net(&org, &q, jan).expect("jan"),
        Amount::from_int(100)
    );
    assert_eq!(
        ctx.account_net(&org, &q, feb).expect("feb"),
        Amount::from_int(150)
    );
    let _ = std::fs::remove_dir_all(&dir);
}
