//! What the engine offers to modules: module sections of the accounting policy (options and
//! checks), deadlines of closing diagnostics, public document numbering, the source of a document's
//! own entry, field visibility and service fields, module warnings on core catalogs, the
//! `system.reset` template, the upgrade of the built-in parameters and catalogs, and the table
//! parts of the individual card.

use engine::meta::Condition;
use engine::testing::TestFields;
use std::collections::BTreeSet;

use engine::prelude::*;
use engine::testing::{FnDocument, TestApp, date};
use pretty_assertions::assert_eq;

fn fields(e: &engine::testing::RpcError) -> Vec<String> {
    e.data["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|m| m["field"].as_str().unwrap_or_default().to_string())
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Module sections of the accounting policy

struct PolicyModule;

impl Module for PolicyModule {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("shop", "Магазин")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        m.policy(engine::app::Policy::stub_option(
            FieldMeta::enumeration(
                "period",
                "Періодичність",
                &[("MONTH", "Щомісяця"), ("YEAR", "Щороку")],
            )
            .default_value(json!("month")),
        ));
        m.policy(engine::app::Policy::stub_option(FieldMeta::boolean(
            "control",
            "Контроль",
        )));
        m.policy(engine::app::Policy::stub_option(FieldMeta::account(
            "account",
            "Рахунок",
        )));
        // A key of the section off the form, read by the check below through its typed section (a
        // key without metadata is refused; read by its type).
        m.policy(engine::app::Policy::typed::<ShopPercent>(|_, f| f.into()));
        // ст. 108 КЗпП-like rule: a percent of at least 20; a warning above 50
        m.contribute_arc::<engine::policy_checks::PolicyChecks>(std::sync::Arc::new(
            |_ctx, req, issues| {
                let percent = req.policy.section::<ShopPercent>()?.percent.unwrap_or(20);
                if percent < 20 {
                    issues.error("policy.shop.percent", "Не менше 20 %");
                } else if percent > 50 {
                    issues.notice(
                        engine::notice::Notice::new(
                            engine::notice::PlatformNotice::ChoiceConditionUnmet,
                            "Понад 50 % — перевірте наказ",
                        )
                        .at("policy.shop.percent"),
                    );
                }
                Ok(())
            },
        ));
    }
}

/// The key of the section `shop` off the form, read by the check of the probe module.
#[derive(engine::typed::DocFields, engine::policy::PolicySection, Debug, Clone, PartialEq)]
#[policy(section = "shop")]
struct ShopPercent {
    #[field(label = "Доплата, %")]
    #[option(
        internal,
        reason = "Ключ поза формою, який читає перевірка пробного модуля"
    )]
    percent: Option<i64>,
}

fn policy_app() -> (TestApp, Id) {
    let mut t = TestApp::builder().module(PolicyModule).build();
    let org = t.org("ТОВ «Тест»");
    (t, org)
}

#[test]
fn policy_options_are_published_and_checked_by_their_metadata() {
    let (mut t, org) = policy_app();
    // The module sections only (`core: false`; without it the options of the core come too).
    let options = t.ok("meta.policyOptions", json!({"core": false}));
    // Keeps the options of the module under test (the core declares the details of the policy
    // order, `engine.*`).
    let options: Vec<Value> = options
        .as_array()
        .unwrap()
        .iter()
        .filter(|o| o["module"] != "engine")
        .cloned()
        .collect();
    let names: Vec<String> = options
        .iter()
        .map(|o| {
            format!(
                "{}.{}",
                o["module"].as_str().unwrap(),
                o["field"]["name"].as_str().unwrap()
            )
        })
        .collect();
    // The core's options come first: the payment term and the sale of movable property by a
    // nonresident of the «Податки» section, the cost accounting
    // scheme, and the accounts of goods and services and of settlements.
    assert_eq!(
        names,
        vec![
            "tax.paymentDueFromMovedDeadline",
            "tax.nonresidentMovableSale",
            "item_accounts.goodsStock",
            "item_accounts.goodsCost",
            "item_accounts.goodsRevenue",
            "item_accounts.servicesRevenue",
            "settlement_accounts.customers",
            "settlement_accounts.customersForeign",
            "settlement_accounts.advancesReceived",
            "settlement_accounts.suppliers",
            "settlement_accounts.suppliersForeign",
            "settlement_accounts.advancesIssued",
            "costs.scheme",
            "costs.class8Transit",
            "shop.period",
            "shop.control",
            "shop.account"
        ]
    );
    assert_eq!(options[0]["moduleLabel"], "Податки");
    assert_eq!(options[0]["field"]["kind"], "BOOL");
    assert_eq!(options[1]["moduleLabel"], "Податки");
    assert_eq!(options[1]["field"]["kind"], "ENUM");
    assert_eq!(options[2]["moduleLabel"], "Рахунки товарів і послуг");
    assert_eq!(options[2]["field"]["kind"], "ACCOUNT");
    assert_eq!(
        options[6]["moduleLabel"],
        "Рахунки розрахунків з контрагентами"
    );
    assert_eq!(options[12]["moduleLabel"], "Облік витрат");
    // This option writes off class 8 through the technical account 899.
    assert_eq!(options[13]["moduleLabel"], "Облік витрат");
    assert_eq!(options[13]["field"]["kind"], "BOOL");
    assert_eq!(options[14]["moduleLabel"], "Магазин");
    assert_eq!(options[14]["field"]["kind"], "ENUM");

    // Checking the kinds of the options needs no database: the first response reports all these
    // errors together, without judging the account or running the module check.
    let err = t.err(
        "policy.set",
        json!({"org": org, "validFrom": "2026-01-01",
               "policy": {"shop": {"period": "week", "control": "так", "account": "9999",
                                   "percent": 10}}}),
    );
    assert_eq!(err.code, 1001);
    let f: BTreeSet<String> = fields(&err).into_iter().collect();
    assert_eq!(
        f,
        ["policy.shop.period", "policy.shop.control"]
            .into_iter()
            .map(String::from)
            .collect()
    );
    // The checks against the database (the chart account and the module check) come in the second
    // response, both together, and nothing is written.
    let err = t.err(
        "policy.set",
        json!({"org": org, "validFrom": "2026-01-01",
               "policy": {"shop": {"period": "MONTH", "control": true, "account": "9999",
                                   "percent": 10}}}),
    );
    assert_eq!(err.code, 1001);
    let f: BTreeSet<String> = fields(&err).into_iter().collect();
    assert_eq!(
        f,
        ["policy.shop.account", "policy.shop.percent"]
            .into_iter()
            .map(String::from)
            .collect()
    );
    let stored = t.ok("policy.get", json!({"org": org, "date": "2026-02-01"}));
    assert!(stored.get("shop").is_none(), "{stored}");

    // A flat key `shop.period` is checked as well (both forms are accepted).
    let err = t.err(
        "policy.set",
        json!({"org": org, "validFrom": "2026-01-01", "policy": {"shop.period": "week"}}),
    );
    assert_eq!(fields(&err), vec!["policy.shop.period"]);

    // A valid policy with a warning is saved and returns the warning.
    let ok = t.ok(
        "policy.set",
        json!({"org": org, "validFrom": "2026-01-01",
               "policy": {"shop": {"period": "YEAR", "control": true, "account": "702",
                                   "percent": 60}}}),
    );
    assert_eq!(ok["shop"]["period"], "YEAR");
    assert_eq!(
        field_and_message(&ok["warnings"]),
        json!([{"field": "policy.shop.percent", "message": "Понад 50 % — перевірте наказ",
                "code": "engine.choice_condition_unmet"}])
    );
    // A module section's option is stored in its section.
    let p = t.read(|ctx| ctx.policy(&org, date("2026-03-01")));
    assert_eq!(
        serde_json::to_value(&p).unwrap()["shop"]["control"],
        json!(true)
    );
    // A section that is not an object.
    let err = t.err(
        "policy.set",
        json!({"org": org, "validFrom": "2026-02-01", "policy": {"shop": 5}}),
    );
    assert_eq!(fields(&err), vec!["policy.shop"]);
}

// ---------------------------------------------------------------------------------------------
// A warning with a deadline becomes an error after it

struct NoticeStep;

impl ClosingStep for NoticeStep {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        "hr.tck_notice"
    }
    fn label(&self) -> &str {
        "Повідомлення до ТЦК"
    }
    fn order(&self) -> u32 {
        61
    }
    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }
    fn run(&self, _tx: &mut StepCtx<'_, '_>, _org: &Id, _period: Period) -> Result<StepOutcome> {
        Ok(StepOutcome {
            diagnostics: vec![
                engine::testing::diagnostic(
                    engine::Severity::Warning,
                    "tck_notice_overdue",
                    "Не подано повідомлення ТЦК",
                )
                .until(date("2026-03-10")),
                engine::testing::diagnostic(
                    engine::Severity::Warning,
                    "reminder",
                    "Звірте дані з ТЦК до 01.12",
                )
                .until(date("2026-12-01")),
            ],
            ..Default::default()
        })
    }
}

#[test]
fn closing_diagnostics_escalate_after_their_deadline() {
    let mut t = TestApp::builder()
        .today(date("2026-03-15"))
        .configure(|m| {
            m.closing_step(NoticeStep);
        })
        .build();
    let org = t.org("ТОВ «Тест»");
    let step = t
        .app
        .closing_steps()
        .iter()
        .find(|s| s.code() == "hr.tck_notice")
        .unwrap()
        .clone();
    assert_eq!(step.code(), "hr.tck_notice");
    let out = t.write(|ctx| {
        engine::testing::run_closing_step(ctx, step.as_ref(), &org, "2026-02".parse().unwrap())
    });
    assert_eq!(out.diagnostics[0].severity(), Severity::Error);
    assert_eq!(
        out.diagnostics[0].cause.as_deref(),
        Some("Строк минув 10.03.2026 (сьогодні 15.03.2026)")
    );
    assert_eq!(out.diagnostics[1].severity(), Severity::Warning);
    assert!(out.has_errors());
}

// ---------------------------------------------------------------------------------------------
// Public numbering of documents

#[test]
fn another_module_takes_numbers_from_the_sequence_of_a_document_type() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(FnDocument::new(
                DocumentTypeMeta::new("receipt_order", "ПКО", "ПКО", "test").number_prefix("ПКО-"),
                |_, _| Ok(MovementSet::new()),
            ));
        })
        .build();
    let org = t.org("ТОВ «Тест»");
    let first = t.write(|ctx| ctx.next_document_number(&org, "receipt_order", date("2026-03-01")));
    assert_eq!(first, "ПКО-000001");
    // `doc.save` continues the same number sequence.
    let doc = t.save_doc(
        json!({"type": "receipt_order", "org": org, "date": "2026-03-02", "header": {}, "tables": {}}),
        false,
    );
    assert_eq!(doc["number"], "ПКО-000002");
    let third = t.write(|ctx| ctx.next_document_number(&org, "receipt_order", date("2026-03-03")));
    assert_eq!(third, "ПКО-000003");
    // A new year starts a new sequence.
    let next_year =
        t.write(|ctx| ctx.next_document_number(&org, "receipt_order", date("2027-01-02")));
    assert_eq!(next_year, "ПКО-000001");
    let err = t
        .try_write(|ctx| ctx.next_document_number(&org, "unknown", date("2026-03-01")))
        .unwrap_err();
    assert_eq!(err.code(), 1004);
}

// ---------------------------------------------------------------------------------------------
// The source of a document's own entry

#[test]
fn a_document_entry_may_carry_its_own_source() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(FnDocument::new(
                DocumentTypeMeta::new("fx_payment", "Оплата", "Оплати", "test"),
                |_, _| {
                    let mut set = MovementSet::new();
                    set.entry(GlEntry::new("631", "311", Amount::from_int(1000)));
                    set.entry(
                        GlEntry::new("92", "311", Amount::from_int(15))
                            .source("bank_fee")
                            .content("Комісія банку за платіж"),
                    );
                    Ok(set)
                },
            ));
            // A posting may not name a calculator's code as its source.
            m.document(FnDocument::new(
                DocumentTypeMeta::new("fake_fx", "Підробка", "Підробки", "test"),
                |_, _| {
                    let mut set = MovementSet::new();
                    set.entry(
                        GlEntry::new("92", "311", Amount::from_int(1)).source("fx_settlement"),
                    );
                    Ok(set)
                },
            ));
            m.document(FnDocument::new(
                DocumentTypeMeta::new("bad_source", "Погане", "Погані", "test"),
                |_, _| {
                    let mut set = MovementSet::new();
                    set.entry(GlEntry::new("631", "311", Amount::from_int(1)).source("Primary"));
                    Ok(set)
                },
            ));
        })
        .build();
    let org = t.org("ТОВ «Тест»");
    let doc = t.save_doc(
        json!({"type": "fx_payment", "org": org, "date": "2026-03-02", "header": {}, "tables": {}}),
        true,
    );
    let id = Id::parse(doc["id"].as_str().unwrap()).unwrap();
    let sources: Vec<(String, String)> = t
        .entries(id)
        .iter()
        .map(|e| (e.entry.dr.to_string(), e.source.to_string()))
        .collect();
    assert_eq!(
        sources,
        vec![
            ("631".to_string(), "primary".to_string()),
            ("92".to_string(), "bank_fee".to_string())
        ]
    );
    // Reports tell it from the main entry.
    let only = t.read(|ctx| {
        ctx.account_balance(
            &org,
            &AccountQuery::new("92").only_source("bank_fee"),
            MomentBound::end_of_day(date("2026-03-31")),
        )
    });
    assert_eq!(only[0].dr, Amount::from_int(15));
    // Reposting replaces it with the rest of the document's movements.
    t.ok("doc.post", json!({"id": id}));
    assert_eq!(t.entries(id).len(), 2);
    t.ok("doc.unpost", json!({"id": id}));
    assert!(t.entries(id).is_empty());
    // An invalid code is refused.
    let err = t.call(
        "doc.save",
        json!({"doc": {"type": "bad_source", "org": org, "date": "2026-03-02", "header": {},
                       "tables": {}}, "post": true}),
    );
    assert!(err.is_err());
    // And so is the code of a calculator: its rows are the calculator's alone.
    let err = t
        .call(
            "doc.save",
            json!({"doc": {"type": "fake_fx", "org": org, "date": "2026-03-02", "header": {},
                           "tables": {}}, "post": true}),
        )
        .unwrap_err();
    assert!(err.message.contains("код калькулятора"), "{}", err.message);
}

// ---------------------------------------------------------------------------------------------
// Field visibility and service fields

#[test]
fn visible_when_and_hidden_fields_are_published_and_checked() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(FnDocument::new(
                DocumentTypeMeta::new("receipt", "Надходження", "Надходження", "test")
                    .field(FieldMeta::enumeration(
                        "operation",
                        "Вид операції",
                        &[("customer", "Від покупця"), ("acquiring", "Еквайринг")],
                    ))
                    .field(
                        FieldMeta::amount("fee", "Комісія")
                            .visible_when(Condition::field_in("operation", &["acquiring"])),
                    )
                    .field(FieldMeta::text("purposeAuto", "Призначення (авто)").hidden()),
                |_, _| Ok(MovementSet::new()),
            ));
        })
        .build();
    let types = t.ok("meta.documentTypes", json!({}));
    let meta = types
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["code"] == "receipt")
        .unwrap()
        .clone();
    let field = |name: &str| {
        meta["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["name"] == name)
            .unwrap()
            .clone()
    };
    assert_eq!(
        field("fee")["visibleWhen"],
        json!({"field": "operation", "in": ["acquiring"]})
    );
    assert_eq!(field("purposeAuto")["hidden"], true);
    assert!(field("operation").get("hidden").is_none());
    let w = Condition::field_in("operation", &["acquiring"]);
    let holds = |v: serde_json::Value| w.holds(&|name: &str| v.get(name));
    assert!(holds(json!({"operation": "acquiring"})));
    assert!(!holds(json!({"operation": "customer"})));
    assert!(!holds(json!({})));
    // The service field is stored with the document.
    let org = t.org("ТОВ «Тест»");
    let doc = t.save_doc(
        json!({"type": "receipt", "org": org, "date": "2026-03-02",
               "header": {"operation": "customer", "purposeAuto": "Оплата за товар"}, "tables": {}}),
        false,
    );
    assert_eq!(doc["header"]["purposeAuto"], "Оплата за товар");

    // `visibleWhen` must name another field of the same form.
    let err = TestApp::builder()
        .configure(|m| {
            m.document(FnDocument::new(
                DocumentTypeMeta::new("bad", "Погане", "Погані", "test").field(
                    FieldMeta::amount("fee", "Комісія")
                        .visible_when(Condition::field_in("nope", &["x"])),
                ),
                |_, _| Ok(MovementSet::new()),
            ));
        })
        .build_error();
    assert!(
        err.contains("document `bad`: field `fee` is visible when unknown field `nope`"),
        "{err}"
    );
}

// ---------------------------------------------------------------------------------------------
// Module warnings of a core catalog

/// A module's warning on the organization card, implemented as an extension.
struct MicroWarning;

impl engine::extension::Extension for MicroWarning {
    type On = engine::extension::Of<engine::kinds::Organization>;
    type Fields = engine::typed::NoFields;
    type Tables = engine::typed::NoTables;

    fn check(
        _r: &dyn engine::BoundedReads,
        on: &engine::extension::Read<Self>,
        _ext: &engine::extension::Draft<Self>,
        phase: engine::extension::Phase,
        out: &mut engine::extension::Checks<Self>,
    ) -> Result<()> {
        if phase == engine::extension::Phase::Edit
            && on.item.data.get_str("reportingFramework").unwrap() == "MICRO"
        {
            out.notice(
                engine::notice::Notice::new(
                    engine::notice::PlatformNotice::ChoiceConditionUnmet,
                    "За показниками 2025 року підприємство мале: мікроформи не застосовуються",
                )
                .at("data.reportingFramework"),
            );
        }
        Ok(())
    }
}

/// The module that adds the warning.
struct Micro;

impl Module for Micro {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("micro_test", "Мікро")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        m.extend::<MicroWarning>();
    }
}

#[test]
fn a_module_adds_warnings_to_a_core_catalog() {
    let mut t = TestApp::builder().module(Micro).build();
    let org = t.ok(
        "catalog.save",
        json!({"type": "organization", "item": {"name": "ТОВ «Мікро»",
               "data": {"edrpou": "14360570", "koatuu": "8036100000",
                        "reportingFramework": "MICRO"}}}),
    );
    assert_eq!(
        field_and_message(&org["warnings"]),
        json!([{"field": "data.reportingFramework",
                "message": "За показниками 2025 року підприємство мале: мікроформи не застосовуються",
                "code": "engine.choice_condition_unmet"}])
    );
    let other = t.ok(
        "catalog.save",
        json!({"type": "organization", "item": {"name": "ТОВ «Мале»",
               "data": {"edrpou": "00032106", "koatuu": "8036100000",
                        "reportingFramework": "SMALL"}}}),
    );
    assert!(other.get("warnings").is_none(), "{other}");
}

// ---------------------------------------------------------------------------------------------
// `system.reset {seedDemo, template, year}`

#[test]
fn reset_passes_the_template_to_the_demo_seed_atomically() {
    let mut t = TestApp::builder()
        .configure_core(|m| {
            m.rpc(
                "test.seed",
                "Демо",
                engine::usecase::Access::Public,
                |ctx, params| {
                    let template = params["template"]
                        .as_str()
                        .unwrap_or("demo_trade")
                        .to_string();
                    if template == "broken" {
                        return Err(Error::business("шаблон не засівається"));
                    }
                    ctx.create_catalog_item(
                        "organization",
                        "",
                        &format!("Демо {template} {}", params["year"]),
                        json!({"edrpou": "14360570"}),
                    )?;
                    Ok(json!({"template": template}))
                },
            );
            m.rpc(
                "test.templates",
                "Шаблони",
                engine::usecase::Access::Public,
                |_, _| {
                    Ok(json!([{"code": "demo_trade", "available": true},
                          {"code": "demo_fop3", "available": true},
                          {"code": "broken", "available": true},
                          {"code": "demo_production", "available": false}]))
                },
            );
        })
        .configure(|m| {
            // The demo module names its methods for `system.reset` (the point `DemoMethods`).
            m.contribute::<engine::app::DemoMethods>(engine::app::DemoSeeder {
                seed: "test.seed".into(),
                templates: "test.templates".into(),
                extend: None,
            });
        })
        .build();
    let names = |t: &mut TestApp| -> Vec<String> {
        t.ok("catalog.list", json!({"type": "organization"}))["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["name"].as_str().unwrap().to_string())
            .collect()
    };
    t.ok(
        "system.reset",
        json!({"seedDemo": true, "template": "demo_fop3", "year": 2025}),
    );
    assert_eq!(names(&mut t), vec!["Демо demo_fop3 2025"]);
    t.ok("system.reset", json!({"seedDemo": true, "year": 2026}));
    assert_eq!(names(&mut t), vec!["Демо demo_trade 2026"]);
    // A failed seed keeps the previous database.
    let err = t.err(
        "system.reset",
        json!({"seedDemo": true, "template": "broken", "year": 2026}),
    );
    assert_eq!(err.code, 1006);
    assert_eq!(names(&mut t), vec!["Демо demo_trade 2026"]);
    // A template the demo module does not offer (or offers as not available) is refused before
    // anything changes.
    for template in ["demo_production", "unknown"] {
        let err = t.err(
            "system.reset",
            json!({"seedDemo": true, "template": template, "year": 2026}),
        );
        assert_eq!(err.code, 1006);
        assert!(err.message.contains("недоступний"), "{}", err.message);
    }
    assert_eq!(names(&mut t), vec!["Демо demo_trade 2026"]);
}

// ---------------------------------------------------------------------------------------------
// Built-in parameters and catalogs of the core

#[test]
fn built_in_parameters_after_spec2() {
    let mut t = TestApp::new();
    // The tax threshold of a fixed asset, the per diem in Ukraine and the kinds of cash limits are
    // norms of mod-assets and mod-cash, whose tests read the data files of the modules. Checked
    // here: «послуга» has no КСПОВО code, and the packaged-goods flag of an item.
    let unit = t.ok(
        "catalog.get",
        json!({"type": "unit", "id": t.by_code("unit", "service")}),
    );
    assert!(unit["data"]["kspovo"].is_null());
    let item = t.ok(
        "catalog.save",
        json!({"type": "item", "item": {"name": "Чай у пакетиках", "data": {"packaged": true}}}),
    );
    assert_eq!(item["data"]["packaged"], true);
    let plain = t.ok(
        "catalog.save",
        json!({"type": "item", "item": {"name": "Цукор ваговий", "data": {}}}),
    );
    assert_eq!(plain["data"]["packaged"], false);
}

#[test]
fn norms_sync_relabels_unchanged_values_and_adds_missing_ones() {
    let mut t = TestApp::new();
    // This is a database of an earlier version: the program's layer has the old reference and no
    // history of the threshold, and there is a version added by the accountant.
    t.write(|ctx| {
        engine::testing::unguarded(|| ctx.test_conn().execute_batch(
            "UPDATE pri_core_norm_versions SET article = 'ПКУ п. 44.3 у старій редакції'
               WHERE code = 'audit_retention_days';
             INSERT INTO pri_core_norm_versions(code, valid_from, origin, status, valid_to, value, article)
               VALUES ('audit_retention_days', '2026-01-01', 'USER', 'ENACTED', NULL, '2000', 'Наказ підприємства');
             DELETE FROM pri_core_norm_versions WHERE code = 'min_wage' AND valid_from < '2024-01-01';
             DELETE FROM sys_core_seeders WHERE name LIKE 'engine.norms_sync@%';",
        ))?;
        // The next release has another revision, so the database is not current for it.
        engine::platform::base_meta::forget_revision(ctx.test_conn())?;
        Ok(())
    });
    // The built-in versions are synchronized on the next start.
    let app = t.app.clone();
    app.init(&mut t.conn).unwrap();
    let list = t.ok(
        "norms.versions.list",
        json!({"code": "audit_retention_days"}),
    );
    let refs: Vec<(String, String, String)> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["validFrom"].as_str().unwrap().to_string(),
                p["origin"].as_str().unwrap().to_string(),
                p["legalRef"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    for (from, origin, legal) in &refs {
        if origin == "USER" {
            // the accountant's version: kept
            assert_eq!(
                (from.as_str(), legal.as_str()),
                ("2026-01-01", "Наказ підприємства")
            );
        } else {
            assert!(
                legal.starts_with("ПКУ п") && !legal.contains("у старій редакції"),
                "{from}: {legal}"
            );
        }
    }
    assert!(
        refs.iter().any(|(_, origin, _)| origin == "USER"),
        "{refs:?}"
    );
    assert_eq!(
        t.read(|ctx| engine::testing::norm_version(
            ctx,
            "audit_retention_days",
            date("2026-03-01")
        ))
        .map(|p| p.value)
        .as_deref(),
        Some("2000")
    );
    assert_eq!(
        t.read(|ctx| engine::testing::norm_version(ctx, "min_wage", date("2023-06-01")))
            .map(|p| p.value)
            .as_deref(),
        Some("6700.00")
    );
    // The norm synchronization leaves one record in the audit journal.
    let synced: i64 = t.read(|ctx| {
        Ok(ctx.test_conn().query_row(
            "SELECT COUNT(*) FROM pri_core_audit_entries WHERE action = 'NORMS_SYNC'",
            [],
            |r| r.get(0),
        )?)
    });
    assert!(synced >= 1);
}

// ---------------------------------------------------------------------------------------------
// The individual card: table parts defined by metadata, checked together with the card rules

#[test]
fn person_tables_are_metadata_and_their_errors_come_with_the_card_rules() {
    let mut t = TestApp::new();
    let types = t.ok("meta.catalogTypes", json!({}));
    let person = types
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["code"] == "person")
        .unwrap()
        .clone();
    let tables: Vec<&str> = person["tables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(tables, vec!["children", "pspBenefits", "disabilities"]);
    // Display fields of the rows.
    let p = t.ok(
        "catalog.save",
        json!({"type": "person", "item": {"name": "", "data": {
            "lastName": "Петренко", "firstName": "Петро", "rnokpp": "1234567890",
            "pspBenefits": [{"kind": "CHILDREN", "from": "2026-01-01"}],
            "disabilities": [{"group": "3", "from": "2025-01-01"}]}}}),
    );
    assert_eq!(p["data"]["disabilities"][0]["group$"], "III група");
    // A header format error does not stop the card rules: they check the card without the rejected
    // value, so the error for a child born after today is returned together with the field errors.
    let err = t.err(
        "catalog.save",
        json!({"type": "person", "item": {"name": "", "data": {
            "lastName": "Коваль", "firstName": "Ганна", "rnokpp": "2234567890",
            "birthDate": "не дата", "children": [{"name": "", "birthDate": "2030-01-01"}]}}}),
    );
    assert_eq!(
        fields(&err),
        vec![
            "data.birthDate",
            "data.children[0].name",
            "data.children[0].birthDate"
        ]
    );
}

/// The field, the message and the code of each warning (the cause and the action are the ones of
/// the catalogue).
fn field_and_message(ws: &serde_json::Value) -> serde_json::Value {
    ws.as_array()
        .map(|a| {
            a.iter()
                .map(|w| json!({"field": w["field"], "message": w["message"], "code": w["code"]}))
                .collect()
        })
        .unwrap_or_default()
}
