//! Long writes done in steps (`engine::platform::steps`): closing a year as a task, one month per
//! step, each step in its own transaction, with the writer free between them. A task interrupted
//! after any step and then resumed gives the same result as one uninterrupted run. The area is
//! reserved while the task runs; before every step the conditions, the right of the user who
//! started it and the build are checked again; a cancel stops it and keeps the closed months.

use engine::prelude::*;
use engine::testing::TestApp;
use engine::users::{AgentGrant, TokenAccess};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

const TODAY: &str = "2027-01-20";

fn app() -> TestApp {
    TestApp::builder()
        .today(kernel::parse_date(TODAY).unwrap())
        // The test users' «Головний бухгалтер» is a role of the Enterprise set, so this seeds every
        // role of the seed, the way that build does.
        .module(engine::testing::RoleSetFixture)
        .build()
}

/// An organization with a year of turnovers: revenue in January and March, expenses in February.
/// The year's result is a profit of 1 000 + 500 − 400 = 1 100 (Інструкція № 291, рах. 79, 44).
fn year_of_work(t: &mut TestApp) -> Id {
    let org = t.org("ТОВ «Кроки»");
    t.set_policy(org, "2026-01-01", &engine::AccountingPolicy::default());
    t.manual(org, "2026-01-15", &[("361", "703", "1000")]);
    t.manual(org, "2026-02-10", &[("92", "631", "400")]);
    t.manual(org, "2026-03-10", &[("361", "703", "500")]);
    org
}

/// Starts `method` as `actor` without driving its steps: the id of the task.
fn start(t: &mut TestApp, actor: &Actor, method: &str, params: Value) -> Id {
    let ticket = t
        .app
        .call_as_later(&mut t.conn, actor, method, params)
        .unwrap_or_else(|e| panic!("{method}: {e}"))
        .answer;
    engine::platform::steps::pending(&ticket).unwrap_or_else(|| panic!("not a task: {ticket}"))
}

/// One step of task `job` as the drivers run it (`drive_step`: measured whole, the pace of the
/// next step learned from it).
fn step(t: &mut TestApp, actor: &Actor, job: Id) -> Value {
    engine::platform::steps::drive_step(&t.app, &mut t.conn, actor, &job)
        .unwrap_or_else(|e| panic!("job.step: {e}"))
        .0
}

fn statuses(t: &mut TestApp, org: Id) -> Vec<String> {
    t.ok("closing.month.list", json!({"org": org, "year": 2026}))["months"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["status"].as_str().unwrap().to_string())
        .collect()
}

/// What of a year report does not depend on the ids of the documents: the months and their
/// outcome, the checks.
fn essence(y: &Value) -> Value {
    json!({
        "closed": y["closed"],
        "months": y["months"].as_array().unwrap().iter()
            .map(|m| json!([m["period"], m["closed"]])).collect::<Vec<_>>(),
        "checks": y["checks"].as_array().unwrap().iter()
            .map(|c| json!([c["code"], c["severity"], c["message"]])).collect::<Vec<_>>(),
    })
}

#[test]
fn a_year_closed_step_by_step_with_work_between_the_steps_equals_one_call() {
    // One call: the steps one after another.
    let mut whole = app();
    let org_w = year_of_work(&mut whole);
    whole.manual(org_w, "2026-10-05", &[("361", "703", "200")]);
    let one = whole.ok("closing.year.close", json!({"org": org_w, "year": 2026}));
    assert_eq!(one["closed"], true, "{one:#}");

    // The same year, one step at a time, with another write between the steps.
    let mut t = app();
    let org = year_of_work(&mut t);
    let me = Actor::system().clone();
    let job = start(
        &mut t,
        &me,
        "closing.year.close",
        json!({"org": org, "year": 2026}),
    );
    let view = t.ok("job.get", json!({"id": job}));
    assert_eq!(view["state"], "RUNNING");
    assert_eq!(view["title"], "Закриття року 2026");
    // 12 months and the checks of the year
    assert_eq!(view["total"], 13);
    assert_eq!(view["done"], 0);
    let mut last = Value::Null;
    for n in 1..=13u64 {
        if n == 4 {
            // The writer is free between the steps: a posting in a month not closed yet.
            t.manual(org, "2026-10-05", &[("361", "703", "200")]);
        }
        last = step(&mut t, &me, job);
        assert_eq!(last["done"], n, "{last:#}");
        if n < 13 {
            assert_eq!(last["state"], "RUNNING", "{last:#}");
            let progress = last["progress"].as_str().unwrap();
            assert!(
                progress.starts_with(&format!("іде «Закриття року 2026», {n} з 13")),
                "{progress}"
            );
        }
    }
    assert_eq!(last["state"], "DONE", "{last:#}");
    assert_eq!(essence(&last["result"]), essence(&one));
    for account in ["441", "79", "44", "703"] {
        assert_eq!(
            t.net(org, account, "2026-12-31"),
            whole.net(org_w, account, "2026-12-31"),
            "{account}"
        );
    }
    // 1 000 + 500 + 200 − 400 = 1 300 of profit in 441 (a credit balance)
    assert_eq!(t.net(org, "441", "2026-12-31"), Amount::from_int(-1300));
    // Every step is a journal operation titled with its month.
    let titles: Vec<String> = t
        .conn
        .prepare("SELECT title FROM pri_core_audit_operations WHERE title LIKE 'Закриття року 2026%' ORDER BY id")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(titles.first().unwrap(), "Закриття року 2026: січень 2026");
    assert_eq!(titles.last().unwrap(), "Закриття року 2026: перевірки року");
    assert_eq!(titles.len(), 13, "{titles:#?}");
    // Stepping a finished task just returns its current state.
    let again = step(&mut t, &me, job);
    assert_eq!(again["state"], "DONE");
    assert_eq!(again["done"], 13);
}

#[test]
fn the_months_of_a_running_closing_are_reserved_but_documents_are_posted() {
    let mut t = app();
    let org = year_of_work(&mut t);
    let me = Actor::system().clone();
    let job = start(
        &mut t,
        &me,
        "closing.year.close",
        json!({"org": org, "year": 2026, "lock": false}),
    );
    step(&mut t, &me, job);
    // The task has closed January. Reopening it, closing March out of turn or moving the lock date
    // into the year is rejected for anyone, with the task's message.
    let e = t.err(
        "closing.month.reopen",
        json!({"org": org, "period": "2026-01"}),
    );
    assert!(
        e.message.starts_with(
            "Січень 2026 зараз не можна відкрити: іде «Закриття року 2026», 1 з 13; почав"
        ),
        "{}",
        e.message
    );
    let e = t.err(
        "closing.month.close",
        json!({"org": org, "period": "2026-03"}),
    );
    assert!(
        e.message.contains("іде «Закриття року 2026»"),
        "{}",
        e.message
    );
    let e = t.err("period.lock.set", json!({"org": org, "date": "2026-06-30"}));
    assert!(
        e.message
            .starts_with("Дату заборони змін зараз не можна змінити: іде «Закриття року 2026»"),
        "{}",
        e.message
    );
    // A lock date that turns no month of the year is not the task's.
    t.set_lock(org, Some("2024-12-31"));
    t.set_lock(org, Some("2025-06-30"));
    // A second closing of the same year cannot start.
    let e = t.err("closing.year.close", json!({"org": org, "year": 2026}));
    assert!(
        e.message
            .starts_with("Зараз не можна почати «Закриття року 2026»"),
        "{}",
        e.message
    );
    // Ordinary work continues: a document in a month the task has not reached yet.
    t.manual(org, "2026-05-20", &[("361", "703", "50")]);
    // The task runs to its end, with the posting of May in its result.
    let done = t
        .app
        .call_as(&mut t.conn, &me, "job.step", json!({"id": job}))
        .unwrap();
    assert_eq!(done.0["state"], "RUNNING");
    let (result, _) = engine::platform::steps::run_to_end(&t.app, &mut t.conn, &me, &job).unwrap();
    assert_eq!(result["closed"], true, "{result:#}");
    assert_eq!(t.net(org, "441", "2026-12-31"), Amount::from_int(-1150));
    // The reserve ends with the task.
    t.ok(
        "closing.month.reopen",
        json!({"org": org, "period": "2026-12"}),
    );
}

#[test]
fn a_document_back_in_time_between_the_steps_stops_the_closing_with_the_months_kept() {
    let mut t = app();
    let org = year_of_work(&mut t);
    let me = Actor::system().clone();
    let job = start(
        &mut t,
        &me,
        "closing.year.close",
        json!({"org": org, "year": 2026, "lock": false}),
    );
    step(&mut t, &me, job);
    step(&mut t, &me, job);
    assert_eq!(statuses(&mut t, org)[..3], ["CLOSED", "CLOSED", "OPEN"]);
    // A posting into the closed January: January needs a reclosing, the order is broken.
    t.manual(org, "2026-01-20", &[("361", "703", "10")]);
    let stopped = step(&mut t, &me, job);
    assert_eq!(stopped["state"], "STOPPED", "{stopped:#}");
    let reason = stopped["reason"].as_str().unwrap();
    assert!(reason.starts_with("Зупинено: "), "{reason}");
    assert_eq!(stopped["done"], 2);
    // What the steps did is kept: January and February stay closed.
    let s = statuses(&mut t, org);
    assert_ne!(s[0], "OPEN", "{s:?}");
    assert_ne!(s[1], "OPEN", "{s:?}");
    assert_eq!(s[2], "OPEN");
    // A stopped task reserves nothing, so the accountant can close January again.
    t.ok(
        "closing.month.reopen",
        json!({"org": org, "period": "2026-01"}),
    );
}

#[test]
fn a_right_revoked_between_the_steps_stops_the_task() {
    let mut t = app();
    let org = year_of_work(&mut t);
    let admin = t.user("Анна Коваль");
    let u = t.ok(
        "user.create",
        json!({"name": "Олег Петренко", "password": "пароль-тесту", "roles": ["chief_accountant"]}),
    );
    let oleg = Actor::user(
        Id::parse(u["id"].as_str().unwrap()).unwrap(),
        "Олег Петренко",
    );
    let job = start(
        &mut t,
        &oleg,
        "closing.year.close",
        json!({"org": org, "year": 2026, "lock": false}),
    );
    assert_eq!(step(&mut t, &oleg, job)["state"], "RUNNING");
    // A step of another user's task is rejected, because a task runs as the user who started it.
    let e = t
        .call_as(&admin, "job.step", json!({"id": job}))
        .unwrap_err();
    assert!(
        e.message.contains("від імені того, хто її почав"),
        "{}",
        e.message
    );
    t.call_as(
        &admin,
        "access.userRoles.set",
        json!({"user": oleg.user_id, "roles": []}),
    )
    .unwrap();
    let stopped = step(&mut t, &oleg, job);
    assert_eq!(stopped["state"], "STOPPED", "{stopped:#}");
    assert!(
        stopped["reason"]
            .as_str()
            .unwrap()
            .starts_with("Зупинено: немає права виконувати «Закриття року 2026»"),
        "{stopped:#}"
    );
    assert_eq!(stopped["done"], 1);
    assert_eq!(statuses(&mut t, org)[..2], ["CLOSED", "OPEN"]);
}

#[test]
fn a_cancel_by_the_one_who_started_or_an_administrator_keeps_the_done_steps() {
    let mut t = app();
    let org = year_of_work(&mut t);
    let admin = t.user("Анна Коваль");
    let u = t.ok(
        "user.create",
        json!({"name": "Олег Петренко", "password": "пароль-тесту", "roles": ["chief_accountant"]}),
    );
    let oleg = Actor::user(
        Id::parse(u["id"].as_str().unwrap()).unwrap(),
        "Олег Петренко",
    );
    let v = t.ok(
        "user.create",
        json!({"name": "Іра Сидоренко", "password": "пароль-тесту", "roles": ["chief_accountant"]}),
    );
    let ira = Actor::user(
        Id::parse(v["id"].as_str().unwrap()).unwrap(),
        "Іра Сидоренко",
    );
    let job = start(
        &mut t,
        &oleg,
        "closing.year.close",
        json!({"org": org, "year": 2026, "lock": false}),
    );
    step(&mut t, &oleg, job);
    // To another user without database administration rights the task does not exist: neither
    // cancelling nor stepping it reveals that it exists or names its method (the same as
    // `job.get`).
    for method in ["job.cancel", "job.step", "job.get"] {
        let e = t.call_as(&ira, method, json!({"id": job})).unwrap_err();
        assert_eq!(
            (e.code, e.message.as_str()),
            (1004, format!("Задачу {job} не знайдено").as_str()),
            "{method}"
        );
    }
    assert_eq!(
        statuses(&mut t, org)[..2],
        ["CLOSED", "OPEN"],
        "the task of Oleg goes on"
    );
    let cancelled = t.call_as(&admin, "job.cancel", json!({"id": job})).unwrap();
    assert_eq!(cancelled["state"], "CANCELLED", "{cancelled:#}");
    assert_eq!(
        cancelled["reason"],
        "Скасовано: Анна Коваль. Виконані кроки збережено"
    );
    // The next step just returns the current state; January stays closed.
    let after = step(&mut t, &oleg, job);
    assert_eq!(after["state"], "CANCELLED");
    assert_eq!(after["done"], 1);
    assert_eq!(statuses(&mut t, org)[..2], ["CLOSED", "OPEN"]);
    // The list shows it to the accountant.
    let list = t.ok("job.list", json!({}));
    assert_eq!(list[0]["id"], json!(job), "{list:#}");
}

/// Cancelling or stepping a task that another user started is a database administration act (effect
/// `ADMIN`). The database administrator may do it in person, but through an agent, even with a
/// `WRITE` token, it is rejected like any `ADMIN` method (1007, `reason: ADMIN`). An agent can
/// cancel a task that its own user started.
#[test]
fn an_agent_cancels_only_a_task_its_user_started() {
    let mut t = app();
    let org = year_of_work(&mut t);
    let oleg = user(&mut t, "Олег Петренко", "chief_accountant");
    let admin = user(&mut t, "Степан Мельник", "system_administrator");
    let job = start(
        &mut t,
        &oleg,
        "closing.year.close",
        json!({"org": org, "year": 2026, "lock": false}),
    );
    step(&mut t, &oleg, job);
    let as_agent = |actor: &Actor| {
        let mut agent = actor.clone();
        agent.agent = Some(AgentGrant::stored("t1", TokenAccess::Write));
        agent
    };
    let admin_agent = as_agent(&admin);
    for method in ["job.cancel", "job.step"] {
        let e = t
            .call_as(&admin_agent, method, json!({"id": job}))
            .unwrap_err();
        assert_eq!(e.code, 1007, "{method}: {e:?}");
        assert_eq!(e.data["reason"], "ADMIN", "{method}: {e:?}");
        assert_eq!(e.data["effect"], "ADMIN", "{method}: {e:?}");
        assert_eq!(e.data["method"], method, "{method}: {e:?}");
    }
    // Oleg's task keeps running, and the administrator in person still sees it.
    let running = t.call_as(&admin, "job.get", json!({"id": job})).unwrap();
    assert_eq!(running["state"], "RUNNING", "{running:#}");
    assert_eq!(statuses(&mut t, org)[..2], ["CLOSED", "OPEN"]);
    // Oleg's agent cancels Oleg's task.
    let cancelled = t
        .call_as(&as_agent(&oleg), "job.cancel", json!({"id": job}))
        .unwrap();
    assert_eq!(cancelled["state"], "CANCELLED", "{cancelled:#}");
    assert_eq!(statuses(&mut t, org)[..2], ["CLOSED", "OPEN"]);
}

/// Creates a database user with `role`.
fn user(t: &mut TestApp, name: &str, role: &str) -> Actor {
    let u = t.ok(
        "user.create",
        json!({"name": name, "password": "пароль-тесту", "roles": [role]}),
    );
    Actor::user(Id::parse(u["id"].as_str().unwrap()).unwrap(), name)
}

/// Returns the ids of the tasks `job.list` shows `actor`.
fn listed(t: &mut TestApp, actor: &Actor) -> Vec<Value> {
    t.call_as(actor, "job.list", json!({}))
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["id"].clone())
        .collect()
}

/// Who sees a task (in the access model an agent acts as its user). The user who started it sees it
/// with the result of its method. Another user does not see it, either through `job.get` (not
/// found) or in `job.list`, whether it is running or done. The database administrator
/// (`admin_bases`: «Адміністратор системи», without the accounting data) sees it in both and may
/// cancel it, but does not see the result of its method (the checks of a year), to which the role
/// has no right.
#[test]
fn a_task_is_seen_by_the_one_who_started_it_and_by_the_administrator_of_the_base_without_its_result()
 {
    let mut t = app();
    let org = year_of_work(&mut t);
    let oleg = user(&mut t, "Олег Петренко", "chief_accountant");
    let ira = user(&mut t, "Іра Сидоренко", "chief_accountant");
    let admin = user(&mut t, "Степан Мельник", "system_administrator");
    let job = start(
        &mut t,
        &oleg,
        "closing.year.close",
        json!({"org": org, "year": 2026, "lock": false}),
    );
    step(&mut t, &oleg, job);
    let unseen = |t: &mut TestApp, who: &Actor| {
        let e = t.call_as(who, "job.get", json!({"id": job})).unwrap_err();
        assert_eq!(e.message, format!("Задачу {job} не знайдено"));
        assert!(!listed(t, who).contains(&json!(job)));
    };
    unseen(&mut t, &ira);
    assert!(listed(&mut t, &oleg).contains(&json!(job)));
    assert!(listed(&mut t, &admin).contains(&json!(job)));
    let running = t.call_as(&admin, "job.get", json!({"id": job})).unwrap();
    assert_eq!(running["state"], "RUNNING", "{running:#}");
    // Ira's task, for her own organization, is hers: Oleg does not see it.
    let other = t.org("ТОВ «Інші кроки»");
    t.set_policy(other, "2026-01-01", &engine::AccountingPolicy::default());
    let hers = start(
        &mut t,
        &ira,
        "closing.year.close",
        json!({"org": other, "year": 2026, "lock": false}),
    );
    assert!(!listed(&mut t, &oleg).contains(&json!(hers)));
    assert!(listed(&mut t, &ira).contains(&json!(hers)));
    t.call_as(&ira, "job.cancel", json!({"id": hers})).unwrap();
    loop {
        let v = step(&mut t, &oleg, job);
        if v["state"] != "RUNNING" {
            assert_eq!(v["state"], "DONE", "{v:#}");
            break;
        }
    }
    let mine = t.call_as(&oleg, "job.get", json!({"id": job})).unwrap();
    assert_eq!(mine["result"]["closed"], true, "{mine:#}");
    unseen(&mut t, &ira);
    let seen = t.call_as(&admin, "job.get", json!({"id": job})).unwrap();
    assert_eq!(seen["state"], "DONE", "{seen:#}");
    assert_eq!(seen["result"], Value::Null, "{seen:#}");
}

#[test]
fn a_task_of_another_build_is_cancelled_and_reserves_nothing() {
    let mut t = app();
    let org = year_of_work(&mut t);
    let me = Actor::system().clone();
    let job = start(
        &mut t,
        &me,
        "closing.year.close",
        json!({"org": org, "year": 2026, "lock": false}),
    );
    step(&mut t, &me, job);
    // The program was updated while the task waited for its next step.
    t.conn
        .execute(
            "UPDATE sys_core_jobs SET build_id = 'збірка-до-оновлення' WHERE id = ?1",
            [job.to_string()],
        )
        .unwrap();
    // The months of the task are free immediately.
    t.ok(
        "closing.month.reopen",
        json!({"org": org, "period": "2026-01"}),
    );
    let after = step(&mut t, &me, job);
    assert_eq!(after["state"], "CANCELLED", "{after:#}");
    assert_eq!(after["reason"], engine::platform::steps::UPDATED);
}

/// Builds a synthetic year of data: `per_day` manual operations on every working day of 2026.
fn busy_year(t: &mut TestApp, per_day: usize) -> Id {
    let org = t.org("ТОВ «Обсяг»");
    t.set_policy(org, "2026-01-01", &engine::AccountingPolicy::default());
    let mut day = kernel::parse_date("2026-01-01").unwrap();
    let end = kernel::parse_date("2026-12-31").unwrap();
    while day <= end {
        if chrono::Datelike::weekday(&day).num_days_from_monday() < 5 {
            let d = day.to_string();
            for n in 0..per_day {
                let sum = format!("{}", 100 + n);
                t.manual(org, &d, &[("361", "703", &sum), ("92", "631", "10")]);
            }
        }
        day = day.succ_opt().unwrap();
    }
    org
}

/// Drives task `job` to its end a step at a time: the longest step and the steps.
fn timed_steps(t: &mut TestApp, me: &Actor, job: Id) -> (std::time::Duration, u32, Value) {
    let (mut longest, mut steps) = (std::time::Duration::ZERO, 0);
    loop {
        let began = std::time::Instant::now();
        let v = step(t, me, job);
        longest = longest.max(began.elapsed());
        steps += 1;
        if v["state"] != "RUNNING" {
            return (longest, steps, v);
        }
    }
}

/// How long the steps hold the writer (`HoldWithinBudget`). On a database with a year of data
/// (`OBLIK_MEASURE_PER_DAY` documents per working day, by default 19, which is ≈ 5 000 documents),
/// a step of the year's repost stays within `Hold::Step` and a step of the closing within
/// `Hold::Long(MONTH_CLOSING)` (the x86 budgets times `OBLIK_HOLD_SLOWER`), whereas a single
/// transaction for everything would hold the writer for the sum of the steps. The time of a step is
/// the whole `job.step` call (its journal, its seal, its commit), not only the work the budget
/// divides. `OBLIK_MEASURE=1` prints the numbers. This is a measurement: the budgets apply to a
/// release build on an idle machine (in a debug build, creating the database alone takes minutes).
#[test]
#[ignore = "замір: cargo test --release -p engine --test it -- --ignored steps::the_steps"]
fn the_steps_of_a_repost_and_of_a_closing_hold_the_writer_within_their_budgets() {
    use engine::usecase::Hold;
    let mut t = app();
    let per_day = std::env::var("OBLIK_MEASURE_PER_DAY")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(19);
    let org = busy_year(&mut t, per_day);
    let me = Actor::system().clone();
    let slower = engine::platform::steps::holds::slower();
    let job = start(
        &mut t,
        &me,
        "doc.repost",
        json!({"org": org, "from": "2026-01-01", "to": "2026-12-31"}),
    );
    let began = std::time::Instant::now();
    let (repost_step, repost_steps, done) = timed_steps(&mut t, &me, job);
    let repost_all = began.elapsed();
    assert_eq!(done["state"], "DONE", "{done:#}");
    assert_eq!(done["result"]["reposted"], 261 * per_day, "{done:#}");
    if std::env::var_os("OBLIK_MEASURE").is_some() {
        eprintln!(
            "MEASURE repost {} docs: {repost_steps} steps, longest {repost_step:?}, all {repost_all:?}",
            261 * per_day
        );
    }
    assert!(
        repost_step <= Hold::Step.budget_on(slower),
        "a step of the repost held the writer {repost_step:?}"
    );
    let job = start(
        &mut t,
        &me,
        "closing.year.close",
        json!({"org": org, "year": 2026}),
    );
    let began = std::time::Instant::now();
    let (close_step, close_steps, done) = timed_steps(&mut t, &me, job);
    let close_all = began.elapsed();
    assert_eq!(done["result"]["closed"], true, "{done:#}");
    if std::env::var_os("OBLIK_MEASURE").is_some() {
        eprintln!(
            "MEASURE year close: {close_steps} steps, longest {close_step:?}, all {close_all:?}"
        );
    }
    let month = Hold::of_code("LONG_MONTH_CLOSING").unwrap();
    assert!(
        close_step <= month.budget_on(slower),
        "a month of the closing held the writer {close_step:?}"
    );
}

/// Reposts a month in steps of one document while another user works in that month between the
/// steps («переперевірка»). A document posted behind the cursor stays as posted (a repost in one
/// call a moment earlier would not see it either), one posted ahead of the cursor is reposted in
/// its turn, and one unposted ahead of it is not brought back. The books: Дт 361 Кт 703 100 + 200 +
/// 1 000 (the 300 was unposted), Дт 92 Кт 631 50 + 70.
#[test]
fn a_repost_by_steps_with_the_postings_of_others_in_its_month_keeps_the_books() {
    let mut t = TestApp::builder()
        .today(kernel::parse_date(TODAY).unwrap())
        .configure_core(|c| {
            c.step_units(1);
        })
        .build();
    let org = t.org("ТОВ «Перепроведення»");
    t.set_policy(org, "2026-01-01", &engine::AccountingPolicy::default());
    t.manual(org, "2026-03-02", &[("361", "703", "100")]);
    t.manual(org, "2026-03-10", &[("361", "703", "200")]);
    t.manual(org, "2026-03-20", &[("92", "631", "50")]);
    let unposted = t.manual(org, "2026-03-25", &[("361", "703", "300")]);
    let me = Actor::system().clone();
    let job = start(
        &mut t,
        &me,
        "doc.repost",
        json!({"org": org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    assert_eq!(t.ok("job.get", json!({"id": job}))["total"], 4);
    assert_eq!(step(&mut t, &me, job)["done"], 1);
    assert_eq!(step(&mut t, &me, job)["done"], 2);
    // The writer is free, so another user works in the same month.
    t.manual(org, "2026-03-05", &[("361", "703", "1000")]);
    t.manual(org, "2026-03-28", &[("92", "631", "70")]);
    t.ok("doc.unpost", json!({"id": unposted}));
    let mut last = Value::Null;
    for _ in 0..10 {
        last = step(&mut t, &me, job);
        if last["state"] != "RUNNING" {
            break;
        }
    }
    assert_eq!(last["state"], "DONE", "{last:#}");
    // 03-02 and 03-10 before the writes, 03-20 and 03-28 after them; not 03-05 (behind the cursor),
    // not 03-25.
    assert_eq!(last["result"]["reposted"], 4, "{last:#}");
    assert_eq!(last["result"]["errors"], json!([]), "{last:#}");
    assert_eq!(t.net(org, "361", "2026-03-31"), Amount::from_int(1300));
    assert_eq!(t.net(org, "703", "2026-03-31"), Amount::from_int(-1300));
    assert_eq!(t.net(org, "92", "2026-03-31"), Amount::from_int(120));
    assert_eq!(t.net(org, "631", "2026-03-31"), Amount::from_int(-120));
}

/// A module command that copies the long-hold class of a public engine method, a value that the
/// name seal (`engine-seal`: `long_hold_in_module`) cannot block.
struct CopiedHold;

impl engine::usecase::Command for CopiedHold {
    const NAME: &'static str = "shop.recount";
    const DESCRIPTION: &'static str = "Перерахувати все";
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    const EFFECT: engine::usecase::WriteEffect = engine::usecase::WriteEffect::Data;
    const HOLD: engine::usecase::Hold =
        <engine::platform::steps::usecases::JobStep as engine::usecase::Command>::HOLD;
    type Input = NoInput;
    type Output = bool;

    fn execute(&self, _input: NoInput, _ctx: &mut WriteCtx<'_>) -> Result<bool> {
        Ok(true)
    }
}

struct Shop;

impl engine::Module for Shop {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("shop", "shop")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        m.usecase(CopiedHold);
    }
}

/// Only the core may hold the writer long. A module that declares a long hold by copying a value
/// from a public method of the engine (`<JobStep as Command>::HOLD`, the class of a month of the
/// closing) fails `build`, because the class a method is registered with is checked, not only its
/// spelling.
#[test]
fn a_module_that_copies_a_long_class_of_the_engine_fails_the_build() {
    assert_eq!(
        <engine::platform::steps::usecases::JobStep as engine::usecase::Command>::HOLD.code(),
        "LONG_MONTH_CLOSING",
        "the value a module can copy"
    );
    let err = match engine::AppBuilder::new()
        .platform(engine::EngineModule)
        .module(Shop)
        .db_path(":memory:")
        .build()
    {
        Ok(_) => panic!("the application was built"),
        Err(e) => e.to_string(),
    };
    assert!(
        err.contains(
            "модуль «shop»: метод «shop.recount» тримає записувача довгим класом LONG_MONTH_CLOSING"
        ),
        "{err}"
    );
}

/// A seeder of a module of the test: the methods it names in the point `DemoMethods`.
struct Seeder(engine::app::DemoSeeder);

/// [`Seeder`]'s own method.
struct OwnSeed;

impl engine::usecase::Command for OwnSeed {
    const NAME: &'static str = "seeder.seed";
    const DESCRIPTION: &'static str = "Засіяти";
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    const EFFECT: engine::usecase::WriteEffect = engine::usecase::WriteEffect::Data;
    type Input = NoInput;
    type Output = bool;

    fn execute(&self, _input: NoInput, _ctx: &mut WriteCtx<'_>) -> Result<bool> {
        Ok(true)
    }
}

impl engine::Module for Seeder {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("seeder", "seeder")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        m.usecase(OwnSeed)
            .contribute::<engine::app::DemoMethods>(self.0.clone());
    }
}

/// Methods named in the `DemoMethods` extension point must belong to the module that filled it,
/// because the engine widens their hold to a part of the demo data. Naming a core method, another
/// module's method or one that is not in the build fails `build`; the module's own methods build.
#[test]
fn the_point_of_the_demo_methods_names_only_the_methods_of_its_module() {
    let build = |seeder: engine::app::DemoSeeder| {
        engine::AppBuilder::new()
            .platform(engine::EngineModule)
            .module(Seeder(seeder))
            .db_path(":memory:")
            .build()
            .map(|_| ())
            .map_err(|e| e.to_string())
    };
    let own = engine::app::DemoSeeder {
        seed: "seeder.seed".into(),
        templates: "seeder.seed".into(),
        extend: None,
    };
    assert_eq!(build(own.clone()), Ok(()));
    let err = build(engine::app::DemoSeeder {
        templates: "job.step".into(),
        extend: Some("seeder.missing".into()),
        ..own
    })
    .unwrap_err();
    assert!(
        err.contains(
            "модуль «seeder»: точка «demo_methods» називає метод «job.step», а його реєструє «engine»"
        ),
        "{err}"
    );
    assert!(
        err.contains(
            "модуль «seeder»: точка «demo_methods» називає метод «seeder.missing», а такого методу в збірці немає"
        ),
        "{err}"
    );
    assert!(!err.contains("«seeder.seed»"), "{err}");
}
