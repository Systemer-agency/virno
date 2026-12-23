//! The cost of one posting in a database with a year of data: a synthetic organization with
//! `OBLIK_MEASURE_PER_DAY` manual operations (two entries) on every working day of 2026 (19 by
//! default, the 4 959 documents of the measurement), followed by a repost of an early month and a
//! late month. The cost of a posting that reads the history in the database grows from the first
//! month to the last; a posting that reads only its own keys stays flat.
//!
//! ```sh
//! OBLIK_MEASURE=1 cargo test --release -p engine --test it -- --ignored --nocapture post_perf::
//! ```
//!
//! `OBLIK_MEASURE_REPORT=early|late|append` prints the spans and statements that took the time of
//! that repost, or of 50 documents added on the last day (the `store::perf` profile).

use engine::prelude::*;
use engine::testing::TestApp;
use serde_json::json;
use std::time::{Duration, Instant};

/// Goes through 2026 one day at a time, saving `per_day` manual operations on every working day;
/// returns the document count and save time of each month.
fn busy_year(t: &mut TestApp, org: Id, per_day: usize) -> Vec<(u32, usize, Duration)> {
    let mut months = Vec::new();
    let mut day = kernel::parse_date("2026-01-01").unwrap();
    let end = kernel::parse_date("2026-12-31").unwrap();
    let (mut month, mut docs, mut began) = (1, 0, Instant::now());
    while day <= end {
        let m = chrono::Datelike::month(&day);
        if m != month {
            months.push((month, docs, began.elapsed()));
            (month, docs, began) = (m, 0, Instant::now());
        }
        if chrono::Datelike::weekday(&day).num_days_from_monday() < 5 {
            let d = day.to_string();
            for n in 0..per_day {
                let sum = format!("{}", 100 + n);
                t.manual(org, &d, &[("361", "703", &sum), ("92", "631", "10")]);
                docs += 1;
            }
        }
        day = day.succ_opt().unwrap();
    }
    months.push((month, docs, began.elapsed()));
    months
}

/// One measured repost of `from..=to`: documents, time, SQL work.
struct Repost {
    docs: i64,
    time: Duration,
    sql: store::perf::Counted,
}

fn repost(t: &mut TestApp, org: Id, from: &str, to: &str) -> Repost {
    let counter = store::perf::count_on(&mut t.conn).unwrap();
    let began = Instant::now();
    let done = t.ok("doc.repost", json!({"org": org, "from": from, "to": to}));
    let time = began.elapsed();
    let sql = counter.finish(&mut t.conn).unwrap();
    Repost {
        docs: done["reposted"].as_i64().unwrap_or_default(),
        time,
        sql,
    }
}

fn per_doc(r: &Repost) -> String {
    let n = r.docs.max(1) as u64;
    format!(
        "{} docs, {:?}/doc, {} stmts/doc, {} VM steps/doc, {} rows/doc",
        r.docs,
        r.time / u32::try_from(n).unwrap_or(u32::MAX),
        r.sql.statements / n,
        r.sql.vm_steps / n,
        r.sql.rows / n
    )
}

#[test]
#[ignore = "замір: OBLIK_MEASURE=1 cargo test --release -p engine --test it -- --ignored post_perf::"]
fn a_posting_on_a_base_of_a_year() {
    let per_day = std::env::var("OBLIK_MEASURE_PER_DAY")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(19);
    let mut t = TestApp::builder()
        .today(kernel::parse_date("2027-01-20").unwrap())
        .build();
    let org = t.org("ТОВ «Обсяг»");
    t.set_policy(org, "2026-01-01", &engine::AccountingPolicy::default());
    let months = busy_year(&mut t, org, per_day);
    for (m, docs, time) in &months {
        eprintln!(
            "MEASURE save+post 2026-{m:02}: {docs} docs, {:?}/doc",
            *time / u32::try_from((*docs).max(1)).unwrap_or(u32::MAX)
        );
    }
    // With `OBLIK_MEASURE_REPORT=early|late`, that repost runs under the `store::perf` profile,
    // with its own trace instead of the connection's statement count.
    let report = std::env::var("OBLIK_MEASURE_REPORT").unwrap_or_default();
    for (name, from, to) in [
        ("early", "2026-01-01", "2026-01-31"),
        ("late", "2026-12-01", "2026-12-31"),
    ] {
        if report == name {
            store::perf::set_enabled(true);
            store::perf::install(&mut t.conn).unwrap();
            let _ = store::perf::take();
            let began = Instant::now();
            let done = t.ok("doc.repost", json!({"org": org, "from": from, "to": to}));
            eprintln!(
                "MEASURE repost {from}..{to} (profiled): {} docs, {:?}",
                done["reposted"],
                began.elapsed()
            );
            eprintln!("{}", store::perf::take().render(40));
            store::perf::set_enabled(false);
            continue;
        }
        let r = repost(&mut t, org, from, to);
        eprintln!("MEASURE repost {from}..{to}: {}", per_doc(&r));
    }
    // Documents added at the end of the year: what a posting of today's document costs.
    let append = 50;
    if report == "append" {
        store::perf::set_enabled(true);
        store::perf::install(&mut t.conn).unwrap();
        let _ = store::perf::take();
    }
    let counter = (report != "append").then(|| store::perf::count_on(&mut t.conn).unwrap());
    let began = Instant::now();
    for n in 0..append {
        let sum = format!("{}", 200 + n);
        t.manual(
            org,
            "2026-12-31",
            &[("361", "703", &sum), ("92", "631", "10")],
        );
    }
    let time = began.elapsed();
    match counter {
        Some(counter) => {
            let sql = counter.finish(&mut t.conn).unwrap();
            eprintln!(
                "MEASURE {}",
                per_doc(&Repost {
                    docs: append,
                    time,
                    sql
                })
                .replacen("docs", "docs appended (save+post)", 1)
            );
        }
        None => {
            eprintln!("MEASURE {append} docs appended (profiled): {time:?}");
            eprintln!("{}", store::perf::take().render(40));
        }
    }
}
