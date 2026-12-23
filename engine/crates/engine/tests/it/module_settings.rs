//! Program settings (`engine::settings`): a module declares a setting by its typed key (code,
//! label, description, unit, default, bounds, level) and registers the declaration with
//! `ModuleBuilder::settings`. A fresh database stores no value and reads the default;
//! `settings.set` stores a value within the bounds, and `settings.reset` removes it; for a
//! per-organization setting, the organization's own value overrides the database value. A code
//! declared twice is D02, a code outside the module's namespace D03, an incomplete declaration D14,
//! all errors of `App::build`.

use engine::kernel::Days;
use engine::norms::NormGroup;
use engine::prelude::*;
use engine::settings::{
    Choice, PerOrg, Setting, SettingDef, SettingVariant, SettingVariants, about, bounds,
};
use engine::testing::TestApp;
use kernel::trace::Source;
use pretty_assertions::assert_eq;
use serde_json::json;

/// A search window, per organization.
const WINDOW: Setting<Days, PerOrg> = Setting::days(
    about(
        "probe.window_days",
        "Вікно пошуку, днів",
        "Скільки днів після платежу шукати документ, який його закриває",
    ),
    60,
    bounds(1, 365),
)
.group(NormGroup::Money)
.per_org();

/// A database-wide flag.
const STRICT: Setting<bool> = Setting::flag(
    about(
        "probe.strict",
        "Суворий пошук",
        "Чи шукати лише документи з тією самою сумою",
    ),
    false,
);

/// The order of a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Order {
    Oldest,
    Newest,
}

impl SettingVariants for Order {
    const VARIANTS: &'static [SettingVariant] = &[
        SettingVariant {
            code: "OLDEST",
            label: "спершу давніші",
        },
        SettingVariant {
            code: "NEWEST",
            label: "спершу новіші",
        },
    ];

    fn of_code(code: &str) -> Option<Self> {
        match code {
            "OLDEST" => Some(Order::Oldest),
            "NEWEST" => Some(Order::Newest),
            _ => None,
        }
    }
}

/// A database-wide choice.
const ORDER: Setting<Choice<Order>> = Setting::choice(
    about(
        "probe.order",
        "Порядок у нагадуваннях",
        "У якому порядку показувати знайдені документи",
    ),
    "OLDEST",
);

const DEFS: &[SettingDef] = &[WINDOW.def(), STRICT.def(), ORDER.def()];

/// A test module whose registration is a function.
struct Probe(fn(&mut ModuleBuilder<'_>));

impl Module for Probe {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("probe", "probe")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        (self.0)(m)
    }
}

fn app() -> TestApp {
    TestApp::builder()
        .module(Probe(|m| {
            m.settings(DEFS);
        }))
        .build()
}

fn build_error(register: fn(&mut ModuleBuilder<'_>)) -> String {
    let app = AppBuilder::new()
        .platform(engine::EngineModule)
        .module(Probe(register));
    match app.db_path(":memory:").build() {
        Ok(_) => panic!("the application was built"),
        Err(e) => e.to_string(),
    }
}

#[test]
fn a_fresh_base_reads_the_defaults_and_keeps_no_row() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    let read = |t: &mut TestApp| {
        t.read(|ctx| {
            Ok((
                WINDOW.get_for(ctx, &org)?.get(),
                STRICT.get(ctx)?,
                ORDER.get(ctx)?.0,
            ))
        })
    };
    assert_eq!(read(&mut t), (60, false, Order::Oldest));
    let rows: i64 = t.read(|ctx| {
        Ok(ctx
            .test_conn()
            .query_row("SELECT COUNT(*) FROM pri_core_settings", [], |r| r.get(0))?)
    });
    assert_eq!(rows, 0);
    let list = t.ok("settings.list", json!({"module": "probe"}));
    assert_eq!(
        list[0],
        json!({
            "code": "probe.window_days", "label": "Вікно пошуку, днів",
            "description": "Скільки днів після платежу шукати документ, який його закриває",
            "group": "MONEY", "groupLabel": "Гроші: банк, каса, підзвітні особи",
            "unit": "DAYS", "unitLabel": "днів", "default": 60, "min": 1, "max": 365,
            "level": "ORGANIZATION", "module": "probe",
            "value": 60, "changed": false, "origin": "DEFAULT",
        })
    );
    assert_eq!(
        (&list[2]["choices"], &list[2]["default"], &list[2]["unit"]),
        (
            &json!([{"code": "OLDEST", "label": "спершу давніші"},
                    {"code": "NEWEST", "label": "спершу новіші"}]),
            &json!("OLDEST"),
            &json!("CHOICE")
        )
    );

    // A change of the database value, of the organization value, and the return to the default.
    t.ok(
        "settings.set",
        json!({"code": "probe.strict", "value": true}),
    );
    t.ok(
        "settings.set",
        json!({"code": "probe.order", "value": "NEWEST"}),
    );
    t.ok(
        "settings.set",
        json!({"code": "probe.window_days", "value": 90}),
    );
    assert_eq!(read(&mut t), (90, true, Order::Newest));
    let row = t.ok(
        "settings.set",
        json!({"code": "probe.window_days", "value": 30, "org": org}),
    );
    assert_eq!(
        (&row["value"], &row["changed"], &row["origin"]),
        (&json!(30), &json!(true), &json!("ORGANIZATION"))
    );
    assert_eq!(read(&mut t).0, 30);
    // Every other organization gets the database value.
    let other = t.org("ТОВ «Інша»");
    assert_eq!(t.read(|ctx| Ok(WINDOW.get_for(ctx, &other)?.get())), 90);
    let row = t.ok(
        "settings.reset",
        json!({"code": "probe.window_days", "org": org}),
    );
    assert_eq!(
        (&row["value"], &row["origin"]),
        (&json!(90), &json!("BASE"))
    );
    t.ok("settings.reset", json!({"code": "probe.window_days"}));
    assert_eq!(read(&mut t).0, 60);
    // Resetting a default changes nothing.
    t.ok("settings.reset", json!({"code": "probe.window_days"}));

    // The source of a trace names the setting and the value read.
    let (_, source) = t.read(|ctx| STRICT.sourced(ctx));
    assert_eq!(source, Source::setting("probe.strict", "true"));
    let (_, source) = t.read(|ctx| ORDER.sourced(ctx));
    assert_eq!(source, Source::setting("probe.order", "NEWEST"));
}

#[test]
fn a_value_outside_the_bounds_or_of_another_kind_is_refused_with_every_error() {
    let mut t = app();
    let fields = |t: &mut TestApp, params: Value| -> Vec<(String, String)> {
        let e = t.err("settings.set", params);
        assert_eq!(e.code, 1001, "{} {}", e.message, e.data);
        e.data["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| {
                (
                    m["field"].as_str().unwrap().to_string(),
                    m["message"].as_str().unwrap().to_string(),
                )
            })
            .collect()
    };
    assert_eq!(
        fields(&mut t, json!({"code": "probe.window_days", "value": 400})),
        vec![(
            "value".to_string(),
            "Налаштування «Вікно пошуку, днів»: значення 400 поза межами: від 1 до 365".to_string()
        )]
    );
    assert_eq!(
        fields(&mut t, json!({"code": "probe.strict", "value": "так"})),
        vec![(
            "value".to_string(),
            "Налаштування «Суворий пошук»: значення — так (true) або ні (false)".to_string()
        )]
    );
    // An organization for a database-wide setting and a value that is not one of its variants: both
    // errors are returned.
    let org = t.org("ТОВ «Тест»");
    assert_eq!(
        fields(
            &mut t,
            json!({"code": "probe.order", "value": "RANDOM", "org": org})
        ),
        vec![
            (
                "org".to_string(),
                "Налаштування «Порядок у нагадуваннях» діє для всієї бази: організацію не вказують"
                    .to_string()
            ),
            (
                "value".to_string(),
                "Налаштування «Порядок у нагадуваннях»: \"RANDOM\" не є варіантом налаштування; \
                 допустимі варіанти: OLDEST (спершу давніші), NEWEST (спершу новіші)"
                    .to_string()
            ),
        ]
    );
    assert_eq!(
        fields(&mut t, json!({"code": "probe.unknown", "value": 1})),
        vec![(
            "code".to_string(),
            "Налаштування «probe.unknown» не оголошено: перелік — settings.list".to_string()
        )]
    );
    // Nothing was written.
    assert_eq!(t.read(|ctx| Ok(WINDOW.get_for(ctx, &org)?.get())), 60);
}

#[test]
fn every_change_is_a_record_of_the_journal() {
    let mut t = app();
    t.ok(
        "settings.set",
        json!({"code": "probe.window_days", "value": 45}),
    );
    t.ok("settings.reset", json!({"code": "probe.window_days"}));
    let rows: Vec<(String, String, String)> = t.read(|ctx| {
        let mut stmt = ctx.test_conn().prepare(
            "SELECT action, label, details FROM pri_core_audit_entries WHERE entity = 'SETTING' ORDER BY id",
        )?;
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    });
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(
        (rows[0].0.as_str(), rows[0].1.as_str()),
        ("SET", "Вікно пошуку, днів")
    );
    let set: Value = serde_json::from_str(&rows[0].2).unwrap();
    assert_eq!(
        (&set["before"], &set["after"], &set["default"]),
        (&Value::Null, &json!(45), &json!(60))
    );
    let reset: Value = serde_json::from_str(&rows[1].2).unwrap();
    assert_eq!(rows[1].0, "RESET");
    assert_eq!(
        (&reset["before"], &reset["after"]),
        (&json!(45), &Value::Null)
    );
}

#[test]
fn a_code_twice_outside_the_namespace_or_an_incomplete_declaration_fails_the_build() {
    let e = build_error(|m| {
        m.settings(DEFS);
        const AGAIN: &[SettingDef] = &[STRICT.def()];
        m.settings(AGAIN);
    });
    assert!(
        e.contains("D02 [probe] налаштування програми «probe.strict» оголошено двічі: модулями «probe» і «probe»"),
        "{e}"
    );
    let e = build_error(|m| {
        const FOREIGN: Setting<bool> = Setting::flag(
            about("cash.strict", "Суворо", "Чи шукати лише ту саму суму"),
            true,
        );
        const DEFS: &[SettingDef] = &[FOREIGN.def()];
        m.settings(DEFS);
    });
    assert!(
        e.contains("D03 [probe] налаштування програми «cash.strict» поза простором модуля"),
        "{e}"
    );
    let e = build_error(|m| {
        const BAD: Setting<Days> =
            Setting::days(about("probe.bad", "Дні", "Дні"), 100, bounds(1, 30));
        const DEFS: &[SettingDef] = &[BAD.def()];
        m.settings(DEFS);
    });
    assert!(
        e.contains(
            "D14 [probe] налаштування програми «probe.bad»: опис повторює назву — скажіть, на що впливає налаштування"
        ) && e.contains("D14 [probe] налаштування програми «probe.bad»: типове значення 100 поза межами 1…30"),
        "{e}"
    );
}

/// A check of the input (the `check` of a document or an extension, a check of the policy) reads a
/// setting with `get_in_check`. The view of a posting is rejected at run time, because a setting
/// changes no entry.
#[test]
fn a_check_reads_a_setting_and_a_posting_view_is_refused() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    t.ok(
        "settings.set",
        json!({"code": "probe.window_days", "value": 45, "org": org}),
    );
    t.ok(
        "settings.set",
        json!({"code": "probe.strict", "value": true}),
    );
    // The reads of a check: a read context behind `&dyn PostingReads`.
    let (window, strict) = t.read(|ctx| {
        let reads: &dyn PostingReads = ctx;
        Ok((
            WINDOW.get_in_check_for(reads, &org)?.get(),
            STRICT.get_in_check(reads)?,
        ))
    });
    assert_eq!((window, strict), (45, true));
    let (_, source) = t.read(|ctx| STRICT.sourced_in_check(ctx));
    assert_eq!(source, Source::setting("probe.strict", "true"));
    // The view of a posting gives an internal error that names the setting.
    let doc = Document::new("probe_doc", org, kernel::parse_date("2026-03-02").unwrap());
    let refused = t.read(|ctx| {
        let view = engine::PostingCtx::new(*ctx, &doc);
        let reads: &dyn PostingReads = &view;
        Ok(STRICT.get_in_check(reads).map_err(|e| e.to_string()))
    });
    let text = refused.expect_err("a posting reads no setting");
    assert!(
        text.contains("probe.strict") && text.contains("проведення не читає налаштувань"),
        "{text}"
    );
}
