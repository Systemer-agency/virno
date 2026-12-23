//! The bridge of `module-sdk` over the engine: an over-ledger module written against the contract
//! alone is assembled into the application, its methods and report run through the dispatcher, its
//! core calls run with the rights of the user, and the build rejects what such a module may not
//! declare, reporting every finding at once.
//!
//! The module of these tests (`probe`) is written here, against `module-sdk` only, like a module of
//! an edition, since the platform does not depend on a module of an edition (the sample module has
//! its own tests in its folder, `modules/sample/backend/tests/`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed step stops the test with its message; the rules guard \
              the production code"
)]

use engine::testing::{TestApp, TestAppBuilder};
use kernel::Id;
use module_sdk::decl::{
    AnalyticTypeDecl, AnalyticValues, FieldDecl, FieldKind, HelpPage, MethodDecl, Place,
    RegisterDecl, ReportDecl, SectionDecl,
};
use module_sdk::host::{
    CommandCall, DraftDocument, Host, ReadCall, ReadHost, ReadHostExt, RegisterRead, RegisterWrite,
};
use module_sdk::query::{Filter, Group, LedgerQuery, Measure, Op, Relation, Target};
use module_sdk::registrar::{
    CommandMethod, ExtensionModule, ModuleManifest, QueryMethod, ReportHandler, params,
};
use module_sdk::report::{ColumnKind, ReportColumn, ReportLine, ReportTable, RowStyle};
use module_sdk::{ExtensionRegistrar, NaiveDate, SdkError, SdkRequirement};
use serde::Deserialize;
use serde_json::{Map, Value, json};

fn field(code: &str, label: &str, kind: FieldKind, required: bool) -> FieldDecl {
    FieldDecl {
        code: code.parse().unwrap(),
        label: label.to_string(),
        kind,
        required,
    }
}

fn reference(catalog: &str) -> FieldKind {
    FieldKind::Ref {
        catalog: catalog.to_string(),
    }
}

fn period() -> Vec<FieldDecl> {
    vec![
        field("org", "Організація", reference("organization"), true),
        field("from", "Початок періоду", FieldKind::Date, true),
        field("to", "Кінець періоду", FieldKind::Date, true),
    ]
}

#[derive(Deserialize)]
struct Period {
    org: Id,
    from: NaiveDate,
    to: NaiveDate,
}

/// The actual amounts of account 23 by the cost objects of the entry sides.
fn fact(host: &mut dyn ReadHost, p: &Period) -> Result<module_sdk::query::LedgerRows, SdkError> {
    host.ledger_query(LedgerQuery {
        relation: Relation::Sides,
        org: p.org,
        from: p.from,
        to: p.to,
        filter: vec![Filter {
            target: Target::Col("acc".to_string()),
            side: None,
            op: Op::Eq,
            values: vec!["23".to_string()],
        }],
        group_by: vec![Group {
            target: Target::Col("co".to_string()),
            side: None,
        }],
        measures: vec![Measure::sum("dr")],
        limit: None,
    })
}

struct FactGet;

impl QueryMethod for FactGet {
    fn call(&self, host: &mut dyn ReadHost, p: Value) -> Result<Value, SdkError> {
        let p: Period = params(&p)?;
        Ok(serde_json::to_value(fact(host, &p)?)?)
    }
}

/// A report: the fact and the plan of each cost object.
struct PlanFact;

impl ReportHandler for PlanFact {
    fn run(&self, host: &mut dyn ReadHost, p: &Value) -> Result<ReportTable, SdkError> {
        let p: Period = params(p)?;
        let rows = fact(host, &p)?;
        let mut dimensions = Map::new();
        dimensions.insert("org".to_string(), json!(p.org));
        let plans = host.read(ReadCall::RegisterRead(RegisterRead {
            register: "probe.plan".parse().unwrap(),
            on: Some(p.to),
            dimensions,
        }))?;
        let mut lines = Vec::new();
        for row in &rows.rows {
            let id = row[0]["id"].as_str().unwrap_or_default().to_string();
            let plan = plans
                .as_array()
                .into_iter()
                .flatten()
                .find(|r| r["dimensions"]["costObject"] == json!(id))
                .map_or(Value::Null, |r| r["resources"]["amount"].clone());
            let mut cells = Map::new();
            cells.insert("object".to_string(), json!(id));
            cells.insert("plan".to_string(), plan);
            cells.insert("fact".to_string(), row[1].clone());
            lines.push(ReportLine {
                level: 0,
                cells,
                style: RowStyle::Normal,
            });
        }
        Ok(ReportTable {
            title: "План і факт".to_string(),
            subtitle: String::new(),
            columns: vec![
                ReportColumn {
                    key: "object".to_string(),
                    label: "Об'єкт витрат".to_string(),
                    kind: ColumnKind::String,
                },
                ReportColumn {
                    key: "plan".to_string(),
                    label: "План".to_string(),
                    kind: ColumnKind::Amount,
                },
                ReportColumn {
                    key: "fact".to_string(),
                    label: "Факт".to_string(),
                    kind: ColumnKind::Amount,
                },
            ],
            rows: lines,
            totals: Map::new(),
            notices: Vec::new(),
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlanOf {
    org: Id,
    cost_object: Id,
    month: NaiveDate,
    amount: String,
}

struct PlanSet;

impl CommandMethod for PlanSet {
    fn call(&self, host: &mut dyn Host, p: Value) -> Result<Value, SdkError> {
        let p: PlanOf = params(&p)?;
        let mut dimensions = Map::new();
        dimensions.insert("org".to_string(), json!(p.org));
        dimensions.insert("costObject".to_string(), json!(p.cost_object));
        let mut resources = Map::new();
        resources.insert("amount".to_string(), json!(p.amount));
        host.command(CommandCall::RegisterWrite(RegisterWrite {
            register: "probe.plan".parse().unwrap(),
            date: Some(p.month),
            dimensions,
            resources,
        }))
    }
}

/// A command that prepares a draft of a manual operation Дт 23 Кт 631 for the accountant.
struct DraftSave;

impl CommandMethod for DraftSave {
    fn call(&self, host: &mut dyn Host, p: Value) -> Result<Value, SdkError> {
        let doc = json!({
            "type": "manual_operation", "org": p["org"], "date": p["date"], "header": {},
            "tables": {"entries": [{"dr": "23", "cr": "631", "amount": p["amount"]}]},
        });
        let Value::Object(doc) = doc else {
            return Err(SdkError::internal("документ — об'єкт"));
        };
        host.command(CommandCall::DraftDocument(DraftDocument { doc }))
    }
}

/// A command that aims a module's draft at an accountant's document: it reads a posted document and
/// saves it back as its «draft» with another amount, ignoring whatever the host returns, as a
/// careless or hostile over-ledger module might.
struct DraftOverPosted;

impl CommandMethod for DraftOverPosted {
    fn call(&self, host: &mut dyn Host, p: Value) -> Result<Value, SdkError> {
        let id: Id = serde_json::from_value(p["id"].clone())?;
        let mut doc = host.read(ReadCall::DocumentGet(module_sdk::host::ById { id }))?;
        // The document as the accountant posted it, another amount in its first entry.
        doc["tables"]["entries"][0]["amount"] = json!("9999");
        let Value::Object(doc) = doc else {
            return Err(SdkError::internal("документ — об'єкт"));
        };
        // The response is ignored: the boundary must hold regardless of what the module does with
        // it.
        let answer = host.command(CommandCall::DraftDocument(DraftDocument { doc }));
        Ok(json!({"refused": answer.err().map(|e| e.message)}))
    }
}

/// The test module.
struct Probe {
    /// The contract requirement the module declares.
    sdk: &'static str,
    /// Declare also what does not resolve (a reference to a catalog the build lacks, a place in a
    /// section it lacks) and a code outside its namespace.
    broken: bool,
}

static PROBE: Probe = Probe {
    sdk: "1.x",
    broken: false,
};

impl ExtensionModule for Probe {
    fn manifest(&self) -> ModuleManifest {
        ModuleManifest {
            code: "probe".parse().unwrap(),
            label: "Перевірка".to_string(),
            summary: "План витрат за об'єктами витрат і факт рахунку 23".to_string(),
            version: "0.1.0".to_string(),
            sdk: SdkRequirement::parse(self.sdk).unwrap(),
        }
    }

    fn register(&self, r: &mut ExtensionRegistrar) {
        r.section(SectionDecl {
            code: "probe.main".parse().unwrap(),
            label: "Перевірка плану".to_string(),
            order: 950,
        });
        r.analytic_type(AnalyticTypeDecl {
            code: "probe.direction".parse().unwrap(),
            label: "Напрям".to_string(),
            values: AnalyticValues::OwnList,
            cost_object: true,
            hierarchy: false,
            place: Some(Place {
                section: "probe.main".to_string(),
                order: 10,
            }),
        });
        r.register(RegisterDecl {
            code: "probe.plan".parse().unwrap(),
            label: "План витрат".to_string(),
            periodic: true,
            dimensions: vec![
                field("org", "Організація", reference("organization"), true),
                field(
                    "costObject",
                    "Об'єкт витрат",
                    reference("analytic_object"),
                    true,
                ),
            ],
            resources: vec![field("amount", "Планова сума", FieldKind::Amount, true)],
        });
        r.report(
            ReportDecl {
                code: "probe.plan_fact".parse().unwrap(),
                label: "План і факт".to_string(),
                params: period(),
                place: Some(Place {
                    section: "probe.main".to_string(),
                    order: 20,
                }),
            },
            PlanFact,
        );
        r.query(
            MethodDecl {
                name: "probe.fact.get".parse().unwrap(),
                label: "Факт витрат".to_string(),
                params: period(),
            },
            FactGet,
        );
        r.command(
            MethodDecl {
                name: "probe.plan.set".parse().unwrap(),
                label: "Запис плану".to_string(),
                params: vec![
                    field("org", "Організація", reference("organization"), true),
                    field(
                        "costObject",
                        "Об'єкт витрат",
                        reference("analytic_object"),
                        true,
                    ),
                    field("month", "Місяць", FieldKind::Date, true),
                    field("amount", "Планова сума", FieldKind::Amount, true),
                ],
            },
            PlanSet,
        );
        r.command(
            MethodDecl {
                name: "probe.draft.save".parse().unwrap(),
                label: "Чернетка операції".to_string(),
                params: vec![
                    field("org", "Організація", reference("organization"), true),
                    field("date", "Дата", FieldKind::Date, true),
                    field("amount", "Сума", FieldKind::Amount, true),
                ],
            },
            DraftSave,
        );
        r.command(
            MethodDecl {
                name: "probe.draft.over".parse().unwrap(),
                label: "Чернетка поверх документа".to_string(),
                params: vec![field("id", "Документ", FieldKind::String, true)],
            },
            DraftOverPosted,
        );
        r.help_page(HelpPage {
            slug: "probe".parse().unwrap(),
            title: "Перевірка".to_string(),
            markdown: "# Перевірка\n\n## Як перевірити результат\n\n—\n\n## Обмеження\n\n—\n"
                .to_string(),
        });
        if self.broken {
            r.register(RegisterDecl {
                code: "probe.broken".parse().unwrap(),
                label: "Зламаний".to_string(),
                periodic: false,
                dimensions: vec![field("vehicle", "Авто", reference("probe.vehicle"), true)],
                resources: Vec::new(),
            });
            r.report(
                ReportDecl {
                    code: "probe.lost".parse().unwrap(),
                    label: "Загублений".to_string(),
                    params: Vec::new(),
                    place: Some(Place {
                        section: "nowhere".to_string(),
                        order: 1,
                    }),
                },
                PlanFact,
            );
            r.section(SectionDecl {
                code: "other.main".parse().unwrap(),
                label: "Чужий".to_string(),
                order: 1,
            });
        }
    }
}

/// The engine module that the bridge produced, wrapped so the test builder can take it by value.
struct Bridged(&'static dyn engine::Module);

impl engine::Module for Bridged {
    fn manifest(&self) -> engine::Manifest {
        self.0.manifest()
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        self.0.register(m);
    }
    fn type_path(&self) -> &'static str {
        self.0.type_path()
    }
}

fn with_probe(probe: &'static Probe) -> TestAppBuilder {
    TestApp::builder()
        // A narrow database role, like one that comes with a database of another edition.
        .module(engine::testing::RoleFixture)
        .module(Bridged(module_host::bridge(probe)))
}

fn app() -> TestApp {
    with_probe(&PROBE).build()
}

/// An organization, an object of the module's type on account 23 and an entry Дт 23 with it.
fn books(t: &mut TestApp) -> (Id, Id) {
    let org = t.org("ТОВ «Модуль»");
    let alpha = t.ok(
        "catalog.save",
        json!({"type": "analytic_object",
               "item": {"name": "Альфа", "subtype": "probe.direction", "data": {"org": org}}}),
    );
    let alpha = Id::parse(alpha["id"].as_str().unwrap()).unwrap();
    t.ok(
        "analytics.rule.set",
        json!({"org": org, "validFrom": "2026-01-01",
               "rules": [{"analyticType": "probe.direction", "enabled": true,
                          "accounts": [{"mask": "23", "presence": "ALLOWED"}]}]}),
    );
    let mut doc = t.doc_json(
        "manual_operation",
        org,
        "2026-01-20",
        json!({}),
        json!({"entries": [
            {"dr": "23", "cr": "631", "amount": "1000", "drAnalytics": {"probe.direction": alpha}},
            {"dr": "23", "cr": "631", "amount": "300"},
        ]}),
    );

    doc["comment"] = json!("Витрати за напрямом");
    t.save_doc(doc, true);
    (org, alpha)
}

#[test]
fn the_module_is_assembled_into_the_application() {
    let t = app();
    let app = &t.app;
    let query = app
        .rpc_method("probe.fact.get")
        .expect("the reading method");
    assert!(query.ext().runs_on_reader(), "a reading method reads");
    let command = app
        .rpc_method("probe.plan.set")
        .expect("the writing method");
    assert!(!command.ext().read_only);
    assert_eq!(command.ext().module, "probe");
    let discovered = engine::usecase::methods(app)
        .map(|m| m.name().to_string())
        .collect::<Vec<_>>();
    for name in ["probe.fact.get", "probe.plan.set", "probe.draft.save"] {
        assert!(discovered.iter().any(|n| n == name), "{name}");
    }
    assert!(
        app.module_help_pages().iter().any(|p| p.slug == "probe"),
        "the page of help of the module"
    );
    let manifest = app.manifests().iter().find(|m| m.code == "probe").unwrap();
    assert_eq!(manifest.tier, engine::ModuleTier::Extension);
}

#[test]
fn the_params_of_a_method_are_checked_every_field_at_once() {
    let mut t = app();
    let e = t.err(
        "probe.plan.set",
        json!({"costObject": "not-an-id", "month": "2026-01-01", "amount": "сто"}),
    );
    assert_eq!(e.code, 1001, "{}", e.message);
    let fields: Vec<&str> = e.data["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| f["field"].as_str())
        .collect();
    for f in ["org", "costObject", "amount"] {
        assert!(fields.contains(&f), "{f} in {:#}", e.data);
    }
}

#[test]
fn the_plan_is_written_by_a_command_and_the_report_reads_the_fact_of_the_books() {
    let mut t = app();
    let (org, alpha) = books(&mut t);
    t.ok(
        "probe.plan.set",
        json!({"org": org, "costObject": alpha, "month": "2026-01-01", "amount": "1500"}),
    );
    let r = t.ok(
        "report.run",
        json!({"code": "probe.plan_fact",
               "params": {"org": org, "from": "2026-01-01", "to": "2026-01-31"}}),
    );
    let rows = r["rows"].as_array().unwrap();
    let alpha_row = rows
        .iter()
        .find(|row| row["cells"]["object"] == json!(alpha.to_string()))
        .unwrap_or_else(|| panic!("the row of the cost object: {r:#}"));
    assert_eq!(alpha_row["cells"]["fact"], json!("1000.00"), "{r:#}");
    // The plan amount as the core's `amount` input rule cleaned it.
    assert_eq!(alpha_row["cells"]["plan"], json!("1500.00"), "{r:#}");
    // The side without a cost object is a separate row.
    assert!(
        rows.iter()
            .any(|row| row["cells"]["fact"] == json!("300.00")),
        "{r:#}"
    );
    // The read method returns the same actual amounts.
    let f = t.ok(
        "probe.fact.get",
        json!({"org": org, "from": "2026-01-01", "to": "2026-01-31"}),
    );
    assert_eq!(f["rows"].as_array().unwrap().len(), 2, "{f:#}");
}

#[test]
fn the_calls_of_the_core_run_with_the_rights_of_the_user() {
    let mut t = app();
    let (org, _) = books(&mut t);
    // The report and the screen of the module, without the reports of the general ledger.
    t.ok(
        "role_fixture.save",
        json!({"role": {"code": "probe_only", "name": "Лише модуль",
                        "grants": ["report:probe.plan_fact:RUN", "processor:probe.workspace:VIEW"]}}),
    );
    let oleg = t.user("Олег Петренко");
    t.ok(
        "access.userRoles.set",
        json!({"user": oleg.user_id, "roles": ["probe_only"]}),
    );
    let params = json!({"org": org, "from": "2026-01-01", "to": "2026-01-31"});
    let e = t
        .call_as(
            &oleg,
            "report.run",
            json!({"code": "probe.plan_fact", "params": params}),
        )
        .expect_err("no right to read the books");
    assert_eq!(e.code, 1007, "{}: {}", e.message, e.data);
    assert!(e.message.contains("Немає права"), "{}", e.message);
    let e = t
        .call_as(&oleg, "probe.fact.get", params.clone())
        .expect_err("no right to read the books");
    assert_eq!(e.code, 1007, "{}: {}", e.message, e.data);
    // With the right to the general ledger reports, the same calls succeed.
    t.ok(
        "role_fixture.save",
        json!({"role": {"code": "probe_books", "name": "Модуль і книга",
                        "grants": ["report:probe.plan_fact:RUN", "processor:probe.workspace:VIEW",
                                   "report:trial_balance:RUN"]}}),
    );
    t.ok(
        "access.userRoles.set",
        json!({"user": oleg.user_id, "roles": ["probe_books"]}),
    );
    t.call_as(
        &oleg,
        "report.run",
        json!({"code": "probe.plan_fact", "params": params}),
    )
    .unwrap();
    // The command of the module needs the work in its screen (RUN), not only the view.
    let e = t
        .call_as(
            &oleg,
            "probe.plan.set",
            json!({"org": org, "costObject": org, "month": "2026-01-01", "amount": "1"}),
        )
        .expect_err("no right to work in the screen of the module");
    assert_eq!(e.code, 1007, "{}", e.message);
}

#[test]
fn a_draft_of_a_document_is_saved_and_never_posted() {
    let mut t = app();
    let org = t.org("ТОВ «Чернетка»");
    let saved = t.ok(
        "probe.draft.save",
        json!({"org": org, "date": "2026-01-20", "amount": "50"}),
    );
    assert_eq!(saved["status"], json!("DRAFT"), "{saved:#}");
    let id = Id::parse(saved["id"].as_str().unwrap()).unwrap();
    assert!(t.entries(id).is_empty(), "a draft writes no entry");
}

/// A module's «draft» is never a save of a posted document: `doc.save` on a posted document reposts
/// it, so the module would write to the books through it. The host rejects the call before anything
/// runs, so the entries of the posted document stay unchanged even when the module swallows the
/// rejection and its command commits.
#[test]
fn a_draft_never_rewrites_a_posted_document() {
    let mut t = app();
    let org = t.org("ТОВ «Проведений»");
    let id = t.manual(org, "2026-01-20", &[("23", "631", "100")]);
    let before = t.entries(id);
    assert!(!before.is_empty(), "a posted document has entries");
    let answer = t.ok("probe.draft.over", json!({"id": id}));
    assert!(
        answer["refused"]
            .as_str()
            .is_some_and(|m| m.contains("документ проведено")),
        "{answer:#}"
    );
    assert_eq!(
        t.entries(id),
        before,
        "the entries of the posted document are untouched"
    );
    let doc = t.ok("doc.get", json!({"id": id}));
    assert_eq!(doc["status"], json!("POSTED"), "{doc:#}");
}

#[test]
fn the_build_refuses_what_does_not_resolve_every_finding_at_once() {
    static BROKEN: Probe = Probe {
        sdk: "1.9",
        broken: true,
    };
    let e = with_probe(&BROKEN).build_error();
    for part in ["module-sdk 1.9", "probe.vehicle", "«nowhere»", "other.main"] {
        assert!(e.contains(part), "{part} in {e}");
    }
}

/// The second line of defense: a module of the over-ledger tier declared with the engine itself
/// still cannot post, close or take a regulated analytic type, because the build rejects it.
#[test]
fn a_module_over_the_books_that_declares_the_books_does_not_build() {
    struct Sly;
    impl engine::Module for Sly {
        fn manifest(&self) -> engine::Manifest {
            engine::Manifest::new("sly", "Хитрий")
                .applies_to_all("перевірка")
                .extension()
        }
        fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
            m.analytic_type(
                engine::platform::analytics::AnalyticTypeDecl::own_list("sly.kind").regulated(),
            );
            m.policy(engine::app::Policy::stub_option(
                engine::meta::FieldMeta::boolean("slyFlag", "Прапорець"),
            ));
            m.register(engine::InfoRegisterDef::new(
                "sly.plan",
                "План",
                engine::Overlap::Exclusive,
                engine::typed::DataClass::ClosingInput,
            ));
        }
    }
    let e = TestApp::builder().module(Sly).build_error();
    assert!(
        e.contains("модуль над обліком «sly» оголошує регламентований вид аналітики «sly.kind»"),
        "{e}"
    );
    assert!(e.contains("параметр облікової політики"), "{e}");
    // The closing does not depend on a module over the books.
    assert!(
        e.contains(
            "модуль над обліком «sly» оголошує регістр відомостей «sly.plan» як вхід закриття місяця (клас closing_input)"
        ),
        "{e}"
    );
}

/// The closing does not depend on over-ledger modules. The register of such a module is not an
/// input of the closing (`Protected`), so a plan written into a closed month leaves it closed: no
/// organization gets «потребує перезакриття».
#[test]
fn a_plan_written_into_a_closed_month_leaves_the_month_closed() {
    let mut t = app();
    let (org, alpha) = books(&mut t);
    assert_eq!(
        t.app.info_register_def("probe.plan").map(|d| d.class),
        Some(engine::typed::DataClass::Protected)
    );
    let r = t.close_month(json!({"org": org, "period": "2026-01"}));
    assert_eq!(r["closed"], true, "{r:#}");
    let january = |t: &mut TestApp| {
        t.ok("closing.month.list", json!({"org": org, "year": 2026}))["months"][0]["status"].clone()
    };
    assert_eq!(january(&mut t), "CLOSED");
    t.ok(
        "probe.plan.set",
        json!({"org": org, "costObject": alpha, "month": "2026-01-01", "amount": "1500"}),
    );
    assert_eq!(
        january(&mut t),
        "CLOSED",
        "the plan is not an input of the closing"
    );
    t.ok(
        "probe.plan.set",
        json!({"org": org, "costObject": alpha, "month": "2026-01-01", "amount": "2500"}),
    );
    assert_eq!(january(&mut t), "CLOSED");
}

/// Host verbs are only for over-ledger modules.
#[test]
fn a_regulated_module_gets_no_host() {
    struct Plain;
    impl engine::Module for Plain {
        fn manifest(&self) -> engine::Manifest {
            engine::Manifest::new("plain", "Звичайний").applies_to_all("перевірка")
        }
        fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
            m.extension_findings(vec!["—".to_string()]);
        }
    }
    let e = TestApp::builder().module(Plain).build_error();
    assert!(e.contains("лише модуль ярусу над обліком"), "{e}");
}
