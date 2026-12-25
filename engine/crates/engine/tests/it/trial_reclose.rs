//! Trial re-closing of a stale closed month (`engine::closing::trial`, `closing.trial.step`,
//! `closing.afterUpdate.step`): a new step version that writes the same rows gives a new mark, one
//! that writes other rows starts the chain, and a change by the accountant stays attributed to the
//! accountant, with its cause named.
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU32, Ordering};

use engine::prelude::*;
use engine::testing::TestApp;
use serde_json::{Value, json};

/// A closing step whose version and amount the test sets, to simulate a release that changes the
/// version of a step, with or without a change of what it writes.
struct VersionedStep {
    version: Arc<AtomicU32>,
    amount: Arc<AtomicI64>,
}

impl ClosingStep for VersionedStep {
    fn version(&self) -> u32 {
        self.version.load(Ordering::SeqCst)
    }
    fn code(&self) -> &str {
        "test_versioned"
    }
    fn label(&self) -> &str {
        "Тестовий крок із версією"
    }
    fn order(&self) -> u32 {
        44
    }
    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }
    fn posts_to(&self) -> &[&str] {
        &["92", "471"]
    }
    fn run(&self, _tx: &mut StepCtx<'_, '_>, _org: &Id, _period: Period) -> Result<StepOutcome> {
        let mut out = StepOutcome::default();
        let amount = Amount::from_int(self.amount.load(Ordering::SeqCst));
        out.movements
            .entry(GlEntry::new("92", "471", amount).content("Тестова проводка"));
        Ok(out)
    }
}

struct Setup {
    t: TestApp,
    org: Id,
    version: Arc<AtomicU32>,
    amount: Arc<AtomicI64>,
}

/// January and February closed by version 1 of the step, 100,00 a month.
fn setup() -> Setup {
    let version = Arc::new(AtomicU32::new(1));
    let amount = Arc::new(AtomicI64::new(100));
    let (v, a) = (version.clone(), amount.clone());
    let mut t = TestApp::builder()
        .today(kernel::parse_date("2026-03-20").unwrap())
        .configure(move |m| {
            m.closing_step(VersionedStep {
                version: v.clone(),
                amount: a.clone(),
            });
        })
        .build();
    let org = t.org("ТОВ «Версії»");
    for period in ["2026-01", "2026-02"] {
        let r = t.close_month(json!({"org": org, "period": period, "lock": false}));
        assert_eq!(r["closed"], true, "{r:#}");
    }
    Setup {
        t,
        org,
        version,
        amount,
    }
}

fn statuses(t: &mut TestApp, org: Id) -> Vec<String> {
    t.ok("closing.month.list", json!({"org": org, "year": 2026}))["months"]
        .as_array()
        .unwrap()
        .iter()
        .take(2)
        .map(|m| m["status"].as_str().unwrap().to_string())
        .collect()
}

/// The closing documents of the months, in order.
fn documents(t: &mut TestApp, org: Id) -> Vec<Value> {
    t.ok("closing.month.list", json!({"org": org, "year": 2026}))["months"]
        .as_array()
        .unwrap()
        .iter()
        .take(2)
        .map(|m| m["docId"].clone())
        .collect()
}

/// The calls of `closing.afterUpdate.step` until `more: false`: `did` and `period` of each.
fn after_update(t: &mut TestApp, org: Id) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    for _ in 0..20 {
        let r = t.ok("closing.afterUpdate.step", json!({"org": org}));
        out.push((r["did"].as_str().unwrap().to_string(), r["period"].clone()));
        if r["more"] != true {
            return out;
        }
    }
    panic!("the chain does not end: {out:?}");
}

fn kept_records(t: &TestApp) -> i64 {
    t.read(|ctx| {
        Ok(ctx.test_conn().query_row(
            "SELECT COUNT(*) FROM pri_core_audit_entries WHERE entity = 'PERIOD' AND action = 'TRIAL_KEPT'",
            [],
            |r| r.get(0),
        )?)
    })
}

/// `closing.trial.step`: `did` and `period`.
fn trial(t: &mut TestApp, org: Id) -> (String, Value) {
    let s = t.ok("closing.trial.step", json!({"org": org}));
    (s["did"].as_str().unwrap().to_string(), s["period"].clone())
}

/// Whether an upgrade left the organization something to close again: what the refill of a demo
/// base asks before its next month.
fn pending(t: &TestApp, org: Id) -> bool {
    t.read(|ctx| engine::closing::after_update::pending(ctx, &org))
}

fn did(d: &str, p: Value) -> (String, Value) {
    (d.to_string(), p)
}

/// A release changes a step's version but not what it writes, so the closed months are marked
/// «потребують перезакриття», with that step named. The trial re-closes each of them as a dry run
/// within the call's transaction and finds its closing identical row for row. The month gets a new
/// mark: it stays closed rather than reopened, the closing documents are the same, and the journal
/// says «зміни не впливають на закриття».
#[test]
fn a_new_version_of_a_step_that_changes_nothing_gives_a_new_mark() {
    let Setup {
        mut t,
        org,
        version,
        ..
    } = setup();
    let docs = documents(&mut t, org);
    assert!(!pending(&t, org));
    version.store(2, Ordering::SeqCst);
    assert_eq!(statuses(&mut t, org), ["NEEDS_RECLOSE", "NEEDS_RECLOSE"]);
    assert!(pending(&t, org));
    let impact = t.ok("closing.impact.start", json!({"org": org, "months": 1}));
    let reason = &impact["months"][0]["reasons"][0];
    assert_eq!(reason["kind"], "STEP", "{impact:#}");
    assert_eq!(
        reason["text"],
        "Оновлення програми змінило розрахунок кроку «Тестовий крок із версією» (версія 1 → 2)"
    );
    assert_eq!(trial(&mut t, org), did("KEPT", json!("2026-01")));
    // The program's chain runs the trial too.
    assert_eq!(
        after_update(&mut t, org),
        [
            ("KEPT".to_string(), json!("2026-02")),
            ("NOTHING".to_string(), Value::Null)
        ]
    );
    assert_eq!(trial(&mut t, org), did("NOTHING", Value::Null));
    assert_eq!(statuses(&mut t, org), ["CLOSED", "CLOSED"]);
    assert!(!pending(&t, org));
    assert_eq!(documents(&mut t, org), docs);
    assert_eq!(kept_records(&t), 2);
    let impact = t.ok("closing.impact.start", json!({"org": org}));
    assert_eq!(impact["upToDate"], true, "{impact:#}");
}

/// A release changes both a step's version and what it writes (100,00 → 150,00). The trial finds
/// that the program alone changed the closing of January. It keeps the attempt with its cause (a
/// second trial of the same state returns it without running), the month stays «потребує
/// перезакриття», and the `closing.afterUpdate.step` chain reopens both months and closes them
/// again.
#[test]
fn a_new_version_of_a_step_that_changes_the_rows_begins_the_chain() {
    let Setup {
        mut t,
        org,
        version,
        amount,
    } = setup();
    amount.store(150, Ordering::SeqCst);
    version.store(2, Ordering::SeqCst);
    let tried = t.ok("closing.trial.step", json!({"org": org}));
    assert_eq!(tried["did"], "DIFFERS", "{tried:#}");
    assert_eq!(tried["period"], "2026-01");
    assert_eq!(tried["program"], true);
    assert_eq!(tried["more"], false);
    assert_eq!(tried["causes"][0]["kind"], "STEP_VERSION");
    assert_eq!(tried["causes"][0]["from"], 1);
    assert_eq!(tried["causes"][0]["to"], 2);
    assert_eq!(statuses(&mut t, org), ["NEEDS_RECLOSE", "NEEDS_RECLOSE"]);
    assert_eq!(t.ok("closing.trial.step", json!({"org": org})), tried);
    let steps = after_update(&mut t, org);
    let did: Vec<&str> = steps.iter().map(|(d, _)| d.as_str()).collect();
    assert_eq!(
        did,
        ["REOPENED", "REOPENED", "CLOSED", "CLOSED"],
        "{steps:?}"
    );
    assert_eq!(statuses(&mut t, org), ["CLOSED", "CLOSED"]);
    assert_eq!(kept_records(&t), 0);
    // The closings now write what the step writes: 150,00 a month.
    let amounts: Vec<i64> = t.read(|ctx| {
        let mut stmt = ctx.test_conn().prepare(
            "SELECT amount FROM led_core_gl_entries WHERE source = 'test_versioned' ORDER BY date",
        )?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    });
    assert_eq!(amounts, [15000, 15000]);
}

/// The accountant posts a back-dated expense into a closed January, and the trial finds its closing
/// changed by the accountant's data. The program's chain reports nothing and reopens nothing, and
/// the month keeps the named document as its cause.
#[test]
fn a_change_of_the_accountant_that_changes_the_closing_keeps_its_cause() {
    let Setup { mut t, org, .. } = setup();
    t.manual(org, "2026-01-20", &[("92", "631", "40")]);
    assert_eq!(statuses(&mut t, org), ["NEEDS_RECLOSE", "NEEDS_RECLOSE"]);
    let tried = t.ok("closing.trial.step", json!({"org": org}));
    assert_eq!(tried["did"], "DIFFERS", "{tried:#}");
    assert_eq!(tried["program"], false);
    assert_eq!(tried["causes"][0]["input"]["kind"], "DOCUMENT", "{tried:#}");
    assert_eq!(
        after_update(&mut t, org),
        [("NOTHING".to_string(), Value::Null)]
    );
    assert_eq!(statuses(&mut t, org), ["NEEDS_RECLOSE", "NEEDS_RECLOSE"]);
    let impact = t.ok("closing.impact.start", json!({"org": org, "months": 1}));
    let reason = &impact["months"][0]["reasons"][0];
    assert_eq!(reason["kind"], "INPUT", "{impact:#}");
    assert!(
        reason["text"]
            .as_str()
            .unwrap_or_default()
            .contains("проведено після закриття"),
        "{impact:#}"
    );
}
