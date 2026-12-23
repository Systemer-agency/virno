//! The calculation stamp of documents paid by an average (`mod_payroll::domain::average_stamp`):
//! while the fingerprint of the stamp's base period holds, the posting takes the checks of the
//! books from the stamp of the fill, and the fingerprint changes whenever a month of the base
//! period changes.
//!
//! The organization keeps its books from 01.01.2026; the employee has worked since 01.03.2025 for
//! 10 000,00. The payrolls of January and February 2026 are posted, that of March is not, so a
//! document of April has the base period April 2025 – March 2026 with nine months before the start
//! of accounting without initial data (unknown) and March not accrued yet. The average warns of
//! both.

use super::common::*;
use engine::prelude::*;
use mod_payroll::domain::average_stamp::stamped;
use mod_payroll::payroll::calc::average::AverageInputs;
use mod_payroll::payroll::registers::payroll_accruals::history_bound;

/// The warning about months before the start of accounting without earnings.
const UNKNOWN: &str = "Початкові дані для середнього заробітку";
/// The warning about a month of the base period not accrued yet.
const NOT_ACCRUED: &str = "Зарплату за березень 2026 ще не нараховано";

struct Base {
    t: TestApp,
    org: Id,
    emp: Id,
}

fn base() -> Base {
    let mut t = app_on("2026-04-20");
    let org = t.catalog(
        "organization",
        "ТОВ «Відбиток»",
        json!({"edrpou": "30000901", "ipn": "300000000901", "vatPayer": true,
               "taxSystem": "GENERAL", "accountingStartDate": "2026-01-01"}),
    );
    let emp = employee(
        &mut t,
        org,
        "Ткаченко Ірина Петрівна",
        "10000",
        json!({"hireDate": "2025-03-01", "sickPayPercent": 100}),
    );
    calculate_post(&mut t, org, "2026-01");
    calculate_post(&mut t, org, "2026-02");
    Base { t, org, emp }
}

fn draft(b: &mut Base, doc_type: &str, header: Value) -> Id {
    let doc = b.t.save_doc(
        json!({"type": doc_type, "org": b.org, "date": "2026-04-10", "header": header}),
        false,
    );
    doc_id(&doc)
}

/// Whether the stored document's stamp still holds on the current data.
fn stands(t: &TestApp, id: Id) -> bool {
    t.read(|ctx| {
        let doc = ctx.document(&id)?;
        Ok(stamped(&doc, |p| prints_stand(ctx, &doc, p))?.is_some())
    })
}

/// The employee of a stored document (`employee` in its header).
fn employee_of(doc: &engine::document::Document) -> Option<Id> {
    doc.header
        .get("employee")
        .and_then(Value::as_str)
        .and_then(|s| Id::parse(s).ok())
}

/// Whether the fingerprints in a stored document's stamp still hold on the current data.
fn prints_stand(
    ctx: &engine::ctx::ReadCtx<'_>,
    doc: &engine::document::Document,
    prints: &[Value],
) -> engine::error::Result<bool> {
    match employee_of(doc) {
        Some(e) => AverageInputs::stands(
            ctx,
            &doc.org,
            engine::typed::Ref::new(e),
            history_bound(doc),
            Some(engine::typed::AnyDocRef(doc.id)),
            prints,
        ),
        None => Ok(false),
    }
}

/// The stamp of a fresh draft holds, and a user's posting takes the checks of the books from it
/// (the average is checked at posting, not on the form): while March is not accrued, the sick leave
/// and the maternity leave are rejected; for the others, the posting response reports the gaps of
/// the base period (`gaps`). The payroll of March changes the fingerprint.
fn stamp_follows_the_base(
    doc_type: &str,
    refused: bool,
    gaps: &[&str],
    header: impl Fn(Id) -> Value,
) {
    let mut b = base();
    let header = header(b.emp);
    let id = draft(&mut b, doc_type, header);
    assert!(stands(&b.t, id), "{doc_type}: the stamp of the fill stands");
    let posted = b.t.call("doc.post", json!({"id": id}));
    if refused {
        let e = posted.expect_err("refused while March is not accrued");
        assert!(
            e.message.contains(NOT_ACCRUED) || e.data.to_string().contains(NOT_ACCRUED),
            "{doc_type}: the refusal of the stamp names March: {} {}",
            e.message,
            e.data
        );
    } else {
        let answer = posted.unwrap_or_else(|e| panic!("{doc_type}: posted: {}", e.message));
        let all = answer["warnings"].to_string();
        for gap in gaps {
            assert!(
                all.contains(gap),
                "{doc_type}: the posting warns of the gaps of the base ({gap}): {all}"
            );
        }
        assert!(
            stands(&b.t, id),
            "{doc_type}: the posting stamps the document filled"
        );
    }
    // The payroll of March, the last month of the base period, changes the fingerprint.
    calculate_post(&mut b.t, b.org, "2026-03");
    assert!(
        !stands(&b.t, id),
        "{doc_type}: the payroll of a base month breaks the stamp"
    );
}

#[test]
fn sick_leave_stamp_follows_the_base() {
    stamp_follows_the_base("payroll.sick_leave", true, &[], |emp| {
        json!({"employee": emp, "certificate": "ЕЛН-0901", "cause": "ILLNESS",
               "startDate": "2026-04-06", "endDate": "2026-04-10"})
    });
}

#[test]
fn maternity_leave_stamp_follows_the_base() {
    stamp_follows_the_base("payroll.maternity_leave", true, &[], |emp| {
        json!({"employee": emp, "certificate": "0901-0001", "duration": "NORMAL",
               "startDate": "2026-04-06"})
    });
}

#[test]
fn average_payment_stamp_follows_the_base() {
    // Порядок № 100, 2 months: February and March 2026, after the start of accounting
    stamp_follows_the_base("payroll.average_payment", false, &[NOT_ACCRUED], |emp| {
        json!({"employee": emp, "reason": "DONOR", "startDate": "2026-04-06",
               "endDate": "2026-04-07", "basis": "Довідка закладу охорони здоров'я"})
    });
}

#[test]
fn vacation_stamp_follows_the_base() {
    // Порядок № 100, 12 months: April 2025 – March 2026, the history read through the eve of the
    // vacation
    stamp_follows_the_base("hr.vacation", false, &[UNKNOWN, NOT_ACCRUED], |emp| {
        json!({"employee": emp, "vacationKind": "ANNUAL",
               "startDate": "2026-04-13", "endDate": "2026-04-17"})
    });
}

/// The messages of the events logged on this thread while `f` runs.
fn logged<R>(f: impl FnOnce() -> R) -> (R, Vec<String>) {
    use std::sync::{Arc, Mutex};
    use tracing::span;

    struct Message<'a>(&'a mut String);
    impl tracing::field::Visit for Message<'_> {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            if field.name() == "message" {
                *self.0 = format!("{value:?}");
            }
        }
    }
    struct Capture(Arc<Mutex<Vec<String>>>);
    impl tracing::Subscriber for Capture {
        fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
            span::Id::from_u64(1)
        }
        fn record(&self, _: &span::Id, _: &span::Record<'_>) {}
        fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            let mut message = String::new();
            event.record(&mut Message(&mut message));
            self.0.lock().expect("the log").push(message);
        }
        fn enter(&self, _: &span::Id) {}
        fn exit(&self, _: &span::Id) {}
    }
    let out = Arc::new(Mutex::new(Vec::new()));
    let r = tracing::subscriber::with_default(Capture(Arc::clone(&out)), f);
    let messages = out.lock().expect("the log").clone();
    (r, messages)
}

/// The stamp `text` as an earlier program version, without versioned fingerprints, stored it: its
/// prints have no `version`, and their context is a digest of the `Debug` of the terms. This is the
/// shape of stamps in demo databases with unversioned fingerprints
/// (`{from, last, months, context}`, the context `{hash, ids}`).
fn as_kept_before_versions(text: &str) -> String {
    let mut stamp: Value = serde_json::from_str(text).expect("a stamp");
    let prints = stamp["prints"].as_array_mut().expect("the prints");
    assert!(!prints.is_empty(), "the fill fingerprints its base");
    for p in prints {
        let p = p.as_object_mut().expect("a print");
        assert_eq!(
            p.remove("version"),
            Some(json!(2)),
            "a stamp of now has version 2"
        );
        p["context"]["hash"] = json!("afd43c03a07493e6");
        let mut keys: Vec<&str> = p.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["context", "from", "last", "months"]);
    }
    stamp.to_string()
}

/// A database written by a program version without versioned fingerprints: a document filled then
/// has an unversioned fingerprint in its stamp. Such a stamp never holds: the posting computes the
/// average in full, and the log says why. The full computation gives the same sums as the document
/// has, and the next fill stamps the current fingerprint, which holds.
#[test]
fn a_stamp_without_a_version_is_computed_in_full_and_stamped_anew() {
    let mut b = base();
    let header = json!({"employee": b.emp, "vacationKind": "ANNUAL",
                        "startDate": "2026-04-13", "endDate": "2026-04-17"});
    let id = draft(&mut b, "hr.vacation", header);
    assert!(stands(&b.t, id), "the stamp of now stands");
    let stored = b.t.ok("doc.get", json!({"id": id}));
    let text = stored["header"]["averageStamp"]
        .as_str()
        .expect("the stamp of the fill");
    let old = as_kept_before_versions(text);

    // A stamp stored before fingerprint versions never holds, and the log gives the reason.
    let (old_stands, log) = logged(|| {
        b.t.read(|ctx| {
            let mut doc = ctx.document(&id)?;
            doc.header.insert(
                mod_payroll::domain::average_stamp::STAMP_FIELD.to_string(),
                Value::String(old.clone()),
            );
            Ok(stamped(&doc, |p| prints_stand(ctx, &doc, p))?.is_some())
        })
    });
    assert!(!old_stands, "a stamp without a version is computed in full");
    assert!(
        log.iter()
            .any(|m| m.contains("older version") && m.contains("version 0 of 2")),
        "the log names the reason: {log:#?}"
    );

    // The full computation gives the document's sums and a current stamp.
    let mut kept = stored.clone();
    kept["header"]["averageStamp"] = json!(old);
    let refilled = b.t.ok("doc.recalculate", json!({"doc": kept}));
    assert!(stored["header"]["avgDaily"].is_string(), "{stored:#}");
    for field in ["avgDaily", "amount", "toPay", "pdfo", "militaryLevy"] {
        assert_eq!(
            refilled["header"][field], stored["header"][field],
            "{field}: the same sum"
        );
    }
    assert_eq!(refilled["tables"], stored["tables"], "the same rows");
    assert_eq!(
        refilled["header"]["averageStamp"], stored["header"]["averageStamp"],
        "the next fill stamps the fingerprint of now"
    );
}
