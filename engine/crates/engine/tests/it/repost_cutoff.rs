//! The early cutoff of a repost through the calculators (`engine::platform::ledger::cutoff`). A
//! document posted again with exactly the same rows makes the calculators replay only itself: the
//! later documents of its key read the books before them, which it left unchanged. A document whose
//! rows change makes them replay every later document, as without the cutoff. The work is counted
//! in SQL statements on the database connection (`store::perf::count_on`), which is deterministic
//! and independent of the machine.

use engine::prelude::*;
use engine::testing::TestApp;
use serde_json::json;

/// An organization with the first document of a `settlements` key (Дт 361 of the test counterparty
/// and contract), followed by `later` documents of the same key.
fn key_with(later: usize) -> (TestApp, Id) {
    let mut t = TestApp::builder()
        .today(kernel::parse_date("2026-04-20").unwrap())
        .build();
    let org = t.org("ТОВ «Відсічення»");
    t.set_policy(org, "2026-01-01", &engine::AccountingPolicy::default());
    let first = t.manual(org, "2026-03-02", &[("361", "703", "100")]);
    for n in 0..later {
        let sum = format!("{}", 10 + n);
        t.manual(org, "2026-03-03", &[("361", "703", &sum)]);
    }
    (t, first)
}

/// Counts the SQL statements `f` runs on the database of `t`.
fn statements(t: &mut TestApp, f: impl FnOnce(&mut TestApp)) -> u64 {
    let counter = store::perf::count_on(&mut t.conn).unwrap();
    f(t);
    counter.finish(&mut t.conn).unwrap().statements
}

/// «Провести» of the stored first document again.
fn repost_unchanged(later: usize) -> u64 {
    let (mut t, first) = key_with(later);
    statements(&mut t, |t| {
        t.ok("doc.post", json!({"id": first}));
    })
}

/// The first document saved with another amount and posted.
fn repost_changed(later: usize) -> u64 {
    let (mut t, first) = key_with(later);
    let mut doc = t.ok("doc.get", json!({"id": first}));
    doc["tables"]["entries"][0]["amount"] = json!("150");
    statements(&mut t, |t| {
        t.save_doc(doc, true);
    })
}

#[test]
fn a_repost_that_changes_nothing_costs_the_same_whatever_follows_it() {
    // The work of the repost does not grow with the number of later documents (without the cutoff,
    // `settlement_split` replays every one of them, ≈ 4 statements each).
    assert_eq!(repost_unchanged(5), repost_unchanged(40));
}

#[test]
fn a_repost_that_changes_the_rows_replays_what_follows_it() {
    // The changed document shifts the balance before every later one, so they are all replayed: at
    // least one statement for each of the 35 extra documents.
    let (few, many) = (repost_changed(5), repost_changed(40));
    assert!(
        many >= few + 35,
        "a changed document replayed {few} statements with 5 documents after it and {many} with 40"
    );
}
