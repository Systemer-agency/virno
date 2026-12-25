//! The accounting policy order in the engine: the sections and permanent clause numbers in the
//! metadata, the accounting core options published by `meta.policyOptions {core: true}`, the «місце
//! складання» detail and the `accounting_policy {org, date}` report, which shows the edition in
//! force on the date.

use engine::app::Policy;
use engine::policy_checks::{ClauseRef, StatementKind};
use engine::prelude::*;
use engine::testing::TestApp;

fn build_error(configure: impl Fn(&mut ModuleBuilder<'_>)) -> String {
    TestApp::builder().configure(configure).build_error()
}

#[test]
fn a_number_of_a_section_or_a_clause_is_never_issued_twice() {
    // Section № 1, «core», belongs to the accounting core.
    let err = build_error(|app| {
        app.policy(Policy::section(PolicyOrderSection::new(
            "probe",
            1,
            "Пробний",
        )));
    });
    assert!(
        err.contains("policy section `probe` (№ 1) repeats the section `core` (№ 1)"),
        "{err}"
    );
    let err = build_error(|app| {
        app.policy(Policy::section(PolicyOrderSection::new(
            "core",
            40,
            "Ще раз",
        )));
    });
    assert!(err.contains("repeats the section `core`"), "{err}");
    // A clause of a section that is not declared fails the build.
    let err = build_error(|app| {
        app.policy(Policy::stub_clause_in(
            "probe",
            FieldMeta::boolean("flag", "Опція").clause(1),
        ));
    });
    assert!(
        err.contains(
            "policy option `probe.flag`: the section `probe` of the order is not declared"
        ),
        "{err}"
    );
    // A number taken by an option, by a fixed clause; the number zero.
    let err = build_error(|app| {
        app.policy(Policy::section(PolicyOrderSection::new(
            "probe",
            40,
            "Пробний",
        )));
        app.policy(Policy::stub_clause_in(
            "probe",
            FieldMeta::boolean("a", "Опція А").clause(1),
        ));
        app.policy(Policy::stub_clause_in(
            "probe",
            FieldMeta::boolean("b", "Опція Б").clause(1),
        ));
        app.policy(Policy::statement("probe", 2, "fixed", "Сталий пункт", None));
        app.policy(Policy::stub_clause_in(
            "probe",
            FieldMeta::boolean("c", "Опція В").clause(2),
        ));
        app.policy(Policy::statement("probe", 3, "removed", "Пункт", None));
        app.policy(Policy::statement("probe", 3, "other", "Інший пункт", None));
        app.policy(Policy::stub_clause_in(
            "probe",
            FieldMeta::boolean("d", "Опція Г").clause(0),
        ));
        // An option must not reuse the name of a fixed clause.
        app.policy(Policy::stub_clause_in(
            "probe",
            FieldMeta::boolean("removed", "Знову").clause(9),
        ));
    });
    for expected in [
        "policy option `probe.b`: the clause number 40.1 is zero or taken",
        "policy option `probe.c`: the clause number 40.2 is zero or taken",
        "policy clause `probe.other`: the clause number 40.3 is zero or taken",
        "policy option `probe.d`: the clause number 40.0 is zero or taken",
        "опцію облікової політики «probe.removed» оголошено двічі",
    ] {
        assert!(err.contains(expected), "{expected}\n{err}");
    }
}

#[test]
fn the_core_declares_its_section_with_the_options_and_the_form_of_accounting() {
    let t = TestApp::new();
    let sections: Vec<(u16, &str, &str)> = t
        .app
        .policy_sections()
        .map(|s| (s.no, s.key.as_str(), s.title.as_str()))
        .collect();
    assert_eq!(
        sections,
        [
            (1, "core", "Основні положення"),
            (2, "costs", "Облік витрат"),
            (16, "tax", "Податки"),
            // The accounts of goods and services and of the settlements: numbered, not printed.
            (17, "item_accounts", "Рахунки товарів і послуг"),
            (
                18,
                "settlement_accounts",
                "Рахунки розрахунків з контрагентами"
            ),
        ]
    );
    let core: Vec<(String, String)> = t
        .app
        .policy_clauses("core")
        .iter()
        .map(|c| (c.number().to_string(), c.key()))
        .collect();
    let expected = [
        ("1.1", "core.inventoryMethod"),
        ("1.2", "core.allowNegativeStock"),
        ("1.3", "core.close79Monthly"),
        ("1.4", "core.accountingForm"),
        // Інструкція № 291, клас 7, клас 9: щомісячне списання на 79
        ("1.5", "core.incomeExpenseClosing"),
        // The non-operating accounts of the exchange differences: numbered, not printed.
        ("1.6", "core.fxNonOperatingAccounts"),
        ("1.7", "core.fxSoldAssetDebt"),
    ];
    assert_eq!(
        core,
        expected
            .map(|(n, k)| (n.to_string(), k.to_string()))
            .to_vec()
    );
    // Module options are clauses in their owners' sections, so they leave no gaps in the numbering
    // of section 1: 1.5 is the last fixed clause, and 1.6 is the list of non-operating accounts.
    let clauses = t.app.policy_clauses("core");
    let fixed = clauses[4];
    assert!(
        matches!(fixed, ClauseRef::Statement(s) if s.kind == StatementKind::Fixed),
        "{fixed:?}"
    );
    assert!(
        matches!(clauses[5], ClauseRef::Option(o, _) if o.field.name == "fxNonOperatingAccounts"),
        "{:?}",
        clauses[5]
    );
    // The details of the order are policy options without a clause.
    let requisites: Vec<&str> = t
        .app
        .policy_options()
        .filter(|o| o.module == "engine")
        .inspect(|o| assert!(o.clause.is_none(), "{}", o.path()))
        .map(|o| o.field.name.as_str())
        .collect();
    assert_eq!(
        requisites,
        ["orderNumber", "orderDate", "orderPlace", "changeGround"]
    );
    // Core options are flat keys of the policy record.
    let method = t
        .app
        .policy_options()
        .find(|o| o.field.name == "inventoryMethod")
        .unwrap();
    assert!(method.flat);
    assert_eq!(method.path(), "policy.inventoryMethod");
    let scheme = t
        .app
        .policy_options()
        .find(|o| o.module == "costs" && o.field.name == "scheme")
        .unwrap();
    assert_eq!(scheme.path(), "policy.costs.scheme");
    assert_eq!(scheme.clause.as_ref().unwrap().number, "2.1");
}

#[test]
fn the_options_of_the_core_are_published_on_request_with_their_clauses() {
    let mut t = TestApp::new();
    // The module sections only: `core: false` (an older client read without `core`).
    let modules = t.ok("meta.policyOptions", json!({"core": false}));
    assert!(
        modules
            .as_array()
            .unwrap()
            .iter()
            .all(|o| o["module"] != "core"),
        "{modules}"
    );
    assert_eq!(
        modules
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["field"]["name"] == "scheme")
            .unwrap()["clause"],
        // Whether the norm was checked comes from the explanations (`explain::present_norm`), so a
        // build without them leaves it out.
        json!({"number": "2.1", "section": "costs",
               "norm": {"act": "Інструкція № 291", "article": "розд. I абз. 6", "redaction": "2025-12-23"}})
    );
    let all = t.ok("meta.policyOptions", json!({"core": true}));
    // The options of the core are published by default.
    assert_eq!(t.ok("meta.policyOptions", json!({})), all);
    let core: Vec<&Value> = all
        .as_array()
        .unwrap()
        .iter()
        .filter(|o| o["module"] == "core")
        .collect();
    // 1.1–1.3 and the options of the exchange differences (1.6, 1.7, top-level keys of `extra`)
    assert_eq!(core.len(), 5);
    assert_eq!(core[4]["field"]["name"], "fxSoldAssetDebt");
    assert_eq!(core[4]["clause"]["number"], "1.7");
    assert_eq!(core[3]["field"]["name"], "fxNonOperatingAccounts");
    assert_eq!(core[3]["field"]["multiple"], true);
    assert_eq!(core[3]["clause"]["number"], "1.6");
    assert_eq!(core[0]["moduleLabel"], "Основні положення");
    assert_eq!(core[0]["flat"], true);
    assert_eq!(core[0]["field"]["name"], "inventoryMethod");
    assert_eq!(core[0]["field"]["label"], "Оцінка запасів при вибутті");
    assert_eq!(core[0]["field"]["kind"], "ENUM");
    assert_eq!(core[0]["field"]["default"], "FIFO");
    assert_eq!(
        core[0]["field"]["enumValues"],
        json!([{"value": "FIFO", "label": "ФІФО"},
               {"value": "AVERAGE", "label": "Середньозважена собівартість"}])
    );
    assert_eq!(
        core[0]["clause"],
        json!({"number": "1.1", "section": "core",
               "norm": {"act": "НП(С)БО 9 «Запаси»", "article": "п. 16", "redaction": "2023-01-01"},
               // What the order adds to a value: shown on the form before the policy is saved; a
               // reference, no tone.
               "valueNotes": [{"value": "AVERAGE", "note": "на дату кожної операції з вибуття запасів за п. 19 НП(С)БО 9"}]})
    );
    // A control of the program, not an element of the policy: numbered, not printed.
    assert_eq!(core[1]["field"]["name"], "allowNegativeStock");
    assert_eq!(core[1]["clause"]["printed"], false);
    // Module options are not core options.
    let names: Vec<&str> = core
        .iter()
        .map(|o| o["field"]["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "inventoryMethod",
            "allowNegativeStock",
            "close79Monthly",
            "fxNonOperatingAccounts",
            "fxSoldAssetDebt"
        ]
    );
    // The metadata defaults match those of the typed policy. The exchange difference options are a
    // typed core section whose defaults are in its metadata.
    let defaults = serde_json::to_value(AccountingPolicy::default()).unwrap();
    for option in &core {
        let name = option["field"]["name"].as_str().unwrap();
        let want = match name {
            "fxNonOperatingAccounts" => {
                serde_json::json!(["14", "35", "50", "51", "53", "60", "61", "684"])
            }
            // With the income of the sale, 712 (714 / 945).
            "fxSoldAssetDebt" => json!("OPERATING"),
            _ => defaults[name].clone(),
        };
        assert_eq!(option["field"]["default"], want, "{name}");
    }
    // A detail of the order has no clause.
    let place = all
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["field"]["name"] == "orderPlace")
        .unwrap();
    assert_eq!(place["module"], "engine");
    assert_eq!(place["moduleLabel"], "Реквізити наказу");
    assert!(place.get("clause").is_none(), "{place}");
}

fn set(t: &mut TestApp, org: Id, valid_from: &str, changes: Value) -> Value {
    let mut policy = t.ok("policy.get", json!({"org": org, "date": valid_from}));
    let object = policy.as_object_mut().unwrap();
    for key in ["validFrom", "org", "warnings"] {
        object.remove(key);
    }
    for (k, v) in changes.as_object().unwrap() {
        object.insert(k.clone(), v.clone());
    }
    t.ok(
        "policy.set",
        json!({"org": org, "validFrom": valid_from, "policy": policy}),
    )
}

fn legal(t: &mut TestApp) -> Id {
    t.catalog(
        "organization",
        "ТОВ «Політика»",
        json!({"edrpou": "12345678", "kind": "LEGAL", "accountingStartDate": "2026-01-01"}),
    )
}

#[test]
fn the_report_shows_the_edition_in_force_on_the_date() {
    let mut t = TestApp::new();
    let org = legal(&mut t);
    // The typical policy of a new organization: no order.
    let typical = t.report(
        "accounting_policy",
        json!({"org": org, "date": "2026-01-31"}),
    );
    assert_eq!(typical.title, "Наказ про облікову політику");
    assert_eq!(
        typical.subtitle,
        "ТОВ «Політика»; редакція з 01.01.2026; типова, наказом не затверджена"
    );
    assert_eq!(typical.notices.len(), 1);
    assert!(
        typical.notices[0].message.contains("ПРОЄКТ"),
        "{:?}",
        typical.notices
    );
    let keys: Vec<&str> = typical.columns.iter().map(|c| c.key.as_str()).collect();
    assert_eq!(keys, ["no", "text", "value", "norm"]);
    let section = &typical.rows[0];
    assert_eq!(section.cells["no"], "1");
    assert_eq!(section.cells["text"], "Основні положення");
    let cells = |row: &ReportRow| {
        ["no", "text", "value", "norm"].map(|k| {
            row.cells
                .get(k)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        })
    };
    assert_eq!(
        cells(&section.children[0]),
        [
            "1.1",
            "Оцінка запасів при вибутті",
            "ФІФО",
            "НП(С)БО 9 «Запаси», п. 16"
        ]
    );
    // Clause 1.2 (a program control) keeps its number but is not in the order. Module options are
    // clauses in their owners' sections, so they leave no gaps in the numbering.
    let numbers: Vec<&str> = section
        .children
        .iter()
        .map(|r| r.cells["no"].as_str().unwrap())
        .collect();
    assert_eq!(numbers, ["1.1", "1.3", "1.4", "1.5"]);
    assert_eq!(
        cells(&section.children[1])[..3],
        ["1.3", "Закривати рахунок 79 щомісяця", "ні"].map(String::from)
    );
    // The fixed clause has no value; its norm is checked against the primary source.
    assert_eq!(section.children[2].cells["no"], "1.4");
    assert!(section.children[2].cells.get("value").is_none());
    assert_eq!(
        section.children[2].cells["norm"],
        "Закон № 996-XIV, ст. 8 ч. 5 абз. 3"
    );
    // Clause 2.2 «Клас 8 — через рахунок 899» is an organization setting (the processing
    // technology, Закон № 996-XIV ст. 8 ч. 5 абз. 5), not a policy element: it keeps its number but
    // is not in the order.
    let costs: Vec<&str> = typical.rows[1]
        .children
        .iter()
        .map(|r| r.cells["no"].as_str().unwrap())
        .collect();
    assert_eq!(costs, ["2.1"]);

    // The order and a second edition from April.
    let saved = set(
        &mut t,
        org,
        "2026-01-01",
        json!({"engine": {"orderNumber": "1-ОП", "orderDate": "2026-01-02", "orderPlace": "м. Львів"}}),
    );
    assert_eq!(saved["engine"]["orderPlace"], "м. Львів");
    set(
        &mut t,
        org,
        "2026-04-01",
        json!({"inventoryMethod": "AVERAGE", "costs": {"scheme": "CLASS8_AND_9"},
               "engine": {"orderNumber": "5-ОП", "orderDate": "2026-03-20", "orderPlace": "м. Львів",
                          "changeGround": "зміна вимог НП(С)БО"}}),
    );
    let first = t.report(
        "accounting_policy",
        json!({"org": org, "date": "2026-03-31"}),
    );
    assert_eq!(
        first.subtitle,
        "ТОВ «Політика»; редакція з 01.01.2026; наказ від 02.01.2026 № 1-ОП"
    );
    assert!(first.notices.is_empty(), "{:?}", first.notices);
    assert_eq!(first.rows[0].children[0].cells["value"], "ФІФО");
    let second = t.report(
        "accounting_policy",
        json!({"org": org, "date": "2026-04-01"}),
    );
    assert_eq!(
        second.subtitle,
        "ТОВ «Політика»; редакція з 01.04.2026; наказ від 20.03.2026 № 5-ОП"
    );
    assert!(second.notices.is_empty(), "{:?}", second.notices);
    // The weighted average names its periodicity: НП(С)БО 9 п. 19, the moving average.
    assert_eq!(
        second.rows[0].children[0].cells["value"],
        "Середньозважена собівартість — на дату кожної операції з вибуття запасів за п. 19 НП(С)БО 9"
    );
    assert_eq!(
        second.rows[1].children[0].cells["value"],
        "Класи 8 і 9: витрати за елементами (80–84) зі списанням на 23, 91–94"
    );
    // The order model has the previous order and the ground for the change.
    let order = t.read(|ctx| {
        engine::report::policy_order::policy_order(ctx, &org, "2026-12-31".parse().unwrap())
    });
    assert!(order.approved() && order.is_change());
    let previous = order.previous.unwrap();
    assert_eq!(
        (previous.number.as_str(), previous.date.to_string().as_str()),
        ("1-ОП", "2026-01-02")
    );
    assert_eq!(order.place, "м. Львів");
    assert_eq!(order.change_ground, "зміна вимог НП(С)БО");

    // Before the first edition and for an entrepreneur: a notice instead of the clauses.
    let early = t.report(
        "accounting_policy",
        json!({"org": org, "date": "2025-12-31"}),
    );
    assert!(early.rows.is_empty());
    assert!(
        early.notices[0].message.contains("ще не діяла"),
        "{:?}",
        early.notices
    );
    let fop = t.catalog(
        "organization",
        "ФОП Тестова Олена",
        json!({"edrpou": "3111111116", "kind": "FOP"}),
    );
    let none = t.report(
        "accounting_policy",
        json!({"org": fop, "date": "2026-01-31"}),
    );
    assert!(none.rows.is_empty());
    assert!(
        none.notices[0].message.contains("юридична особа"),
        "{:?}",
        none.notices
    );
}

#[test]
fn an_edition_recorded_with_the_requisites_of_the_previous_one_has_no_order_of_its_own() {
    let mut t = TestApp::new();
    let org = legal(&mut t);
    set(
        &mut t,
        org,
        "2026-01-01",
        json!({"engine": {"orderNumber": "1-ОП", "orderDate": "2026-01-02"}}),
    );
    // The form copies the details of the edition in force into the new one.
    set(
        &mut t,
        org,
        "2026-07-01",
        json!({"allowNegativeStock": true}),
    );
    let report = t.report(
        "accounting_policy",
        json!({"org": org, "date": "2026-07-31"}),
    );
    assert_eq!(
        report.subtitle,
        "ТОВ «Політика»; редакція з 01.07.2026; зміни до наказу від 02.01.2026 № 1-ОП наказом не затверджені"
    );
    assert_eq!(report.notices.len(), 2, "{:?}", report.notices);
    assert!(
        report.notices[0]
            .message
            .contains("наказ від 02.01.2026 № 1-ОП"),
        "{:?}",
        report.notices
    );
    assert!(
        report.notices[1].message.contains("підставу зміни"),
        "{:?}",
        report.notices
    );
    let order = t.read(|ctx| {
        engine::report::policy_order::policy_order(ctx, &org, "2026-07-31".parse().unwrap())
    });
    assert!(!order.approved() && order.is_change());
}

/// A database from an earlier release may hold an account option that the checks of that release
/// accepted but the current checks reject: an account with subaccounts
/// (`item_accounts.goodsRevenue: "70"`). The policy still opens and can be saved again, with a
/// warning on that option and without migrating the stored data; a new value of the same kind is
/// rejected (1001). The record format is unchanged.
#[test]
fn a_value_written_before_a_new_check_does_not_stop_the_policy_from_being_saved() {
    let mut t = TestApp::new();
    let org = legal(&mut t);
    // Writes the record as an earlier release could: the typical policy with a group account.
    let mut stored = t.ok("policy.get", json!({"org": org, "date": "2026-01-01"}));
    let object = stored.as_object_mut().unwrap();
    for key in ["validFrom", "org", "warnings"] {
        object.remove(key);
    }
    object.insert("item_accounts".into(), json!({"goodsRevenue": "70"}));
    let from = chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
    t.write(|ctx| {
        engine::testing::raw(ctx).set_core_info(
            engine::info::ACCOUNTING_POLICY,
            Some(&org),
            from,
            &[],
            stored.clone(),
        )
    });
    // it opens
    let read = t.ok("policy.get", json!({"org": org, "date": "2026-01-31"}));
    assert_eq!(read["item_accounts"]["goodsRevenue"], "70", "{read}");
    // A new edition that keeps it is saved, with a warning on the option.
    let saved = set(
        &mut t,
        org,
        "2026-02-01",
        json!({"inventoryMethod": "AVERAGE"}),
    );
    let warnings = saved["warnings"].as_array().cloned().unwrap_or_default();
    assert!(
        warnings
            .iter()
            .any(|w| w["field"] == "policy.item_accounts.goodsRevenue"
                && w["message"]
                    .as_str()
                    .is_some_and(|m| m.contains("має субрахунки") && m.contains("уже записаної"))),
        "{saved}"
    );
    // The same edition can also be saved again.
    set(
        &mut t,
        org,
        "2026-02-01",
        json!({"inventoryMethod": "FIFO"}),
    );
    // Another group account is a new value: refused.
    let mut policy = t.ok("policy.get", json!({"org": org, "date": "2026-02-01"}));
    let object = policy.as_object_mut().unwrap();
    for key in ["validFrom", "org", "warnings"] {
        object.remove(key);
    }
    object.insert("item_accounts".into(), json!({"goodsRevenue": "71"}));
    let e = t.err(
        "policy.set",
        json!({"org": org, "validFrom": "2026-03-01", "policy": policy}),
    );
    assert_eq!(e.code, 1001, "{e:?}");
    assert!(
        format!("{e:?}").contains("рахунок «71» має субрахунки"),
        "{e:?}"
    );
}

/// A damaged policy edition raises an error that names what is damaged, rather than yielding a
/// profile without the flag «облікова політика дозволяє від'ємні залишки» (the flags that profile
/// hooks derive are read strictly), because the organization's sections are built from that
/// profile.
#[test]
fn a_damaged_edition_of_the_policy_stops_the_profile_with_its_name() {
    let mut t = TestApp::new();
    let org = legal(&mut t);
    set(
        &mut t,
        org,
        "2026-01-01",
        json!({"allowNegativeStock": false}),
    );
    let damage = |t: &TestApp, value: &str| {
        engine::testing::unguarded(|| {
            t.conn.execute(
                "UPDATE pri_core_info_records SET value = ?1 WHERE register = 'accounting_policy'",
                [value],
            )
        })
        .unwrap()
    };
    // The option's flag holds something that is not a yes/no value.
    assert_eq!(damage(&t, r#"{"allowNegativeStock": "можливо"}"#), 1);
    let err = t.err("meta.sections", json!({"org": org}));
    assert!(
        err.message
            .contains("Поле «Дозволити від'ємні залишки запасів»: очікується «так» або «ні»"),
        "{}",
        err.message
    );
    // The record is no set of options.
    damage(&t, r#""зламано""#);
    let err = t.err("meta.sections", json!({"org": org}));
    assert!(
        err.message
            .contains("облікова політика з 01.01.2026 пошкоджена"),
        "{}",
        err.message
    );
}

/// If a profile hook leaves a flag as anything other than yes/no, the result is an error naming the
/// flag, not «ні» for every section and rule that asks for it (the profile reads the flags of the
/// hooks as strictly as the flags of the card).
#[test]
fn a_flag_a_profile_hook_derives_is_read_strictly() {
    let mut t = TestApp::builder()
        .configure_core(|c| {
            c.org_profile_hook(|_, _, data| {
                data.insert("diiaCityResident".into(), json!("можливо"));
                Ok(())
            });
        })
        .build();
    // Saving the card builds its profile.
    let err = t.err(
        "catalog.save",
        json!({"type": "organization", "item": {"name": "ТОВ «Профіль»",
            "data": {"edrpou": "12345678", "kind": "LEGAL"}}}),
    );
    assert!(
        err.message
            .contains("Поле «резидент Дія Сіті»: очікується «так» або «ні», а не «можливо»"),
        "{}",
        err.message
    );
}
