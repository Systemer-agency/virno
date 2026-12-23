//! Reading a window's absences by the keys of their ends (`Absences::load_window`) gives those of
//! the whole history (`Absences::load`) that overlap the window: every kind of absence, a call-up
//! without an end and its return, a suspension, the travellers of a business trip, inclusive
//! bounds, and an absence that crosses an edge of the window.

use std::collections::BTreeSet;

use chrono::NaiveDate;

use engine::prelude::*;
use mod_payroll::hr::queries::employment::{Absence, Absences};
use pretty_assertions::assert_eq;

use super::common::*;

fn d(s: &str) -> NaiveDate {
    date(s)
}

/// An absence as a comparable key: the document, the employee, the kind, the dates.
fn key(a: &Absence) -> (Id, Id, String, NaiveDate, NaiveDate, bool) {
    (
        a.doc,
        a.employee,
        format!("{:?}", a.kind),
        a.from,
        a.to,
        a.open_end,
    )
}

fn hired(t: &mut TestApp, org: Id, name: &str) -> Id {
    employee(
        t,
        org,
        name,
        "20000",
        json!({"hireDate": "2024-01-01", "sickPayPercent": "100"}),
    )
}

#[test]
fn the_window_of_the_absences_is_the_whole_history_cut_to_it() {
    let mut t = app_on("2026-12-31");
    let org = t.org("ТОВ «Вікно відсутностей»");
    let (e1, e2, e3, e4, e5, e6, e7) = (
        hired(&mut t, org, "Перша Ганна"),
        hired(&mut t, org, "Друга Ганна"),
        hired(&mut t, org, "Третя Ганна"),
        hired(&mut t, org, "Четверта Ганна"),
        hired(&mut t, org, "П'ята Ганна"),
        hired(&mut t, org, "Шоста Ганна"),
        hired(&mut t, org, "Сьома Ганна"),
    );
    vacation(&mut t, org, e1, "2026-03-16", "2026-03-29");
    sick_leave(&mut t, org, e1, "2026-05-04", "2026-05-08");
    // A call-up without an end and the return that ends it on 31.03.
    post_hr(
        &mut t,
        "hr.military_call_up",
        org,
        "2026-02-09",
        json!({"employee": e2, "event": "CALL_UP", "startDate": "2026-02-09"}),
    );
    post_hr(
        &mut t,
        "hr.military_call_up",
        org,
        "2026-04-01",
        json!({"employee": e2, "event": "RETURN", "startDate": "2026-04-01"}),
    );
    // A call-up with an end.
    post_hr(
        &mut t,
        "hr.military_call_up",
        org,
        "2026-06-01",
        json!({"employee": e3, "event": "CALL_UP", "startDate": "2026-06-01", "endDate": "2026-06-30"}),
    );
    // A call-up without an end still open.
    post_hr(
        &mut t,
        "hr.military_call_up",
        org,
        "2026-08-03",
        json!({"employee": e3, "event": "CALL_UP", "startDate": "2026-08-03"}),
    );
    // A return entered with a «Дата закінчення» (a call-up field: the type's fill now clears it,
    // but a return saved by an earlier version keeps it hidden; the window reads every return
    // regardless of its end): the return ends the call-up on 01.03
    post_hr(
        &mut t,
        "hr.military_call_up",
        org,
        "2026-02-02",
        json!({"employee": e7, "event": "CALL_UP", "startDate": "2026-02-02"}),
    );
    post_hr(
        &mut t,
        "hr.military_call_up",
        org,
        "2026-03-02",
        json!({"employee": e7, "event": "RETURN", "startDate": "2026-03-02", "endDate": "2026-02-10"}),
    );
    post_hr(
        &mut t,
        "hr.suspension",
        org,
        "2026-09-30",
        json!({
            "employee": e4, "startDate": "2026-10-01", "endDate": "2026-12-29",
            "basis": "Наказ № 70-к від 30.09.2026", "initiative": "EMPLOYER",
            "reasons": "Зупинення роботи цеху через пошкодження обладнання",
            "communication": "Телефон", "resumeConditions": "Відновлення роботи цеху"
        }),
    );
    let trip = t.post_doc(
        "hr.business_trip",
        org,
        "2026-07-01",
        json!({"tripKind": "DOMESTIC", "destination": "Україна, м. Одеса", "purpose": "Монтаж обладнання"}),
        json!({"travellers": [
            {"employee": e5, "from": "2026-07-06", "to": "2026-07-08", "advance": 1000},
            {"employee": e1, "from": "2026-07-06", "to": "2026-07-10", "advance": 1000}
        ]}),
    );
    post_hr(
        &mut t,
        "payroll.average_payment",
        org,
        "2026-11-13",
        json!({"employee": e6, "reason": "BUSINESS_TRIP", "startDate": "2026-11-16", "endDate": "2026-11-18"}),
    );

    // The trip saved again with a later end of a row: the keys of its rows follow the new body.
    let mut stored = t.ok("doc.get", json!({"id": trip}));
    stored["tables"]["travellers"][1]["to"] = json!("2026-07-20");
    t.save_doc(stored, true);
    let unsound: Vec<String> = engine::storage::tiers::check_replays_base(&t.app, &t.conn)
        .unwrap()
        .into_iter()
        .filter(|d| !d.is_sound())
        .map(|d| format!("{}: {:?}", d.name, d.problems))
        .collect();
    assert!(unsound.is_empty(), "{unsound:#?}");

    let all = t.read(|ctx| Absences::load(ctx, &org, None)).list;
    assert!(
        all.iter()
            .any(|a| a.employee == e1 && a.to == d("2026-07-20")),
        "{all:#?}"
    );
    assert!(all.len() >= 10, "{all:#?}");
    // The bounds: every edge of an absence, the day before and after it.
    let mut edges: BTreeSet<NaiveDate> = [d("2026-01-01"), d("2026-12-31")].into();
    for a in &all {
        for x in [a.from, a.to.min(d("2027-01-31"))] {
            edges.extend([x.pred_opt().unwrap(), x, x.succ_opt().unwrap()]);
        }
    }
    let edges: Vec<NaiveDate> = edges.into_iter().collect();
    let mut windows = 0;
    for (i, from) in edges.iter().enumerate() {
        let ends = edges[i..].iter().map(|x| Some(*x)).chain([None]);
        for to in ends {
            let want: BTreeSet<_> = all
                .iter()
                .filter(|a| a.to >= *from && to.is_none_or(|b| a.from <= b))
                .map(key)
                .collect();
            let have: BTreeSet<_> = t
                .read(|ctx| Absences::load_window(ctx, &org, *from, to))
                .list
                .iter()
                .map(key)
                .collect();
            assert_eq!(have, want, "вікно {from}..{to:?}");
            windows += 1;
        }
    }
    assert!(windows > 100, "{windows}");
}
