//! `hr.time_sheet`: days actually worked replace the production calendar for the salary.

use engine::prelude::*;
use pretty_assertions::assert_eq;

use super::common::*;

fn sheet(t: &TestApp, org: Id, period: &str, rows: Value) -> Value {
    let p: Period = period.parse().unwrap();
    t.doc_json(
        "hr.time_sheet",
        org,
        &p.last_day().to_string(),
        json!({"period": period}),
        json!({"rows": rows}),
    )
}

#[test]
fn timesheet_days_replace_the_calendar() {
    let mut t = app();
    let org = t.org("ТОВ «Табель»");
    let full = veteran(&mut t, org, "Повний П.", "22000");
    let absent = veteran(&mut t, org, "Прогульний П.", "22000");
    let doc = t.save_doc(
        sheet(
            &t,
            org,
            "2026-03",
            json!([{"employee": absent, "workedDays": 20, "note": "Прогул 30–31.03"}]),
        ),
        true,
    );
    assert_eq!(doc["number"], "ТБ-000001");
    assert_eq!(doc["header"]["normDays"], 22);
    assert_eq!(doc["tables"]["rows"][0]["availableDays"], 22);
    let payroll = calculate(&mut t, org, "2026-03");
    // Without a timesheet row: the calendar, 22 of 22 days.
    assert_eq!(sum_kind(&t, &payroll, full, "salary"), a("22000.00"));
    // By the timesheet: 22 000 × 20 / 22 = 20 000.00.
    let r = &rows(&payroll, absent, Some(kind(&t, "salary")))[0];
    assert_eq!(r["days"], 20);
    assert_eq!(r["amount"], "20000.00");
    assert!(r["note"].as_str().unwrap().contains("за табелем"));
    // April has no timesheet: the calendar again (22 working days, 22 000)
    let april = calculate(&mut t, org, "2026-04");
    assert_eq!(sum_kind(&t, &april, absent, "salary"), a("22000.00"));
}

#[test]
fn timesheet_with_absences_and_changed_terms() {
    let mut t = app();
    let org = t.org("ТОВ «Табель і накази»");
    let emp = veteran(&mut t, org, "Змінний З.", "22000");
    // A raise from 16 March: 1–15 (10 working days) at 22 000, 16–31 (12) at 33 000.
    post_hr(
        &mut t,
        "hr.transfer",
        org,
        "2026-03-16",
        json!({"employee": emp, "effectiveDate": "2026-03-16", "salary": "33000", "workRate": "1"}),
    );
    t.save_doc(
        sheet(
            &t,
            org,
            "2026-03",
            json!([{"employee": emp, "workedDays": 20}]),
        ),
        true,
    );
    // 2 days not worked are taken from the end of the month: 10 + 10 days →
    // 22 000 × 10 / 22 = 10 000.00 + 33 000 × 10 / 22 = 15 000.00
    let doc = calculate(&mut t, org, "2026-03");
    let salary = rows(&doc, emp, Some(kind(&t, "salary")));
    assert_eq!(salary.len(), 2);
    assert_eq!(
        (salary[0]["days"].clone(), salary[0]["amount"].clone()),
        (json!(10), json!("10000.00"))
    );
    assert_eq!(
        (salary[1]["days"].clone(), salary[1]["amount"].clone()),
        (json!(10), json!("15000.00"))
    );
}

#[test]
fn timesheet_validation() {
    let mut t = app();
    let org = t.org("ТОВ «Перевірка табеля»");
    let emp = veteran(&mut t, org, "Хворий Х.", "22000");
    // Sick 2–6 March: 5 working days → 17 available.
    sick_leave(&mut t, org, emp, "2026-03-02", "2026-03-06");
    let other_org = t.org("ТОВ «Інша»");
    let stranger = veteran(&mut t, other_org, "Чужий Ч.", "10000");
    let err = t.err(
        "doc.save",
        json!({"doc": sheet(&t, org, "2026-03", json!([
            {"employee": emp, "workedDays": 18},
            {"employee": emp, "workedDays": 1},
            {"employee": stranger, "workedDays": 1},
            {"employee": emp, "workedDays": -1},
        ])), "post": true}),
    );
    let msgs: Vec<(String, String)> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            (
                m["field"].as_str().unwrap().to_string(),
                m["message"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(msgs.len(), 5, "{msgs:?}");
    assert_eq!(msgs[0].0, "rows[0].workedDays");
    assert!(msgs[0].1.contains("не більше 17 роб. дн."), "{}", msgs[0].1);
    assert_eq!(msgs[1].0, "rows[1].employee");
    assert!(msgs[1].1.contains("уже є в табелі"));
    assert_eq!(msgs[2].0, "rows[2].employee");
    assert!(msgs[2].1.contains("іншій організації"));
    assert_eq!(msgs[3].0, "rows[3].workedDays");
    assert_eq!(msgs[4].0, "rows[3].employee");
    // A date outside the month.
    let mut outside = sheet(
        &t,
        org,
        "2026-03",
        json!([{"employee": emp, "workedDays": 15}]),
    );
    outside["date"] = json!("2026-04-01");
    let err = t.err("doc.save", json!({"doc": outside, "post": true}));
    assert_eq!(err.data["messages"][0]["field"], "date");
    // 15 of 17: 22 000 × 15 / 22 = 15 000.00
    t.save_doc(
        sheet(
            &t,
            org,
            "2026-03",
            json!([{"employee": emp, "workedDays": 15}]),
        ),
        true,
    );
    let doc = calculate(&mut t, org, "2026-03");
    assert_eq!(sum_kind(&t, &doc, emp, "salary"), a("15000.00"));
    // One posted timesheet per month.
    let err = t.err(
        "doc.save",
        json!({"doc": sheet(&t, org, "2026-03", json!([{"employee": emp, "workedDays": 16}])), "post": true}),
    );
    assert_eq!(err.code, 1006);
    assert!(err.message.contains("уже проведено"), "{}", err.message);
}

#[test]
fn timesheet_after_the_payroll_is_recalculated_next_month() {
    let mut t = app();
    let org = t.org("ТОВ «Пізній табель»");
    let emp = veteran(&mut t, org, "Пізній П.", "22000");
    calculate_post(&mut t, org, "2026-03");
    t.save_doc(
        sheet(
            &t,
            org,
            "2026-03",
            json!([{"employee": emp, "workedDays": 11}]),
        ),
        true,
    );
    // April: the March salary is recalculated by the timesheet:
    // 22 000 × 11 / 22 = 11 000 − 22 000 accrued = −11 000.00
    let april = calculate(&mut t, org, "2026-04");
    let recalc = rows(&april, emp, Some(kind(&t, "recalc")));
    assert_eq!(recalc.len(), 1);
    assert_eq!(recalc[0]["actionPeriod"], "2026-03");
    assert_eq!(recalc[0]["amount"], "-11000.00");
}

/// «Заповнити» of a timesheet leaves an employee out only by a rule (a civil-law contractor, no
/// such card; the summary names the reason). A card it cannot read is a fill error, never a silent
/// skip of the employee, whose days would vanish from the salary.
#[test]
fn a_card_the_fill_cannot_read_is_its_error_not_a_silent_skip() {
    let mut t = app_on("2026-11-30");
    let org = t.org("ТОВ «Табель»");
    let worker = veteran(&mut t, org, "Бондар Анна Іванівна", "30000");
    let doc = |rows: Value| {
        json!({"doc": {"type": "hr.time_sheet", "org": org, "date": "2026-11-30",
                       "header": {"period": "2026-11", "mode": "FULL"},
                       "tables": {"rows": rows}}})
    };
    // A readable card: the fill plans the employee.
    let filled = t.ok("hr.timeSheet.fill", doc(json!([])));
    assert_eq!(filled["tables"]["cells"].as_array().map(Vec::len), Some(21));
    // An employee card with unreadable data (a rate that is not a number), written past the catalog
    // checks, as an earlier program version could have stored it.
    let broken = t.write(|ctx| {
        let mut item = ctx.catalog_item_of("employee", &worker)?;
        item.id = Id::new();
        item.name = "Дорошенко Петро Іванович".into();
        item.data.insert("workRate".into(), json!("ціла"));
        item.data.insert("rnokpp".into(), json!(next_rnokpp()));
        engine::testing::raw(ctx).insert_catalog_row(&item)?;
        Ok(item.id)
    });
    let refused = t.err(
        "hr.timeSheet.fill",
        doc(json!([{"employee": broken, "manual": true}])),
    );
    assert!(
        !refused.message.is_empty(),
        "the fill must refuse, not skip the employee: {refused:?}"
    );
}
