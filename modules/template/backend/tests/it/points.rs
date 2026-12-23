//! The core extension points the module uses: it contributes a policy check to `PolicyChecks`
//! (`Many`: the core runs every contribution in `policy.set`) and reads the optional `WorkCalendar`
//! that its manifest `uses` (`Optional`: without a contribution there is no such calendar, and the
//! module's behaviour is still defined).

use engine::prelude::*;
use engine::testing::TestApp;
use mod_template::TemplateModule;
use pretty_assertions::assert_eq;

use super::support::{World, operation, world, world_on};
use engine::notice::NoticeCatalog;
use mod_template::rules::notices::TemplateNotice;

#[test]
fn the_check_of_the_policy_warns_of_an_organization_without_places() {
    let mut t = super::support::app();
    let org = t.org("ТОВ «Елеватор Тест»");
    let policy = json!({"org": org, "validFrom": "2026-01-01", "policy": {"template": {"requirePlace": true}}});
    // No place yet: the policy is saved with the warning of the module.
    let saved = t.ok("policy.set", policy.clone());
    assert_eq!(
        brief(&saved["warnings"]),
        json!([{
            "field": "policy.template.requirePlace",
            "code": TemplateNotice::RequirePlaceWithoutPlaces.code(),
            "message": "В організації ще немає місць зберігання: операції відповідального зберігання не проведуться, доки ви не створите місце в довіднику «Місця зберігання»"
        }])
    );
    // With a place there is nothing to warn about.
    t.catalog(
        "template.item",
        "Склад № 2",
        json!({"org": org, "address": "м. Вінниця"}),
    );
    let saved = t.ok("policy.set", policy);
    assert_eq!(saved["warnings"], Value::Null, "{saved}");
}

/// The field, the code and the text of each warning (the cause and the action of the catalogue
/// are checked by the catalogue).
fn brief(warnings: &Value) -> Value {
    match warnings.as_array() {
        Some(list) => Value::Array(
            list.iter()
                .map(|w| json!({"field": w["field"], "code": w["code"], "message": w["message"]}))
                .collect(),
        ),
        None => warnings.clone(),
    }
}

/// The storage term warning of an acceptance dated 05.03.2026.
fn term_warnings(w: &mut World, term: &str) -> Value {
    let wheat = w.wheat;
    let mut doc = operation(w, "2026-03-05", "RECEIPT", &[(wheat, "10", "8.50")]);
    doc["header"]["term"] = json!(term);
    let saved = w.t.ok("doc.save", json!({"doc": doc, "post": false}));
    saved["warnings"].clone()
}

#[test]
fn without_a_calendar_a_term_on_a_saturday_ends_on_monday() {
    let mut w = world();
    // 28.03.2026 is a Saturday: the term ends on Monday 30.03 (ЦКУ ст. 254 ч. 5)
    assert_eq!(
        brief(&term_warnings(&mut w, "2026-03-28")),
        json!([{
            "field": "term",
            "code": TemplateNotice::TermOnDayOff.code(),
            "message": "Строк зберігання 28.03.2026 припадає на неробочий день: днем його закінчення буде перший за ним робочий день — 30.03.2026 (ЦКУ ст. 254 ч. 5)"
        }])
    );
    // Friday 27.03 is a working day: nothing to say
    assert_eq!(term_warnings(&mut w, "2026-03-27"), Value::Null);
}

/// A production calendar of a test: 30.03.2026 is a day off as well.
struct Holiday;

impl engine::WorkCalendar for Holiday {
    fn is_working_day(&self, _r: &dyn engine::BoundedReads, day: Date) -> Result<bool> {
        let holiday: Date = "2026-03-30"
            .parse()
            .map_err(|_| Error::internal("a date"))?;
        Ok(day != holiday && kernel::dates::is_weekday(day))
    }
}

/// A test module that contributes the calendar.
struct CalendarModule;

impl engine::Module for CalendarModule {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("test_calendar", "Календар тесту")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        m.contribute::<dyn engine::WorkCalendar>(Holiday);
    }
}

#[test]
fn with_a_calendar_the_term_moves_past_its_days_off() {
    let t = TestApp::builder()
        .platform(print::PrintModule)
        .module(TemplateModule)
        .module(CalendarModule)
        .build();
    let mut w = world_on(t);
    let warnings = term_warnings(&mut w, "2026-03-28");
    assert_eq!(
        warnings[0]["message"],
        json!(
            "Строк зберігання 28.03.2026 припадає на неробочий день: днем його закінчення буде перший за ним робочий день — 31.03.2026 (ЦКУ ст. 254 ч. 5)"
        )
    );
}
