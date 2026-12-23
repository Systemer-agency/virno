//! Saved report variants in the core: the migrations add the tables to an existing database, the
//! history of a variant is append-only, every change is written to the audit journal with the
//! entity `report_variant`, and a report with a `VariantSpec` keeps variants of its specs. The
//! builder's own variants (`report_builder.custom_report`) are not tested here.

use engine::testing::TestApp;
use serde_json::{Value, json};

/// A spec of the test module's report ([`TestSpec`]).
fn spec() -> Value {
    json!({"x": "Обороти"})
}

fn save(t: &mut TestApp, name: &str) -> Value {
    t.ok(
        "report.variant.save",
        json!({"kind": "BUILDER", "report": "test_spec_report", "name": name, "spec": spec()}),
    )
}

#[test]
fn the_history_of_a_variant_is_append_only() {
    let mut t = with_test_spec();
    let v = save(&mut t, "Обороти");
    let id = v["id"].as_str().unwrap().to_string();
    t.ok(
        "report.variant.save",
        json!({"id": id, "version": 1, "kind": "BUILDER", "report": "test_spec_report", "name": "Обороти за рахунками", "spec": spec()}),
    );
    let versions: i64 = t
        .conn
        .query_row(
            "SELECT COUNT(*) FROM pri_core_report_variant_versions WHERE variant_id = ?1",
            [&id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(versions, 2);
    let upd = t
        .conn
        .execute("UPDATE pri_core_report_variant_versions SET name = 'x'", [])
        .unwrap_err();
    assert!(upd.to_string().contains("append-only"), "{upd}");
    let del = t
        .conn
        .execute("DELETE FROM pri_core_report_variant_versions", [])
        .unwrap_err();
    assert!(del.to_string().contains("append-only"), "{del}");
}

#[test]
fn changes_of_variants_are_audited_and_notified() {
    let mut t = with_test_spec();
    let v = save(&mut t, "Обороти");
    let id = v["id"].as_str().unwrap().to_string();
    t.ok(
        "report.variant.setDefault",
        json!({"report": "test_spec_report", "variant": id}),
    );
    t.ok(
        "report.variant.markDeleted",
        json!({"id": id, "mark": true, "version": 1}),
    );
    let actions: Vec<String> = {
        let mut stmt = t
            .conn
            .prepare("SELECT action FROM pri_core_audit_entries WHERE entity = 'REPORT_VARIANT' AND entity_id = ?1 ORDER BY id")
            .unwrap();
        stmt.query_map([&id], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    assert_eq!(actions, ["SAVE", "SET_DEFAULT", "MARK_DELETED"]);
    assert!(
        t.changes
            .iter()
            .any(|c| c.entity == "REPORT_VARIANT" && c.id == id && c.action == "MARK_DELETED"),
        "{:?}",
        t.changes
    );
    // A deleted default variant is no longer the default.
    let list = t.ok("report.variant.list", json!({"includeDeleted": true}));
    assert_eq!(list[0]["isDefault"], false);
}

/// `build` rejects a placement of a drill-only report, whether it is the report's own or part of
/// the default layout, and reports all findings at once.
#[test]
fn a_drill_only_report_cannot_be_placed_in_a_section() {
    struct Drill;
    impl engine::Report for Drill {
        fn meta(&self) -> engine::meta::ReportMeta {
            engine::meta::ReportMeta::new("test_drill", "Розшифровка", "test").drill_only()
        }
        fn run(&self, _: &engine::ReadCtx<'_>, _: &Value) -> engine::Result<engine::ReportResult> {
            Err(engine::Error::internal("not run"))
        }
    }
    let err = TestApp::builder()
        .configure(|m| {
            m.report(Drill).place("sales", 10);
        })
        .build_error();
    assert!(
        err.contains("report `test_drill` opens only by a drill-down (`drill_only`) and cannot be placed in section `sales`"),
        "{err}"
    );
    let err = TestApp::builder()
        .configure(|m| {
            m.report(Drill);
            m.menu(engine::app::Menu::place(
                engine::app::ItemRef::report("test_drill"),
                engine::meta::Placement::new("cash", "reports", 10),
            ));
        })
        .build_error();
    assert!(err.contains("cannot be placed in section `cash`"), "{err}");
}

/// A test module's report that keeps variants of kind `BUILDER` through its own
/// [`engine::report::variants::VariantSpec`]: the core's store knows none of the builder's code.
struct TestReport;

impl engine::Report for TestReport {
    fn meta(&self) -> engine::meta::ReportMeta {
        engine::meta::ReportMeta::new("test_spec_report", "Звіт зі специфікацією", "test")
    }
    fn run(&self, _: &engine::ReadCtx<'_>, _: &Value) -> engine::Result<engine::ReportResult> {
        Err(engine::Error::internal("not run"))
    }
}

/// A spec is `{"x": <non-empty string>}`; its form is one field; a spec with `"hidden": true` is
/// visible only for a legal entity.
struct TestSpec;

impl engine::report::variants::VariantSpec for TestSpec {
    fn version(&self) -> u32 {
        7
    }
    fn check(
        &self,
        _: &engine::ReadCtx<'_>,
        spec: &Value,
    ) -> engine::Result<Vec<engine::FieldError>> {
        Ok(match spec.get("x").and_then(Value::as_str) {
            Some(x) if !x.is_empty() => Vec::new(),
            Some(_) | None => vec![engine::FieldError::new("spec.x", "Не заповнено «x»")],
        })
    }
    fn form(&self, _: &engine::ReadCtx<'_>, spec: Option<&Value>) -> Vec<engine::meta::FieldMeta> {
        let label = spec
            .and_then(|s| s.get("x"))
            .and_then(Value::as_str)
            .unwrap_or("?");
        vec![engine::meta::FieldMeta::string("x", label)]
    }
    fn visibility(&self, _: &engine::App, spec: &Value) -> Option<engine::Visibility> {
        (spec.get("hidden") == Some(&json!(true))).then(engine::Visibility::legal_entity)
    }
}

fn with_test_spec() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            m.report(TestReport).place("sales", 10);
        })
        .configure_core(|c| {
            c.report_variant_spec("test_spec_report", TestSpec);
        })
        .build()
}

/// Any report with a `VariantSpec` keeps variants of kind `BUILDER`. The spec checks them (1001
/// with its paths) and provides the form, its version is stored, and a variant with a section is a
/// report of that section, visible as the spec decides. Variants of params of such a report are
/// rejected, and so are variants of kind `BUILDER` of a report without a spec.
#[test]
fn a_report_with_a_variant_spec_keeps_variants_of_its_specs() {
    let mut t = with_test_spec();
    let draft = |spec: Value| {
        json!({"kind": "BUILDER", "report": "test_spec_report", "name": "Мій звіт",
               "section": "sales", "spec": spec})
    };
    let err = t.err("report.variant.save", draft(json!({"x": ""})));
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["messages"][0]["field"], "spec.x", "{err:?}");
    let v = t.ok(
        "report.variant.save",
        draft(json!({"x": "Склад", "hidden": true})),
    );
    assert_eq!(v["report"], "test_spec_report");
    let params: Vec<(&str, &str)> = v["params"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| (f["name"].as_str().unwrap(), f["label"].as_str().unwrap()))
        .collect();
    assert_eq!(params, [("x", "Склад")]);
    assert_eq!(v["problems"], json!([]));
    let spec_version: i64 = t
        .conn
        .query_row(
            "SELECT spec_version FROM pri_core_report_variants WHERE id = ?1",
            [v["id"].as_str().unwrap()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(spec_version, 7);
    // The menu: the variant is a report of «Продаж → Звіти», for a legal entity only.
    let item_of = |sections: &Value| -> Option<Value> {
        sections.as_array()?.iter().find(|s| s["code"] == "sales")?["groups"]
            .as_array()?
            .iter()
            .find(|g| g["code"] == "reports")?["items"]
            .as_array()?
            .iter()
            .find(|i| i["label"] == "Мій звіт")
            .cloned()
    };
    let org = t.org("ТОВ «Специфікація»");
    let item = item_of(&t.ok("meta.sections", json!({"org": org}))).expect("placed");
    assert_eq!(item["code"], "test_spec_report");
    assert_eq!(item["params"]["variant"], v["id"]);
    let fop = t.catalog(
        "organization",
        "ФОП Специфікація",
        json!({"kind": "FOP", "edrpou": "3000000102"}),
    );
    assert!(item_of(&t.ok("meta.sections", json!({"org": fop}))).is_none());
    // Params of a report with a spec; a spec of a report without one.
    let err = t.err(
        "report.variant.save",
        json!({"kind": "PARAMS", "report": "test_spec_report", "name": "Параметри",
               "spec": {"params": {}}}),
    );
    assert_eq!(
        err.data["messages"][0]["message"], "Невідомий звіт",
        "{err:?}"
    );
    let err = t.err(
        "report.variant.save",
        json!({"kind": "BUILDER", "report": "trial_balance", "name": "ОСВ", "spec": {"x": "a"}}),
    );
    assert_eq!(
        err.data["messages"][0]["message"],
        "Варіант конструктора належить звіту «test_spec_report»",
        "{err:?}"
    );
    let err = t.err(
        "report.variant.import",
        json!({"items": [{"report": "test_spec_report", "name": "Локальний", "params": {}}]}),
    );
    assert_eq!(
        err.data["messages"][0]["field"], "items[0].report",
        "{err:?}"
    );
}

/// `build` rejects a spec for a report that is not registered and a second spec for the same
/// report, reporting all findings at once.
#[test]
fn a_variant_spec_names_a_registered_report_once() {
    let err = TestApp::builder()
        .configure(|m| {
            m.report(TestReport).place("sales", 10);
        })
        .configure_core(|c| {
            c.report_variant_spec("test_unknown", TestSpec)
                .report_variant_spec("test_spec_report", TestSpec)
                .report_variant_spec("test_spec_report", TestSpec);
        })
        .build_error();
    assert!(
        err.contains("report variant spec of report `test_unknown`, which is not registered"),
        "{err}"
    );
    assert!(
        err.contains("специфікацію варіантів звіту «test_spec_report» оголошено двічі"),
        "{err}"
    );
}
