//! Document verdicts: the posting rejection of an accrual whose stored taxes are behind the cards
//! is judged once per saved version and state of the data it reads, then taken without a trial
//! posting while nothing it read has changed.

use engine::prelude::*;
use engine::verdict::{reset_stats, stats};

use super::common::*;

/// The warning texts of a document response.
fn warnings(doc: &Value) -> Vec<String> {
    doc["warnings"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|w| w["message"].as_str().map(str::to_string))
        .collect()
}

/// `doc.get` of `id`: its warnings, how many judgements of documents it computed and how many
/// verdicts it took.
fn get_counted(t: &mut TestApp, id: Value) -> (Vec<String>, u64, u64) {
    reset_stats();
    let doc = t.ok("doc.get", json!({"id": id}));
    let s = stats();
    (warnings(&doc), s.document_judgements, s.verdict_hits)
}

/// `doc.get` of `id`: its warnings and how many judgements of documents it computed.
fn get(t: &mut TestApp, id: Value) -> (Vec<String>, u64) {
    let (w, judged, _) = get_counted(t, id);
    (w, judged)
}

/// The input classes of the stored verdict of `id` (for the assertion messages).
fn inputs(t: &TestApp, id: &Value) -> String {
    t.conn
        .query_row(
            "SELECT inputs FROM drv_core_document_verdicts WHERE doc_id = ?1",
            [id.as_str().unwrap_or_default()],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| "(none kept)".into())
}

fn stale(w: &[String]) -> bool {
    w.iter()
        .any(|m| m.contains("Податки в документі не відповідають"))
}

#[test]
fn a_payroll_is_judged_once_per_version_and_state_of_its_inputs() {
    let mut t = app();
    let org = t.org("ТОВ «Вердикт»");
    let other = t.org("ТОВ «Стороння»");
    let emp = veteran(&mut t, org, "Судимий С.", "20000");
    // An employee of another organization (her person card is shared between organizations, so
    // creating it writes to the database; it is made before the verdict).
    let stranger = veteran(&mut t, other, "Сторонній С.", "30000");
    reset_stats();
    let payroll = calculate_post(&mut t, org, "2026-03");
    let id = payroll["id"].clone();
    // The answer of the posting (the form of the document, read on a snapshot after the commit)
    // judged it and kept the verdict.
    assert_eq!(stats().document_judgements, 1, "the answer of the posting");

    // The first click takes the verdict the response kept, and so does the second.
    let (w, judged, hits) = get_counted(&mut t, id.clone());
    assert!(!stale(&w), "{w:?}");
    assert_eq!(
        (judged, hits),
        (0, 1),
        "the first click after the posting — nothing is computed: {}",
        inputs(&t, &id)
    );
    let (w, judged, hits) = get_counted(&mut t, id.clone());
    assert!(!stale(&w), "{w:?}");
    assert_eq!((judged, hits), (0, 1), "read again — nothing is computed");

    // A write in another organization (its employee's card and its payroll): nothing is judged.
    let mut card = t.ok("catalog.get", json!({"type": "employee", "id": stranger}));
    card["data"]["salary"] = json!("31000");
    t.ok(
        "catalog.save",
        json!({"type": "employee", "item": {"id": stranger, "name": card["name"], "data": card["data"]}}),
    );
    calculate_post(&mut t, other, "2026-03");
    let (_, judged, hits) = get_counted(&mut t, id.clone());
    assert_eq!(
        (judged, hits),
        (0, 1),
        "a write of another organization: {}",
        inputs(&t, &id)
    );
    // A write in this organization that the payroll does not read, a bank account and a manual
    // operation on the accounts (the payroll reads the documents of its types and its registers,
    // not the entries of other documents): nothing is judged.
    t.bank_account(org, "Поточний рахунок", "UAH", json!({}));
    t.manual(org, "2026-03-20", &[("311", "401", "100000")]);
    let (_, judged, hits) = get_counted(&mut t, id.clone());
    assert_eq!(
        (judged, hits),
        (0, 1),
        "an unrelated write of the organization: {}",
        inputs(&t, &id)
    );

    // The employee gets a disability status, so the ESV rate differs: judged once, then the posting
    // rejection is taken from the verdict.
    let mut card = t.ok("catalog.get", json!({"type": "employee", "id": emp}));
    card["data"]["disabled"] = json!(true);
    t.ok(
        "catalog.save",
        json!({"type": "employee", "item": {"id": emp, "name": card["name"], "data": card["data"]}}),
    );
    let (w, judged) = get(&mut t, id.clone());
    assert!(stale(&w), "the card changed the taxes: {w:?}");
    assert_eq!(judged, 1);
    let (w, judged) = get(&mut t, id.clone());
    assert!(stale(&w), "{w:?}");
    assert_eq!(judged, 0, "the stale verdict is kept too");
    // The warning is exactly the posting rejection.
    let err = t.err("doc.post", json!({"id": id}));
    assert!(
        err.message.contains("Перерахуйте документ"),
        "{}",
        err.message
    );

    // A new saved version is judged once, by the save response, and is current.
    let doc = t.ok("doc.get", json!({"id": id}));
    reset_stats();
    t.save_doc(doc, true);
    assert_eq!(stats().document_judgements, 1, "the answer of the save");
    let (w, judged, hits) = get_counted(&mut t, id.clone());
    assert!(!stale(&w), "{w:?}");
    assert_eq!((judged, hits), (0, 1), "the first click after the save");
}

/// A stale vacation average: a repost response shows the warning once. The posting check and the
/// form warnings read the same verdict, and the response does not repeat a message the form already
/// has.
#[test]
fn the_stale_average_is_warned_once_in_the_answer_of_a_repost() {
    let mut t = app_on("2026-05-25");
    let org = t.org("ТОВ «Середня»");
    let emp = veteran(&mut t, org, "Відпусткова В.", "36500");
    let months = monthly("2025-06", "2026-04");
    let rows: Vec<(&str, &str, &str, i64)> = months
        .iter()
        .map(|p| (p.as_str(), "salary", "36500", 0))
        .collect();
    history(&mut t, org, "2026-05-25", emp, &rows);
    // Posted 25.05 before the payroll of May: the average is preliminary.
    let vac = post_hr(
        &mut t,
        "hr.vacation",
        org,
        "2026-05-25",
        json!({"employee": emp, "vacationKind": "ANNUAL", "startDate": "2026-06-15", "endDate": "2026-06-28"}),
    );
    calculate_post(&mut t, org, "2026-05");
    let stale_avg = |w: &[String]| {
        w.iter()
            .filter(|m| m.contains("Розрахунок застарів"))
            .count()
    };
    let (w, _) = get(&mut t, json!(vac));
    assert_eq!(stale_avg(&w), 1, "the form: {w:?}");
    let answer = t.ok("doc.post", json!({"id": vac}));
    let w = warnings(&answer);
    assert_eq!(stale_avg(&w), 1, "the answer of the repost: {w:?}");
}

/// By design, a verdict is the result of the judging code, not only of its data. After a program
/// update (another build), opening the database rebuilds every derived declaration, so no verdict
/// of the old code remains. A verdict of the old build is not taken even if its counters still hold
/// (another process of the old build stored it after the rebuild): the new code judges it again,
/// then takes it.
#[test]
fn a_verdict_of_another_build_is_judged_again() {
    let mut t = app();
    let org = t.org("ТОВ «Вердикт»");
    veteran(&mut t, org, "Судимий С.", "20000");
    let payroll = calculate_post(&mut t, org, "2026-03");
    let id = payroll["id"].clone();
    let (_, judged, hits) = get_counted(&mut t, id.clone());
    assert_eq!((judged, hits), (0, 1), "{}", inputs(&t, &id));
    let old = engine::verdict::kept(&t.conn).expect("the kept verdicts");

    // The next program build over the same database: not current, so opening it rebuilds.
    let next = builder_on("2026-03-15")
        .server_build("the next build of the program")
        .try_build()
        .expect("the next build");
    assert!(!next.is_current(&t.conn).expect("is current"));
    next.init(&mut t.conn).expect("the opening");
    t.app = std::sync::Arc::new(next);
    let kept = |t: &TestApp| -> i64 {
        t.conn
            .query_row("SELECT count(*) FROM drv_core_document_verdicts", [], |r| {
                r.get(0)
            })
            .expect("count")
    };
    assert_eq!(kept(&t), 0, "no verdict of the old code is left");

    // Puts back the verdict of the old build, stamped with the current counters.
    engine::verdict::restore_kept(&t.conn, &old).expect("restore");
    engine::testing::unguarded(|| {
        t.conn.execute_batch(
            "UPDATE drv_core_document_verdicts SET
               seq_org = coalesce((SELECT seq FROM sys_core_change_seq s
                                    WHERE s.org_id = drv_core_document_verdicts.org_id), 0),
               seq_global = coalesce((SELECT seq FROM sys_core_change_seq WHERE org_id = ''), 0);",
        )
    })
    .expect("the stamp of now");
    assert_eq!(kept(&t), 1);
    let (w, judged, hits) = get_counted(&mut t, id.clone());
    assert!(!stale(&w), "{w:?}");
    assert_eq!((judged, hits), (1, 0), "judged again by the new code");
    let (_, judged, hits) = get_counted(&mut t, id.clone());
    assert_eq!((judged, hits), (0, 1), "then taken: {}", inputs(&t, &id));
}
