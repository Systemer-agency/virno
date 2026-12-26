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
    /// The month (1–12) the step stops with an error; 0: none.
    fails_in: Arc<AtomicU32>,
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
    fn run(&self, _tx: &mut StepCtx<'_, '_>, _org: &Id, period: Period) -> Result<StepOutcome> {
        let mut out = StepOutcome::default();
        if period.month() == self.fails_in.load(Ordering::SeqCst) {
            return Err(Error::business(
                "Податки в документі «Нарахування НЗ-000001» застаріли",
            ));
        }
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
    fails_in: Arc<AtomicU32>,
}

/// January and February closed by version 1 of the step, 100,00 a month.
fn setup() -> Setup {
    let version = Arc::new(AtomicU32::new(1));
    let amount = Arc::new(AtomicI64::new(100));
    let fails_in = Arc::new(AtomicU32::new(0));
    let (v, a, f) = (version.clone(), amount.clone(), fails_in.clone());
    let mut t = TestApp::builder()
        .today(kernel::parse_date("2026-03-20").unwrap())
        .configure(move |m| {
            m.closing_step(VersionedStep {
                version: v.clone(),
                amount: a.clone(),
                fails_in: f.clone(),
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
        fails_in,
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
        ..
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

/// The closing records, the closing entries and the lock date: what must stay as it was.
fn closing_state(t: &TestApp, org: Id) -> Vec<String> {
    t.read(|ctx| {
        let mut out: Vec<String> = Vec::new();
        for sql in [
            "SELECT period || state || ran_at || fingerprint || versions || steps || locked || snapshot
               FROM pri_core_closing_periods WHERE org_id = ?1 ORDER BY period",
            "SELECT id || date || dr_account || cr_account || amount FROM led_core_gl_entries
              WHERE source = 'test_versioned' AND org_id = ?1 ORDER BY id",
            "SELECT lock_date FROM pri_core_period_locks WHERE org_id = ?1",
        ] {
            let mut stmt = ctx.test_conn().prepare(sql)?;
            let rows = stmt.query_map([org], |r| r.get::<_, String>(0))?;
            out.extend(rows.collect::<rusqlite::Result<Vec<_>>>()?);
        }
        Ok(out)
    })
}

fn notes(t: &mut TestApp, org: Id) -> Vec<Value> {
    t.ok("closing.month.list", json!({"org": org, "year": 2026}))["months"]
        .as_array()
        .unwrap()
        .iter()
        .take(2)
        .map(|m| m["note"].clone())
        .collect()
}

/// The closing of a month can no longer pass: an employee's card changed after the closing, which
/// is not an input of the month, so only the program seems to have changed. The program tries the
/// closing of the whole chain before it opens anything: both months stay closed exactly as they
/// were, whichever of them fails, and the screen names the month, the step and the document.
#[test]
fn a_chain_whose_trial_fails_opens_no_month() {
    for (failing, period, title) in [(1, "2026-01", "Січень 2026"), (2, "2026-02", "Лютий 2026")]
    {
        let Setup {
            mut t,
            org,
            version,
            amount,
            fails_in,
        } = setup();
        amount.store(150, Ordering::SeqCst);
        version.store(2, Ordering::SeqCst);
        fails_in.store(failing, Ordering::SeqCst);
        let before = closing_state(&t, org);
        let r = t.ok("closing.afterUpdate.step", json!({"org": org}));
        assert_eq!(r["did"], "LEFT", "{r:#}");
        assert_eq!(r["period"], period, "{r:#}");
        assert_eq!(r["more"], false, "{r:#}");
        let reason = r["reason"].as_str().unwrap().to_string();
        for part in [
            title,
            "«Тестовий крок із версією»",
            "Податки в документі «Нарахування НЗ-000001» застаріли",
            "лишилися закритими",
        ] {
            assert!(reason.contains(part), "{part}: {reason}");
        }
        assert_eq!(closing_state(&t, org), before);
        assert_eq!(statuses(&mut t, org), ["NEEDS_RECLOSE", "NEEDS_RECLOSE"]);
        for note in notes(&mut t, org) {
            assert_eq!(note["text"], reason.as_str(), "{note:#}");
        }
        // Asked again (the console): the same answer, and nothing is opened.
        assert_eq!(
            after_update(&mut t, org),
            [("LEFT".to_string(), json!(period))]
        );
        assert_eq!(closing_state(&t, org), before);

        // The accountant removed the obstacle: the chain passes, as any other.
        fails_in.store(0, Ordering::SeqCst);
        let did: Vec<String> = after_update(&mut t, org)
            .into_iter()
            .map(|(d, _)| d)
            .collect();
        assert_eq!(did, ["REOPENED", "REOPENED", "CLOSED", "CLOSED"]);
        assert_eq!(statuses(&mut t, org), ["CLOSED", "CLOSED"]);
        assert_eq!(notes(&mut t, org), [Value::Null, Value::Null]);
    }
}

/// The data changed while the chain was closing the months again: the months that stay open say
/// that the program opened them after an update and what to do. A base in which 0.24.0 left the
/// months open says the same: the note is read from the journal of changes.
#[test]
fn a_month_the_program_opened_and_did_not_close_says_so() {
    let Setup {
        mut t,
        org,
        version,
        amount,
        fails_in,
    } = setup();
    amount.store(150, Ordering::SeqCst);
    version.store(2, Ordering::SeqCst);
    let r = t.ok("closing.afterUpdate.step", json!({"org": org}));
    assert_eq!(r["did"], "REOPENED", "{r:#}");
    fails_in.store(1, Ordering::SeqCst);
    let did: Vec<String> = after_update(&mut t, org)
        .into_iter()
        .map(|(d, _)| d)
        .collect();
    assert_eq!(did, ["REOPENED", "FAILED"]);
    assert_eq!(statuses(&mut t, org), ["OPEN", "OPEN"]);
    for note in notes(&mut t, org) {
        assert_eq!(note["short"], "Відкрила програма", "{note:#}");
        let text = note["text"].as_str().unwrap();
        assert!(
            text.contains("після оновлення") && text.contains("січень 2026"),
            "{text}"
        );
    }
    // The accountant closes January: February still waits, and once closed it has no note.
    fails_in.store(0, Ordering::SeqCst);
    for (period, left) in [("2026-01", 1), ("2026-02", 0)] {
        let r = t.close_month(json!({"org": org, "period": period, "lock": false}));
        assert_eq!(r["closed"], true, "{r:#}");
        let open = notes(&mut t, org).iter().filter(|n| !n.is_null()).count();
        assert_eq!(open, left);
    }
}
