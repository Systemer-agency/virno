//! Over RPC: a document that consumes its base document is not dated before it. Saving a draft and
//! posting both reject it on «Дата», «Дата» names the bound, and the base document is not moved
//! past the posted documents that consume it (`engine::platform::meta::base_date`).

use engine::prelude::*;
use engine::testing::{FnDocument, TestApp, date};
use engine::{EngineModule, WorkCalendar};

/// `t_act` is a base document; `t_pay` consumes it (`.base_date(BaseDate::consumes(…))`).
fn app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            m.document(FnDocument::new(
                DocumentTypeMeta::new("t_act", "Акт", "Акти", "test").number_prefix("АК-"),
                |_, _| Ok(MovementSet::new()),
            ));
            m.document(FnDocument::new(
                DocumentTypeMeta::new("t_pay", "Виплата", "Виплати", "test")
                    .number_prefix("ВП-")
                    .based_on(&["t_act"])
                    .base_side_none("the act only fills the payment")
                    .base_date(BaseDate::consumes("виплачують нараховане актом")),
                |_, _| Ok(MovementSet::new()),
            ));
            // A month's wages are dated no earlier than the last working day on or before the
            // accrual.
            m.document(FnDocument::new(
                DocumentTypeMeta::new("t_wages", "Зарплата", "Зарплата", "test")
                    .number_prefix("ЗП-")
                    .based_on(&["t_act"])
                    .base_side_none("the act only fills the payment")
                    .base_date(
                        BaseDate::consumes("виплачують нараховане актом").from_last_workday(),
                    ),
                |_, _| Ok(MovementSet::new()),
            ));
        })
        .build()
}

#[test]
fn a_document_consuming_its_base_is_not_dated_before_it() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    let act = t.save_doc(
        t.doc_json("t_act", org, "2026-03-10", json!({}), json!({})),
        true,
    );
    let pay_on = |t: &TestApp, date: &str| {
        let mut pay = t.doc_json("t_pay", org, date, json!({}), json!({}));
        pay["basedOn"] = act["id"].clone();
        pay
    };

    // A draft or a posting dated before the act gives 1001 on «Дата».
    for post in [false, true] {
        let e = t.err(
            "doc.save",
            json!({"doc": pay_on(&t, "2026-03-09"), "post": post}),
        );
        assert_eq!(e.code, 1001, "{} {}", e.message, e.data);
        let data = e.data.to_string();
        assert!(
            data.contains("\"date\"")
                && data.contains("а його дата 09.03.2026 — раніша: виплачують нараховане актом. Поставте дату не ранішу за 10.03.2026"),
            "{data}"
        );
    }

    // Dated on the act's date, it posts, and «Дата» names the bound.
    let pay = t.save_doc(pay_on(&t, "2026-03-10"), true);
    let got = t.ok("doc.get", json!({"id": pay["id"]}));
    assert!(
        got["fieldStates"]["date"]["hint"].as_str() == Some("Не раніше 10.03.2026 — дати підстави"),
        "{got}"
    );

    // The act does not move past the posted payment; an earlier date is fine.
    let mut moved = t.ok("doc.get", json!({"id": act["id"]}));
    moved["date"] = json!("2026-03-11");
    let e = t.err("doc.save", json!({"doc": moved}));
    assert_eq!(e.code, 1001, "{} {}", e.message, e.data);
    assert!(
        e.data
            .to_string()
            .contains("Поставте дату не пізнішу за 10.03.2026"),
        "{}",
        e.data
    );
    let mut earlier = t.ok("doc.get", json!({"id": act["id"]}));
    earlier["date"] = json!("2026-03-05");
    t.ok("doc.save", json!({"doc": earlier}));

    // With the payment unposted, the act moves freely, and the draft is not posted before it.
    t.ok("doc.unpost", json!({"id": pay["id"]}));
    let mut later = t.ok("doc.get", json!({"id": act["id"]}));
    later["date"] = json!("2026-03-12");
    t.ok("doc.save", json!({"doc": later}));
    let e = t.err("doc.post", json!({"id": pay["id"]}));
    assert_eq!(e.code, 1001, "{} {}", e.message, e.data);
}

#[test]
fn a_base_on_a_day_off_is_consumed_from_the_working_day_before() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    // 31.10.2026 is a Saturday; without a module's calendar, every weekday is a working day.
    let act = t.save_doc(
        t.doc_json("t_act", org, "2026-10-31", json!({}), json!({})),
        true,
    );
    let wages_on = |t: &TestApp, date: &str| {
        let mut pay = t.doc_json("t_wages", org, date, json!({}), json!({}));
        pay["basedOn"] = act["id"].clone();
        pay
    };
    let e = t.err(
        "doc.save",
        json!({"doc": wages_on(&t, "2026-10-29"), "post": true}),
    );
    assert_eq!(e.code, 1001, "{} {}", e.message, e.data);
    assert!(
        e.data
            .to_string()
            .contains("Поставте дату не ранішу за 30.10.2026"),
        "{}",
        e.data
    );
    let pay = t.save_doc(wages_on(&t, "2026-10-30"), true);
    let got = t.ok("doc.get", json!({"id": pay["id"]}));
    assert!(
        got["fieldStates"]["date"]["hint"].as_str()
            == Some("Не раніше 30.10.2026: підстава від 31.10.2026 — вихідний"),
        "{got}"
    );
    // The act moves to Sunday 01.11: its last working day is still 30.10, so this is allowed.
    let mut moved = t.ok("doc.get", json!({"id": act["id"]}));
    moved["date"] = json!("2026-11-01");
    t.ok("doc.save", json!({"doc": moved}));
    // Monday 02.11 is past the payment.
    let mut moved = t.ok("doc.get", json!({"id": act["id"]}));
    moved["date"] = json!("2026-11-02");
    let e = t.err("doc.save", json!({"doc": moved}));
    assert_eq!(e.code, 1001, "{} {}", e.message, e.data);
}

#[test]
fn doc_new_on_a_base_keeps_the_date_it_is_given() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    let act = t.save_doc(
        t.doc_json("t_act", org, "2026-03-10", json!({}), json!({})),
        true,
    );

    // As in `doc.new` without a base document, the given date wins over the base document: the
    // draft is dated 09.03, «Дата» names the bound, and the rejection comes on saving, as in the
    // form.
    let draft = t.ok(
        "doc.new",
        json!({"type": "t_pay", "org": org, "basedOn": act["id"], "date": "2026-03-09"}),
    );
    assert_eq!(draft["date"], json!("2026-03-09"), "{draft}");
    assert_eq!(draft["basedOn"], act["id"], "{draft}");
    assert!(
        draft["fieldStates"]["date"]["hint"]
            .as_str()
            .is_some_and(|h| h.starts_with("Не раніше ") && h.ends_with(" — дати підстави")),
        "{draft}"
    );
    for post in [false, true] {
        let e = t.err("doc.save", json!({"doc": draft.clone(), "post": post}));
        assert_eq!(e.code, 1001, "{} {}", e.message, e.data);
        assert!(
            e.data
                .to_string()
                .contains("а його дата 09.03.2026 — раніша"),
            "{}",
            e.data
        );
    }

    // A later given date is kept too.
    let later = t.ok(
        "doc.new",
        json!({"type": "t_pay", "org": org, "basedOn": act["id"], "date": "2026-03-20"}),
    );
    assert_eq!(later["date"], json!("2026-03-20"), "{later}");

    // Without a date, the default date applies, but not one earlier than the base document.
    let base_ahead = t.save_doc(
        t.doc_json("t_act", org, "2099-01-15", json!({}), json!({})),
        false,
    );
    let undated = t.ok(
        "doc.new",
        json!({"type": "t_pay", "org": org, "basedOn": base_ahead["id"]}),
    );
    assert_eq!(undated["date"], json!("2099-01-15"), "{undated}");
}

/// A production calendar of a module (`WorkCalendar`): Friday 30.10.2026 is a holiday.
struct HolidayCalendar(&'static str);

struct Holidays;

impl WorkCalendar for Holidays {
    fn is_working_day(&self, _r: &dyn engine::BoundedReads, day: Date) -> Result<bool> {
        use chrono::Datelike;
        Ok(day != date("2026-10-30") && day.weekday().number_from_monday() <= 5)
    }
}

impl Module for HolidayCalendar {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new(self.0, "Календар")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        m.contribute::<dyn WorkCalendar>(Holidays);
    }
}

/// The date rule's calendar has a single provider. A second module that registers a calendar does
/// not silently replace the first: the build fails and names both (D08: the calendar is an
/// `Optional` point).
#[test]
fn a_second_production_calendar_is_a_build_error() {
    let built = AppBuilder::new()
        .platform(EngineModule)
        .module(HolidayCalendar("cal_a"))
        .module(HolidayCalendar("cal_b"))
        .db_path(":memory:")
        .build();
    let Err(e) = built else {
        panic!("two production calendars build");
    };
    let text = e.to_string();
    assert!(
        text.contains(
            "D08 [cal_b] точка «work_calendar» має лише один внесок, а внесли «cal_a» і «cal_b»"
        ),
        "{text}"
    );
}

/// The calendar of the module moves the bound: the act of Saturday 31.10.2026 after the holiday
/// of Friday 30.10 is consumed from Thursday 29.10.
#[test]
fn the_calendar_of_a_module_moves_the_bound_by_its_holidays() {
    let mut t = TestApp::builder()
        .module(HolidayCalendar("cal"))
        .configure(|m| {
            m.document(FnDocument::new(
                DocumentTypeMeta::new("t_act", "Акт", "Акти", "test").number_prefix("АК-"),
                |_, _| Ok(MovementSet::new()),
            ));
            m.document(FnDocument::new(
                DocumentTypeMeta::new("t_wages", "Зарплата", "Зарплата", "test")
                    .number_prefix("ЗП-")
                    .based_on(&["t_act"])
                    .base_side_none("the act only fills the payment")
                    .base_date(
                        BaseDate::consumes("виплачують нараховане актом").from_last_workday(),
                    ),
                |_, _| Ok(MovementSet::new()),
            ));
        })
        .build();
    let org = t.org("ТОВ «Тест»");
    let act = t.save_doc(
        t.doc_json("t_act", org, "2026-10-31", json!({}), json!({})),
        true,
    );
    let mut pay = t.doc_json("t_wages", org, "2026-10-28", json!({}), json!({}));
    pay["basedOn"] = act["id"].clone();
    let e = t.err("doc.save", json!({"doc": pay.clone(), "post": true}));
    assert_eq!(e.code, 1001, "{} {}", e.message, e.data);
    assert!(
        e.data
            .to_string()
            .contains("Поставте дату не ранішу за 29.10.2026"),
        "{}",
        e.data
    );
    pay["date"] = json!("2026-10-29");
    t.save_doc(pay, true);
}
