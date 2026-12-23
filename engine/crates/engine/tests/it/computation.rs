//! Computations in parts (`engine::usecase::Computation`, `engine::platform::steps::computation`):
//! the posting purity check of a period (`integrity.repost.start`) runs as a task, one month per
//! part. A task driven part by part, including a part that gave way to a writer and was retried,
//! gives the same result as one uninterrupted run; its progress counts the months; and it keeps
//! nothing: no journal operation, no feed change, and the books stay as they were.

use engine::prelude::*;
use engine::testing::{TestApp, amount};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

fn app() -> TestApp {
    TestApp::builder()
        .today(kernel::parse_date("2026-05-20").unwrap())
        .build()
}

/// An organization with documents in January, February and April, none in March (Інструкція № 291:
/// рах. 361, 703, 92, 631).
fn quarter_of_work(t: &mut TestApp) -> Id {
    let org = t.org("ТОВ «Частини»");
    t.set_policy(org, "2026-01-01", &engine::AccountingPolicy::default());
    t.manual(org, "2026-01-15", &[("361", "703", "1000")]);
    t.manual(org, "2026-01-20", &[("92", "631", "300")]);
    t.manual(org, "2026-02-10", &[("92", "631", "400")]);
    t.manual(org, "2026-04-10", &[("361", "703", "500")]);
    org
}

fn params(org: Id) -> Value {
    json!({"org": org, "from": "2026-01-01", "to": "2026-04-30"})
}

/// The number of rows in a table.
fn count(t: &TestApp, table: &str) -> i64 {
    t.conn
        .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

/// The task as `job.get` shows it.
fn view(t: &mut TestApp, job: Id) -> Value {
    t.ok("job.get", json!({"id": job}))
}

#[test]
fn a_check_driven_part_by_part_with_a_part_that_gave_way_equals_one_run() {
    let mut t = app();
    let org = quarter_of_work(&mut t);
    let me = Actor::system().clone();
    // One run: the engine drives the task to its end, the answer is the result.
    let once = t.ok("integrity.repost.start", params(org));
    assert_eq!(once["ok"], true, "{once:#}");
    assert_eq!(once["reposted"], 4, "{once:#}");
    let operations = count(&t, "pri_core_audit_operations");
    let feed = count(&t, "sys_core_change_feed");

    // The same check part by part: the start returns the task, with one month per part.
    let ticket = t
        .app
        .call_as_later(&mut t.conn, &me, "integrity.repost.start", params(org))
        .unwrap()
        .answer;
    let job = engine::platform::steps::pending(&ticket).expect("a task");
    assert_eq!(ticket["$job"]["total"], 4, "{ticket:#}");
    let mut seen = Vec::new();
    for part in 1..=4u64 {
        // A writer waits while the part runs: the part gives way, none of its work is kept, and the
        // task stays where it was.
        let gave_way = engine::platform::trial::give_way_at_once(|| {
            engine::platform::steps::drive_step(&t.app, &mut t.conn, &me, &job)
        })
        .expect_err("the part gave way");
        assert_eq!(gave_way.code(), 1009, "{gave_way}");
        assert_eq!(gave_way.data()["kind"], "GAVE_WAY", "{}", gave_way.data());
        let before = view(&mut t, job);
        assert_eq!(before["state"], "RUNNING", "{before:#}");
        assert_eq!(before["done"], part - 1, "{before:#}");
        // The database is free again, so the same part runs once more.
        let after = engine::platform::steps::drive_step(&t.app, &mut t.conn, &me, &job)
            .unwrap()
            .0;
        seen.push((after["done"].clone(), after["state"].clone()));
    }
    assert_eq!(
        seen,
        vec![
            (json!(1), json!("RUNNING")),
            (json!(2), json!("RUNNING")),
            (json!(3), json!("RUNNING")),
            (json!(4), json!("DONE")),
        ]
    );
    let done = view(&mut t, job);
    assert_eq!(done["result"], once, "the parts gave another result");
    // Nothing is kept: neither the runs nor the parts create a journal operation or a change.
    assert_eq!(count(&t, "pri_core_audit_operations"), operations);
    assert_eq!(count(&t, "sys_core_change_feed"), feed);
}

#[test]
fn a_check_of_a_period_refuses_a_bad_period_before_it_starts() {
    let mut t = app();
    let org = quarter_of_work(&mut t);
    let err = t.err(
        "integrity.repost.start",
        json!({"org": org, "from": "2026-04-01", "to": "2026-01-31"}),
    );
    assert_eq!(err.code, 1001, "{}", err.message);
    let tasks = count(&t, "sys_core_jobs");
    assert_eq!(tasks, 0, "a refused start keeps no task");
}

#[test]
fn a_cancelled_check_ends_with_its_reason_and_no_result() {
    let mut t = app();
    let org = quarter_of_work(&mut t);
    let me = Actor::system().clone();
    let ticket = t
        .app
        .call_as_later(&mut t.conn, &me, "integrity.repost.start", params(org))
        .unwrap()
        .answer;
    let job = engine::platform::steps::pending(&ticket).expect("a task");
    engine::platform::steps::drive_step(&t.app, &mut t.conn, &me, &job).unwrap();
    t.ok("job.cancel", json!({"id": job}));
    let after = engine::platform::steps::drive_step(&t.app, &mut t.conn, &me, &job)
        .unwrap()
        .0;
    assert_eq!(after["state"], "CANCELLED", "{after:#}");
    assert_eq!(after["done"], 1, "{after:#}");
    assert!(after["result"].is_null(), "{after:#}");
}

/// The task of `method` driven part by part, each part first giving way to a writer: the
/// progress after each part, and the task as `job.get` shows it at its end.
fn driven(t: &mut TestApp, method: &str, params: Value) -> (Vec<(Value, Value)>, Value) {
    let me = Actor::system().clone();
    let ticket = t
        .app
        .call_as_later(&mut t.conn, &me, method, params)
        .unwrap()
        .answer;
    let job = engine::platform::steps::pending(&ticket).expect("a task");
    let total = ticket["$job"]["total"].as_u64().expect("total");
    let mut seen = Vec::new();
    for part in 1..=total {
        let gave_way = engine::platform::trial::give_way_at_once(|| {
            engine::platform::steps::drive_step(&t.app, &mut t.conn, &me, &job)
        })
        .expect_err("the part gave way");
        assert_eq!(gave_way.code(), 1009, "{method}: {gave_way}");
        assert_eq!(view(t, job)["done"], part - 1, "{method}");
        let after = engine::platform::steps::drive_step(&t.app, &mut t.conn, &me, &job)
            .unwrap()
            .0;
        seen.push((after["done"].clone(), after["state"].clone()));
    }
    (seen, view(t, job))
}

/// The progress of `n` parts: `RUNNING` for all but the last, which is `DONE`.
fn parts(n: u64) -> Vec<(Value, Value)> {
    (1..=n)
        .map(|k| (json!(k), json!(if k == n { "DONE" } else { "RUNNING" })))
        .collect()
}

/// The heavy review (`review.recalculation.start`): one part for the rules, then one per month.
/// Driven part by part, with parts that gave way, it gives the answer of a single run (except the
/// check time) and keeps nothing.
#[test]
fn the_heavy_review_driven_part_by_part_equals_one_run() {
    let mut t = app();
    let org = quarter_of_work(&mut t);
    // 643 (an active account) has a credit balance from January on, so the dry run of every month's
    // closing warns of it: every part has remarks of the same check.
    t.manual(org, "2026-01-25", &[("703", "643", "100")]);
    let without_time = |mut v: Value| {
        v.as_object_mut().unwrap().remove("checkedAt");
        v
    };
    let once = t.ok("review.recalculation.start", params(org));
    assert!(
        once["summary"].as_array().is_some_and(|s| !s.is_empty()),
        "{once:#}"
    );
    let operations = count(&t, "pri_core_audit_operations");
    let feed = count(&t, "sys_core_change_feed");
    let (seen, done) = driven(&mut t, "review.recalculation.start", params(org));
    // The rules, then January … April.
    assert_eq!(seen, parts(5));
    assert_eq!(
        without_time(done["result"].clone()),
        without_time(once.clone())
    );
    // A check's summary gathered from the parts counts its remarks from every part. The parts are
    // merged by the same code as one run, so this checks that the merge keeps the remarks.
    let remarks = once["remarks"].as_array().unwrap();
    let mut spread = false;
    for s in once["summary"].as_array().unwrap() {
        let mine: Vec<&Value> = remarks
            .iter()
            .filter(|r| r["check"] == s["check"])
            .collect();
        assert_eq!(s["total"], json!(mine.len()), "{s:#}");
        let by_severity: u64 = s["bySeverity"]
            .as_object()
            .unwrap()
            .values()
            .map(|n| n.as_u64().unwrap())
            .sum();
        assert_eq!(json!(by_severity), json!(mine.len()), "{s:#}");
        let months: std::collections::BTreeSet<String> = mine
            .iter()
            .filter_map(|r| r["period"].as_str().map(|p| p[..7].to_string()))
            .collect();
        spread |= months.len() > 1;
    }
    assert!(
        spread,
        "no check has remarks in two months: the merge is not exercised"
    );
    assert_eq!(count(&t, "pri_core_audit_operations"), operations);
    assert_eq!(count(&t, "sys_core_change_feed"), feed);
}

/// The full rules check (`integrity.start`): one part per month of an organization's documents,
/// with the state rules last. Driven part by part, with parts that gave way, it gives the same
/// answer as one run and as the one-pass check of the area, with the violations of two
/// organizations in the order of the books.
#[test]
fn the_full_check_driven_part_by_part_equals_one_pass() {
    let mut t = app();
    let org = quarter_of_work(&mut t);
    let other = t.org("ТОВ «Друга»");
    t.set_policy(other, "2026-01-01", &engine::AccountingPolicy::default());
    let feb = t.manual(other, "2026-02-12", &[("92", "631", "200")]);
    let apr = t.manual(org, "2026-04-20", &[("92", "631", "100")]);
    // Drafts with entries behind the engine's back: a violation of a document rule in each.
    for doc in [feb, apr] {
        engine::testing::unguarded(|| {
            t.conn.execute(
                "UPDATE pri_core_documents SET status = 'DRAFT' WHERE id = ?1",
                [doc.to_string()],
            )
        })
        .unwrap();
    }
    let once = t.ok("integrity.start", json!({}));
    assert_eq!(once["ok"], false, "{once:#}");
    let pass = t.read(|ctx| engine::platform::integrity::check_area_full(ctx, &Default::default()));
    let mut pass = json!({"ok": pass.violations.is_empty(), "violations": pass.violations,
                          "findings": pass.findings});
    // The response omits the findings when there are none.
    if pass["findings"] == json!([]) {
        pass.as_object_mut().unwrap().remove("findings");
    }
    assert_eq!(once, pass, "one run is the check of the area in one pass");
    let documents: Vec<&Value> = once["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| &v["document"])
        .collect();
    let mut by_org = [(org, apr), (other, feb)];
    by_org.sort();
    assert_eq!(
        documents,
        by_org
            .iter()
            .map(|(_, d)| json!(d))
            .collect::<Vec<_>>()
            .iter()
            .collect::<Vec<_>>(),
        "the organizations in the order of the books"
    );
    // ТОВ «Частини»: January … April; ТОВ «Друга»: February; then the state rules.
    let (seen, done) = driven(&mut t, "integrity.start", json!({}));
    assert_eq!(seen, parts(6));
    assert_eq!(done["result"], once, "the parts gave another result");
}

/// A part's writes are carried over in full (`engine::platform::carry`), including the monthly
/// totals of an entry that the part writes last, which the writer holds in the fold buffer
/// (`ledger::folds`) until something reads them or the transaction is sealed. The next part reads
/// the month with that entry: turnover 100,00 on 361 (Інструкція № 291: Дт 361 Кт 703).
#[test]
fn a_part_that_ends_with_a_write_carries_its_monthly_totals() {
    let mut t = app();
    let org = quarter_of_work(&mut t);
    // The entry of 20.04 as a draft: posted only inside the part.
    let doc = t.manual(org, "2026-04-20", &[("361", "703", "100")]);
    t.ok("doc.unpost", json!({"id": doc}));
    let april = Period::new(2026, 4).unwrap();
    let carried = t.write(|ctx| {
        let ((), carried) = ctx.carrying(&engine::platform::carry::Carried::default(), |c| {
            c.call_method("doc.post", json!({"id": doc}))?;
            Ok(())
        })?;
        Ok(carried)
    });
    let figures = |ctx: &mut WriteCtx<'_>| -> Result<(Amount, Amount)> {
        let f = ctx.month_figures(&org, april)?;
        // saturate: an account without a turnover in the month is zero
        let f = f.get("361").copied().unwrap_or_default();
        Ok((f.turn_dr, f.balance))
    };
    let (alone, carried_on) = t.write(|ctx| {
        let alone = figures(ctx)?;
        let (on, _) = ctx.carrying(&carried, |c| figures(c))?;
        Ok((alone, on))
    });
    // The stored April: 500,00 of 10.04; the balance 1 000,00 + 500,00 (January and April).
    assert_eq!(alone, (amount("500.00"), amount("1500.00")));
    // With the part carried: + 100,00 of 20.04.
    assert_eq!(carried_on, (amount("600.00"), amount("1600.00")));
}
